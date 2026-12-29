//! La connexion entre deux joueurs, par un relais ([`Relay`]) : les deux
//! donnent le même nom de salon, et le relais fait passer leurs paquets de l'un
//! à l'autre. Aucun ne voit l'adresse de l'autre. Le relais ne connaît pas
//! le jeu et ne garde rien : n'importe qui peut lancer le sien
//! (`cargo run --release --example relay`), et [`Host`] en ouvre un dans le
//! jeu, pour jouer sans intermédiaire.
//!
//! Tout passe en UDP. Le premier octet dit le sens du message ; les paquets
//! perdus ne sont pas renvoyés, sauf l'arrivée au salon et la présentation,
//! répétées jusqu'à leur réponse.

use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Au relais : ENTER, l'empreinte du jeu et de sa version, puis le nom du
/// salon ; il répond PLACE et la place (0 ou 1), ou FULL.
const ENTER: u8 = 1;
const PLACE: u8 = 2;
const FULL: u8 = 3;
/// À l'autre joueur, par le relais : ses réglages, une image, un départ.
const HELLO: u8 = 4;
const PLAY: u8 = 5;
const LEAVE: u8 = 6;
/// Sur un réseau local, à tous : SEEK et la marque ([`Mark`]) de qui cherche ;
/// un hôte répond HERE et la sienne.
const SEEK: u8 = 7;
const HERE: u8 = 8;

/// Le port d'un relais, quand son adresse n'en dit rien.
pub(crate) const PORT: u16 = 7777;
/// Le nom d'un salon au plus, en octets.
const NAME: usize = 32;
/// Un paquet au plus.
const PACKET: usize = 512;
/// Entre deux demandes sans réponse.
const AGAIN: Duration = Duration::from_millis(250);
/// Sans nouvelles au-delà, la connexion est perdue.
const SILENCE: Duration = Duration::from_secs(8);

/// Un nom de salon tel que le relais le compare : sans majuscules, ni
/// espaces ou ponctuation, qu'on oublie en le dictant. `None` s'il ne reste
/// rien ou s'il est trop long.
pub(crate) fn room_name(typed: &str) -> Option<String> {
    let name: String = typed.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    (1..=NAME).contains(&name.len()).then_some(name)
}

fn game_print(game: &str) -> [u8; 8] {
    crate::rollback::fingerprint(&game).to_le_bytes()
}

/// Les signes d'un code : ni I, ni L, ni O, ni U, qu'on lit de travers.
const SIGNS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Un code fait 40 bits : l'adresse et 8 bits de contrôle, mêlés par un
/// multiplicateur impair, donc inversible.
const CODE: u64 = (1 << 40) - 1;
const MIX: u64 = 0x9E_3779_B97F;
/// Son inverse : `MIX * UNMIX` vaut 1 sur 40 bits.
const UNMIX: u64 = 0x4C_19BC_067F;

/// L'adresse avec son contrôle, qui refuse un code mal tapé.
fn checked(ip: u32) -> u64 {
    u64::from(ip) << 8 | u64::from(ip.wrapping_mul(0x9E37_79B1) >> 24)
}

/// Un code court à donner à la place d'une adresse, qu'il ne montre pas. Ce
/// n'est pas un secret : qui a le code peut retrouver l'adresse.
pub(crate) fn code(ip: Ipv4Addr) -> String {
    let value = checked(ip.into()).wrapping_mul(MIX) & CODE;
    let sign = |k: u32| char::from(SIGNS[(value >> (35 - 5 * k)) as usize & 31]);
    let signs = |range: std::ops::Range<u32>| range.map(sign).collect::<String>();
    format!("{}-{}", signs(0..4), signs(4..8))
}

/// L'adresse d'un code, tapé avec ou sans son tiret.
fn decode(typed: &str) -> Option<Ipv4Addr> {
    let signs = typed.bytes().filter(|c| !matches!(c, b'-' | b' ')).map(|c| match c.to_ascii_uppercase() {
        b'O' => b'0',
        b'I' | b'L' => b'1',
        c => c,
    });
    let values: Option<Vec<u64>> = signs.map(|c| SIGNS.iter().position(|s| *s == c).map(|v| v as u64)).collect();
    let value = values.filter(|v| v.len() == 8)?.iter().fold(0, |value, v| value << 5 | v);
    let value = value.wrapping_mul(UNMIX) & CODE;
    let ip = (value >> 8) as u32;
    (checked(ip) == value).then(|| ip.into())
}

/// L'adresse d'un relais telle qu'on la tape : un code, un nom ou un numéro,
/// avec ou sans port.
fn resolve(typed: &str) -> Result<SocketAddr, Error> {
    let typed = typed.trim();
    if let Some(ip) = decode(typed) {
        return Ok((ip, PORT).into());
    }
    let mut found = match typed.parse::<IpAddr>() {
        Ok(ip) => return Ok((ip, PORT).into()),
        Err(_) if typed.contains(':') => typed.to_socket_addrs()?,
        Err(_) => (typed, PORT).to_socket_addrs()?,
    };
    found.next().ok_or(ErrorKind::NotFound.into())
}

/// Où en est la connexion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Le relais n'a pas encore répondu.
    Calling,
    /// Le premier arrivé attend l'autre joueur.
    Waiting,
    /// Les deux joueurs sont là : ma place (0 pour le premier arrivé) et les
    /// réglages du joueur 0, qui valent pour les deux.
    Linked { me: usize, settings: Vec<u8> },
    /// Fini, et pourquoi, pour le joueur.
    Lost(&'static str),
}

pub struct Link {
    socket: UdpSocket,
    enter: Vec<u8>,
    settings: Vec<u8>,
    state: State,
    place: Option<usize>,
    sent: Instant,
    /// Les dernières nouvelles : du relais, puis de l'autre joueur.
    heard: Instant,
}

impl Link {
    /// Entre dans le salon `room` ([`room_name`]) du relais `relay`, au port
    /// [`PORT`] s'il n'est pas dit. `game` nomme le jeu et sa version : seuls
    /// les mêmes se rencontrent. `settings` sont mes réglages, si je suis le
    /// premier.
    pub fn enter(relay: &str, game: &str, room: &str, settings: &[u8]) -> Result<Link, Error> {
        let relay = resolve(relay)?;
        let any: IpAddr = if relay.is_ipv4() { Ipv4Addr::UNSPECIFIED.into() } else { Ipv6Addr::UNSPECIFIED.into() };
        let socket = UdpSocket::bind((any, 0))?;
        socket.connect(relay)?;
        socket.set_nonblocking(true)?;
        let game = game_print(game);
        let now = Instant::now();
        let link = Link {
            socket,
            enter: [&[ENTER], &game[..], room.as_bytes()].concat(),
            settings: settings.to_vec(),
            state: State::Calling,
            place: None,
            sent: now,
            heard: now,
        };
        link.post(&link.enter);
        Ok(link)
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// Envoie un paquet de la partie à l'autre joueur.
    pub fn send(&self, data: &[u8]) {
        self.post(&[&[PLAY], data].concat());
    }

    /// À appeler à chaque image : avance la connexion et rend les paquets de
    /// la partie arrivés depuis.
    pub fn receive(&mut self) -> Vec<Vec<u8>> {
        let mut play = Vec::new();
        let mut buffer = [0; PACKET];
        while !matches!(self.state, State::Lost(_)) {
            match self.socket.recv(&mut buffer) {
                Ok(n) => play.extend(self.read(&buffer[..n])),
                // Sous Windows, un envoi à un relais arrêté revient en erreur
                // ici : le silence en décidera.
                Err(e) if e.kind() == ErrorKind::ConnectionReset => {}
                Err(_) => break,
            }
        }
        self.keep_alive();
        play
    }

    fn read(&mut self, data: &[u8]) -> Option<Vec<u8>> {
        let (&kind, body) = data.split_first()?;
        match (kind, self.place) {
            // La place change si l'autre joueur est parti avant la partie.
            (PLACE, _) if matches!(self.state, State::Calling | State::Waiting) => {
                self.place = body.first().map(|&p| usize::from(p.min(1)));
                self.state = State::Waiting;
                self.heard = Instant::now();
            }
            (FULL, _) if self.state == State::Calling => self.state = State::Lost("This room is already in use."),
            (HELLO, Some(me)) => {
                self.heard = Instant::now();
                if self.state == State::Waiting {
                    let settings = if me == 0 { self.settings.clone() } else { body.to_vec() };
                    self.state = State::Linked { me, settings };
                    self.introduce();
                } else if me == 0 {
                    // Il n'a pas reçu ma présentation.
                    self.introduce();
                }
            }
            (PLAY, Some(_)) if matches!(self.state, State::Linked { .. }) => {
                self.heard = Instant::now();
                return Some(body.to_vec());
            }
            (LEAVE, Some(_)) if matches!(self.state, State::Linked { .. }) => self.state = State::Lost("The other player has left."),
            _ => {}
        }
        None
    }

    /// Répète ce qui attend une réponse, et constate un silence.
    fn keep_alive(&mut self) {
        let linked = matches!(self.state, State::Linked { .. });
        if self.heard.elapsed() > SILENCE {
            self.state = State::Lost(if linked { "The connection was lost." } else { "No answer from this address." });
        } else if !linked && self.sent.elapsed() > AGAIN {
            self.sent = Instant::now();
            self.post(&self.enter);
            // Le second arrivé se présente : le premier est forcément là.
            if self.place == Some(1) {
                self.introduce();
            }
        }
    }

    fn introduce(&self) {
        self.post(&[&[HELLO], &self.settings[..]].concat());
    }

    /// Un envoi manqué vaut un paquet perdu.
    fn post(&self, data: &[u8]) {
        let _ = self.socket.send(data);
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.post(&[LEAVE]);
    }
}

/// Un salon : ses deux joueurs, et depuis quand ils se taisent.
struct Room {
    players: [Option<(SocketAddr, Instant)>; 2],
}

/// Le relais : des salons de deux joueurs. Il n'envoie qu'en réponse, jamais
/// plus qu'il ne reçoit, et ne dit à personne l'adresse d'un autre.
#[derive(Default)]
pub struct Relay {
    rooms: HashMap<Vec<u8>, Room>,
    places: HashMap<SocketAddr, (Vec<u8>, usize)>,
}

/// Les salons au plus, et ceux d'une même adresse.
const ROOMS: usize = 1000;
const PER_ADDRESS: usize = 8;

impl Relay {
    /// Traite un paquet venu de `from` ; rend celui à envoyer, et à qui.
    pub fn handle(&mut self, from: SocketAddr, data: &[u8], now: Instant) -> Option<(SocketAddr, Vec<u8>)> {
        let (&kind, body) = data.split_first()?;
        if kind == ENTER {
            return Some((from, self.enter(from, body, now)?));
        }
        let (name, place) = self.places.get(&from)?;
        let room = self.rooms.get_mut(name)?;
        room.players[*place] = Some((from, now));
        let other = room.players[1 - place];
        if kind == LEAVE {
            self.leave(from);
        }
        matches!(kind, HELLO | PLAY | LEAVE).then_some((other?.0, data.to_vec()))
    }

    /// Un joueur attend-il l'autre, ou personne n'est là ?
    fn has_place(&self) -> bool {
        self.rooms.values().all(|room| room.players.contains(&None))
    }

    fn enter(&mut self, from: SocketAddr, name: &[u8], now: Instant) -> Option<Vec<u8>> {
        if !(9..=8 + NAME).contains(&name.len()) {
            return None;
        }
        if self.places.get(&from).is_some_and(|(old, _)| old != name) {
            self.leave(from);
        }
        if !self.places.contains_key(&from) {
            self.clean(now);
            let same = self.places.keys().filter(|a| a.ip() == from.ip()).count();
            let known = self.rooms.get(name);
            let place = known.map_or(Some(0), |room| room.players.iter().position(Option::is_none));
            let room_left = known.is_some() || self.rooms.len() < ROOMS;
            let Some(place) = place.filter(|_| same < PER_ADDRESS && room_left) else { return Some(vec![FULL]) };
            self.places.insert(from, (name.to_vec(), place));
        }
        let place = self.places[&from].1;
        let room = self.rooms.entry(name.to_vec()).or_insert(Room { players: [None; 2] });
        room.players[place] = Some((from, now));
        Some(vec![PLACE, place as u8])
    }

    /// Un joueur part : le salon ferme, et son nom redevient libre.
    fn leave(&mut self, player: SocketAddr) {
        if let Some((name, _)) = self.places.remove(&player)
            && let Some(room) = self.rooms.remove(&name)
        {
            for (address, _) in room.players.into_iter().flatten() {
                self.places.remove(&address);
            }
        }
    }

    /// Ferme les salons où quelqu'un se tait depuis trop longtemps.
    fn clean(&mut self, now: Instant) {
        let silent = |p: &(SocketAddr, Instant)| now.duration_since(p.1) > SILENCE;
        let gone: Vec<_> = self.rooms.values().filter_map(|r| r.players.iter().flatten().find(|p| silent(p))).map(|p| p.0).collect();
        for player in gone {
            self.leave(player);
        }
    }
}

/// Ce qui distingue deux copies du même jeu sur un réseau local : l'empreinte
/// du jeu, et un numéro au hasard.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark {
    game: [u8; 8],
    id: u64,
}

impl Mark {
    pub fn new(game: &str) -> Mark {
        Mark { game: game_print(game), id: RandomState::new().build_hasher().finish() }
    }

    fn write(&self, kind: u8) -> Vec<u8> {
        [&[kind], &self.game[..], &self.id.to_le_bytes()].concat()
    }

    /// Le numéro d'une autre copie du même jeu.
    fn read(&self, kind: u8, data: &[u8]) -> Option<u64> {
        let id = data.strip_prefix(&[kind])?.strip_prefix(&self.game)?;
        Some(u64::from_le_bytes(id.try_into().ok()?)).filter(|id| *id != self.id)
    }
}

/// La recherche d'un hôte sur le réseau local. Les deux joueurs cherchent et
/// hébergent à la fois : celui au plus petit numéro reste l'hôte, l'autre le
/// rejoint.
pub(crate) struct Search {
    socket: UdpSocket,
    mark: Mark,
    hosting: bool,
    to: SocketAddr,
    sent: Option<Instant>,
}

impl Search {
    /// Cherche en `to`, par exemple tout le réseau (255.255.255.255) au port
    /// [`PORT`]. Sans héberger soi-même (`hosting`), on rejoint n'importe qui.
    pub fn new(mark: Mark, hosting: bool, to: SocketAddr) -> Result<Search, Error> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        socket.set_broadcast(true)?;
        socket.set_nonblocking(true)?;
        Ok(Search { socket, mark, hosting, to, sent: None })
    }

    /// À appeler à chaque image : l'adresse de l'hôte à rejoindre, une fois
    /// trouvé.
    pub fn found(&mut self) -> Option<SocketAddr> {
        if self.sent.is_none_or(|sent| sent.elapsed() > AGAIN) {
            self.sent = Some(Instant::now());
            let _ = self.socket.send_to(&self.mark.write(SEEK), self.to);
        }
        let mut buffer = [0; PACKET];
        loop {
            match self.socket.recv_from(&mut buffer) {
                Ok((n, from)) => {
                    let id = self.mark.read(HERE, &buffer[..n]);
                    if id.is_some_and(|id| !self.hosting || id < self.mark.id) {
                        return Some(from);
                    }
                }
                Err(e) if e.kind() == ErrorKind::ConnectionReset => {}
                Err(_) => return None,
            }
        }
    }
}

/// Un relais ouvert dans le jeu, sur son fil, jusqu'à ce qu'on le lâche.
pub(crate) struct Host {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Host {
    /// Entre deux regards sur `stop`.
    const PAUSE: Duration = Duration::from_millis(50);

    /// Avec `mark`, il se montre à ceux qui cherchent ([`Search`]), tant qu'il
    /// reste une place.
    pub fn open(address: impl ToSocketAddrs, mark: Option<Mark>) -> Result<Host, Error> {
        let socket = UdpSocket::bind(address)?;
        socket.set_read_timeout(Some(Host::PAUSE))?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            let (mut relay, mut buffer) = (Relay::default(), [0; PACKET]);
            let mut end = None;
            // Une fois lâché, le temps de transmettre les derniers paquets.
            while end.is_none_or(|end| Instant::now() < end) {
                if let Ok((n, from)) = socket.recv_from(&mut buffer) {
                    let data = &buffer[..n];
                    let answer = match mark.filter(|mark| mark.read(SEEK, data).is_some()) {
                        Some(mark) => relay.has_place().then(|| (from, mark.write(HERE))),
                        None => relay.handle(from, data, Instant::now()),
                    };
                    if let Some((to, data)) = answer {
                        let _ = socket.send_to(&data, to);
                    }
                }
                if end.is_none() && stopped.load(Ordering::Relaxed) {
                    end = Some(Instant::now() + Host::PAUSE);
                }
            }
        });
        Ok(Host { stop, thread: Some(thread) })
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_adresse_se_tape_avec_ou_sans_port() {
        for (typed, wanted) in [(" 10.0.0.2 ", "10.0.0.2:7777"), ("10.0.0.2:80", "10.0.0.2:80"), ("::1", "[::1]:7777"), ("[::1]:80", "[::1]:80")] {
            assert_eq!(resolve(typed).unwrap().to_string(), wanted);
        }
        assert!(resolve("10.0.0.2:port").is_err());
    }

    fn player(n: u8) -> SocketAddr {
        SocketAddr::from(([10, 0, 0, n], 1000))
    }

    fn enter(name: &str) -> Vec<u8> {
        [&[ENTER], &[0; 8][..], name.as_bytes()].concat()
    }

    #[test]
    fn un_code_vaut_une_adresse() {
        for ip in [Ipv4Addr::new(198, 51, 100, 7), Ipv4Addr::new(198, 51, 100, 8), Ipv4Addr::UNSPECIFIED, Ipv4Addr::BROADCAST] {
            let code = code(ip);
            assert_eq!(code.len(), 9);
            assert_eq!(resolve(&code.to_lowercase()).unwrap(), (ip, PORT).into());
            // Presque toute faute de frappe se voit.
            let wrong = (0..9).filter(|&k| k != 4).flat_map(|k| SIGNS.iter().map(move |s| (k, *s))).filter(|&(k, s)| {
                let mut typed = code.clone().into_bytes();
                typed[k] = s;
                decode(std::str::from_utf8(&typed).unwrap()).is_some_and(|found| found != ip)
            });
            assert!(wrong.count() < 8, "sur 248 fautes possibles");
        }
        assert_eq!((decode("ABCD"), decode("10.0.0.2"), decode("")), (None, None, None));
    }

    #[test]
    fn un_nom_de_salon_se_dicte() {
        assert_eq!(room_name(" Disc-Party 42 ").as_deref(), Some("discparty42"));
        assert_eq!(room_name("ドクロ").as_deref(), Some("ドクロ"));
        assert_eq!((room_name(" - "), room_name(&"a".repeat(33))), (None, None));
    }

    #[test]
    fn le_relais_reunit_deux_joueurs() {
        let (mut relay, now) = (Relay::default(), Instant::now());
        let [a, b, c] = [1, 2, 3].map(player);
        assert_eq!(relay.handle(a, &enter("x"), now), Some((a, vec![PLACE, 0])));
        assert_eq!(relay.handle(a, &enter("x"), now), Some((a, vec![PLACE, 0])), "la demande se répète");
        assert_eq!(relay.handle(a, &[PLAY, 7], now), None, "personne encore");
        assert_eq!(relay.handle(b, &enter("x"), now), Some((b, vec![PLACE, 1])));
        assert_eq!(relay.handle(c, &enter("x"), now), Some((c, vec![FULL])));
        assert_eq!(relay.handle(a, &[PLAY, 7], now), Some((b, vec![PLAY, 7])));
        assert_eq!(relay.handle(b, &[HELLO, 8], now), Some((a, vec![HELLO, 8])));
        assert_eq!(relay.handle(c, &[PLAY, 9], now), None, "un inconnu ne parle à personne");
        assert_eq!(relay.handle(b, &[LEAVE], now), Some((a, vec![LEAVE])));
        assert!(relay.rooms.is_empty() && relay.places.is_empty());
    }

    #[test]
    fn un_salon_abandonne_se_libere() {
        let (mut relay, now) = (Relay::default(), Instant::now());
        relay.handle(player(1), &enter("x"), now);
        let later = now + SILENCE * 2;
        assert_eq!(relay.handle(player(2), &enter("x"), later), Some((player(2), vec![PLACE, 0])));
        assert_eq!(relay.places.len(), 1);
    }

    #[test]
    fn une_adresse_ne_prend_pas_tous_les_salons() {
        let (mut relay, now) = (Relay::default(), Instant::now());
        let answers = (0..20).map(|n| relay.handle(SocketAddr::from(([10, 0, 0, 1], 1000 + n)), &enter(&format!("r{n}")), now).unwrap().1);
        assert_eq!(answers.filter(|a| a[0] == PLACE).count(), PER_ADDRESS);
    }

    /// Deux copies qui cherchent et hébergent à la fois : une seule rejoint
    /// l'autre, et un salon plein ne se montre plus.
    #[test]
    fn deux_joueurs_se_trouvent_sur_le_reseau() {
        let ports = ["127.0.0.1:7794", "127.0.0.1:7795"].map(|a| a.parse::<SocketAddr>().unwrap());
        let marks = [Mark { id: 1, ..Mark::new("jeu 1") }, Mark { id: 2, ..Mark::new("jeu 1") }];
        let _hosts = [0, 1].map(|k| Host::open(ports[k], Some(marks[k])).unwrap());
        let look = |mark: Mark, hosting: bool, to: usize| {
            let mut search = Search::new(mark, hosting, ports[to]).unwrap();
            let start = Instant::now();
            std::iter::repeat_with(|| search.found()).take_while(|_| start.elapsed() < AGAIN).find_map(|found| found)
        };
        assert_eq!(look(marks[1], true, 0), Some(ports[0]), "le plus grand numéro rejoint l'autre");
        assert_eq!(look(marks[0], true, 1), None, "le plus petit reste l'hôte");
        assert_eq!(look(marks[0], true, 0), None, "on ne se trouve pas soi-même");
        assert_eq!(look(marks[0], false, 1), Some(ports[1]), "sans héberger, on rejoint n'importe qui");
        assert_eq!(look(Mark::new("jeu 2"), false, 0), None, "un autre jeu ne se trouve pas");
        let _players = [0, 1].map(|_| Link::enter("127.0.0.1:7794", "jeu 1", "x", &[]).unwrap());
        std::thread::sleep(AGAIN);
        assert_eq!(look(marks[1], true, 0), None, "la place est prise");
    }

    /// Le premier arrivé se tait pour de bon : le second prend sa place, pour
    /// que le suivant ait l'autre.
    #[test]
    fn la_place_suit_le_relais() {
        let mut link = Link::enter("127.0.0.1:9", "jeu 1", "x", &[]).unwrap();
        for place in [1, 0] {
            link.read(&[PLACE, place]);
            assert_eq!((link.place, link.state()), (Some(place.into()), &State::Waiting));
        }
        link.read(&[HELLO]);
        link.read(&[PLACE, 1]);
        assert_eq!(*link.state(), State::Linked { me: 0, settings: Vec::new() }, "la partie a commencé");
    }

    /// Deux joueurs et un vrai relais, sur cette machine.
    #[test]
    fn deux_joueurs_se_parlent_par_le_relais() {
        let address = "127.0.0.1:7793";
        let _host = Host::open(address, None).unwrap();
        let wait = |links: &mut [Link], done: &dyn Fn(&[Link]) -> bool| {
            let start = Instant::now();
            while !done(links) {
                assert!(start.elapsed() < Duration::from_secs(5), "{:?}", links.iter().map(Link::state).collect::<Vec<_>>());
                links.iter_mut().for_each(|l| drop(l.receive()));
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let mut links = vec![Link::enter(address, "jeu 1", "x", &[1]).unwrap()];
        wait(&mut links, &|l| *l[0].state() == State::Waiting);
        links.push(Link::enter(address, "jeu 1", "x", &[2]).unwrap());
        wait(&mut links, &|l| l.iter().all(|l| matches!(l.state(), State::Linked { .. })));
        for (me, link) in links.iter().enumerate() {
            assert_eq!(*link.state(), State::Linked { me, settings: vec![1] }, "les réglages du premier");
        }
        links[0].send(&[42]);
        let start = Instant::now();
        let mut got = Vec::new();
        while got.is_empty() && start.elapsed() < Duration::from_secs(5) {
            got = links[1].receive();
        }
        assert_eq!(got, [vec![42]]);
        links.pop();
        wait(&mut links, &|l| *l[0].state() == State::Lost("The other player has left."));
    }
}

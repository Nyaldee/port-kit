//! La rencontre de deux joueurs : la petite fenêtre où chacun dit comment
//! rejoindre l'autre ([`Way`]), sur son propre fil pour ne pas arrêter le jeu.
//! Sous Linux, ou sans passer par elle, la ligne de commande dit la même chose
//! ([`Way::from_args`]).
//!
//! Par un relais, aucun joueur ne voit l'adresse de l'autre. Directement, l'un
//! héberge et l'autre tape son code ([`code`], une adresse qui ne se lit pas) :
//! c'est le relais du kit, chez l'hôte ([`Host`]), et la box ouvre le port si
//! elle le peut ([`crate::router`]). Sur un réseau local, l'hôte se trouve tout
//! seul ([`Search`]).
//!
//! La même fenêtre s'ouvre hors du jeu, dans un programme qui le lance ou
//! ouvre un relais ([`launch`]).

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use crate::link::{Host, Link, Mark, PORT, Search, State, code, room_name};
use crate::router::{self, Door};
use crate::save::Save;

/// Le groupe de la sauvegarde, et ses clés : ce que le joueur a tapé.
const ONLINE: &str = "online";
const RELAY: &str = "relay";
const ROOM: &str = "room";
const ADDRESS: &str = "address";

/// Le salon d'une partie sans relais.
const DIRECT: &str = "direct";

/// Comment rejoindre l'autre joueur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    /// Sur le même réseau, sans rien taper.
    Local,
    /// Dans le salon d'un relais.
    Relay { relay: String, room: String },
    /// Il me rejoint.
    Host,
    /// Je le rejoins, avec son code ou son adresse.
    Join(String),
}

impl Way {
    /// `--local`, `--relay <adresse> <salon>`, `--host` ou `--join <adresse>`.
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Option<Way> {
        let mut args = args.into_iter();
        match args.next()?.as_str() {
            "--relay" => Some(Way::Relay { relay: args.next()?, room: args.next()? }),
            "--local" => Some(Way::Local),
            "--host" => Some(Way::Host),
            "--join" => Some(Way::Join(args.next()?)),
            _ => None,
        }
    }

    /// La ligne de commande que lit [`Way::from_args`].
    #[cfg(any(windows, test))]
    fn args(&self) -> Vec<&str> {
        match self {
            Way::Local => vec!["--local"],
            Way::Relay { relay, room } => vec!["--relay", relay, room],
            Way::Host => vec!["--host"],
            Way::Join(address) => vec!["--join", address],
        }
    }

    /// Retient ce que le joueur a tapé.
    pub fn remember(&self, save: &mut Save) {
        match self {
            Way::Relay { relay, room } => {
                save.set(ONLINE, RELAY, relay.as_str());
                save.set(ONLINE, ROOM, room.as_str());
            }
            Way::Join(address) => save.set(ONLINE, ADDRESS, address.as_str()),
            Way::Local | Way::Host => return,
        }
        save.flush();
    }

    /// Dit ce qui manque, pour le joueur.
    fn check(&self) -> Result<(), &'static str> {
        match self {
            Way::Relay { relay, .. } if relay.trim().is_empty() => Err("Type the address of a relay."),
            Way::Relay { room, .. } if room_name(room).is_none() => Err("Type a room name (32 letters or digits at most)."),
            Way::Join(address) if address.trim().is_empty() => Err("Type the code given by the host."),
            _ => Ok(()),
        }
    }

    /// Part à la rencontre de l'autre joueur ; peut attendre le nom d'un
    /// serveur. L'erreur est pour le joueur.
    fn connect(&self, game: &'static str, settings: &[u8]) -> Result<Connection, &'static str> {
        self.check()?;
        let enter = |address: &str, room: &str| Link::enter(address, game, room, settings).map_err(|_| "This address was not found.");
        let joined = |link| Connection { link: Some(link), host: None, local: None, notice: "Waiting for the other player...".into() };
        Ok(match self {
            Way::Relay { relay, room } => joined(enter(relay, &room_name(room).unwrap_or_default())?),
            Way::Join(address) => joined(enter(address, DIRECT)?),
            Way::Host => {
                let host = open_host(None)?;
                // Avant la box, qui peut tarder : l'hôte est le premier arrivé.
                let link = enter(HERE, DIRECT)?;
                let (door, reach) = open_door("the other player");
                Connection { host: Some((host, door)), notice: format!("Waiting for the other player. {reach}"), ..joined(link) }
            }
            Way::Local => {
                // Le port peut être pris, par exemple par une autre copie sur
                // cette machine : on cherche seulement.
                let mark = Mark::new(game);
                let host = open_host(Some(mark)).ok().map(|host| (host, None));
                let link = host.as_ref().map(|_| enter(HERE, DIRECT)).transpose()?;
                let search = Search::new(mark, host.is_some(), (Ipv4Addr::BROADCAST, PORT).into()).map_err(|_| "No network was found.")?;
                let notice = "Looking for the other player on this network. They must also click Local.".into();
                Connection { link, host, local: Some(Local { search, game, settings: settings.to_vec() }), notice }
            }
        })
    }
}

/// L'hôte, chez moi, vu de mon propre jeu.
const HERE: &str = "127.0.0.1";

fn open_host(mark: Option<Mark>) -> Result<Host, &'static str> {
    Host::open((Ipv4Addr::UNSPECIFIED, PORT), mark).map_err(|_| "UDP port 7777 is already in use on this computer.")
}

/// Demande à la box d'ouvrir le port ; rend ce qui le garde ouvert, et ce que
/// le joueur doit faire pour que `who` le rejoigne par internet.
fn open_door(who: &str) -> (Option<router::Opened>, String) {
    // Rien n'est envoyé : relier la prise suffit à choisir l'adresse de départ.
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0));
    let door = match socket.and_then(|s| s.connect("192.0.2.1:9").and_then(|()| s.local_addr())).map(|a| a.ip()) {
        Ok(IpAddr::V4(me)) => router::open(PORT, me),
        _ => Door::Silent,
    };
    match door {
        Door::Open(ip, opened) => (Some(opened), format!("Give this code to {who}: {}", code(ip))),
        Door::Closed(ip) => (None, format!("Open UDP port {PORT} on your router, then give this code to {who}: {}", code(ip))),
        Door::Shared => (None, "Your IP address is shared with other subscribers or behind a second router: over the internet, nobody can reach you. Use a relay hosted elsewhere, or let the other player host.".into()),
        Door::Silent => (None, format!("Your router did not answer: over the internet, open UDP port {PORT} on it yourself and give your public IP address to {who}, or use a relay hosted elsewhere.")),
    }
}

/// Ouvre un relais aux autres joueurs ; rend aussi où le trouver, pour eux.
fn open_relay() -> Result<(Opened, String), &'static str> {
    let host = open_host(None)?;
    let (door, reach) = open_door("the players");
    Ok(((host, door), format!("The relay is open until you close this window. {reach}")))
}

/// La recherche sur le réseau local, et de quoi rejoindre l'hôte trouvé.
struct Local {
    search: Search,
    game: &'static str,
    settings: Vec<u8>,
}

/// La connexion (sauf si on ne fait encore que chercher), et le relais qui la
/// porte si je suis l'hôte. Dans cet ordre : le relais, fermé en dernier,
/// transmet mon départ.
pub struct Connection {
    link: Option<Link>,
    host: Option<Opened>,
    local: Option<Local>,
    /// Ce que lit le joueur en attendant l'autre ; vide une fois dit.
    pub notice: String,
}

/// Un relais ouvert ici, et le port de la box qui y mène.
type Opened = (Host, Option<router::Opened>);

impl Connection {
    pub fn state(&self) -> &State {
        self.link.as_ref().map_or(&State::Waiting, Link::state)
    }

    /// Voir [`Link::send`].
    pub fn send(&self, data: &[u8]) {
        if let Some(link) = &self.link {
            link.send(data);
        }
    }

    /// Voir [`Link::receive`].
    pub fn receive(&mut self) -> Vec<Vec<u8>> {
        let packets = self.link.as_mut().map(Link::receive).unwrap_or_default();
        if matches!(self.state(), State::Linked { .. }) {
            self.local = None;
        } else if let Some(local) = &mut self.local
            && let Some(host) = local.search.found()
        {
            self.link = Link::enter(&host.to_string(), local.game, DIRECT, &local.settings).ok();
            self.host = None;
            self.local = None;
        }
        packets
    }
}

/// Ce que dit la rencontre au jeu.
pub enum Event {
    /// Une connexion s'ouvre, comme le joueur l'a demandé.
    Opened(Way, Box<Connection>),
    /// Le joueur renonce.
    Closed,
}

/// Une nouvelle pour le joueur, et s'il peut de nouveau choisir.
struct Notice {
    text: String,
    again: bool,
}

pub struct Lobby {
    events: Receiver<(Way, Connection)>,
    notices: Sender<Notice>,
    #[cfg(windows)]
    window: windows::Shared,
}

impl Lobby {
    /// Ouvre la rencontre : avec `way`, on part aussitôt ; sinon la fenêtre
    /// attend le choix du joueur, rempli de ce que `save` retient. `game` et
    /// `settings` sont ceux de [`Link::enter`].
    pub fn open(title: &str, notice: &str, way: Option<Way>, save: &Save, game: &'static str, settings: Vec<u8>) -> Lobby {
        let (send_event, events) = channel();
        let (notices, get_notice) = channel();
        let connect = move |way: Way| -> Result<(), &'static str> {
            let connection = way.connect(game, &settings)?;
            // Le jeu a pu refermer la rencontre entre-temps.
            let _ = send_event.send((way, connection));
            Ok(())
        };
        #[cfg(windows)]
        {
            let window = windows::Shared::default();
            let typed = typed(way.as_ref(), save);
            let thread = windows::Lobby { title: title.into(), notice: notice.into(), typed, launcher: false, shared: window.clone(), notices: get_notice };
            std::thread::spawn(move || thread.run(way, connect));
            Lobby { events, notices, window }
        }
        #[cfg(not(windows))]
        {
            let (title, notice, _) = (title.to_string(), notice.to_string(), save);
            std::thread::spawn(move || terminal(&title, &notice, way, connect, &get_notice));
            Lobby { events, notices }
        }
    }

    /// Ce qui vient d'arriver, sans attendre.
    pub fn event(&self) -> Option<Event> {
        match self.events.try_recv() {
            Ok((way, connection)) => Some(Event::Opened(way, connection.into())),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Event::Closed),
        }
    }

    /// Montre une nouvelle au joueur ; `again` : il peut de nouveau choisir.
    pub fn tell(&self, text: &str, again: bool) {
        let _ = self.notices.send(Notice { text: text.into(), again });
        #[cfg(windows)]
        self.window.poke(windows::NOTICE);
    }

    /// Remet la fenêtre devant.
    pub fn show(&self) {
        #[cfg(windows)]
        self.window.poke(windows::SHOW);
    }
}

#[cfg(windows)]
impl Drop for Lobby {
    fn drop(&mut self) {
        self.window.close();
    }
}

/// Le relais, le salon et l'adresse à montrer : ceux de `way`, sinon les
/// derniers tapés.
#[cfg(windows)]
fn typed(way: Option<&Way>, save: &Save) -> [String; 3] {
    let mut typed = [RELAY, ROOM, ADDRESS].map(|key| save.text(ONLINE, key).unwrap_or("").to_string());
    match way {
        Some(Way::Relay { relay, room }) => (typed[0], typed[1]) = (relay.clone(), room.clone()),
        Some(Way::Join(address)) => typed[2] = address.clone(),
        Some(Way::Local | Way::Host) | None => {}
    }
    typed
}

/// Le programme du jeu en ligne, à côté du jeu : la même fenêtre, qui lance le
/// jeu `program` avec le choix du joueur, ou ouvre un relais tant qu'elle
/// reste ouverte. `--relay-server` ouvre un relais sans fenêtre ; c'est tout
/// ce que fait le programme sous Linux, où le jeu se lance avec les siens.
pub fn launch(title: &str, program: &str, save: &Save) {
    if std::env::args().nth(1).as_deref() == Some(SERVER) {
        match open_relay() {
            Ok((_relay, reach)) => {
                println!("{title}: {reach}");
                loop {
                    std::thread::park();
                }
            }
            Err(why) => eprintln!("{title}: {why}"),
        }
        return;
    }
    #[cfg(windows)]
    {
        let path = std::env::current_exe().map(|me| me.with_file_name(program).with_extension("exe")).unwrap_or_default();
        let start = move |way: Way| {
            way.check()?;
            std::process::Command::new(&path).args(way.args()).spawn().map(|_| ()).map_err(|_| "The game was not found next to this program.")
        };
        let window = windows::Lobby { title: title.into(), notice: String::new(), typed: typed(None, save), launcher: true, shared: Default::default(), notices: channel().1 };
        window.run(None, start);
    }
    #[cfg(not(windows))]
    {
        let _ = save;
        println!("{title}: start {program} with {USAGE}, or this program with {SERVER} to open a relay.");
    }
}

/// Ouvre un relais, sans fenêtre.
const SERVER: &str = "--relay-server";
/// Ce que lit [`Way::from_args`], pour le joueur.
#[cfg(not(windows))]
const USAGE: &str = "--local, --relay <address> <room>, --host or --join <code>";

/// La rencontre au terminal : les nouvelles y passent, jusqu'à la partie ou au
/// premier échec.
#[cfg(not(windows))]
fn terminal(title: &str, notice: &str, way: Option<Way>, connect: impl Fn(Way) -> Result<(), &'static str>, notices: &Receiver<Notice>) {
    if !notice.is_empty() {
        eprintln!("{title}: {notice}");
    }
    match way.map(&connect) {
        None => eprintln!("{title}: to play online, start the game with {USAGE}."),
        Some(Err(why)) => eprintln!("{title}: {why}"),
        Some(Ok(())) => {
            for notice in notices {
                eprintln!("{title}: {}", notice.text);
                if notice.again {
                    break;
                }
            }
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
    use std::sync::mpsc::Receiver;

    use super::{Notice, Opened, Way, open_relay};
    use crate::dialog::{BUTTON, CANCEL, Dialog, FIELD_ID, GAP, MARGIN, poke};

    /// Les boutons ; Échap vaut CANCEL.
    const PLAY: usize = 10;
    const HOST: usize = 11;
    const JOIN: usize = 12;
    /// Demandés par le jeu : lire ses nouvelles, revenir devant.
    pub const NOTICE: usize = 13;
    pub const SHOW: usize = 14;
    /// Le texte des nouvelles.
    const STATUS: usize = 15;
    const LOCAL: usize = 16;
    /// Ouvre ou ferme un relais.
    const SERVE: usize = 17;
    /// Les champs, avec le bouton de leur touche Entrée.
    const RELAY: usize = FIELD_ID + PLAY;
    const ROOM: usize = 2 * FIELD_ID + PLAY;
    const ADDRESS: usize = FIELD_ID + JOIN;
    /// Ce qui s'éteint pendant une tentative.
    const CHOICES: [usize; 7] = [LOCAL, RELAY, ROOM, PLAY, ADDRESS, JOIN, HOST];

    /// La largeur du contenu, celle des noms des champs, et la hauteur des
    /// textes (le nom d'un champ, les nouvelles), à 96 points par pouce.
    const WIDTH: i32 = 440;
    const LABELS: i32 = 90;
    const LINE: i32 = 17;
    const STATUS_LINES: i32 = 4;

    const LOCALLY: &str = "On the same network: both of you click Local, and the games find each other.";
    const BY_RELAY: &str = "Through a relay: type the same room name as the other player. Neither of you sees the other's IP address.";
    const DIRECTLY: &str = "Direct IP, with the host's code. Be careful who you play with.";

    /// La fenêtre, vue des deux fils : sa poignée une fois ouverte, et si le
    /// jeu n'en veut plus.
    #[derive(Clone, Default)]
    pub struct Shared(Arc<(AtomicPtr<std::ffi::c_void>, AtomicBool)>);

    impl Shared {
        pub fn poke(&self, id: usize) {
            let window = self.0.0.load(Ordering::SeqCst);
            if !window.is_null() {
                poke(window, id);
            }
        }

        pub fn close(&self) {
            self.0.1.store(true, Ordering::SeqCst);
            self.poke(CANCEL);
        }

        /// La fenêtre vient de s'ouvrir ; faux si elle arrive trop tard.
        fn opened(&self, dialog: &Dialog) -> bool {
            self.0.0.store(dialog.window, Ordering::SeqCst);
            !self.0.1.load(Ordering::SeqCst)
        }
    }

    /// De quoi ouvrir la fenêtre, sur son fil.
    pub struct Lobby {
        pub title: String,
        pub notice: String,
        pub typed: [String; 3],
        /// Hors du jeu : une tentative le lance et ferme la fenêtre, qui peut
        /// aussi ouvrir un relais.
        pub launcher: bool,
        pub shared: Shared,
        pub notices: Receiver<Notice>,
    }

    impl Lobby {
        pub fn run(self, way: Option<Way>, connect: impl Fn(Way) -> Result<(), &'static str>) {
            let Some(d) = self.build() else { return };
            // Le relais ouvert pour les autres, et ce que le joueur doit en dire.
            let mut relay: Option<(Opened, String)> = None;
            let start = |way: Way, relay: &Option<(Opened, String)>| {
                CHOICES.iter().for_each(|&id| d.enable(id, false));
                d.focus(CANCEL);
                d.write(STATUS, "Connecting...");
                d.redraw();
                match (connect(way), relay) {
                    (Err(why), _) => ready(&d, why),
                    (Ok(()), Some((_, reach))) => ready(&d, reach),
                    (Ok(()), None) if self.launcher => d.close(),
                    (Ok(()), None) => {}
                }
            };
            if self.shared.opened(&d) {
                d.show();
                d.focus(if self.typed[0].is_empty() { RELAY } else { ROOM });
                if let Some(way) = way {
                    start(way, &relay);
                }
            } else {
                d.close();
            }
            while let Some(id) = d.next() {
                match id {
                    LOCAL => start(Way::Local, &relay),
                    PLAY => start(Way::Relay { relay: d.read(RELAY).trim().into(), room: d.read(ROOM).trim().into() }, &relay),
                    HOST => start(Way::Host, &relay),
                    JOIN => start(Way::Join(d.read(ADDRESS).trim().into()), &relay),
                    SERVE if relay.take().is_some() => {
                        d.write(SERVE, OPEN_RELAY);
                        d.write(STATUS, "The relay is closed.");
                    }
                    SERVE => {
                        d.write(STATUS, "Opening the relay...");
                        d.redraw();
                        match open_relay() {
                            Ok(opened) => {
                                d.write(SERVE, "Close relay");
                                d.write(STATUS, &opened.1);
                                relay = Some(opened);
                            }
                            Err(why) => d.write(STATUS, why),
                        }
                    }
                    SHOW => d.show(),
                    CANCEL => d.close(),
                    _ => {}
                }
                // Une nouvelle a pu arriver avant que la fenêtre ne soit connue.
                while let Ok(notice) = self.notices.try_recv() {
                    if notice.again { ready(&d, &notice.text) } else { d.write(STATUS, &notice.text) }
                }
            }
        }

        /// La fenêtre et ses contrôles, dans l'ordre de la touche Tab.
        fn build(&self) -> Option<Dialog> {
            let mut texts = [0; 3];
            let mut height = 0;
            let beside = WIDTH - BUTTON.0 - GAP;
            let d = Dialog::open(&self.title, |d| {
                texts = [(LOCALLY, beside), (BY_RELAY, WIDTH), (DIRECTLY, WIDTH)].map(|(t, w)| d.measure(t, d.px(w)).1);
                texts[0] = texts[0].max(d.px(BUTTON.1));
                // Entre les marges : les trois façons de jouer, les nouvelles, puis Cancel.
                let rows = texts.iter().sum::<i32>() + d.px(BUTTON.1) * 3 + d.px(GAP) * 4;
                height = d.px(MARGIN) * 4 + rows + d.px(LINE * STATUS_LINES) + d.px(2 * GAP + BUTTON.1);
                (d.px(WIDTH + 2 * MARGIN), height)
            })?;
            let (left, right, gap, line) = (d.px(MARGIN), d.px(MARGIN + WIDTH), d.px(GAP), d.px(BUTTON.1 + GAP));
            let (field, button) = (left + d.px(LABELS), d.px(BUTTON.0));
            let row = |label: &str, text: &str, y: i32, buttons: i32, id: usize| {
                d.text(label, [left, y + d.px((BUTTON.1 - LINE) / 2), d.px(LABELS), d.px(LINE)], 0);
                d.field(text, field, y, right - field - buttons * (button + gap), id);
            };

            let mut y = d.px(MARGIN);
            d.text(LOCALLY, [left, y, d.px(beside), texts[0]], 0);
            d.button("Local", right - button, y, LOCAL);

            y += texts[0] + d.px(MARGIN);
            d.text(BY_RELAY, [left, y, d.px(WIDTH), texts[1]], 0);
            y += texts[1] + gap;
            row("Relay", &self.typed[0], y, 0, RELAY);
            y += line;
            row("Room name", &self.typed[1], y, 1, ROOM);
            d.button("Play", right - button, y, PLAY);

            y += line + d.px(MARGIN) - gap;
            d.text(DIRECTLY, [left, y, d.px(WIDTH), texts[2]], 0);
            y += texts[2] + gap;
            row("Host's code", &self.typed[2], y, 2, ADDRESS);
            d.button("Join", right - 2 * button - gap, y, JOIN);
            d.button("Host", right - button, y, HOST);

            y += line + d.px(MARGIN) - gap;
            d.text(&self.notice, [left, y, d.px(WIDTH), d.px(LINE * STATUS_LINES)], STATUS);
            y = height - gap - d.px(BUTTON.1);
            if self.launcher {
                d.button(OPEN_RELAY, left, y, SERVE);
            }
            d.button(if self.launcher { "Close" } else { "Cancel" }, right - button, y, CANCEL);
            Some(d)
        }
    }

    const OPEN_RELAY: &str = "Open a relay";

    /// Montre pourquoi la tentative est finie, et laisse choisir de nouveau.
    fn ready(d: &Dialog, why: &str) {
        d.write(STATUS, why);
        CHOICES.iter().for_each(|&id| d.enable(id, true));
        d.focus(ROOM);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_ligne_de_commande_dit_comment_se_rejoindre() {
        let way = |line: &str| Way::from_args(line.split(' ').map(String::from));
        assert_eq!(way("--relay exemple.org disc"), Some(Way::Relay { relay: "exemple.org".into(), room: "disc".into() }));
        for way in [Way::Local, Way::Host, Way::Join("10.0.0.2".into()), Way::Relay { relay: "exemple.org".into(), room: "Disc Party".into() }] {
            assert_eq!(Way::from_args(way.args().into_iter().map(String::from)), Some(way.clone()), "le programme en ligne le dit au jeu");
        }
        assert_eq!((way("--join"), way("--relay exemple.org"), way("autre")), (None, None, None));
    }

    #[test]
    fn ce_que_le_joueur_tape_est_retenu() {
        let mut save = Save::default();
        Way::Relay { relay: "exemple.org".into(), room: "Disc Party".into() }.remember(&mut save);
        Way::Join("10.0.0.2".into()).remember(&mut save);
        assert_eq!([RELAY, ROOM, ADDRESS].map(|k| save.text(ONLINE, k)), [Some("exemple.org"), Some("Disc Party"), Some("10.0.0.2")]);
    }

    #[test]
    fn une_adresse_ou_un_salon_vide_se_dit() {
        assert!(Way::Relay { relay: " ".into(), room: "x".into() }.connect("jeu", &[]).is_err());
        assert!(Way::Relay { relay: "127.0.0.1".into(), room: "-".into() }.connect("jeu", &[]).is_err());
        assert!(Way::Join(String::new()).connect("jeu", &[]).is_err());
    }
}

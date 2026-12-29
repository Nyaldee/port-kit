//! Le jeu à deux en ligne : chaque copie joue la même partie, et seules les
//! touches s'échangent. Une copie n'attend pas celles de l'autre : elle les
//! suppose inchangées, et quand les vraies arrivent et diffèrent, elle reprend
//! la partie à cette image et rejoue jusqu'à maintenant.
//!
//! Le jeu donne sa partie ([`World`]) ; [`Rollback`] ne sait rien du réseau : il
//! lit et écrit des paquets, qui peuvent se perdre ou arriver dans le
//! désordre ([`crate::link`] les transporte).

use std::collections::VecDeque;
use std::fmt::{Debug, Write};

/// Les images jouées au plus sur des touches supposées ; au-delà, la partie
/// attend l'autre joueur.
const GUESSED: u32 = 8;
/// Une touche agit deux images plus tard, chez les deux joueurs : ce retard
/// cache celui d'une bonne connexion.
const DELAY: u32 = 2;
/// Les deux parties se comparent toutes les 60 images.
const CHECKED: u32 = 60;
/// Les empreintes gardées, le temps que celles de l'autre arrivent.
const CHECKS: usize = 8;
/// Entre deux images sautées pour attendre l'autre joueur.
const BETWEEN_SKIPS: u32 = 30;
/// Les touches au plus dans un paquet.
const SENT: usize = 64;

/// Une partie qui se rejoue à l'identique : une copie, avancée avec les mêmes
/// touches, donne la même partie.
pub trait World: Clone {
    /// Joue une image avec les touches de chaque joueur, un bit par bouton ;
    /// rend les sons qu'elle demande.
    fn step(&mut self, input: [u8; 2]) -> Vec<u32>;
    /// L'empreinte de toute la partie ([`fingerprint`]).
    fn fingerprint(&self) -> u64;
}

/// L'empreinte de ce qu'affiche `Debug` (FNV-1a).
pub fn fingerprint(state: &impl Debug) -> u64 {
    struct Fnv(u64);
    impl Write for Fnv {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0 = s.bytes().fold(self.0, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
            Ok(())
        }
    }
    let mut hash = Fnv(0xcbf2_9ce4_8422_2325);
    let _ = write!(hash, "{state:?}");
    hash.0
}

/// Les touches connues d'un joueur, image par image.
#[derive(Default)]
struct Inputs {
    first: u32,
    list: VecDeque<u8>,
}

impl Inputs {
    /// La première image dont les touches manquent.
    fn end(&self) -> u32 {
        self.first + self.list.len() as u32
    }

    /// Les touches d'une image ; les dernières connues si elles manquent.
    fn at(&self, frame: u32) -> u8 {
        let known = self.list.get(frame.wrapping_sub(self.first) as usize);
        known.or(self.list.back()).copied().unwrap_or(0)
    }

    /// Oublie les images avant `frame`, sauf la dernière connue.
    fn forget(&mut self, frame: u32) {
        while self.first < frame && self.list.len() > 1 {
            self.list.pop_front();
            self.first += 1;
        }
    }
}

/// Une image jouée : la partie juste avant elle, ses touches, et les sons déjà
/// joués pour elle.
struct Past<W> {
    world: W,
    input: [u8; 2],
    sounds: Vec<u32>,
}

pub struct Rollback<W> {
    world: W,
    /// La prochaine image à jouer.
    frame: u32,
    /// Ma place, 0 ou 1.
    me: usize,
    inputs: [Inputs; 2],
    /// Les images encore à confirmer, jusqu'à la dernière jouée.
    past: VecDeque<Past<W>>,
    /// Mes touches que l'autre a reçues : toutes avant cette image.
    received: u32,
    /// L'image de l'autre joueur, d'après son dernier paquet.
    other_frame: u32,
    /// Mon avance sur l'image reçue, celle qu'il a mesurée, et la moyenne de
    /// leur écart : le temps de trajet s'y annule.
    lead: i32,
    drift: f32,
    since_skip: u32,
    /// Mes empreintes récentes, et la dernière reçue.
    checks: VecDeque<(u32, u64)>,
    other_check: Option<(u32, u64)>,
    apart: bool,
    replayed: u32,
}

impl<W: World> Rollback<W> {
    /// La partie `world`, la même chez les deux joueurs, où je suis le joueur
    /// `me` (0 ou 1).
    pub fn new(world: W, me: usize) -> Rollback<W> {
        let mut inputs = [Inputs::default(), Inputs::default()];
        inputs[me].list.extend([0; DELAY as usize]);
        Rollback {
            world,
            frame: 0,
            me,
            inputs,
            past: VecDeque::new(),
            received: 0,
            other_frame: 0,
            lead: 0,
            drift: 0.0,
            since_skip: 0,
            checks: VecDeque::new(),
            other_check: None,
            apart: false,
            replayed: 0,
        }
    }

    /// La partie à montrer.
    pub fn world(&self) -> &W {
        &self.world
    }

    /// La prochaine image à jouer.
    pub fn frame(&self) -> u32 {
        self.frame
    }

    /// Les deux parties ne sont plus les mêmes : il faut arrêter.
    pub fn apart(&self) -> bool {
        self.apart
    }

    /// Les images rejouées depuis le début.
    pub fn replayed(&self) -> u32 {
        self.replayed
    }

    /// Un soixantième de seconde : corrige les images supposées, puis en joue
    /// une avec mes touches, sauf s'il faut attendre l'autre joueur. Rend les
    /// sons à jouer.
    pub fn tick(&mut self, input: u8) -> Vec<u32> {
        let mut sounds = self.correct();
        self.confirm();
        self.since_skip += 1;
        if self.frame >= self.inputs[1 - self.me].end() + GUESSED {
            return sounds;
        }
        // Une image d'avance sur l'autre joueur fait un écart de deux.
        if self.drift >= 2.0 && self.since_skip >= BETWEEN_SKIPS {
            self.drift -= 2.0;
            self.since_skip = 0;
            return sounds;
        }
        self.inputs[self.me].list.push_back(input);
        let input = self.input(self.frame);
        let world = self.world.clone();
        let asked = self.world.step(input);
        sounds.extend(&asked);
        self.past.push_back(Past { world, input, sounds: asked });
        self.frame += 1;
        sounds
    }

    fn input(&self, frame: u32) -> [u8; 2] {
        [self.inputs[0].at(frame), self.inputs[1].at(frame)]
    }

    /// L'image de la plus ancienne partie gardée.
    fn oldest(&self) -> u32 {
        self.frame - self.past.len() as u32
    }

    /// Rejoue depuis la première image dont les touches étaient mal supposées ;
    /// rend les sons qui n'avaient pas été joués.
    fn correct(&mut self) -> Vec<u32> {
        let oldest = self.oldest();
        let wrong = (0..self.past.len()).find(|&k| self.past[k].input != self.input(oldest + k as u32));
        let Some(wrong) = wrong else { return Vec::new() };
        let mut missed = Vec::new();
        self.world = self.past[wrong].world.clone();
        for k in wrong..self.past.len() {
            let input = self.input(oldest + k as u32);
            let past = &mut self.past[k];
            past.world = self.world.clone();
            past.input = input;
            let mut played = past.sounds.clone();
            for sound in self.world.step(input) {
                match played.iter().position(|&s| s == sound) {
                    Some(at) => drop(played.swap_remove(at)),
                    None => {
                        past.sounds.push(sound);
                        missed.push(sound);
                    }
                }
            }
            self.replayed += 1;
        }
        missed
    }

    /// Oublie les images dont toutes les touches sont connues, en gardant
    /// l'empreinte d'une sur [`CHECKED`].
    fn confirm(&mut self) {
        let known = self.inputs[1 - self.me].end();
        while self.oldest() < known.min(self.frame) {
            let frame = self.oldest();
            let Some(past) = self.past.pop_front() else { break };
            if frame.is_multiple_of(CHECKED) {
                self.checks.push_back((frame, past.world.fingerprint()));
                if self.checks.len() > CHECKS {
                    self.checks.pop_front();
                }
            }
        }
        let oldest = self.oldest();
        self.inputs[1 - self.me].forget(oldest);
        self.inputs[self.me].forget(oldest.min(self.received));
        if let Some((frame, print)) = self.other_check {
            self.apart |= self.checks.iter().any(|&(f, p)| f == frame && p != print);
        }
    }

    /// Le paquet à envoyer à l'autre joueur après chaque [`Rollback::tick`] :
    /// toutes mes touches qu'il n'a pas encore, pour qu'un paquet perdu ne
    /// coûte rien.
    pub fn write(&self) -> Vec<u8> {
        let mine = &self.inputs[self.me];
        let from = self.received.max(mine.first);
        let (check, print) = self.checks.back().copied().unwrap_or((u32::MAX, 0));
        let mut out = Vec::with_capacity(HEADER + SENT);
        out.extend(self.frame.to_le_bytes());
        out.extend(self.inputs[1 - self.me].end().to_le_bytes());
        out.extend(self.lead.to_le_bytes());
        out.extend(check.to_le_bytes());
        out.extend(print.to_le_bytes());
        out.extend(from.to_le_bytes());
        out.extend(mine.list.iter().skip((from - mine.first) as usize).take(SENT));
        out
    }

    /// Lit un paquet de l'autre joueur ; un paquet qui n'a pas de sens est
    /// ignoré.
    pub fn read(&mut self, data: &[u8]) {
        let Some((header, keys)) = data.split_at_checked(HEADER) else { return };
        let word = |at: usize| u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]);
        let (frame, received, lead, check, from) = (word(0), word(4), word(8) as i32, word(12), word(24));
        if received > self.inputs[self.me].end() || keys.len() > SENT {
            return;
        }
        self.received = self.received.max(received);
        // L'autre ne peut pas avoir joué plus loin que mes touches supposées.
        let furthest = self.inputs[self.me].end() + GUESSED + DELAY;
        let theirs = &mut self.inputs[1 - self.me];
        for (at, &key) in (from..furthest).zip(keys) {
            if at == theirs.end() {
                theirs.list.push_back(key);
            }
        }
        if frame > self.other_frame && frame <= furthest {
            self.other_frame = frame;
            self.lead = self.frame as i32 - frame as i32;
            let gap = (self.lead - lead.clamp(-60, 60)) as f32;
            self.drift += (gap - self.drift) / 16.0;
        }
        if check != u32::MAX {
            self.other_check = Some((check, u64::from(word(16)) | u64::from(word(20)) << 32));
        }
    }
}

/// Les octets d'un paquet avant les touches : l'image, les touches reçues,
/// l'avance, une empreinte et son image, et l'image de la première touche.
const HEADER: usize = 28;

#[cfg(test)]
mod tests {
    use super::*;

    /// Une partie où chaque touche compte, et qui demande un son par appui.
    #[derive(Clone, Debug, PartialEq)]
    struct Sum {
        frame: u32,
        total: u64,
        held: [u8; 2],
    }

    impl World for Sum {
        fn step(&mut self, input: [u8; 2]) -> Vec<u32> {
            let pressed = (0..2).filter(|&j| input[j] != 0 && self.held[j] == 0);
            let sounds = pressed.map(|j| self.frame * 2 + j as u32).collect();
            self.total = self.total.wrapping_mul(31).wrapping_add(u64::from(input[0]) << 8 | u64::from(input[1]));
            self.held = input;
            self.frame += 1;
            sounds
        }

        fn fingerprint(&self) -> u64 {
            fingerprint(self)
        }
    }

    const START: Sum = Sum { frame: 0, total: 1, held: [0; 2] };

    /// Un réseau simulé : retard et gigue en images, une perte sur `loss`.
    struct Net {
        seed: u32,
        delay: u32,
        jitter: u32,
        loss: u32,
        way: Vec<(u32, usize, Vec<u8>)>,
    }

    impl Net {
        fn below(&mut self, n: u32) -> u32 {
            self.seed = self.seed.wrapping_mul(214_013).wrapping_add(2_531_011);
            (self.seed >> 16 & 0x7fff) % n
        }

        fn send(&mut self, now: u32, to: usize, data: Vec<u8>) {
            if self.loss == 0 || self.below(self.loss) != 0 {
                let late = self.delay + self.below(self.jitter + 1);
                self.way.push((now + late, to, data));
            }
        }

        fn arrived(&mut self, now: u32, to: usize) -> Vec<Vec<u8>> {
            self.way.extract_if(.., |p| p.0 <= now && p.1 == to).map(|p| p.2).collect()
        }
    }

    /// Joue dix mille tours ; le joueur 1 part `late` tours après l'autre.
    fn play(delay: u32, jitter: u32, loss: u32, late: u32) -> [Rollback<Sum>; 2] {
        let mut net = Net { seed: 5, delay, jitter, loss, way: Vec::new() };
        let mut sides = [0, 1].map(|me| Rollback::new(START, me));
        let mut heard = [Vec::new(), Vec::new()];
        let mut keys = [0u8; 2];
        for now in 0..10_000 {
            for me in 0..2 {
                if me == 1 && now < late {
                    continue;
                }
                if net.below(5) == 0 {
                    keys[me] = net.below(3) as u8;
                }
                for data in net.arrived(now, me) {
                    sides[me].read(&data);
                }
                heard[me].extend(sides[me].tick(keys[me]));
                let data = sides[me].write();
                net.send(now, 1 - me, data);
                assert!(sides[me].past.len() <= GUESSED as usize);
                assert!(sides[me].inputs.iter().all(|i| i.list.len() < 100));
            }
        }
        // Aucun son deux fois.
        for list in &mut heard {
            let all = list.len();
            list.sort_unstable();
            list.dedup();
            assert_eq!(list.len(), all);
        }
        sides
    }

    #[test]
    fn les_deux_parties_restent_les_memes() {
        for (delay, jitter, loss, late) in [(0, 0, 0, 0), (3, 0, 0, 0), (4, 3, 10, 0), (6, 6, 4, 90)] {
            let [a, b] = play(delay, jitter, loss, late);
            assert!(!a.apart() && !b.apart());
            assert!(a.checks.iter().any(|c| b.checks.contains(c)), "une empreinte commune");
            assert!(a.frame() > 8000 && a.frame().abs_diff(b.frame()) <= 4, "{} et {}", a.frame(), b.frame());
        }
    }

    #[test]
    fn une_partie_differente_se_voit() {
        let mut sides = [Rollback::new(START, 0), Rollback::new(Sum { total: 2, ..START }, 1)];
        for _ in 0..200 {
            for me in 0..2 {
                sides[me].tick(0);
                let data = sides[me].write();
                sides[1 - me].read(&data);
            }
        }
        assert!(sides[0].apart() && sides[1].apart());
    }

    #[test]
    fn la_partie_attend_un_joueur_muet() {
        let mut alone = Rollback::new(START, 0);
        for _ in 0..100 {
            alone.tick(1);
        }
        assert_eq!(alone.frame(), GUESSED);
    }

    #[test]
    fn un_paquet_absurde_est_ignore() {
        let mut side = Rollback::new(START, 0);
        side.read(&[1, 2, 3]);
        side.read(&[0xff; HEADER + SENT + 9]);
        side.read(&[0xff; HEADER + 4]);
        side.tick(0);
        assert_eq!((side.frame(), side.apart()), (1, false));
    }
}

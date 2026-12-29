//! Une partie en ligne, de la rencontre ([`crate::lobby`]) à la fin : la
//! connexion ([`crate::link`]) et la partie rejouée ([`crate::rollback`]).
//! Tant que l'autre joueur n'est pas là, le jeu continue de son côté.

use crate::link::State;
use crate::lobby::{Connection, Event, Lobby, Way};
use crate::rollback::{Rollback, World};
use crate::save::Save;

/// Une image, vue de la partie en ligne.
pub enum Turn {
    /// Pas de partie en ligne : au jeu d'avancer.
    Alone,
    /// L'image est jouée : ses sons. La partie à montrer est dans
    /// [`Online::game`].
    Played(Vec<u32>),
    /// La partie en ligne vient de finir ; le joueur sait pourquoi.
    Over,
}

pub struct Online<W> {
    /// Le titre des messages au joueur.
    title: &'static str,
    /// Le jeu et sa version : seuls les mêmes se rencontrent.
    name: &'static str,
    /// La partie de départ, d'après les réglages du premier arrivé.
    start: fn(&[u8]) -> W,
    lobby: Option<Lobby>,
    connection: Option<Box<Connection>>,
    /// Mes réglages, si je suis le premier arrivé.
    settings: Vec<u8>,
    game: Option<Rollback<W>>,
}

impl<W: World> Online<W> {
    pub fn new(title: &'static str, name: &'static str, start: fn(&[u8]) -> W) -> Online<W> {
        Online { title, name, start, lobby: None, connection: None, settings: Vec::new(), game: None }
    }

    /// Ouvre la rencontre, ou la remet devant ; sans effet pendant une partie.
    /// Avec `way`, on part aussitôt. `settings` valent si je suis le premier.
    pub fn open(&mut self, way: Option<Way>, save: &Save, settings: Vec<u8>) {
        match &self.lobby {
            _ if self.game.is_some() => {}
            Some(lobby) => lobby.show(),
            None => {
                self.settings = settings;
                self.meet("", way, save);
            }
        }
    }

    fn meet(&mut self, notice: &str, way: Option<Way>, save: &Save) {
        self.lobby = Some(Lobby::open(self.title, notice, way, save, self.name, self.settings.clone()));
    }

    /// Quitte la partie ou la rencontre ; l'autre joueur le sait aussitôt. À
    /// appeler avant de fermer le jeu, que miniquad arrête sans rien libérer.
    pub fn leave(&mut self) {
        self.lobby = None;
        self.connection = None;
        self.game = None;
    }

    /// La partie, si elle a commencé.
    pub fn game(&self) -> Option<&Rollback<W>> {
        self.game.as_ref()
    }

    /// Un soixantième de seconde, avec mes touches.
    pub fn tick(&mut self, input: u8, save: &mut Save) -> Turn {
        if self.game.is_none() && !self.wait(save) {
            return Turn::Alone;
        }
        match self.play(input) {
            Ok(sounds) => Turn::Played(sounds),
            Err(why) => {
                self.leave();
                self.meet(why, None, save);
                Turn::Over
            }
        }
    }

    /// Suit la rencontre ; vrai quand la partie commence.
    fn wait(&mut self, save: &mut Save) -> bool {
        let Some(lobby) = &self.lobby else { return false };
        match lobby.event() {
            Some(Event::Opened(way, connection)) => {
                way.remember(save);
                self.connection = Some(connection);
            }
            Some(Event::Closed) => {
                self.leave();
                return false;
            }
            None => {}
        }
        let Some(connection) = &mut self.connection else { return false };
        connection.receive();
        match connection.state() {
            State::Calling => {}
            State::Waiting => {
                let notice = std::mem::take(&mut connection.notice);
                if !notice.is_empty() {
                    lobby.tell(&notice, false);
                }
            }
            State::Lost(why) => {
                lobby.tell(why, true);
                self.connection = None;
            }
            State::Linked { me, settings } => {
                self.game = Some(Rollback::new((self.start)(settings), *me));
                self.lobby = None;
            }
        }
        self.game.is_some()
    }

    fn play(&mut self, input: u8) -> Result<Vec<u32>, &'static str> {
        let (Some(connection), Some(game)) = (&mut self.connection, &mut self.game) else { return Ok(Vec::new()) };
        for packet in &connection.receive() {
            game.read(packet);
        }
        if let State::Lost(why) = connection.state() {
            return Err(why);
        }
        let sounds = game.tick(input);
        if game.apart() {
            return Err("The two games are no longer the same.");
        }
        connection.send(&game.write());
        Ok(sounds)
    }
}

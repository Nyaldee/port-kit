//! Montre la fenêtre du jeu en ligne, et les nouvelles qu'elle affiche :
//! `cargo run --example lobby`.

use port_kit::link::State;
use port_kit::lobby::{Event, Lobby, Way};
use port_kit::save::Save;

fn main() {
    let lobby = Lobby::open("Port Kit", "", Way::from_args(std::env::args().skip(1)), &Save::default(), "exemple", Vec::new());
    let mut open = None;
    loop {
        match lobby.event() {
            Some(Event::Opened(_, connection)) => {
                lobby.tell(&connection.notice, false);
                open = Some(connection);
            }
            Some(Event::Closed) => return,
            None => {}
        }
        if let Some(connection) = &mut open {
            connection.receive();
            match connection.state() {
                State::Linked { me, .. } => return println!("linked: player {}", me + 1),
                State::Lost(why) => {
                    lobby.tell(why, true);
                    open = None;
                }
                _ => {}
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
}

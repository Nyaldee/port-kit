//! Montre le message d'un jeu qui plante, sa fenêtre ouverte :
//! `cargo run --example crash`.

use miniquad::{EventHandler, conf};
use port_kit::save::Save;

/// Les images avant l'erreur.
const FRAMES: u32 = 60;

struct App(u32);

impl EventHandler for App {
    fn update(&mut self) {
        self.0 += 1;
        assert!(self.0 < FRAMES, "example error at frame {}", self.0);
    }

    fn draw(&mut self) {}
}

fn main() {
    port_kit::crash::report("Port Kit", env!("CARGO_PKG_VERSION"), &Save::load("Port Kit", "save.json"));
    port_kit::window::start(conf::Conf { window_title: "Port Kit".to_string(), high_dpi: true, ..Default::default() }, false, |_| Box::new(App(0)));
}

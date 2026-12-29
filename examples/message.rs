//! Montre le message d'un jeu introuvable, et le fichier choisi :
//! `cargo run --example message`.

fn main() {
    let save = port_kit::save::Save::default();
    let reason = "The original game was not found.\n\nPut your own copy of the game's CD image (a \".bin\" file) next to this executable.";
    println!("{:?}", port_kit::message::no_original("Port Kit", reason, "bin", &save));
}

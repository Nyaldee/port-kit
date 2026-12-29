//! Les ressources des essais et des exemples du kit ; chaque portage met les
//! siennes par son propre build.rs (voir build/).

fn main() {
    port_kit_build::embed("Port Kit");
}

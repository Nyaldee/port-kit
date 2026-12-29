//! Un portage qui plante : il n'a pas de terminal sous Windows, l'erreur est
//! donc montrée au joueur, et écrite à côté de la sauvegarde
//! (save.crash.txt pour save.json) pour pouvoir être rapportée.

use std::panic::PanicHookInfo;
use std::path::Path;
use std::sync::Once;

use crate::save::Save;
use crate::{clock, message};

/// À appeler au lancement : les erreurs internes du jeu `title`, à sa version
/// `version`, seront montrées et écrites à côté de `save`.
pub fn report(title: &'static str, version: &'static str, save: &Save) {
    let file = save.crash_file();
    let terminal = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        terminal(info);
        // Une erreur en entraîne parfois d'autres : seule la première compte.
        static FIRST: Once = Once::new();
        FIRST.call_once(|| {
            let error = describe(info);
            let written = file.as_deref().filter(|f| write(f, &format!("{title} {version}\n{}\n\n{error}\n", system())).is_ok());
            let details = written.map_or_else(String::new, |f| format!("\n\nThis report was saved to:\n{}", f.display()));
            let text = format!("The game stopped because of an internal error.\n\n{error}{details}");
            // Sur un autre fil : celui du jeu peut être au milieu d'un
            // message de sa fenêtre, et ne doit plus en recevoir.
            if let Ok(shown) = std::thread::Builder::new().spawn(move || message::error(title, &text)) {
                let _ = shown.join();
            }
        });
    }));
}

/// L'erreur, et où elle est arrivée dans le code.
fn describe(info: &PanicHookInfo) -> String {
    let reason = info.payload_as_str().unwrap_or("Unknown error");
    info.location().map_or_else(|| reason.to_string(), |at| format!("{reason}\n({at})"))
}

/// L'heure et le système.
fn system() -> String {
    let [year, month, day, hour, minute] = clock::local_time();
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}, {} {}", std::env::consts::OS, std::env::consts::ARCH)
}

fn write(file: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, text)
}

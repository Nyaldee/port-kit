//! Le mode de test des portages, en debug : jouer un nombre d'images donné,
//! une par affichage, avec des commandes prévues d'avance, enregistrer la
//! fenêtre en PNG et quitter. On le demande par des variables d'environnement
//! au nom du jeu (ici JEU) :
//!
//! - `JEU_SNAPSHOT=<images>:<fichier.png>` : ce qu'il faut jouer, et où
//!   enregistrer la dernière image ;
//! - `JEU_INPUT=<image>[-<image>]:<commande>;…` : une commande à une image, ou
//!   à chacune de l'une à l'autre ; son sens est celui que lui donne le jeu ;
//! - `JEU_EVERY=<n>[@<image>]` : aussi une image sur n, à partir de celle-ci
//!   (`<fichier>_<image>.png`).
//!
//! Pendant un test seulement, le jeu est muet et sa sauvegarde ne s'écrit pas
//! ([`crate::save::Save::detached`]).

use miniquad::{gl, window};

use crate::png;

pub struct Snapshot {
    frame: u32,
    frames: u32,
    every: u32,
    from: u32,
    path: String,
    commands: Vec<(u32, String)>,
}

impl Snapshot {
    /// Le test que demandent les variables de `game` (son nom en capitales).
    pub fn from_env(game: &str) -> Option<Snapshot> {
        if !cfg!(debug_assertions) {
            return None;
        }
        let var = |name| std::env::var(format!("{game}_{name}")).unwrap_or_default();
        Snapshot::parse(&var("SNAPSHOT"), &var("INPUT"), &var("EVERY"))
    }

    fn parse(snapshot: &str, input: &str, every: &str) -> Option<Snapshot> {
        let (frames, path) = snapshot.split_once(':')?;
        let command = |e: &str| {
            let (frames, command) = e.split_once(':')?;
            let (from, to) = frames.split_once('-').unwrap_or((frames, frames));
            let command = command.to_string();
            Some((from.parse::<u32>().ok()?..=to.parse().ok()?).map(move |f| (f, command.clone())))
        };
        let (every, from) = every.split_once('@').unwrap_or((every, "0"));
        Some(Snapshot {
            frame: 0,
            frames: frames.parse().ok()?,
            every: every.parse().unwrap_or(0),
            from: from.parse().unwrap_or(0),
            path: path.to_string(),
            commands: input.split(';').filter_map(command).flatten().collect(),
        })
    }

    /// Le numéro de l'image à jouer, depuis 0.
    pub fn frame(&self) -> u32 {
        self.frame
    }

    /// Joue une image : ses commandes.
    pub fn step(&mut self) -> Vec<String> {
        let commands = self.commands.iter().filter(|c| c.0 == self.frame).map(|c| c.1.clone()).collect();
        self.frame += 1;
        commands
    }

    /// Une fois l'image dessinée dans la fenêtre : l'enregistre s'il le faut.
    /// Vrai à la dernière, où le jeu quitte.
    pub fn shoot(&self) -> bool {
        if let Some(path) = self.file() {
            let (w, h) = window::screen_size();
            let _ = std::fs::write(path, png::encode(w as u32, h as u32, &read_window(w as i32, h as i32)));
        }
        self.over()
    }

    fn over(&self) -> bool {
        self.frame >= self.frames
    }

    /// Où enregistrer l'image qui vient d'être jouée, s'il le faut.
    fn file(&self) -> Option<String> {
        if self.over() {
            return Some(self.path.clone());
        }
        let due = self.every > 0 && self.frame >= self.from && self.frame.is_multiple_of(self.every);
        due.then(|| format!("{}_{}.png", self.path.trim_end_matches(".png"), self.frame))
    }
}

/// Les pixels RGBA de la fenêtre, ligne du haut d'abord.
fn read_window(width: i32, height: i32) -> Vec<u8> {
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    // SAFETY : le tampon a la taille demandée, en RGBA 8 bits.
    unsafe { gl::glReadPixels(0, 0, width, height, gl::GL_RGBA, gl::GL_UNSIGNED_BYTE, pixels.as_mut_ptr().cast()) };
    // OpenGL donne la ligne du bas d'abord.
    pixels.chunks((width * 4) as usize).rev().flatten().copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_commandes_viennent_a_leur_image() {
        let mut test = Snapshot::parse("4:a.png", "1:a;1-2:mouse@3,4;x:b", "").unwrap();
        assert_eq!(test.frame(), 0);
        assert!(test.step().is_empty());
        assert_eq!(test.step(), ["a", "mouse@3,4"]);
        assert_eq!(test.step(), ["mouse@3,4"]);
        assert!(test.step().is_empty());
        assert!(Snapshot::parse("", "", "").is_none());
    }

    #[test]
    fn les_images_a_enregistrer() {
        let mut test = Snapshot::parse("6:C:/a.png", "", "2@3").unwrap();
        let mut files = Vec::new();
        for _ in 0..6 {
            test.step();
            files.extend(test.file());
        }
        assert_eq!(files, ["C:/a_4.png", "C:/a.png"]);
        assert!(test.over());
    }
}

//! Le jeu original du joueur : cherché au chemin donné, puis à côté de
//! l'exécutable, sous n'importe quel nom, et reconnu par son CRC32.

use std::path::{Path, PathBuf};

use crate::save::Save;
use crate::{crc32, message};

/// Le fichier attendu : son CRC32, et sa taille quand elle est connue (elle
/// évite de calculer le CRC32 des autres fichiers).
pub struct Original {
    pub crc32: u32,
    pub size: Option<u64>,
}

impl Original {
    /// Le premier fichier qui est le bon, et sa marque à retenir : un fichier
    /// de marque `known` est reconnu sans refaire le CRC32.
    pub fn recognise(&self, files: &[PathBuf], known: &str) -> Option<(PathBuf, String)> {
        files.iter().find_map(|path| {
            let meta = std::fs::metadata(path).ok()?;
            if self.size.is_some_and(|s| s != meta.len()) {
                return None;
            }
            let stamp = stamp(&meta);
            let good = stamp == known || crc32::of_file(path).is_ok_and(|c| c == self.crc32);
            good.then(|| (path.clone(), stamp))
        })
    }
}

/// La marque d'un fichier : sa taille et sa date de modification.
fn stamp(meta: &std::fs::Metadata) -> String {
    let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    format!("{}:{modified}", meta.len())
}

/// Ouvre le jeu original. `load` le cherche (d'après le chemin et la marque
/// retenus, voir [`find`]) et rend sa marque, ou un message pour le joueur.
/// S'il manque, le joueur peut choisir le fichier ; ce choix est retenu une
/// fois le jeu ouvert. None : il a renoncé.
pub fn open<T>(title: &str, extension: &str, save: &mut Save, load: impl Fn(&str, &str) -> Result<(T, String), String>) -> Option<T> {
    let (path, known) = save.assets();
    let (mut path, known) = (path.to_string(), known.to_string());
    loop {
        match load(&path, &known) {
            Ok((game, stamp)) => {
                save.set_assets(&path, &stamp);
                return Some(game);
            }
            Err(reason) => path = message::no_original(title, &reason, extension, save)?.to_str()?.to_string(),
        }
    }
}

/// Le dossier de l'exécutable.
pub(crate) fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(PathBuf::from)
}

/// Les fichiers d'extension `extension` où chercher le jeu : celui que donne
/// le joueur (`path`, un fichier ou un dossier ; un chemin relatif part de
/// l'exécutable ; vide : aucun), ceux à côté de l'exécutable, puis ceux du
/// dossier de développement `dev`.
pub fn find(path: &str, extension: &str, dev: Option<&str>) -> Vec<PathBuf> {
    let exe = exe_dir();
    let (mut files, mut dirs) = (Vec::new(), Vec::new());
    if !path.is_empty() {
        let given = exe.as_ref().map_or_else(|| PathBuf::from(path), |e| e.join(path));
        if given.is_dir() {
            dirs.push(given);
        } else if given.is_file() {
            files.push(given);
        }
    }
    dirs.extend(exe);
    dirs.extend(dev.map(PathBuf::from));
    files.extend(dirs.iter().flat_map(|d| in_dir(d, extension)));
    files
}

/// Les fichiers d'extension `extension` d'un dossier, par ordre de nom.
pub fn in_dir(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension)) && p.is_file())
        .collect();
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_bon_fichier_est_reconnu_sous_n_importe_quel_nom() {
        let dir = std::env::temp_dir().join(format!("port-kit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.bin"), b"autre jeu").unwrap();
        std::fs::write(dir.join("b.BIN"), b"123456789").unwrap();
        std::fs::write(dir.join("c.txt"), b"123456789").unwrap();
        let files = find(dir.to_str().unwrap(), "bin", None);
        let found = Original { crc32: 0xCBF4_3926, size: None }.recognise(&files, "");
        let stamp = found.clone().map(|(_, stamp)| stamp).unwrap_or_default();
        let sized = Original { crc32: 0xCBF4_3926, size: Some(8) }.recognise(&files, "");
        let known = Original { crc32: 0, size: None }.recognise(&files, &stamp);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(files[..2], [dir.join("a.bin"), dir.join("b.BIN")]);
        assert_eq!(found.map(|(path, _)| path), Some(dir.join("b.BIN")));
        assert_eq!(sized, None, "la taille ne correspond pas");
        assert!(known.is_some(), "la marque retenue suffit");
    }
}

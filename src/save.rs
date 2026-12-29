//! Ce qu'un portage retient d'une partie à l'autre, en JSON : des groupes de
//! nombres, de textes et de oui/non. Le kit tient « assets » (le chemin du jeu
//! original donné par le joueur, et la marque de celui déjà vérifié, voir
//! [`crate::original`]) et, dans « settings », l'affichage ; chaque jeu range
//! ses réglages dans « settings » et ce que le joueur a gagné dans « stats ».
//! Le fichier est dans Documents\My Games\<jeu> (~/.local/share/<jeu> sous
//! Linux), ou dans « saves » à côté de l'exécutable si un portable.txt y est.
//!
//! ```json
//! {
//!   "assets": {
//!     "checked": "1487536128:1131573600",
//!     "path": ""
//!   },
//!   "settings": {
//!     "displaysetting": "window"
//!   }
//! }
//! ```

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::folders;
use crate::original::exe_dir;

/// Les réglages.
pub const SETTINGS: &str = "settings";
/// Ce que le joueur a gagné : records, déblocages.
pub const STATS: &str = "stats";

/// Le mode d'affichage, et ses deux valeurs.
const DISPLAY: &str = "displaysetting";
const WINDOW: &str = "window";
const BORDERLESS: &str = "borderless";

const ASSETS: &str = "assets";
/// Le jeu original (fichier, ou dossier où le chercher) donné par le joueur.
const PATH: &str = "path";
/// La marque (taille et date) du fichier déjà vérifié.
const CHECKED: &str = "checked";

type Groups = BTreeMap<String, BTreeMap<String, Value>>;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Flag(bool),
    Number(f64),
    Text(String),
}

impl From<bool> for Value {
    fn from(v: bool) -> Value {
        Value::Flag(v)
    }
}

impl From<f64> for Value {
    fn from(v: f64) -> Value {
        Value::Number(v)
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Value {
        Value::Text(v.to_string())
    }
}

/// La sauvegarde ; celle par défaut est vierge et ne s'écrit nulle part.
#[derive(Debug, Default)]
pub struct Save {
    path: Option<PathBuf>,
    groups: Groups,
}

impl Save {
    /// Le fichier `file` du dossier de sauvegarde `game` ; vierge s'il manque
    /// ou ne se lit pas (mal retouché à la main, il est gardé en
    /// `<file>.bad`, pour que la prochaine écriture ne perde rien).
    pub fn load(game: &str, file: &str) -> Save {
        Save::open(folder(game).map(|d| d.join(file)))
    }

    fn open(path: Option<PathBuf>) -> Save {
        let text = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let groups = parse(text.trim_start_matches('\u{feff}')).unwrap_or_else(|| {
            if let Some(path) = path.as_ref().filter(|_| !text.is_empty()) {
                let _ = std::fs::copy(path, path.with_extension("json.bad"));
            }
            Groups::new()
        });
        Save { path, groups }
    }

    /// La même, qui ne s'écrira plus (essais).
    pub fn detached(self) -> Save {
        Save { path: None, ..self }
    }

    /// Le fichier de la sauvegarde, pour le joueur.
    pub fn file(&self) -> String {
        self.path.as_ref().map_or_else(String::new, |p| p.display().to_string())
    }

    /// Où écrire l'erreur d'un plantage : à côté de la sauvegarde.
    pub(crate) fn crash_file(&self) -> Option<PathBuf> {
        Some(self.path.as_ref()?.with_extension("crash.txt"))
    }

    pub fn get(&self, group: &str, key: &str) -> Option<&Value> {
        self.groups.get(group)?.get(key)
    }

    pub fn flag(&self, group: &str, key: &str) -> Option<bool> {
        if let Value::Flag(v) = self.get(group, key)? { Some(*v) } else { None }
    }

    pub fn number(&self, group: &str, key: &str) -> Option<f64> {
        if let Value::Number(v) = self.get(group, key)? { Some(*v) } else { None }
    }

    pub fn text(&self, group: &str, key: &str) -> Option<&str> {
        if let Value::Text(v) = self.get(group, key)? { Some(v) } else { None }
    }

    /// Les clés et les valeurs d'un groupe, par ordre de clé.
    pub fn group(&self, group: &str) -> impl Iterator<Item = (&str, &Value)> {
        self.groups.get(group).into_iter().flatten().map(|(k, v)| (k.as_str(), v))
    }

    /// Change une valeur ; [`Save::flush`] l'écrit.
    pub fn set(&mut self, group: &str, key: &str, value: impl Into<Value>) {
        self.groups.entry(group.to_string()).or_default().insert(key.to_string(), value.into());
    }

    /// Écrit la sauvegarde sur le disque.
    pub fn flush(&self) {
        let Some(path) = &self.path else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Écrit à côté puis remplace : jamais de fichier à moitié écrit.
        let draft = path.with_extension("json.tmp");
        if std::fs::write(&draft, write(&self.groups)).is_ok() {
            let _ = std::fs::rename(&draft, path);
        }
    }

    /// Le jeu est-il en plein écran ?
    pub fn borderless(&self) -> bool {
        self.text(SETTINGS, DISPLAY) == Some(BORDERLESS)
    }

    /// Retient le mode d'affichage.
    pub fn set_borderless(&mut self, on: bool) {
        if self.borderless() != on {
            self.set(SETTINGS, DISPLAY, if on { BORDERLESS } else { WINDOW });
            self.flush();
        }
    }

    /// Le chemin du jeu donné par le joueur, et la marque retenue.
    pub fn assets(&self) -> (&str, &str) {
        (self.text(ASSETS, PATH).unwrap_or(""), self.text(ASSETS, CHECKED).unwrap_or(""))
    }

    /// Retient le chemin du joueur et la marque du fichier vérifié ; « path »
    /// est toujours écrit, même vide, pour que le joueur le trouve.
    pub fn set_assets(&mut self, path: &str, stamp: &str) {
        if self.get(ASSETS, PATH).is_none() || self.assets() != (path, stamp) {
            self.set(ASSETS, PATH, path);
            self.set(ASSETS, CHECKED, stamp);
            self.flush();
        }
    }
}

/// La sauvegarde en JSON, lisible.
fn write(groups: &Groups) -> String {
    let group = |(name, values): (&String, &BTreeMap<String, Value>)| {
        let lines: Vec<String> = values.iter().map(|(k, v)| format!("    {}: {}", quote(k), json(v))).collect();
        format!("  {}: {{\n{}\n  }}", quote(name), lines.join(",\n"))
    };
    let groups: Vec<String> = groups.iter().map(group).collect();
    format!("{{\n{}\n}}\n", groups.join(",\n"))
}

fn json(value: &Value) -> String {
    match value {
        // Les nombres gardent toute leur précision ; JSON n'a ni NaN ni infini.
        Value::Number(n) if n.is_finite() => n.to_string(),
        Value::Number(_) => "null".into(),
        Value::Text(t) => quote(t),
        Value::Flag(b) => b.to_string(),
    }
}

fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Lit les groupes de la sauvegarde ; None si ce n'est pas du JSON valide.
fn parse(text: &str) -> Option<Groups> {
    let mut p = Parser { s: text.as_bytes(), i: 0 };
    let mut groups = BTreeMap::new();
    p.object(|p, name| {
        // Hors d'un groupe, rien n'est à nous : lu et ignoré.
        if p.peek() != Some(b'{') {
            return p.value().map(|_| ());
        }
        let mut values = BTreeMap::new();
        p.object(|p, key| {
            if let Some(v) = p.value()? {
                values.insert(key, v);
            }
            Some(())
        })?;
        groups.insert(name, values);
        Some(())
    })?;
    Some(groups)
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn peek(&mut self) -> Option<u8> {
        while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
        self.s.get(self.i).copied()
    }

    fn expect(&mut self, c: u8) -> Option<()> {
        (self.peek()? == c).then(|| self.i += 1)
    }

    /// Un objet : chaque clé et sa valeur passent à `f`.
    fn object(&mut self, mut f: impl FnMut(&mut Self, String) -> Option<()>) -> Option<()> {
        self.expect(b'{')?;
        if self.peek()? == b'}' {
            self.i += 1;
            return Some(());
        }
        loop {
            let key = self.string()?;
            self.expect(b':')?;
            f(self, key)?;
            match self.peek()? {
                b',' => self.i += 1,
                b'}' => {
                    self.i += 1;
                    return Some(());
                }
                _ => return None,
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        self.expect(b'"')?;
        let mut out = Vec::new();
        loop {
            let c = *self.s.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'u' => {
                            let hex = std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?;
                            self.i += 4;
                            let c = char::from_u32(u32::from_str_radix(hex, 16).ok()?)?;
                            out.extend_from_slice(c.to_string().as_bytes());
                        }
                        other => out.push(other),
                    }
                }
                c => out.push(c),
            }
        }
    }

    /// Une valeur : null et les objets sont lus et ignorés.
    fn value(&mut self) -> Option<Option<Value>> {
        match self.peek()? {
            b'"' => Some(Some(Value::Text(self.string()?))),
            b'{' => self.object(|p, _| p.value().map(|_| ())).map(|()| None),
            b't' | b'f' | b'n' => {
                let start = self.i;
                while self.s.get(self.i).is_some_and(u8::is_ascii_alphabetic) {
                    self.i += 1;
                }
                match &self.s[start..self.i] {
                    b"true" => Some(Some(Value::Flag(true))),
                    b"false" => Some(Some(Value::Flag(false))),
                    b"null" => Some(None),
                    _ => None,
                }
            }
            _ => {
                let start = self.i;
                while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || b"+-.eE".contains(c)) {
                    self.i += 1;
                }
                let n: f64 = std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok()?;
                Some(Some(Value::Number(n)))
            }
        }
    }
}

/// Le dossier des sauvegardes d'un jeu.
fn folder(game: &str) -> Option<PathBuf> {
    let portable = exe_dir().filter(|d| d.join("portable.txt").is_file()).map(|d| d.join("saves"));
    portable.or_else(|| {
        let base = folders::user_data()?;
        Some(if cfg!(windows) { base.join("My Games") } else { base }.join(game))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_sauvegarde_se_relit() {
        let dir = std::env::temp_dir().join(format!("port-kit-save-{}", std::process::id()));
        let file = Some(dir.join("save.json"));
        let mut save = Save::open(file.clone());
        assert!(!save.borderless());
        save.set(STATS, "nom", "a\"b\\c Ω");
        save.set(STATS, "record", 137.29123456789012);
        save.set(STATS, "boss", true);
        save.set_borderless(true);
        save.set_assets("D:\\jeu.iso", "1:2");
        let next = Save::open(file);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(next.borderless());
        assert_eq!(next.text(STATS, "nom"), Some("a\"b\\c Ω"));
        assert_eq!(next.number(STATS, "record"), Some(137.29123456789012));
        assert_eq!(next.flag(STATS, "boss"), Some(true));
        assert_eq!(next.assets(), ("D:\\jeu.iso", "1:2"));
    }

    #[test]
    fn un_fichier_retouche_a_la_main_se_lit() {
        let groups = parse("{ \"settings\": { \"n\": 3, \"vide\": null }, \"assets\": { \"path\": \"D:\\\\iso\" }, \"x\": \"y\" }").unwrap();
        assert_eq!(groups["settings"]["n"], Value::Number(3.0));
        assert_eq!(groups["assets"]["path"], Value::Text("D:\\iso".into()));
        assert_eq!(groups.len(), 2);
        assert_eq!(parse("pas du json"), None);
    }

    #[test]
    fn un_fichier_illisible_est_garde() {
        let dir = std::env::temp_dir().join(format!("port-kit-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let broken = "{ \"stats\": { \"record\": 12, } }";
        std::fs::write(dir.join("save.json"), broken).unwrap();
        Save::open(Some(dir.join("save.json"))).set_borderless(true);
        let kept = std::fs::read_to_string(dir.join("save.json.bad"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(kept.unwrap(), broken);
    }

    #[test]
    fn le_fichier_est_lisible() {
        let mut save = Save::default();
        save.set(ASSETS, PATH, "");
        assert_eq!(write(&save.groups), "{\n  \"assets\": {\n    \"path\": \"\"\n  }\n}\n");
        assert_eq!(save.group(ASSETS).map(|(k, _)| k).collect::<Vec<_>>(), [PATH]);
    }
}

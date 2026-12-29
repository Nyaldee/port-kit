//! Port Kit : ce que les portages de jeux ont en commun, par-dessus miniquad.
//! Les manettes ([`pad`]), la fenêtre ([`window`]), la cadence et l'heure
//! ([`clock`]), le son ([`audio`]), la recherche du jeu original
//! ([`original`]), la sauvegarde ([`save`]), les dossiers de l'utilisateur
//! ([`folders`]), les messages d'erreur ([`message`], [`crash`]), les captures
//! ([`png`], [`snapshot`]) et le jeu à deux en ligne ([`online`], [`lobby`],
//! [`link`], [`rollback`]). Les ressources des exécutables Windows sont dans
//! build/. Les formats, le rendu et le mixage restent à chaque jeu.

pub mod audio;
pub mod clock;
pub mod crash;
mod crc32;
#[cfg(windows)]
mod dialog;
pub mod folders;
pub mod link;
pub mod lobby;
pub mod message;
pub mod online;
pub mod original;
pub mod pad;
pub mod png;
pub mod rollback;
mod router;
pub mod save;
pub mod snapshot;
#[cfg(windows)]
mod theme;
pub mod window;

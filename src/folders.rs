//! Les dossiers de l'utilisateur, tels que le système les connaît (déplacés ou
//! synchronisés compris).

#[cfg(not(windows))]
pub use unix::{pictures, user_data};
#[cfg(windows)]
pub use windows::{pictures, user_data};

#[cfg(not(windows))]
mod unix {
    use std::path::PathBuf;

    /// Une variable XDG, ou son dossier par défaut dans le dossier personnel.
    fn xdg(name: &str, default: &str) -> Option<PathBuf> {
        let var = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
        var(name).or_else(|| Some(var("HOME")?.join(default)))
    }

    /// Les données des jeux : $XDG_DATA_HOME (~/.local/share).
    pub fn user_data() -> Option<PathBuf> {
        xdg("XDG_DATA_HOME", ".local/share")
    }

    /// Les images : XDG_PICTURES_DIR de user-dirs.dirs, sinon ~/Pictures.
    pub fn pictures() -> Option<PathBuf> {
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute())?;
        let dirs = std::fs::read_to_string(xdg("XDG_CONFIG_HOME", ".config")?.join("user-dirs.dirs")).unwrap_or_default();
        let named = dirs.lines().find_map(|l| l.trim().strip_prefix("XDG_PICTURES_DIR=")).map(|v| v.trim_matches('"'));
        Some(match named {
            Some(v) if v.starts_with('/') => PathBuf::from(v),
            Some(v) if v.starts_with("$HOME/") => home.join(&v[6..]),
            _ => home.join("Pictures"),
        })
    }
}

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    /// FOLDERID_Documents, FOLDERID_Pictures.
    const DOCUMENTS: Guid = Guid(0xFDD3_9AD0, 0x238F, 0x46AF, [0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7]);
    const PICTURES: Guid = Guid(0x33E2_8130, 0x4E1E, 0x4676, [0x83, 0x5A, 0x98, 0x39, 0x5C, 0x3B, 0xC3, 0xBB]);

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: *mut c_void, path: *mut *mut u16) -> i32;
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoTaskMemFree(p: *mut c_void);
    }

    /// Le dossier Documents.
    pub fn user_data() -> Option<PathBuf> {
        known(&DOCUMENTS)
    }

    /// Le dossier Images.
    pub fn pictures() -> Option<PathBuf> {
        known(&PICTURES)
    }

    fn known(id: &Guid) -> Option<PathBuf> {
        let mut path: *mut u16 = std::ptr::null_mut();
        // SAFETY : Windows écrit un chemin terminé par 0, libéré par
        // CoTaskMemFree après la copie.
        unsafe {
            let ok = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut path) >= 0 && !path.is_null();
            let result = ok.then(|| {
                let len = (0..).take_while(|&i| *path.add(i) != 0).count();
                PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(path, len)))
            });
            CoTaskMemFree(path.cast());
            result
        }
    }
}

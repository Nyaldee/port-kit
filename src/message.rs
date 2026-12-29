//! Le message d'un jeu qui ne peut pas démarrer, ou continuer : une petite fenêtre sombre
//! sous Windows, dont la boîte de message n'a pas de thème sombre ; le
//! terminal sous Linux.

use std::path::PathBuf;

use crate::save::Save;

/// Le site des portages, qu'ouvre le bouton Website.
#[cfg(windows)]
const WEBSITE: &str = "https://www.nyaruhodo.com/";

/// Montre le message et attend qu'il soit fermé.
pub fn error(title: &str, text: &str) {
    #[cfg(windows)]
    windows::show(title, text, None);
    #[cfg(not(windows))]
    eprintln!("{title}: {text}");
}

/// Le jeu original manque ou ne convient pas (`reason`) : le joueur peut
/// choisir lui-même le fichier, d'extension `extension` ; sous Linux, le
/// message dit où écrire son chemin.
#[allow(unused_variables)] // `extension` sert sous Windows, `save` sous Linux
pub fn no_original(title: &str, reason: &str, extension: &str, save: &Save) -> Option<PathBuf> {
    #[cfg(windows)]
    return windows::show(title, &format!("{reason}\n\nOr click Browse to choose the file."), Some(extension));
    #[cfg(not(windows))]
    {
        error(title, &format!("{reason}\n\nIts path can also be set in \"assets\" > \"path\" of {}.", save.file()));
        None
    }
}

#[cfg(windows)]
mod windows {
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;
    use std::ptr::{null, null_mut};

    use crate::dialog::{BUTTON, CANCEL, Dialog, GAP, Handle, MARGIN, wide};

    /// OPENFILENAMEW.
    #[repr(C)]
    struct OpenFile {
        size: u32,
        owner: Handle,
        instance: Handle,
        filter: *const u16,
        custom_filter: *mut u16,
        custom_filter_len: u32,
        filter_index: u32,
        file: *mut u16,
        file_len: u32,
        file_title: *mut u16,
        file_title_len: u32,
        initial_dir: *const u16,
        title: *const u16,
        flags: u32,
        file_offset: u16,
        file_extension: u16,
        default_extension: *const u16,
        data: isize,
        hook: Handle,
        template: *const u16,
        reserved: Handle,
        reserved_len: u32,
        flags_ex: u32,
    }

    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn GetOpenFileNameW(open: *mut OpenFile) -> i32;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(owner: Handle, verb: *const u16, file: *const u16, parameters: *const u16, dir: *const u16, show: i32) -> Handle;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBeep(kind: u32) -> i32;
    }

    /// La largeur du texte, à 96 points par pouce.
    const TEXT_WIDTH: i32 = 380;
    const MB_ICONERROR: u32 = 0x10;
    const SW_SHOW: i32 = 5;
    const OK: usize = 1;
    const WEBSITE: usize = 100;

    /// OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR |
    /// OFN_HIDEREADONLY.
    const OPEN_FLAGS: u32 = 0x0008_0000 | 0x1000 | 0x0800 | 0x0008 | 0x0004;

    /// Laisse le joueur choisir un fichier d'extension `extension`.
    fn browse(owner: Handle, extension: &str) -> Option<PathBuf> {
        let filter = wide(&format!("*.{extension}\0*.{extension}\0*.*\0*.*\0"));
        let mut file = vec![0u16; 0x8000];
        let mut open = OpenFile {
            size: size_of::<OpenFile>() as u32,
            owner,
            instance: null_mut(),
            filter: filter.as_ptr(),
            custom_filter: null_mut(),
            custom_filter_len: 0,
            filter_index: 1,
            file: file.as_mut_ptr(),
            file_len: file.len() as u32,
            file_title: null_mut(),
            file_title_len: 0,
            initial_dir: null(),
            title: null(),
            flags: OPEN_FLAGS,
            file_offset: 0,
            file_extension: 0,
            default_extension: null(),
            data: 0,
            hook: null_mut(),
            template: null(),
            reserved: null_mut(),
            reserved_len: 0,
            flags_ex: 0,
        };
        // SAFETY : la structure, le filtre et la place du chemin vivent jusqu'à
        // la fin de l'appel.
        (unsafe { GetOpenFileNameW(&mut open) } != 0).then(|| {
            let len = file.iter().position(|&c| c == 0).unwrap_or(file.len());
            PathBuf::from(std::ffi::OsString::from_wide(&file[..len]))
        })
    }

    /// Montre le message et attend qu'il soit fermé. Le bouton Website ouvre
    /// le site sans le fermer ; avec une extension, un bouton Browse fait
    /// choisir le fichier, que rend la fonction.
    pub fn show(title: &str, text: &str, extension: Option<&str>) -> Option<PathBuf> {
        let names: &[(&str, usize)] = if extension.is_some() { &[("Close", CANCEL), ("Browse...", OK)] } else { &[("OK", OK)] };
        // Le texte, coupé à la largeur prévue, puis la fenêtre autour.
        let (mut width, mut button_y, mut area) = (0, 0, [0; 4]);
        let dialog = Dialog::open(title, |d| {
            let (w, h) = d.measure(text, d.px(TEXT_WIDTH));
            area = [d.px(MARGIN), d.px(MARGIN), w, h];
            let buttons = names.len() as i32 + 1;
            width = (w + 2 * d.px(MARGIN)).max(d.px(GAP + BUTTON.0) * buttons + d.px(GAP));
            button_y = h + 2 * d.px(MARGIN);
            (width, button_y + d.px(BUTTON.1 + GAP))
        })?;
        dialog.text(text, area, 0);
        // Website à gauche, les autres depuis la droite ; le dernier est choisi.
        dialog.button("Website", dialog.px(GAP), button_y, WEBSITE);
        for (k, (name, id)) in (1..).zip(names) {
            dialog.button(name, width - dialog.px(GAP + BUTTON.0) * k, button_y, *id);
        }
        dialog.show();
        dialog.focus(OK);
        // SAFETY : aucun pointeur.
        unsafe { MessageBeep(MB_ICONERROR) };

        let mut chosen = None;
        while let Some(id) = dialog.next() {
            if id == WEBSITE {
                // SAFETY : les chaînes finissent par 0 et vivent jusqu'à la fin
                // de l'appel.
                unsafe { ShellExecuteW(dialog.window, wide("open").as_ptr(), wide(super::WEBSITE).as_ptr(), null(), null(), SW_SHOW) };
                continue;
            }
            // Un choix abandonné laisse le message ouvert.
            chosen = extension.filter(|_| id == OK).and_then(|e| browse(dialog.window, e));
            if chosen.is_some() || extension.is_none() || id == CANCEL {
                dialog.close();
            }
        }
        chosen
    }
}

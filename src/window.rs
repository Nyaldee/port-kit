//! La fenêtre d'un portage : centrée à l'ouverture, une barre de titre
//! sombre, le plein écran sans bordure, l'écran du jeu dans la fenêtre, et la
//! mise en veille retenue pendant la partie.
//! Sous Windows on bascule le style de la fenêtre et on la met à la taille de
//! l'écran ; sous Linux le bureau se charge de la place, du titre et du plein
//! écran.

use miniquad::conf::Conf;
use miniquad::{EventHandler, KeyCode, KeyMods};

#[cfg(not(windows))]
pub use unix::stay_awake;
#[cfg(not(windows))]
use unix::set_borderless;
#[cfg(windows)]
pub(crate) use windows::{dark_title, set_icon};
#[cfg(windows)]
pub use windows::stay_awake;
#[cfg(windows)]
use windows::{prepare, set_borderless};

/// Ouvre la fenêtre du jeu, en plein écran si `fullscreen`, sinon centrée, puis
/// fait tourner ce que rend `game`. Sa taille de départ est celle qu'on retrouve
/// en quittant le plein écran.
pub fn start(conf: Conf, fullscreen: bool, game: impl FnOnce(Fullscreen) -> Box<dyn EventHandler> + 'static) {
    #[cfg(windows)]
    prepare(fullscreen);
    #[cfg(not(windows))]
    let conf = Conf { fullscreen, ..conf };
    miniquad::start(conf, move || game(Fullscreen { on: fullscreen }));
}

/// Le plein écran sans bordure, basculé par Alt+Entrée ou F11.
pub struct Fullscreen {
    on: bool,
}

impl Fullscreen {
    pub fn on(&self) -> bool {
        self.on
    }

    pub fn set(&mut self, on: bool) {
        self.on = on;
        set_borderless(on);
    }

    /// Une touche enfoncée ; vrai si c'était celle du plein écran.
    pub fn key(&mut self, key: KeyCode, mods: KeyMods) -> bool {
        let ours = (key == KeyCode::Enter && mods.alt) || key == KeyCode::F11;
        if ours {
            self.set(!self.on);
        }
        ours
    }
}

/// L'écran du jeu dans la fenêtre (x, y, largeur, hauteur) : aux proportions
/// `aspect` (largeur / hauteur), agrandi pour tenir, centré.
pub fn viewport(aspect: f32) -> (i32, i32, i32, i32) {
    fit(miniquad::window::screen_size(), aspect)
}

/// Un point de la fenêtre sur l'écran du jeu de taille `size` (y vers le
/// bas), [`viewport`] étant aux mêmes proportions que `aspect`.
pub fn to_screen((x, y): (f32, f32), aspect: f32, size: (f32, f32)) -> (f32, f32) {
    place(viewport(aspect), (x, y), size)
}

fn place((vx, vy, vw, vh): (i32, i32, i32, i32), (x, y): (f32, f32), size: (f32, f32)) -> (f32, f32) {
    ((x - vx as f32) / vw as f32 * size.0, (y - vy as f32) / vh as f32 * size.1)
}

fn fit((ww, wh): (f32, f32), aspect: f32) -> (i32, i32, i32, i32) {
    let (w, h) = if ww / wh > aspect { (wh * aspect, wh) } else { (ww, ww / aspect) };
    (((ww - w) / 2.0) as i32, ((wh - h) / 2.0) as i32, w as i32, h as i32)
}

#[cfg(not(windows))]
mod unix {
    /// Plein écran sans bordure, géré par le bureau, qui rend ensuite sa taille
    /// à la fenêtre.
    pub fn set_borderless(on: bool) {
        miniquad::window::set_fullscreen(on);
    }

    /// Le bureau décide de la mise en veille.
    pub fn stay_awake() {}
}

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};

    use crate::theme;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct MonitorInfo {
        size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
    }

    /// CWPSTRUCT : un message sur le point d'arriver à une fenêtre.
    #[repr(C)]
    struct Sent {
        l: isize,
        w: usize,
        message: u32,
        window: *mut c_void,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetWindowsHookExW(kind: i32, hook: unsafe extern "system" fn(i32, usize, isize) -> isize, module: *mut c_void, thread: u32) -> *mut c_void;
        fn UnhookWindowsHookEx(hook: *mut c_void) -> i32;
        fn CallNextHookEx(hook: *mut c_void, code: i32, w: usize, l: isize) -> isize;
        fn GetWindowLongPtrW(wnd: *mut c_void, index: i32) -> isize;
        fn GetClassNameW(wnd: *mut c_void, name: *mut u16, len: i32) -> i32;
        fn GetWindowRect(wnd: *mut c_void, rect: *mut Rect) -> i32;
        fn SetWindowLongPtrW(wnd: *mut c_void, index: i32, value: isize) -> isize;
        fn SetWindowPos(
            wnd: *mut c_void,
            after: *mut c_void,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            flags: u32,
        ) -> i32;
        fn MonitorFromWindow(wnd: *mut c_void, flags: u32) -> *mut c_void;
        fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MonitorInfo) -> i32;
        fn GetForegroundWindow() -> *mut c_void;
        fn GetSystemMetrics(index: i32) -> i32;
        fn LoadImageW(instance: *mut c_void, name: *const u16, kind: u32, w: i32, h: i32, flags: u32) -> *mut c_void;
        fn SendMessageW(wnd: *mut c_void, message: u32, w: usize, l: isize) -> isize;
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(wnd: *mut c_void, attribute: u32, value: *const c_void, size: u32) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
        fn SetThreadExecutionState(state: u32) -> u32;
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    const WH_CALLWNDPROC: i32 = 4;
    const WM_SHOWWINDOW: u32 = 0x0018;
    const GWL_STYLE: i32 = -16;
    const WS_POPUP: isize = 0x8000_0000;
    const WS_VISIBLE: isize = 0x1000_0000;
    const WS_SYSMENU: isize = 0x0008_0000;
    /// Une fenêtre normale (titre, bords, réduire, agrandir).
    const WS_WINDOW: isize = 0x00CF_0000 | 0x0400_0000 | 0x0200_0000;
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_DONOTROUND: u32 = 1;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWA_TEXT_COLOR: u32 = 36;
    /// L'icône du kit dans l'exécutable (voir build/).
    const KIT_ICON: usize = 1;
    const IMAGE_ICON: u32 = 1;
    const WM_SETICON: u32 = 0x0080;
    /// La petite icône (barre de titre) et la grande (barre des tâches) : leur
    /// numéro pour WM_SETICON, et la mesure qui donne leur taille (SM_CXSMICON,
    /// SM_CXICON).
    const ICON_SIZES: [(usize, i32); 2] = [(0, 49), (1, 11)];
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const SWP_FRAMECHANGED: u32 = 0x0020;
    /// ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED.
    const IN_USE: u32 = 1 | 2;
    /// Entre deux signes d'activité (secondes) : moins que la plus courte
    /// mise en veille, une minute.
    const AWAKE_EVERY: u64 = 30;
    /// Classe de la fenêtre que crée miniquad.
    const WINDOW_CLASS: &str = "MINIQUADAPP";

    /// La fenêtre du jeu et sa taille au lancement (bords compris), retrouvée
    /// en revenant en fenêtre.
    static WINDOW: OnceLock<(isize, (i32, i32))> = OnceLock::new();

    /// L'écoute des messages de la fenêtre, jusqu'à ce qu'elle se montre, et ce
    /// qu'elle doit alors être : en plein écran ou non.
    static HOOK: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    static FULLSCREEN: AtomicBool = AtomicBool::new(false);

    /// miniquad crée la fenêtre cachée, là où Windows la met, et ne donne la
    /// main au jeu qu'une fois montrée. [`shown`] la met en place juste avant.
    pub fn prepare(fullscreen: bool) {
        FULLSCREEN.store(fullscreen, Ordering::Relaxed);
        // SAFETY : l'écoute ne vaut que pour ce fil, celui de la fenêtre.
        HOOK.store(unsafe { SetWindowsHookExW(WH_CALLWNDPROC, shown, std::ptr::null_mut(), GetCurrentThreadId()) }, Ordering::Relaxed);
    }

    /// Un message va arriver à une fenêtre du fil : si c'est celle du jeu qui
    /// va se montrer, elle se met en place, et l'écoute s'arrête.
    unsafe extern "system" fn shown(code: i32, w: usize, l: isize) -> isize {
        let hook = HOOK.load(Ordering::Relaxed);
        // SAFETY : `l` est l'adresse d'un CWPSTRUCT quand `code` n'est pas
        // négatif.
        unsafe {
            if code >= 0 {
                let sent = &*(l as *const Sent);
                if sent.message == WM_SHOWWINDOW && sent.w != 0 && is_game(sent.window) {
                    UnhookWindowsHookEx(hook);
                    open(sent.window, FULLSCREEN.load(Ordering::Relaxed));
                }
            }
            CallNextHookEx(hook, code, w, l)
        }
    }

    /// Vrai pour la fenêtre que crée miniquad.
    fn is_game(wnd: *mut c_void) -> bool {
        let mut name = [0u16; 32];
        // SAFETY : la taille du tampon est donnée.
        let n = unsafe { GetClassNameW(wnd, name.as_mut_ptr(), name.len() as i32) };
        String::from_utf16_lossy(&name[..n.max(0) as usize]) == WINDOW_CLASS
    }

    /// La fenêtre, encore cachée : elle est retenue avec sa taille, prend
    /// l'icône du kit et une barre de titre sombre, puis elle est centrée ou
    /// passe en plein écran.
    fn open(wnd: *mut c_void, on: bool) {
        let mut r = Rect::default();
        // SAFETY : `wnd` est la fenêtre du jeu, `r` un RECT.
        unsafe { GetWindowRect(wnd, &mut r) };
        let _ = WINDOW.set((wnd as isize, (r.right - r.left, r.bottom - r.top)));
        set_icon(wnd);
        dark_title(wnd);
        set_borderless(on);
    }

    /// L'icône du kit, dans la taille exacte que demande Windows.
    pub(crate) fn set_icon(wnd: *mut c_void) {
        for (which, metric) in ICON_SIZES {
            // SAFETY : une icône absente donne une poignée nulle, laissée de
            // côté ; la fenêtre garde l'icône jusqu'à la fin du programme.
            unsafe {
                let size = GetSystemMetrics(metric);
                let icon = LoadImageW(GetModuleHandleW(std::ptr::null()), KIT_ICON as *const u16, IMAGE_ICON, size, size, 0);
                if !icon.is_null() {
                    SendMessageW(wnd, WM_SETICON, which, icon as isize);
                }
            }
        }
    }

    /// Une barre de titre sombre, aux couleurs du thème, et des coins droits.
    /// Windows 10 n'a que le gris sombre du système (depuis 20H1) : il refuse
    /// les couleurs, et ses coins sont déjà droits.
    pub(crate) fn dark_title(wnd: *mut c_void) {
        let attributes = [
            (DWMWA_USE_IMMERSIVE_DARK_MODE, 1),
            (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND),
            (DWMWA_BORDER_COLOR, theme::BORDER),
            (DWMWA_CAPTION_COLOR, theme::RAISED),
            (DWMWA_TEXT_COLOR, theme::TEXT),
        ];
        for (attribute, value) in attributes {
            // SAFETY : chaque valeur tient sur 32 bits, comme annoncé ; une
            // poignée périmée ou un attribut inconnu est refusé par Windows.
            unsafe { DwmSetWindowAttribute(wnd, attribute, (&raw const value).cast(), size_of::<u32>() as u32) };
        }
    }

    /// À appeler à chaque image : tant que le jeu est au premier plan, l'écran
    /// ne s'éteint pas. Windows ne compte ni la manette ni un dialogue qui
    /// défile seul comme une activité.
    pub fn stay_awake() {
        static LAST: AtomicU64 = AtomicU64::new(0);
        let now = miniquad::date::now() as u64;
        if now.abs_diff(LAST.load(Ordering::Relaxed)) < AWAKE_EVERY {
            return;
        }
        LAST.store(now, Ordering::Relaxed);
        // SAFETY : aucun pointeur ; le signe d'activité ne vaut que pour cet
        // instant, il n'y a rien à défaire.
        unsafe {
            if WINDOW.get().is_some_and(|w| w.0 == GetForegroundWindow() as isize) {
                SetThreadExecutionState(IN_USE);
            }
        }
    }

    /// Plein écran sans bordure (l'écran, dépassé d'un pixel en bas pour que
    /// Windows garde la main sur l'affichage), ou fenêtre à sa taille de
    /// départ, centrée. Une fenêtre cachée le reste.
    pub fn set_borderless(on: bool) {
        let Some(&(wnd, (w, h))) = WINDOW.get() else { return };
        let wnd = wnd as *mut c_void;
        // SAFETY : `wnd` est la fenêtre du jeu ; les structures sont celles de
        // Windows, `size` rempli.
        unsafe {
            let mut info = MonitorInfo {
                size: size_of::<MonitorInfo>() as u32,
                ..MonitorInfo::default()
            };
            if GetMonitorInfoW(MonitorFromWindow(wnd, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
                return;
            }
            let m = info.monitor;
            let (style, x, y, w, h) = if on {
                (
                    WS_POPUP | WS_SYSMENU,
                    m.left,
                    m.top,
                    m.right - m.left,
                    m.bottom - m.top + 1,
                )
            } else {
                let a = info.work;
                (
                    WS_WINDOW,
                    a.left + (a.right - a.left - w) / 2,
                    a.top + (a.bottom - a.top - h) / 2,
                    w,
                    h,
                )
            };
            SetWindowLongPtrW(wnd, GWL_STYLE, style | GetWindowLongPtrW(wnd, GWL_STYLE) & WS_VISIBLE);
            SetWindowPos(
                wnd,
                std::ptr::null_mut(),
                x,
                y,
                w,
                h,
                SWP_FRAMECHANGED,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn l_ecran_tient_dans_la_fenetre() {
        assert_eq!(super::fit((1920.0, 1080.0), 4.0 / 3.0), (240, 0, 1440, 1080));
        assert_eq!(super::fit((960.0, 1000.0), 4.0 / 3.0), (0, 140, 960, 720));
    }

    #[test]
    fn la_souris_suit_l_ecran_du_jeu() {
        assert_eq!(super::place((240, 0, 1440, 1080), (960.0, 540.0), (640.0, 448.0)), (320.0, 224.0));
        assert_eq!(super::place((0, 140, 960, 720), (0.0, 140.0), (640.0, 448.0)), (0.0, 0.0));
    }
}

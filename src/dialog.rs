//! Une petite fenêtre sombre de Windows et ses contrôles : des textes, des
//! boutons, des champs. Celle de [`crate::message`] et de [`crate::lobby`].
//! Entrée vaut le bouton choisi, ou celui du champ où l'on écrit ; Échap ferme.

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use crate::theme::{BACKGROUND, BORDER, DISABLED, RAISED, SELECTED, SELECTED_TEXT, TEXT};

pub type Handle = *mut c_void;

#[repr(C)]
#[derive(Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// WNDCLASSW.
#[repr(C)]
struct Class {
    style: u32,
    proc: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    name: *const u16,
}

/// MSG.
#[repr(C)]
struct Message {
    window: Handle,
    message: u32,
    w: usize,
    l: isize,
    time: u32,
    point: [i32; 2],
}

/// DRAWITEMSTRUCT.
#[repr(C)]
struct DrawItem {
    kind: u32,
    id: u32,
    item: u32,
    action: u32,
    state: u32,
    window: Handle,
    dc: Handle,
    rect: Rect,
    data: usize,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDpiForSystem() -> u32;
    fn AdjustWindowRectExForDpi(rect: *mut Rect, style: u32, menu: i32, ex_style: u32, dpi: u32) -> i32;
    fn SystemParametersInfoW(action: u32, param: u32, data: *mut c_void, flags: u32) -> i32;
    fn RegisterClassW(class: *const Class) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Handle, id: Handle, instance: Handle, param: Handle) -> Handle;
    fn DestroyWindow(window: Handle) -> i32;
    fn ShowWindow(window: Handle, command: i32) -> i32;
    fn SetForegroundWindow(window: Handle) -> i32;
    fn RedrawWindow(window: Handle, area: *const Rect, region: Handle, flags: u32) -> i32;
    fn SetFocus(window: Handle) -> Handle;
    fn EnableWindow(window: Handle, on: i32) -> i32;
    fn DefWindowProcW(window: Handle, message: u32, w: usize, l: isize) -> isize;
    fn SendMessageW(window: Handle, message: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(message: *mut Message, window: Handle, first: u32, last: u32) -> i32;
    fn IsDialogMessageW(window: Handle, message: *mut Message) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn PostMessageW(window: Handle, message: u32, w: usize, l: isize) -> i32;
    fn PostQuitMessage(code: i32);
    fn GetFocus() -> Handle;
    fn GetDlgItem(window: Handle, id: i32) -> Handle;
    fn GetDlgCtrlID(window: Handle) -> i32;
    fn GetWindowTextW(window: Handle, text: *mut u16, len: i32) -> i32;
    fn SetWindowTextW(window: Handle, text: *const u16) -> i32;
    fn GetClassLongPtrW(window: Handle, index: i32) -> usize;
    fn LoadImageW(instance: Handle, name: *const u16, kind: u32, w: i32, h: i32, flags: u32) -> Handle;
    fn GetDC(window: Handle) -> Handle;
    fn ReleaseDC(window: Handle, dc: Handle) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, len: i32, rect: *mut Rect, format: u32) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateSolidBrush(color: u32) -> Handle;
    fn CreateFontW(h: i32, w: i32, escapement: i32, orientation: i32, weight: i32, italic: u32, underline: u32, strike: u32, charset: u32, out: u32, clip: u32, quality: u32, pitch: u32, face: *const u16) -> Handle;
    fn GetStockObject(index: i32) -> Handle;
    fn SetDCBrushColor(dc: Handle, color: u32) -> u32;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
    fn CreatePen(style: i32, width: i32, color: u32) -> Handle;
    fn Rectangle(dc: Handle, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
    fn SetTextColor(dc: Handle, color: u32) -> u32;
    fn SetBkColor(dc: Handle, color: u32) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
}

const SPI_GETWORKAREA: u32 = 0x30;
/// WS_CAPTION | WS_SYSMENU.
const WINDOW_STYLE: u32 = 0x00C8_0000;
/// WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS.
const CHILD: u32 = 0x5400_0000;
const SS_NOPREFIX: u32 = 0x80;
/// SS_OWNERDRAW : le cadre d'un champ, que dessine [`draw_item`].
const FRAME: u32 = 0x0D;
/// WS_TABSTOP | BS_OWNERDRAW : un bouton que dessine [`draw_item`].
const OWN_BUTTON: u32 = 0x0001_000B;
/// WS_TABSTOP | ES_AUTOHSCROLL.
const FIELD: u32 = 0x0001_0080;
/// ODT_STATIC : ce qui se dessine est un cadre, pas un bouton.
const ODT_STATIC: u32 = 5;
/// ODS_SELECTED, ODS_DISABLED, ODS_FOCUS : le bouton est enfoncé, éteint,
/// choisi au clavier.
const PRESSED: u32 = 1;
const OFF: u32 = 4;
const FOCUSED: u32 = 0x10;
/// DT_CENTER | DT_VCENTER | DT_SINGLELINE.
const CENTERED: u32 = 0x01 | 0x04 | 0x20;
const TRANSPARENT: i32 = 1;
/// DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT.
const MEASURE: u32 = 0x10 | 0x800 | 0x400;
const GCLP_HBRBACKGROUND: i32 = -10;
const DC_BRUSH: i32 = 18;
const IDC_ARROW: usize = 32512;
const IMAGE_CURSOR: u32 = 2;
const LR_DEFAULTSIZE: u32 = 0x40;
const LR_SHARED: u32 = 0x8000;
const SW_SHOW: i32 = 5;
/// RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW.
const REDRAW: u32 = 0x0001 | 0x0080 | 0x0100;

const WM_DESTROY: u32 = 0x0002;
const WM_DRAWITEM: u32 = 0x002B;
const WM_SETFONT: u32 = 0x0030;
const WM_GETFONT: u32 = 0x0031;
const WM_COMMAND: u32 = 0x0111;
const WM_CTLCOLOREDIT: u32 = 0x0133;
const WM_CTLCOLORSTATIC: u32 = 0x0138;
const EM_SETSEL: u32 = 0x00B1;
const EM_LIMITTEXT: u32 = 0x00C5;
/// DM_GETDEFID et le drapeau de sa réponse (DC_HASDEFID).
const DM_GETDEFID: u32 = 0x0400;
const HAS_DEFAULT: isize = 0x534B << 16;
/// Un bouton a servi (WM_APP), ou [`poke`] ; [`Dialog::next`] le rend.
const WM_CHOICE: u32 = 0x8000;

/// Le bouton de la touche Échap (IDCANCEL).
pub const CANCEL: usize = 2;
/// Un champ porte le numéro du bouton que vaut Entrée quand on y écrit, plus
/// un multiple de ceci.
pub const FIELD_ID: usize = 0x100;

/// Les mesures communes, en pixels à 96 points par pouce.
pub const MARGIN: i32 = 22;
pub const GAP: i32 = 14;
pub const BUTTON: (i32, i32) = (88, 28);
/// Du bord d'un champ à son texte.
const INSET: (i32, i32) = (8, 6);
/// Un champ au plus, en caractères.
const FIELD_TEXT: usize = 128;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Rend `id` à la boucle ([`Dialog::next`]) d'une fenêtre, depuis n'importe
/// quel fil ; sans effet si elle est fermée.
pub fn poke(window: Handle, id: usize) {
    // SAFETY : aucun pointeur ; une poignée périmée est refusée par Windows.
    unsafe { PostMessageW(window, WM_CHOICE, id, 0) };
}

pub struct Dialog {
    pub window: Handle,
    font: Handle,
    dpi: i32,
}

impl Dialog {
    /// Une fenêtre pas encore montrée, au centre de l'écran. `size` donne la
    /// taille de son contenu, une fois la police connue. Elle reste au fil qui
    /// l'a créée, qui doit la mener à sa fin avec [`Dialog::next`].
    pub fn open(title: &str, size: impl FnOnce(&Dialog) -> (i32, i32)) -> Option<Dialog> {
        let (title, class, face) = (wide(title), wide("PORTKITDIALOG"), wide("Segoe UI"));
        // SAFETY : les chaînes finissent par 0 et, comme les structures, vivent
        // jusqu'à la fin de l'appel.
        unsafe {
            let dpi = GetDpiForSystem() as i32;
            let font = CreateFontW(-12 * dpi / 96, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
            let mut dialog = Dialog { window: null_mut(), font, dpi };
            let (width, height) = size(&dialog);
            let mut frame = Rect { right: width, bottom: height, ..Rect::default() };
            AdjustWindowRectExForDpi(&mut frame, WINDOW_STYLE, 0, 0, dpi as u32);
            let (w, h) = (frame.right - frame.left, frame.bottom - frame.top);
            let mut work = Rect::default();
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work).cast(), 0);
            let (x, y) = ((work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2);

            let instance = GetModuleHandleW(null());
            let background = CreateSolidBrush(BACKGROUND);
            let registered = RegisterClassW(&Class {
                style: 0,
                proc: window_proc,
                class_extra: 0,
                window_extra: 0,
                instance,
                icon: null_mut(),
                cursor: LoadImageW(null_mut(), IDC_ARROW as *const u16, IMAGE_CURSOR, 0, 0, LR_SHARED | LR_DEFAULTSIZE),
                background,
                menu: null(),
                name: class.as_ptr(),
            });
            if registered == 0 {
                // La classe existe déjà, avec son fond.
                DeleteObject(background);
            }
            dialog.window = CreateWindowExW(0, class.as_ptr(), title.as_ptr(), WINDOW_STYLE, x, y, w, h, null_mut(), null_mut(), instance, null_mut());
            if dialog.window.is_null() {
                return None;
            }
            crate::window::set_icon(dialog.window);
            crate::window::dark_title(dialog.window);
            Some(dialog)
        }
    }

    /// Une mesure à 96 points par pouce, en pixels.
    pub fn px(&self, v: i32) -> i32 {
        v * self.dpi / 96
    }

    /// La place d'un texte coupé à `width` pixels.
    pub fn measure(&self, text: &str, width: i32) -> (i32, i32) {
        let text = wide(text);
        let mut area = Rect { right: width, ..Rect::default() };
        // SAFETY : le texte finit par 0 ; le contexte est rendu tel quel.
        unsafe {
            let dc = GetDC(null_mut());
            let old = SelectObject(dc, self.font);
            DrawTextW(dc, text.as_ptr(), -1, &mut area, MEASURE);
            SelectObject(dc, old);
            ReleaseDC(null_mut(), dc);
        }
        (area.right, area.bottom)
    }

    fn child(&self, class: &str, text: &str, style: u32, [x, y, w, h]: [i32; 4], id: usize) -> Handle {
        let (class, text) = (wide(class), wide(text));
        // SAFETY : les chaînes vivent jusqu'à la fin de l'appel, la police
        // autant que la fenêtre.
        unsafe {
            let child = CreateWindowExW(0, class.as_ptr(), text.as_ptr(), CHILD | style, x, y, w, h, self.window, id as Handle, GetModuleHandleW(null()), null_mut());
            SendMessageW(child, WM_SETFONT, self.font as usize, 0);
            child
        }
    }

    pub fn text(&self, text: &str, area: [i32; 4], id: usize) {
        self.child("STATIC", text, SS_NOPREFIX, area, id);
    }

    /// Un bouton, à la taille commune.
    pub fn button(&self, name: &str, x: i32, y: i32, id: usize) {
        self.child("BUTTON", name, OWN_BUTTON, [x, y, self.px(BUTTON.0), self.px(BUTTON.1)], id);
    }

    /// Un champ d'une ligne, à la hauteur d'un bouton.
    pub fn field(&self, text: &str, x: i32, y: i32, width: i32, id: usize) {
        let (h, dx, dy) = (self.px(BUTTON.1), self.px(INSET.0), self.px(INSET.1));
        // Le champ d'abord : le premier créé est devant son cadre.
        let edit = self.child("EDIT", text, FIELD, [x + dx, y + dy, width - 2 * dx, h - 2 * dy], id);
        // SAFETY : un message sans pointeur.
        unsafe { SendMessageW(edit, EM_LIMITTEXT, FIELD_TEXT - 1, 0) };
        self.child("STATIC", "", FRAME, [x, y, width, h], 0);
    }

    /// Le texte d'un contrôle.
    pub fn read(&self, id: usize) -> String {
        let mut text = [0; FIELD_TEXT];
        // SAFETY : la taille du tampon est donnée.
        let len = unsafe { GetWindowTextW(GetDlgItem(self.window, id as i32), text.as_mut_ptr(), text.len() as i32) };
        String::from_utf16_lossy(&text[..len.max(0) as usize])
    }

    pub fn write(&self, id: usize, text: &str) {
        // SAFETY : le texte finit par 0 et vit jusqu'à la fin de l'appel.
        unsafe { SetWindowTextW(GetDlgItem(self.window, id as i32), wide(text).as_ptr()) };
    }

    /// Allume ou éteint un contrôle.
    pub fn enable(&self, id: usize, on: bool) {
        // SAFETY : aucun pointeur.
        unsafe { EnableWindow(GetDlgItem(self.window, id as i32), i32::from(on)) };
    }

    /// Choisit un contrôle ; dans un champ, tout son texte.
    pub fn focus(&self, id: usize) {
        // SAFETY : aucun pointeur.
        unsafe {
            let control = GetDlgItem(self.window, id as i32);
            SetFocus(control);
            if id >= FIELD_ID {
                SendMessageW(control, EM_SETSEL, 0, -1);
            }
        }
    }

    /// Montre la fenêtre, ou la remet devant.
    pub fn show(&self) {
        // SAFETY : aucun pointeur.
        unsafe {
            ShowWindow(self.window, SW_SHOW);
            SetForegroundWindow(self.window);
        }
    }

    /// Dessine la fenêtre tout de suite, avant un travail qui la fait attendre.
    pub fn redraw(&self) {
        // SAFETY : pas de zone ni de région : toute la fenêtre.
        unsafe { RedrawWindow(self.window, null(), null_mut(), REDRAW) };
    }

    /// Attend le prochain bouton (ou [`poke`]) ; `None` quand la fenêtre est
    /// fermée.
    pub fn next(&self) -> Option<usize> {
        let mut message = Message { window: null_mut(), message: 0, w: 0, l: 0, time: 0, point: [0; 2] };
        // SAFETY : `message` vit jusqu'à la fin de l'appel.
        unsafe {
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                if message.message == WM_CHOICE && message.window == self.window {
                    return Some(message.w);
                }
                if IsDialogMessageW(self.window, &mut message) == 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
        None
    }

    /// Ferme la fenêtre ; [`Dialog::next`] rend ensuite `None`.
    pub fn close(&self) {
        // SAFETY : la fenêtre est à ce fil.
        unsafe { DestroyWindow(self.window) };
    }
}

impl Drop for Dialog {
    fn drop(&mut self) {
        // SAFETY : la fenêtre, fermée, ne se sert plus de sa police.
        unsafe { DeleteObject(self.font) };
    }
}

/// La fenêtre, ses contrôles aux couleurs sombres.
unsafe extern "system" fn window_proc(window: Handle, message: u32, w: usize, l: isize) -> isize {
    // SAFETY : les poignées sont celles que Windows donne avec le message.
    unsafe {
        match message {
            WM_CTLCOLORSTATIC if GetDlgCtrlID(l as Handle) < FIELD_ID as i32 => {
                SetTextColor(w as Handle, TEXT);
                SetBkColor(w as Handle, BACKGROUND);
                GetClassLongPtrW(window, GCLP_HBRBACKGROUND) as isize
            }
            // Un champ, ou (WM_CTLCOLORSTATIC) un champ éteint.
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
                SetTextColor(w as Handle, if message == WM_CTLCOLOREDIT { TEXT } else { DISABLED });
                SetBkColor(w as Handle, RAISED);
                SetDCBrushColor(w as Handle, RAISED);
                GetStockObject(DC_BRUSH) as isize
            }
            WM_DRAWITEM => {
                draw_item(&mut *(l as *mut DrawItem));
                1
            }
            DM_GETDEFID => HAS_DEFAULT | (GetDlgCtrlID(GetFocus()) as usize % FIELD_ID) as isize,
            // Un bouton (les champs annoncent leurs changements avec un code).
            WM_COMMAND if w >> 16 == 0 && w != 0 => {
                poke(window, w);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(window, message, w, l),
        }
    }
}

/// Un bouton, bleu quand il est choisi et couleur du fond quand il est enfoncé,
/// ou le cadre d'un champ.
unsafe fn draw_item(item: &mut DrawItem) {
    let (face, ink) = match item.state {
        _ if item.kind == ODT_STATIC => (RAISED, TEXT),
        s if s & OFF != 0 => (BACKGROUND, DISABLED),
        s if s & PRESSED != 0 => (BACKGROUND, TEXT),
        s if s & FOCUSED != 0 => (SELECTED, SELECTED_TEXT),
        _ => (RAISED, TEXT),
    };
    let (dc, r) = (item.dc, &mut item.rect);
    // SAFETY : `item` vient de WM_DRAWITEM ; les objets choisis dans `dc` y
    // sont remplacés par les siens avant d'être détruits.
    unsafe {
        let (pen, brush) = (CreatePen(0, 1, BORDER), CreateSolidBrush(face));
        let font = SendMessageW(item.window, WM_GETFONT, 0, 0) as Handle;
        let old = [pen, brush, font].map(|o| SelectObject(dc, o));
        Rectangle(dc, r.left, r.top, r.right, r.bottom);
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, ink);
        let mut name = [0; 32];
        let len = GetWindowTextW(item.window, name.as_mut_ptr(), name.len() as i32);
        DrawTextW(dc, name.as_ptr(), len, r, CENTERED);
        for o in old {
            SelectObject(dc, o);
        }
        DeleteObject(pen);
        DeleteObject(brush);
    }
}

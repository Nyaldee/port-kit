//! Les couleurs des fenêtres sous Windows : le thème Arc Dark, celles de la
//! palette du Slint Window Kit.

/// Une couleur 0xRRVVBB telle que Windows la veut (0x00BBVVRR).
const fn color(rgb: u32) -> u32 {
    rgb.swap_bytes() >> 8
}

pub const BACKGROUND: u32 = color(0x383C4A);
/// Ce qui ressort du fond : la barre de titre, les boutons.
pub const RAISED: u32 = color(0x404552);
pub const TEXT: u32 = color(0xD3DAE3);
pub const BORDER: u32 = color(0x4B5162);
/// Un contrôle éteint.
pub const DISABLED: u32 = color(0x7C818C);
/// Le bouton choisi, et son texte.
pub const SELECTED: u32 = color(0x5294E2);
pub const SELECTED_TEXT: u32 = color(0xFFFFFF);

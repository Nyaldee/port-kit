//! Les ressources des exécutables Windows, à demander en [build-dependencies] :
//! l'icône (icon/icon.ico), le manifeste (windows.manifest) et les propriétés
//! (nom, version, auteur). Le build.rs d'un portage appelle [`embed`].
//!
//! Le manifeste demande les droits de l'utilisateur et le DPI par moniteur
//! (v2), sans quoi Windows étire la fenêtre d'un écran à l'autre.

use std::path::PathBuf;

const ICON: &[u8] = include_bytes!("../../icon/icon.ico");
const MANIFEST: &[u8] = include_bytes!("../../windows.manifest");
/// Les sortes de ressources : une image, l'icône qui les réunit, les
/// propriétés, le manifeste.
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const RT_MANIFEST: u16 = 24;
/// MOVEABLE | DISCARDABLE.
const MEMORY_FLAGS: u16 = 0x1010;
/// Anglais (États-Unis), et Unicode pour les textes des propriétés.
const LANGUAGE: u16 = 0x0409;
const UNICODE: u16 = 0x04B0;

/// Sous Windows, met dans l'exécutable l'icône, le manifeste et les propriétés
/// du portage `name`, à la version de son Cargo.toml. L'éditeur de liens de
/// Visual Studio prend le fichier de ressources (.res) tel quel.
pub fn embed(name: &str) {
    println!("cargo:rerun-if-changed=build.rs");
    let target = |name: &str| std::env::var(format!("CARGO_CFG_TARGET_{name}")).unwrap_or_default();
    if target("OS") != "windows" || target("ENV") != "msvc" {
        return;
    }
    let number = |part: &str| std::env::var(format!("CARGO_PKG_VERSION_{part}")).ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    let path = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("port-kit.res");
    std::fs::write(&path, resources(name, [number("MAJOR"), number("MINOR"), number("PATCH")])).expect("écriture des ressources");
    println!("cargo:rustc-link-arg={}", path.display());
}

/// Les ressources : les images de l'icône, numérotées depuis 1, puis l'icône,
/// les propriétés et le manifeste, que Windows cherche au numéro 1.
fn resources(name: &str, version: [u16; 3]) -> Vec<u8> {
    // Un .res commence par une ressource vide.
    let mut res = Vec::new();
    add(&mut res, 0, 0, 0, 0, &[]);
    let count = usize::from(u16::from_le_bytes([ICON[4], ICON[5]]));
    let mut group = ICON[..6].to_vec();
    for (k, entry) in ICON[6..].chunks(16).take(count).enumerate() {
        let number = |at: usize| u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]]) as usize;
        let (size, offset, id) = (number(8), number(12), k as u16 + 1);
        add(&mut res, RT_ICON, id, MEMORY_FLAGS, LANGUAGE, &ICON[offset..offset + size]);
        // La même fiche, son numéro à la place de sa position.
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    add(&mut res, RT_GROUP_ICON, 1, MEMORY_FLAGS, LANGUAGE, &group);
    add(&mut res, RT_VERSION, 1, MEMORY_FLAGS, LANGUAGE, &properties(name, version));
    add(&mut res, RT_MANIFEST, 1, MEMORY_FLAGS, LANGUAGE, MANIFEST);
    res
}

/// Ajoute une ressource : son en-tête de 32 octets, puis ses données, sur un
/// multiple de 4.
fn add(res: &mut Vec<u8>, kind: u16, id: u16, flags: u16, language: u16, data: &[u8]) {
    res.extend_from_slice(&(data.len() as u32).to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    // La sorte et le nom, donnés par un numéro (0xFFFF devant) ; la version des
    // données (0) ; les drapeaux et la langue ; deux mots de version (0).
    res.extend(words(&[0xFFFF, kind, 0xFFFF, id, 0, 0, flags, language, 0, 0, 0, 0]));
    res.extend_from_slice(data);
    align(res);
}

/// Les propriétés de l'exécutable (VS_VERSIONINFO) : la version en nombres,
/// puis les textes que montre l'Explorateur.
fn properties(name: &str, [major, minor, patch]: [u16; 3]) -> Vec<u8> {
    // VS_FIXEDFILEINFO : signature et version de la structure, version du
    // fichier et du produit, masque des drapeaux, drapeaux, Windows NT,
    // application, puis des zéros.
    let (high, low) = (u32::from(major) << 16 | u32::from(minor), u32::from(patch) << 16);
    let fixed: Vec<u8> = [0xFEEF_04BD, 0x0001_0000, high, low, high, low, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0u32].iter().flat_map(|v| v.to_le_bytes()).collect();
    let version = format!("{major}.{minor}.{patch}");
    let texts = [
        ("CompanyName", "Nyaldee"),
        ("FileDescription", name),
        ("FileVersion", &version),
        ("LegalCopyright", "Unofficial port © 2026 Nyaldee"),
        ("ProductName", name),
        ("ProductVersion", &version),
    ];
    let texts = texts.map(|(key, text)| {
        let text = wide(text);
        block(key, 1, text.len() / 2, &text, &[])
    });
    let table = block(&format!("{LANGUAGE:04X}{UNICODE:04X}"), 1, 0, &[], &texts);
    let translation = block("Translation", 0, 4, &words(&[LANGUAGE, UNICODE]), &[]);
    let children = [block("StringFileInfo", 1, 0, &[], &[table]), block("VarFileInfo", 1, 0, &[], &[translation])];
    block("VS_VERSION_INFO", 0, fixed.len(), &fixed, &children)
}

/// Un bloc des propriétés : sa longueur, celle de sa valeur (en mots pour un
/// texte), sa sorte (1 : texte), son nom, sa valeur et ses blocs, chacun sur
/// un multiple de 4.
fn block(key: &str, kind: u16, value_len: usize, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = words(&[0, value_len as u16, kind]);
    out.extend(wide(key));
    for part in std::iter::once(value).chain(children.iter().map(Vec::as_slice)).filter(|p| !p.is_empty()) {
        align(&mut out);
        out.extend_from_slice(part);
    }
    let len = out.len() as u16;
    out[..2].copy_from_slice(&len.to_le_bytes());
    out
}

fn words(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn wide(text: &str) -> Vec<u8> {
    words(&text.encode_utf16().chain([0]).collect::<Vec<u16>>())
}

fn align(data: &mut Vec<u8>) {
    data.resize(data.len().next_multiple_of(4), 0);
}

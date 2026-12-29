//! Le CRC32 (celui des zip et des PNG), par tranches de 8 octets : une image
//! de disque peut dépasser le gigaoctet.

use std::io::Read;
use std::path::Path;

/// Les tables, calculées à la compilation.
static TABLES: [[u32; 256]; 8] = tables();

const fn tables() -> [[u32; 256]; 8] {
    let mut t = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut bit = 0;
        while bit < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            bit += 1;
        }
        t[0][i] = c;
        i += 1;
    }
    let mut k = 1;
    while k < 8 {
        let mut i = 0;
        while i < 256 {
            t[k][i] = (t[k - 1][i] >> 8) ^ t[0][(t[k - 1][i] & 0xFF) as usize];
            i += 1;
        }
        k += 1;
    }
    t
}

fn update(mut c: u32, data: &[u8]) -> u32 {
    let t = &TABLES;
    let mut chunks = data.chunks_exact(8);
    for b in &mut chunks {
        let lo = c ^ u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        c = t[7][(lo & 0xFF) as usize]
            ^ t[6][((lo >> 8) & 0xFF) as usize]
            ^ t[5][((lo >> 16) & 0xFF) as usize]
            ^ t[4][(lo >> 24) as usize]
            ^ t[3][b[4] as usize]
            ^ t[2][b[5] as usize]
            ^ t[1][b[6] as usize]
            ^ t[0][b[7] as usize];
    }
    for &b in chunks.remainder() {
        c = t[0][((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
    }
    c
}

/// Le CRC32 d'octets en mémoire.
pub fn of(data: &[u8]) -> u32 {
    !update(!0, data)
}

/// Le CRC32 d'un fichier, lu par morceaux.
pub fn of_file(path: &Path) -> std::io::Result<u32> {
    let mut file = std::fs::File::open(path)?;
    let mut buf = vec![0u8; 4 << 20];
    let mut c = !0;
    loop {
        match file.read(&mut buf)? {
            0 => return Ok(!c),
            n => c = update(c, &buf[..n]),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn valeur_de_reference() {
        assert_eq!(super::of(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn les_tranches_valent_l_octet_par_octet() {
        let data: Vec<u8> = (0..1001u32).map(|i| (i * 7) as u8).collect();
        let slow = !data.iter().fold(!0u32, |c, &b| super::update(c, &[b]));
        assert_eq!(super::of(&data), slow);
    }
}

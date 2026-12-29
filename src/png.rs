//! Écriture PNG (RGBA), pour les captures et les tests.

use crate::crc32;

/// Encode une image RGBA (une ligne du haut vers le bas) en PNG.
pub fn encode(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    // Données brutes : un octet de filtre (0) par ligne, puis les pixels.
    let mut raw = Vec::with_capacity(rgba.len() + height as usize);
    for line in rgba.chunks_exact(width as usize * 4) {
        raw.push(0);
        raw.extend_from_slice(line);
    }

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32::of(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    };

    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]); // 8 bits, RGBA, sans entrelacement
    chunk(b"IHDR", &header);
    chunk(
        b"IDAT",
        &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6),
    );
    chunk(b"IEND", &[]);
    out
}

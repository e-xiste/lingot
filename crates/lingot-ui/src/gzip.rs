//! Compression gzip (RFC 1952) de la feuille, une fois, à la vérification.
//! Le flux DEFLATE vient de `miniz_oxide`, déjà compilé pour les images
//! PNG ; l'en-tête et le CRC-32 tiennent en quelques lignes.

/// CRC-32 (polynôme 0xEDB88320) de `bytes`.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// `bytes` compressés au niveau le plus haut, au format gzip.
pub fn gzip(bytes: &[u8]) -> Vec<u8> {
    gzip_level(bytes, 10)
}

/// `bytes` compressés au format gzip, au niveau `level` (1 à 10 de
/// `miniz_oxide`) : 10 pour ce qui se compresse une fois (feuille,
/// modules), moins pour une page compressée à chaque réponse.
pub fn gzip_level(bytes: &[u8], level: u8) -> Vec<u8> {
    let deflated = miniz_oxide::deflate::compress_to_vec(bytes, level);
    let mut out = Vec::with_capacity(deflated.len() + 18);
    // Magie, méthode DEFLATE, aucun drapeau, aucune date, niveau (2 : le
    // plus haut, 4 : le plus rapide, 0 sinon), système inconnu (255).
    let xfl = match level {
        10.. => 2,
        0..=1 => 4,
        _ => 0,
    };
    out.extend_from_slice(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, xfl, 255]);
    out.extend_from_slice(&deflated);
    out.extend_from_slice(&crc32(bytes).to_le_bytes());
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_of_known_values() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn gzip_round_trips() {
        let text = "body{color:red}".repeat(100);
        let gz = gzip(text.as_bytes());
        assert_eq!(&gz[..2], &[0x1f, 0x8b]);
        assert!(gz.len() < text.len() / 5);
        let inflated = miniz_oxide::inflate::decompress_to_vec(&gz[10..gz.len() - 8]).unwrap();
        assert_eq!(inflated, text.as_bytes());
    }

    #[test]
    fn a_page_level_round_trips() {
        let text = "<svg class=\"ui-icon\"><path d=\"M1 2\"/></svg>".repeat(200);
        let gz = gzip_level(text.as_bytes(), 6);
        assert_eq!(gz[8], 0);
        let inflated = miniz_oxide::inflate::decompress_to_vec(&gz[10..gz.len() - 8]).unwrap();
        assert_eq!(inflated, text.as_bytes());
        assert_eq!(&gz[gz.len() - 4..], &(text.len() as u32).to_le_bytes());
    }
}

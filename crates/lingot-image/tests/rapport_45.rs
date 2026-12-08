//! Rapport n° 45 (8 décembre 2026) : réduction des images face au corpus
//! hostile du testeur (`tests/corpus/`, fichiers de moins de 120 Ko qu'il a
//! générés). Chaque essai échouait avant la correction.

use lingot_image::{Format, MAX_MEMORY, Refusal, reduce, reduce_within};
use std::io::Cursor;

fn corpus(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/corpus")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn icc_of(jpeg: &[u8]) -> Option<Vec<u8>> {
    let mut d = jpeg_decoder::Decoder::new(Cursor::new(jpeg));
    d.decode().unwrap();
    d.icc_profile()
}

/// D4 : un JPEG de 630 octets qui annonce 7071 × 7071 (ou 16000 × 3000)
/// était décodé, complété de gris, à 500 µs de processeur par octet reçu.
/// Sa donnée ne couvre pas l'image : `not_an_image`, sans décodage.
#[test]
fn a_jpeg_whose_data_does_not_cover_the_image_is_not_an_image() {
    for name in [
        "a_jpg_lie_7071x7071.jpg",
        "a_jpg_lie_gray_7071.jpg",
        "a_jpg_lie_16000x3000.jpg",
        "jpg_7000x7000_header.jpg",
    ] {
        let t = std::time::Instant::now();
        let r = reduce(&corpus(name), 256);
        assert_eq!(r, Err(Refusal::NotAnImage("the JPEG is truncated")), "{name}");
        assert!(
            t.elapsed() < std::time::Duration::from_millis(50),
            "{name}: {:?}",
            t.elapsed()
        );
    }
}

/// Le seuil ne touche aucun encodeur réel : un JPEG séquentiel ou progressif
/// d'une image unie (le moins d'octets par bloc possible) passe.
#[test]
fn a_flat_image_still_covers_its_blocks() {
    for progressive in [false, true] {
        let (w, h) = (2000u16, 1500u16);
        let flat = vec![128u8; usize::from(w) * usize::from(h) * 3];
        let mut out = Vec::new();
        let mut e = jpeg_encoder::Encoder::new(&mut out, 50);
        e.set_progressive(progressive);
        e.set_optimized_huffman_tables(true);
        e.encode(&flat, w, h, jpeg_encoder::ColorType::Rgb).unwrap();
        let r = reduce(&out, 256).unwrap();
        assert_eq!((r.width, r.height), (256, 192), "progressive: {progressive}");
        // Une seule passe coupée de moitié : refusée.
        let sos = out.windows(2).rposition(|w| w == [0xFF, 0xDA]).unwrap();
        let mut cut = out[..sos + (out.len() - sos) / 8].to_vec();
        cut.extend_from_slice(&[0xFF, 0xD9]);
        if !progressive {
            assert!(matches!(reduce(&cut, 256), Err(Refusal::NotAnImage(_))));
        }
    }
}

/// D2 : une PNG de 113 Ko dont le profil iCCP se décompresse en 63 Mio
/// (plus 50 Mpx de gris) faisait monter l'enfant à 117 Mio. Le profil n'est
/// plus décompressé au-delà de 64 Kio : il est ignoré, l'image passe.
#[test]
fn a_compressed_profile_bomb_is_not_inflated() {
    // La borne de décompression elle-même est essayée dans `lib.rs`
    // (`a_profile_is_not_inflated_beyond_its_bound`) ; la mémoire crête de
    // l'enfant, dans `lingot-cli`.
    for (name, side) in [("m_png_iccp_plus_50mpx.png", 256), ("png_iccp_bomb.png", 64)] {
        let r = reduce(&corpus(name), side).unwrap();
        assert_eq!(r.format, Format::Jpeg, "{name}");
        assert_eq!(icc_of(&r.bytes), None, "{name}");
    }
}

/// D2 : un WebP sans perte de 13 Mpx (566 octets) demandait 92 à 105 Mio :
/// l'estimation compte maintenant les pixels ARVB du décodeur. Refusé
/// avant décodage ; à 12 Mpx avec alpha, il tient et passe.
#[test]
fn lossless_webp_memory_is_counted() {
    assert!(matches!(
        reduce(&corpus("webp_lossless_13mpx.webp"), 1600),
        Err(Refusal::TooLarge(_))
    ));
    // Toute la chaîne est comptée : une image qui se décode dans la borne,
    // mais que sa réduction à 4096 px ferait dépasser, est refusée.
    for name in ["png_50mpx_gray8_zeros.png", "m_png_iccp_plus_50mpx.png"] {
        assert!(reduce(&corpus(name), 1600).is_ok(), "{name}");
        assert_eq!(
            reduce(&corpus(name), 4096),
            Err(Refusal::TooLarge("reducing the image would take more than 64 MiB")),
            "{name}"
        );
    }
    const { assert!(MAX_MEMORY == 64 << 20) };
}

/// D5 : un profil ICC qui n'en est pas un (`<html><script>...`) traversait
/// la réduction ; il est retiré.
#[test]
fn a_garbage_profile_is_dropped() {
    let src = corpus("jpg_icc_garbage.jpg");
    assert!(contains(&src, b"<script>"));
    let r = reduce(&src, 256).unwrap();
    assert!(!contains(&r.bytes, b"<script>"));
    assert_eq!(icc_of(&r.bytes), None);
}

/// D5 : un vrai profil sRGB suivi de 100 fois `SECRET-ICC-PAYLOAD-<script>`
/// (WebP du testeur) : la charge ne passe pas, les couleurs restent (un
/// profil reconstruit avec les balises de couleur seulement).
#[test]
fn a_profile_keeps_only_its_colour_tags() {
    let src = corpus("webp_meta.webp");
    assert!(contains(&src, b"SECRET-ICC-PAYLOAD"));
    let r = reduce(&src, 256).unwrap();
    assert!(!contains(&r.bytes, b"SECRET"));
    let icc = icc_of(&r.bytes).expect("the colour profile is kept");
    for tag in [b"rXYZ", b"gXYZ", b"bXYZ", b"rTRC", b"wtpt"] {
        assert!(contains(&icc, tag), "{}", String::from_utf8_lossy(tag));
    }
    for gone in [&b"cprt"[..], b"dmnd", b"dmdd", b"meta"] {
        assert!(!contains(&icc, gone), "{}", String::from_utf8_lossy(gone));
    }
    assert!(icc.len() < 1024, "{}", icc.len());
}

/// D3 : le fichier produit est borné pendant l'encodage : une PNG de bruit
/// qui en ferait des dizaines de Mo s'arrête à la borne.
#[test]
fn the_produced_file_is_bounded_while_it_is_written() {
    // Bruit RVBA : la sortie PNG pèse à peu près l'image brute.
    let (w, h) = (600u32, 400u32);
    let mut s = 7u32;
    let rgba: Vec<u8> = (0..w * h * 4)
        .map(|i| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            if i % 4 == 3 { 128 } else { (s >> 24) as u8 }
        })
        .collect();
    let mut png = Vec::new();
    {
        let mut e = png::Encoder::new(&mut png, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut wr = e.write_header().unwrap();
        wr.write_image_data(&rgba).unwrap();
        wr.finish().unwrap();
    }
    let whole = reduce(&png, 4096).unwrap();
    assert_eq!(whole.format, Format::Png);
    assert!(whole.bytes.len() > 500_000, "{}", whole.bytes.len());
    assert_eq!(reduce_within(&png, 4096, 100_000), Err(Refusal::Oversized));
    assert_eq!(Refusal::Oversized.code(), "file_too_large");
    let fits = reduce_within(&png, 4096, whole.bytes.len()).unwrap();
    assert_eq!(fits.bytes, whole.bytes);
}

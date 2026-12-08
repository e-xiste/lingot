//! Réduction d'images réelles et d'images hostiles : chaque essai fabrique
//! son image (JPEG, PNG, WebP) avec les encodeurs de la crate, ou l'écrit
//! octet par octet quand elle doit mentir.

use lingot_image::{Format, MAX_JPEG_SCANS, Refusal, reduce};
use std::io::Cursor;

// ---- Fabrication ----

/// Bloc EXIF (`Exif\0\0` puis TIFF petit-boutiste) : fabricant, orientation,
/// et un répertoire GPS (latitude 48° 51' 23,76" N).
fn exif(orientation: u16, make: &str) -> Vec<u8> {
    let mut t: Vec<u8> = b"II*\0".to_vec();
    t.extend_from_slice(&8u32.to_le_bytes());
    let make_bytes = format!("{make}\0");
    // IFD0 : 3 entrées, à l'octet 8 ; données après.
    let ifd0_len = 2 + 3 * 12 + 4;
    let make_at = 8 + ifd0_len;
    let gps_at = make_at + make_bytes.len();
    let entry = |t: &mut Vec<u8>, tag: u16, ty: u16, n: u32, v: u32| {
        t.extend_from_slice(&tag.to_le_bytes());
        t.extend_from_slice(&ty.to_le_bytes());
        t.extend_from_slice(&n.to_le_bytes());
        t.extend_from_slice(&v.to_le_bytes());
    };
    t.extend_from_slice(&3u16.to_le_bytes());
    entry(&mut t, 0x010F, 2, make_bytes.len() as u32, make_at as u32);
    entry(&mut t, 0x0112, 3, 1, u32::from(orientation));
    entry(&mut t, 0x8825, 4, 1, gps_at as u32);
    t.extend_from_slice(&0u32.to_le_bytes());
    t.extend_from_slice(make_bytes.as_bytes());
    // Répertoire GPS : référence N (en ligne), latitude (3 rationnels).
    let lat_at = gps_at + 2 + 2 * 12 + 4;
    t.extend_from_slice(&2u16.to_le_bytes());
    entry(&mut t, 0x0001, 2, 2, u32::from_le_bytes(*b"N\0\0\0"));
    entry(&mut t, 0x0002, 5, 3, lat_at as u32);
    t.extend_from_slice(&0u32.to_le_bytes());
    for (n, d) in [(48u32, 1u32), (51, 1), (2376, 100)] {
        t.extend_from_slice(&n.to_le_bytes());
        t.extend_from_slice(&d.to_le_bytes());
    }
    [b"Exif\0\0".as_slice(), &t].concat()
}

fn rgb(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    let mut v = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            v.extend_from_slice(&f(x, y));
        }
    }
    v
}

fn jpeg_of(
    data: &[u8],
    w: u32,
    h: u32,
    color: jpeg_encoder::ColorType,
    app1: Option<Vec<u8>>,
    icc: Option<&[u8]>,
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = jpeg_encoder::Encoder::new(&mut out, 95);
    if let Some(a) = app1 {
        e.add_app_segment(1, a).unwrap();
    }
    if let Some(p) = icc {
        e.add_icc_profile(p).unwrap();
    }
    e.encode(data, w as u16, h as u16, color).unwrap();
    out
}

/// Coin haut gauche rouge (un quart de chaque côté), le reste bleu.
fn corner(x: u32, y: u32, w: u32, h: u32) -> [u8; 3] {
    if x < w / 4 && y < h / 4 {
        [230, 20, 20]
    } else {
        [20, 20, 230]
    }
}

fn png_of(w: u32, h: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(color);
    e.set_depth(png::BitDepth::Eight);
    let mut wr = e.write_header().unwrap();
    wr.write_image_data(data).unwrap();
    wr.finish().unwrap();
    out
}

fn decode_jpeg(b: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut d = jpeg_decoder::Decoder::new(Cursor::new(b));
    let px = d.decode().unwrap();
    let i = d.info().unwrap();
    (u32::from(i.width), u32::from(i.height), px)
}

fn decode_png(b: &[u8]) -> (u32, u32, png::ColorType, Vec<u8>) {
    let mut r = png::Decoder::new(Cursor::new(b)).read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    (info.width, info.height, info.color_type, buf)
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// Une PNG qui annonce `w` × `h` : l'en-tête est réécrit, son CRC refait,
/// les données restent celles d'une image d'un pixel.
fn png_claiming(w: u32, h: u32, color: png::ColorType) -> Vec<u8> {
    let samples = color.samples();
    let mut b = png_of(1, 1, color, &vec![7; samples]);
    b[16..20].copy_from_slice(&w.to_be_bytes());
    b[20..24].copy_from_slice(&h.to_be_bytes());
    let crc = crc32(&b[12..29]);
    b[29..33].copy_from_slice(&crc.to_be_bytes());
    b
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn pixel(px: &[u8], w: u32, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * w + x) * 3) as usize;
    [px[i], px[i + 1], px[i + 2]]
}

fn reddish(p: [u8; 3]) -> bool {
    p[0] > 150 && p[2] < 100
}

// ---- Essais ----

/// Une photo de téléphone : réduite pour tenir dans le carré, redressée,
/// sans EXIF ni position GPS, en JPEG.
#[test]
fn a_phone_photo_is_reduced_turned_upright_and_stripped() {
    let (w, h) = (640, 480);
    let src = jpeg_of(
        &rgb(w, h, |x, y| corner(x, y, w, h)),
        w,
        h,
        jpeg_encoder::ColorType::Rgb,
        Some(exif(6, "SECRETPHONE")),
        None,
    );
    assert!(contains(&src, b"SECRETPHONE") && contains(&src, b"Exif"));
    let r = reduce(&src, 160).unwrap();
    assert_eq!(r.format, Format::Jpeg);
    // 640 × 480 tient dans 160 : 160 × 120, puis tourné d'un quart (6).
    assert_eq!((r.width, r.height), (120, 160));
    assert!(!contains(&r.bytes, b"SECRETPHONE"));
    assert!(!contains(&r.bytes, b"Exif"));
    assert!(!contains(&r.bytes, &[0xFF, 0xE1]), "no APP1 segment");
    let (dw, dh, px) = decode_jpeg(&r.bytes);
    assert_eq!((dw, dh), (120, 160));
    // Le coin rouge (haut gauche de l'image stockée) est, une fois l'image
    // tournée d'un quart dans le sens horaire, en haut à droite.
    assert!(reddish(pixel(&px, dw, dw - 5, 5)), "{:?}", pixel(&px, dw, dw - 5, 5));
    assert!(!reddish(pixel(&px, dw, 5, 5)));
    assert!(!reddish(pixel(&px, dw, dw - 5, dh - 5)));
}

#[test]
fn every_orientation_puts_the_corner_where_it_belongs() {
    let (w, h) = (64, 48);
    let raw = rgb(w, h, |x, y| corner(x, y, w, h));
    // Coin rouge attendu après redressement : (droite ?, bas ?).
    let expected = [
        (1, false, false),
        (2, true, false),
        (3, true, true),
        (4, false, true),
        (5, false, false),
        (6, true, false),
        (7, true, true),
        (8, false, true),
    ];
    for (o, right, bottom) in expected {
        let src = jpeg_of(&raw, w, h, jpeg_encoder::ColorType::Rgb, Some(exif(o, "X")), None);
        let r = reduce(&src, 1600).unwrap();
        let (dw, dh, px) = decode_jpeg(&r.bytes);
        let swapped = o >= 5;
        assert_eq!((dw, dh), if swapped { (h, w) } else { (w, h) }, "orientation {o}");
        let x = if right { dw - 3 } else { 2 };
        let y = if bottom { dh - 3 } else { 2 };
        assert!(
            reddish(pixel(&px, dw, x, y)),
            "orientation {o}: {:?}",
            pixel(&px, dw, x, y)
        );
    }
}

#[test]
fn a_small_image_is_never_enlarged_but_is_still_reencoded() {
    let src = jpeg_of(
        &rgb(100, 80, |x, _| [x as u8, 100, 50]),
        100,
        80,
        jpeg_encoder::ColorType::Rgb,
        Some(exif(1, "SECRETPHONE")),
        None,
    );
    let r = reduce(&src, 1600).unwrap();
    assert_eq!((r.width, r.height), (100, 80));
    assert!(!contains(&r.bytes, b"SECRETPHONE"));
}

/// Un profil ICC matrice et courbes (Display P3, primaires écrites ici)
/// avec une description personnelle.
fn matrix_profile() -> Vec<u8> {
    let xyz = |x: u32, y: u32, z: u32| {
        let mut d = b"XYZ \0\0\0\0".to_vec();
        for v in [x, y, z] {
            d.extend_from_slice(&v.to_be_bytes());
        }
        d
    };
    let mut desc = b"text\0\0\0\0".to_vec();
    desc.extend_from_slice(b"Ecran de SECRET-NAME\0");
    let trc = b"curv\0\0\0\0\0\0\0\x01\x02\x33\0\0".to_vec();
    let tags: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"desc", desc),
        (b"rXYZ", xyz(0x0000_D0B0, 0x0000_7AE1, 0)),
        (b"gXYZ", xyz(0x0000_4F5C, 0x0000_B333, 0x0000_0BC7)),
        (b"bXYZ", xyz(0x0000_2147, 0x0000_0E14, 0x0000_C0A3)),
        (b"wtpt", xyz(0x0000_F6D6, 0x0001_0000, 0x0000_D32D)),
        (b"rTRC", trc.clone()),
        (b"gTRC", trc.clone()),
        (b"bTRC", trc),
    ];
    let mut p = vec![0u8; 128];
    p[8] = 2;
    p[12..16].copy_from_slice(b"mntr");
    p[16..20].copy_from_slice(b"RGB ");
    p[20..24].copy_from_slice(b"XYZ ");
    p[36..40].copy_from_slice(b"acsp");
    p.extend_from_slice(&(tags.len() as u32).to_be_bytes());
    let mut data = Vec::new();
    let base = 132 + 12 * tags.len();
    for (sig, d) in &tags {
        p.extend_from_slice(*sig);
        p.extend_from_slice(&((base + data.len()) as u32).to_be_bytes());
        p.extend_from_slice(&(d.len() as u32).to_be_bytes());
        data.extend_from_slice(d);
    }
    p.extend_from_slice(&data);
    let n = p.len() as u32;
    p[0..4].copy_from_slice(&n.to_be_bytes());
    p
}

/// Changé délibérément le 8 décembre 2026 (rapport n° 45, D5) : le profil
/// ICC n'est plus recopié tel quel, mais reconstruit avec ses seules
/// balises de couleur ; un profil qui n'en est pas un est retiré.
#[test]
fn the_color_profile_is_kept_and_grayscale_stays_grayscale() {
    let icc = matrix_profile();
    let src = jpeg_of(
        &rgb(300, 200, |_, _| [10, 200, 30]),
        300,
        200,
        jpeg_encoder::ColorType::Rgb,
        None,
        Some(&icc),
    );
    let r = reduce(&src, 100).unwrap();
    let mut d = jpeg_decoder::Decoder::new(Cursor::new(&r.bytes));
    d.decode().unwrap();
    let kept = d.icc_profile().expect("the colour profile is kept");
    // Mêmes primaires, même blanc, même courbe ; pas la description.
    assert!(contains(&kept, &[0, 0, 0xD0, 0xB0, 0, 0, 0x7A, 0xE1]));
    assert!(contains(&kept, &[0, 0, 0xF6, 0xD6, 0, 1, 0, 0, 0, 0, 0xD3, 0x2D]));
    assert!(contains(&kept, b"curv\0\0\0\0\0\0\0\x01\x02\x33"));
    assert!(contains(&kept, b"rXYZ") && contains(&kept, b"rTRC"));
    assert!(!contains(&kept, b"SECRET-NAME"));
    // Un profil qui n'en est pas un : retiré.
    let fake = b"fake-display-p3-profile".repeat(8);
    let src = jpeg_of(
        &rgb(300, 200, |_, _| [10, 200, 30]),
        300,
        200,
        jpeg_encoder::ColorType::Rgb,
        None,
        Some(&fake),
    );
    let r = reduce(&src, 100).unwrap();
    let mut d = jpeg_decoder::Decoder::new(Cursor::new(&r.bytes));
    d.decode().unwrap();
    assert_eq!(d.icc_profile(), None);

    let gray: Vec<u8> = (0..300 * 200).map(|i| (i % 256) as u8).collect();
    let src = jpeg_of(&gray, 300, 200, jpeg_encoder::ColorType::Luma, None, None);
    let r = reduce(&src, 100).unwrap();
    let mut d = jpeg_decoder::Decoder::new(Cursor::new(&r.bytes));
    d.decode().unwrap();
    assert_eq!(d.info().unwrap().pixel_format, jpeg_decoder::PixelFormat::L8);
    assert_eq!((r.width, r.height), (100, 67));
}

/// Une photo de 12 Mpx, au facteur de décodage réduit : la mémoire reste
/// celle d'une image de 2000 × 1500.
#[test]
fn a_twelve_megapixel_photo_fits_in_1600() {
    let (w, h) = (4000, 3000);
    let raw = rgb(w, h, |x, y| [(x % 256) as u8, (y % 256) as u8, ((x ^ y) % 256) as u8]);
    let src = jpeg_of(&raw, w, h, jpeg_encoder::ColorType::Rgb, Some(exif(1, "X")), None);
    drop(raw);
    let r = reduce(&src, 1600).unwrap();
    assert_eq!((r.width, r.height), (1600, 1200));
    assert_eq!(decode_jpeg(&r.bytes).0, 1600);
}

#[test]
fn transparency_gives_a_png_and_an_opaque_png_gives_a_jpeg() {
    let mut rgba = Vec::new();
    for y in 0..40u32 {
        for x in 0..60u32 {
            rgba.extend_from_slice(&[200, 100, 0, if x < 30 && y < 20 { 0 } else { 255 }]);
        }
    }
    let src = png_of(60, 40, png::ColorType::Rgba, &rgba);
    let r = reduce(&src, 30).unwrap();
    assert_eq!(r.format, Format::Png);
    let (w, h, color, px) = decode_png(&r.bytes);
    assert_eq!((w, h, color), (30, 20, png::ColorType::Rgba));
    assert_eq!(px[3], 0, "the transparent corner stays transparent");
    assert_eq!(&px[px.len() - 4..], &[200, 100, 0, 255]);

    let opaque: Vec<u8> = rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
    let r = reduce(&png_of(60, 40, png::ColorType::Rgba, &opaque), 30).unwrap();
    assert_eq!(r.format, Format::Jpeg);
    let r = reduce(&png_of(60, 40, png::ColorType::Rgb, &rgb(60, 40, |_, _| [1, 2, 3])), 30).unwrap();
    assert_eq!((r.format, r.width, r.height), (Format::Jpeg, 30, 20));
}

#[test]
fn a_webp_image_is_read() {
    let raw = rgb(90, 60, |x, y| corner(x, y, 90, 60));
    let mut src = Vec::new();
    image_webp::WebPEncoder::new(&mut src)
        .encode(&raw, 90, 60, image_webp::ColorType::Rgb8)
        .unwrap();
    let r = reduce(&src, 45).unwrap();
    assert_eq!((r.format, r.width, r.height), (Format::Jpeg, 45, 30));
}

// ---- Entrées hostiles ----

fn not_an_image(r: Result<lingot_image::Reduced, Refusal>) -> bool {
    matches!(r, Err(Refusal::NotAnImage(_)))
}

fn too_large(r: Result<lingot_image::Reduced, Refusal>) -> bool {
    matches!(r, Err(Refusal::TooLarge(_)))
}

/// Bombe de décompression : une PNG de quelques dizaines d'octets qui
/// annonce 50 000 × 50 000 pixels (10 Go en RVBA) est refusée sur son
/// en-tête, sans rien allouer. De même sous 50 Mpx quand le décodage
/// demanderait plus de 64 Mio.
#[test]
fn a_dimension_bomb_is_refused_before_decoding() {
    let bomb = png_claiming(50_000, 50_000, png::ColorType::Rgba);
    assert!(bomb.len() < 100);
    assert!(too_large(reduce(&bomb, 1600)));
    // 7000 × 7000 RVBA : 49 Mpx, 196 Mo décodés.
    assert!(too_large(reduce(&png_claiming(7000, 7000, png::ColorType::Rgba), 1600)));
    // Un JPEG qui annonce 65 000 × 65 000.
    let mut j = jpeg_of(
        &rgb(8, 8, |_, _| [9, 9, 9]),
        8,
        8,
        jpeg_encoder::ColorType::Rgb,
        None,
        None,
    );
    let sof = j.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    j[sof + 5..sof + 7].copy_from_slice(&65_000u16.to_be_bytes());
    j[sof + 7..sof + 9].copy_from_slice(&65_000u16.to_be_bytes());
    assert!(too_large(reduce(&j, 1600)));
}

/// Un JPEG progressif tient tous ses coefficients en mémoire : 8000 × 6000
/// en demanderait plus de 64 Mio, refusé avant le décodage ; trop de passes,
/// refusé aussi.
#[test]
fn a_costly_progressive_jpeg_is_refused() {
    let mut j = jpeg_of(
        &rgb(8, 8, |_, _| [9, 9, 9]),
        8,
        8,
        jpeg_encoder::ColorType::Rgb,
        None,
        None,
    );
    let sof = j.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    j[sof + 1] = 0xC2;
    j[sof + 5..sof + 7].copy_from_slice(&6000u16.to_be_bytes());
    j[sof + 7..sof + 9].copy_from_slice(&8000u16.to_be_bytes());
    assert!(too_large(reduce(&j, 1600)));

    let mut many = jpeg_of(
        &rgb(8, 8, |_, _| [9, 9, 9]),
        8,
        8,
        jpeg_encoder::ColorType::Rgb,
        None,
        None,
    );
    let eoi = many.len() - 2;
    let sos = many.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
    let scan = many[sos..eoi].to_vec();
    for _ in 0..MAX_JPEG_SCANS {
        many.splice(eoi..eoi, scan.iter().copied());
    }
    assert_eq!(
        reduce(&many, 1600),
        Err(Refusal::NotAnImage("the JPEG has too many scans"))
    );
}

#[test]
fn truncated_and_lying_files_are_not_images() {
    let (w, h) = (200, 150);
    let good = jpeg_of(
        &rgb(w, h, |x, y| corner(x, y, w, h)),
        w,
        h,
        jpeg_encoder::ColorType::Rgb,
        None,
        None,
    );
    assert!(reduce(&good, 100).is_ok());
    // Tronqué au milieu des données, ou juste avant la fin d'image.
    assert!(not_an_image(reduce(&good[..good.len() / 2], 100)));
    assert!(not_an_image(reduce(&good[..good.len() - 2], 100)));
    // En-tête JPEG, puis n'importe quoi.
    let mut liar = vec![0xFF, 0xD8, 0xFF, 0xE0];
    liar.extend((0..5000).map(|i| (i * 7 % 256) as u8));
    assert!(not_an_image(reduce(&liar, 100)));
    // Signature PNG, puis n'importe quoi ; PNG tronquée ; CRC faux.
    let png = png_of(40, 30, png::ColorType::Rgb, &rgb(40, 30, |_, _| [5, 6, 7]));
    let mut garbage = png[..8].to_vec();
    garbage.extend_from_slice(&[0; 64]);
    assert!(not_an_image(reduce(&garbage, 100)));
    assert!(not_an_image(reduce(&png[..png.len() - 20], 100)));
    let mut bad_crc = png.clone();
    bad_crc[30] ^= 0xFF;
    assert!(not_an_image(reduce(&bad_crc, 100)));
    // RIFF....WEBP, puis rien de lisible.
    let mut webp = b"RIFF\x20\0\0\0WEBPVP8 ".to_vec();
    webp.extend_from_slice(&[0; 20]);
    assert!(not_an_image(reduce(&webp, 100)));
}

#[test]
fn other_formats_and_animations_are_not_read() {
    assert!(not_an_image(reduce(b"GIF89a\x01\0\x01\0\0\0\0;", 100)));
    assert!(not_an_image(reduce(
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        100
    )));
    assert!(not_an_image(reduce(b"\0\0\0\x18ftypheic\0\0\0\0mif1heic", 100)));
    assert!(not_an_image(reduce(b"%PDF-1.7", 100)));
    assert!(not_an_image(reduce(b"", 100)));
    // PNG animée (acTL) : refusée, pas réduite à sa première image.
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, 4, 4);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.set_animated(2, 0).unwrap();
        let mut w = e.write_header().unwrap();
        w.write_image_data(&[1; 48]).unwrap();
        w.write_image_data(&[2; 48]).unwrap();
        w.finish().unwrap();
    }
    assert!(not_an_image(reduce(&out, 100)));
}

#[test]
fn the_worker_answer_round_trips() {
    use lingot_image::worker::{decode, encode};
    let src = jpeg_of(
        &rgb(50, 50, |_, _| [1, 2, 3]),
        50,
        50,
        jpeg_encoder::ColorType::Rgb,
        None,
        None,
    );
    let out = encode(reduce(&src, 20));
    let (format, img) = decode(&out).unwrap();
    assert_eq!(format, Format::Jpeg);
    assert_eq!(decode_jpeg(img).0, 20);
    assert!(matches!(
        decode(&encode(reduce(b"GIF89a", 20))),
        Err(Refusal::NotAnImage(_))
    ));
    assert!(matches!(
        decode(&encode(Err(Refusal::TooLarge("x")))),
        Err(Refusal::TooLarge(_))
    ));
    // Réponse vide ou inconnue : pas une image.
    assert!(matches!(decode(b""), Err(Refusal::NotAnImage(_))));
    assert!(matches!(decode(b"j"), Err(Refusal::NotAnImage(_))));
    assert!(matches!(decode(b"zzz"), Err(Refusal::NotAnImage(_))));
}

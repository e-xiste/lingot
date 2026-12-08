//! Réduction d'une image reçue (`photo file as image(1600)`).
//!
//! L'image est reconnue au contenu (JPEG, PNG, WebP), ses dimensions et le
//! coût de son décodage sont jugés avant tout décodage, puis elle est
//! décodée, réduite pour tenir dans un carré de `side` px (jamais agrandie),
//! redressée selon son orientation EXIF et réencodée : JPEG de qualité
//! fixe, ou PNG si elle a de la transparence. Rien des métadonnées
//! d'origine n'est recopié (EXIF, position GPS, XMP, commentaires,
//! vignettes), seul le profil de couleur ICC d'un JPEG est gardé.
//!
//! Le serveur appelle `reduce` dans un processus à part (`lingot
//! __reduce-image`, voir `worker`) : un décodeur qui paniquerait ou
//! bouclerait sur une entrée hostile n'emporte que ce processus.

use std::io::Cursor;

mod exif;
mod jpeg;
mod pixels;

pub use pixels::{Pixels, fit, orient, resize};

/// Côté du carré : bornes de `as image(n)`.
pub const SIDE_MIN: u32 = 16;
pub const SIDE_MAX: u32 = 4096;
/// Pixels d'une image reçue, au plus : un capteur de 50 Mpx.
pub const MAX_PIXELS: u64 = 50_000_000;
/// Mémoire que le décodage d'une image peut demander, estimée avant de
/// décoder : plans, coefficients d'un JPEG progressif, image décodée.
pub const MAX_MEMORY: u64 = 64 << 20;
/// Passes d'un JPEG progressif, au plus. Un encodeur courant en écrit une
/// dizaine ; chaque passe repasse sur toute l'image.
pub const MAX_JPEG_SCANS: usize = 64;
/// Octets d'une image reçue, au plus (plafond de
/// `[uploads] max_image_input_bytes`).
pub const MAX_INPUT_BYTES: usize = 64 << 20;
/// Qualité du JPEG produit : 85, sous-échantillonnage 4:2:0.
pub const JPEG_QUALITY: u8 = 85;
/// Profil de couleur gardé jusqu'à cette taille (un profil Display P3 fait
/// moins d'un Kio).
const MAX_ICC: usize = 64 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Jpeg,
    Png,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reduced {
    pub bytes: Vec<u8>,
    pub format: Format,
    pub width: u32,
    pub height: u32,
}

/// Pourquoi une image n'est pas réduite. Le texte va au journal, jamais à
/// l'utilisateur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Pas une image lisible : type non lu (GIF, HEIC, SVG...), animation,
    /// fichier tronqué ou mal formé. Code `not_an_image`.
    NotAnImage(&'static str),
    /// Trop de pixels ou un décodage trop coûteux. Code `file_too_large`.
    TooLarge(&'static str),
}

impl Refusal {
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::NotAnImage(_) => "not_an_image",
            Refusal::TooLarge(_) => "file_too_large",
        }
    }

    pub fn why(&self) -> &'static str {
        match self {
            Refusal::NotAnImage(w) | Refusal::TooLarge(w) => w,
        }
    }
}

/// Décodage brut : pixels, orientation, profil ICC.
struct Decoded {
    pixels: Pixels,
    /// Dimensions de l'image entière (le JPEG est décodé déjà réduit).
    full: (u32, u32),
    orientation: u8,
    icc: Option<Vec<u8>>,
}

fn check_size(width: u32, height: u32) -> Result<(), Refusal> {
    if width == 0 || height == 0 {
        return Err(Refusal::NotAnImage("the image has no pixel"));
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(Refusal::TooLarge("the image has more than 50 million pixels"));
    }
    Ok(())
}

const TOO_COSTLY: Refusal = Refusal::TooLarge("decoding the image would take more than 64 MiB");

fn decode_jpeg(input: &[u8], side: u32) -> Result<Decoded, Refusal> {
    let p = jpeg::probe(input)?;
    check_size(p.width, p.height)?;
    let (tw, th) = fit(p.width, p.height, side);
    // Le plus petit facteur de décodage (1/8, 1/4, 1/2, 1) qui donne au
    // moins la taille voulue : un JPEG de 12 Mpx réduit à 1600 px est
    // décodé au quart ou à la moitié, sans jamais tenir l'image entière.
    let idct = [1u32, 2, 4, 8]
        .into_iter()
        .find(|k| (p.width * k).div_ceil(8) >= tw && (p.height * k).div_ceil(8) >= th)
        .unwrap_or(8);
    if p.memory(idct) > MAX_MEMORY {
        return Err(TOO_COSTLY);
    }
    let bad = |_| Refusal::NotAnImage("the JPEG could not be decoded");
    let mut d = jpeg_decoder::Decoder::new(Cursor::new(input));
    d.set_max_decoding_buffer_size(MAX_MEMORY as usize);
    let (sw, sh) = (
        (p.width * idct).div_ceil(8) as u16,
        (p.height * idct).div_ceil(8) as u16,
    );
    d.scale(sw, sh).map_err(bad)?;
    let data = d.decode().map_err(bad)?;
    let info = d.info().ok_or(Refusal::NotAnImage("the JPEG could not be decoded"))?;
    let channels = match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => 1,
        jpeg_decoder::PixelFormat::RGB24 => 3,
        _ => return Err(Refusal::NotAnImage("only grayscale and color JPEG images are read")),
    };
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    if data.len() != w as usize * h as usize * channels {
        return Err(Refusal::NotAnImage("the JPEG could not be decoded"));
    }
    let icc = d.icc_profile().filter(|p| p.len() <= MAX_ICC);
    Ok(Decoded {
        pixels: Pixels {
            width: w,
            height: h,
            channels: channels as u8,
            data,
        },
        full: (p.width, p.height),
        orientation: p.orientation,
        icc,
    })
}

fn decode_png(input: &[u8]) -> Result<Decoded, Refusal> {
    let bad = |_| Refusal::NotAnImage("the PNG could not be decoded");
    let mut d = png::Decoder::new_with_limits(
        Cursor::new(input),
        png::Limits {
            bytes: MAX_MEMORY as usize,
        },
    );
    d.set_transformations(png::Transformations::normalize_to_color8());
    d.set_ignore_text_chunk(true);
    let mut r = d.read_info().map_err(bad)?;
    let info = r.info();
    if info.animation_control.is_some() {
        return Err(Refusal::NotAnImage("animated images are not read"));
    }
    let (w, h) = (info.width, info.height);
    check_size(w, h)?;
    let orientation = info.exif_metadata.as_deref().map_or(1, exif::orientation);
    let icc = info
        .icc_profile
        .as_deref()
        .filter(|p| p.len() <= MAX_ICC)
        .map(<[u8]>::to_vec);
    let size = r.output_buffer_size().ok_or(TOO_COSTLY)?;
    if size as u64 > MAX_MEMORY {
        return Err(TOO_COSTLY);
    }
    let (color, _) = r.output_color_type();
    let channels = color.samples() as u8;
    let mut data = vec![0u8; size];
    let out = r.next_frame(&mut data).map_err(bad)?;
    r.finish().map_err(bad)?;
    data.truncate(out.buffer_size());
    if out.width != w || out.height != h || data.len() != w as usize * h as usize * usize::from(channels) {
        return Err(Refusal::NotAnImage("the PNG could not be decoded"));
    }
    Ok(Decoded {
        pixels: Pixels {
            width: w,
            height: h,
            channels,
            data,
        },
        full: (w, h),
        orientation,
        icc,
    })
}

fn decode_webp(input: &[u8]) -> Result<Decoded, Refusal> {
    let bad = |_| Refusal::NotAnImage("the WebP image could not be decoded");
    let mut d = image_webp::WebPDecoder::new(Cursor::new(input)).map_err(bad)?;
    if d.is_animated() {
        return Err(Refusal::NotAnImage("animated images are not read"));
    }
    let (w, h) = d.dimensions();
    check_size(w, h)?;
    let size = d.output_buffer_size().ok_or(TOO_COSTLY)?;
    // Le décodeur avec perte tient en plus ses plans Y, U, V.
    if size as u64 + u64::from(w) * u64::from(h) * 2 > MAX_MEMORY {
        return Err(TOO_COSTLY);
    }
    let channels = if d.has_alpha() { 4 } else { 3 };
    let orientation = d.exif_metadata().ok().flatten().map_or(1, |e| exif::orientation(&e));
    let icc = d.icc_profile().ok().flatten().filter(|p| p.len() <= MAX_ICC);
    let mut data = vec![0u8; size];
    d.read_image(&mut data).map_err(bad)?;
    if data.len() != w as usize * h as usize * channels {
        return Err(Refusal::NotAnImage("the WebP image could not be decoded"));
    }
    Ok(Decoded {
        pixels: Pixels {
            width: w,
            height: h,
            channels: channels as u8,
            data,
        },
        full: (w, h),
        orientation,
        icc,
    })
}

/// Format reconnu aux premiers octets, comme `file_type` : seuls JPEG, PNG
/// et WebP se réduisent.
pub fn readable(input: &[u8]) -> bool {
    input.starts_with(&[0xFF, 0xD8, 0xFF])
        || input.starts_with(b"\x89PNG\r\n\x1a\n")
        || (input.len() >= 12 && &input[0..4] == b"RIFF" && &input[8..12] == b"WEBP")
}

/// Décode, réduit pour tenir dans `side` × `side`, redresse et réencode.
pub fn reduce(input: &[u8], side: u32) -> Result<Reduced, Refusal> {
    let side = side.clamp(SIDE_MIN, SIDE_MAX);
    if input.len() > MAX_INPUT_BYTES {
        return Err(Refusal::TooLarge("the image is larger than 64 MiB"));
    }
    let d = if input.starts_with(&[0xFF, 0xD8, 0xFF]) {
        decode_jpeg(input, side)?
    } else if input.starts_with(b"\x89PNG\r\n\x1a\n") {
        decode_png(input)?
    } else if readable(input) {
        decode_webp(input)?
    } else {
        return Err(Refusal::NotAnImage("only JPEG, PNG and WebP images are read"));
    };
    let (tw, th) = fit(d.full.0, d.full.1, side);
    let px = if (d.pixels.width, d.pixels.height) == (tw, th) {
        d.pixels
    } else {
        resize(&d.pixels, tw, th)
    };
    let px = orient(px, d.orientation);
    encode(px, d.icc.as_deref())
}

fn encode(px: Pixels, icc: Option<&[u8]>) -> Result<Reduced, Refusal> {
    let failed = |_| Refusal::NotAnImage("the image could not be encoded");
    let px = if px.translucent() { px } else { px.drop_alpha() };
    let (width, height) = (px.width, px.height);
    let mut bytes = Vec::new();
    let format = match px.channels {
        1 | 3 => {
            let mut e = jpeg_encoder::Encoder::new(&mut bytes, JPEG_QUALITY);
            e.set_optimized_huffman_tables(true);
            if let Some(icc) = icc {
                e.add_icc_profile(icc).map_err(failed)?;
            }
            let color = if px.channels == 1 {
                jpeg_encoder::ColorType::Luma
            } else {
                jpeg_encoder::ColorType::Rgb
            };
            e.encode(&px.data, width as u16, height as u16, color).map_err(failed)?;
            Format::Jpeg
        }
        _ => {
            let mut e = png::Encoder::new(&mut bytes, width, height);
            e.set_color(if px.channels == 2 {
                png::ColorType::GrayscaleAlpha
            } else {
                png::ColorType::Rgba
            });
            e.set_depth(png::BitDepth::Eight);
            e.set_compression(png::Compression::Fast);
            let mut w = e
                .write_header()
                .map_err(|_| Refusal::NotAnImage("the image could not be encoded"))?;
            w.write_image_data(&px.data)
                .map_err(|_| Refusal::NotAnImage("the image could not be encoded"))?;
            w.finish()
                .map_err(|_| Refusal::NotAnImage("the image could not be encoded"))?;
            Format::Png
        }
    };
    Ok(Reduced {
        bytes,
        format,
        width,
        height,
    })
}

/// Le processus de réduction (`lingot __reduce-image <side>`) : l'image sur
/// l'entrée standard, au plus `MAX_INPUT_BYTES` ; sur la sortie, un octet
/// puis le reste : `j` ou `p` et l'image (JPEG, PNG), `n` (`not_an_image`)
/// ou `l` (`file_too_large`) et la raison. Code de sortie 0 dans ces quatre
/// cas ; tout autre issue (panique, signal, délai) est lue par le serveur
/// comme `not_an_image`.
pub mod worker {
    use std::io::{Read, Write};

    pub fn run(side: &str) -> i32 {
        let Ok(side) = side.parse::<u32>() else {
            return 2;
        };
        let mut input = Vec::new();
        if std::io::stdin()
            .lock()
            .take(super::MAX_INPUT_BYTES as u64 + 1)
            .read_to_end(&mut input)
            .is_err()
        {
            return 2;
        }
        let out = encode(super::reduce(&input, side));
        drop(input);
        let mut stdout = std::io::stdout().lock();
        if stdout.write_all(&out).and_then(|_| stdout.flush()).is_err() {
            return 2;
        }
        0
    }

    /// Réponse du processus : un octet, puis l'image ou la raison.
    pub fn encode(r: Result<super::Reduced, super::Refusal>) -> Vec<u8> {
        match r {
            Ok(img) => {
                let mut out = Vec::with_capacity(img.bytes.len() + 1);
                out.push(match img.format {
                    super::Format::Jpeg => b'j',
                    super::Format::Png => b'p',
                });
                out.extend_from_slice(&img.bytes);
                out
            }
            Err(super::Refusal::NotAnImage(w)) => [b"n", w.as_bytes()].concat(),
            Err(super::Refusal::TooLarge(w)) => [b"l", w.as_bytes()].concat(),
        }
    }

    /// Lecture de la réponse par le serveur. La raison d'un refus n'est
    /// gardée que si elle est l'une des raisons connues (le texte vient d'un
    /// autre processus).
    pub fn decode(out: &[u8]) -> Result<(super::Format, &[u8]), super::Refusal> {
        const UNREAD: super::Refusal = super::Refusal::NotAnImage("the image could not be read");
        match out.split_first() {
            Some((b'j', img)) if !img.is_empty() => Ok((super::Format::Jpeg, img)),
            Some((b'p', img)) if !img.is_empty() => Ok((super::Format::Png, img)),
            Some((b'l', _)) => Err(super::Refusal::TooLarge("the image is too large to be reduced")),
            _ => Err(UNREAD),
        }
    }
}

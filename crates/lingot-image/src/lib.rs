//! Réduction d'une image reçue (`photo file as image(1600)`).
//!
//! L'image est reconnue au contenu (JPEG, PNG, WebP), ses dimensions et le
//! coût de sa réduction sont jugés avant tout décodage, puis elle est
//! décodée, réduite pour tenir dans un carré de `side` px (jamais agrandie),
//! redressée selon son orientation EXIF et réencodée : JPEG de qualité
//! fixe, ou PNG si elle a de la transparence. Rien des métadonnées
//! d'origine n'est recopié (EXIF, position GPS, XMP, commentaires,
//! vignettes) ; le profil de couleur ICC n'est gardé que reconstruit, avec
//! ses seules balises de couleur (`icc`).
//!
//! Le serveur appelle `reduce` dans un processus à part (`lingot
//! __reduce-image`, voir `worker`) : un décodeur qui paniquerait ou
//! bouclerait sur une entrée hostile n'emporte que ce processus.

use std::io::Cursor;

mod exif;
mod icc;
mod jpeg;
mod pixels;

pub use pixels::{Pixels, fit, orient, resize};

/// Côté du carré : bornes de `as image(n)`.
pub const SIDE_MIN: u32 = 16;
pub const SIDE_MAX: u32 = 4096;
/// Pixels d'une image reçue, au plus : un capteur de 50 Mpx.
pub const MAX_PIXELS: u64 = 50_000_000;
/// Mémoire que la réduction d'une image peut demander, estimée avant de
/// décoder, à chacune de ses étapes : décodage (plans, coefficients d'un
/// JPEG progressif, tampons du décodeur, image décodée), réduction (image
/// décodée et image réduite), redressement (deux copies), encodage (image,
/// tampons de l'encodeur, fichier produit). L'image reçue elle-même n'y est
/// pas comptée : elle est bornée par `max_image_input_bytes`.
pub const MAX_MEMORY: u64 = 64 << 20;
/// Passes d'un JPEG progressif, au plus. Un encodeur courant en écrit une
/// dizaine ; chaque passe repasse sur toute l'image.
pub const MAX_JPEG_SCANS: usize = 64;
/// Octets d'une image reçue, au plus (plafond de
/// `[uploads] max_image_input_bytes`).
pub const MAX_INPUT_BYTES: usize = 64 << 20;
/// Qualité du JPEG produit : 85, sous-échantillonnage 4:2:0.
pub const JPEG_QUALITY: u8 = 85;
/// Profil de couleur et EXIF lus jusqu'à cette taille, décompression
/// comprise (un profil Display P3 fait moins d'un Kio ; un bloc EXIF de JPEG
/// tient dans 64 Kio). Au-delà, ils ne sont pas lus.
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
    /// L'image réduite dépasse la taille admise (`max_file_bytes`) : son
    /// encodage s'est arrêté là. Code `file_too_large`.
    Oversized,
}

impl Refusal {
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::NotAnImage(_) => "not_an_image",
            Refusal::TooLarge(_) | Refusal::Oversized => "file_too_large",
        }
    }

    pub fn why(&self) -> &'static str {
        match self {
            Refusal::NotAnImage(w) | Refusal::TooLarge(w) => w,
            Refusal::Oversized => "the reduced image is larger than the limit",
        }
    }
}

/// Décodage brut : pixels, orientation, profil ICC (déjà reconstruit).
struct Decoded {
    pixels: Pixels,
    /// Dimensions de l'image entière (le JPEG est décodé déjà réduit).
    full: (u32, u32),
    orientation: u8,
    icc: Option<Vec<u8>>,
    /// Encodage JPEG avec tables de Huffman optimisées (voir `Plan::check`).
    optimize: bool,
}

/// Ce que la réduction demandera, connu avant de décoder.
struct Plan {
    /// Mémoire du décodage, image décodée comprise.
    decode: u64,
    /// Image décodée : largeur, hauteur, canaux.
    decoded: (u32, u32, u32),
    /// Image entière, avant le facteur de décodage d'un JPEG.
    full: (u32, u32),
    side: u32,
    orientation: u8,
    /// Taille au plus du fichier produit.
    max_bytes: usize,
}

impl Plan {
    /// Refuse (`TOO_COSTLY`) si une étape dépasse `MAX_MEMORY`. Rend s'il
    /// reste de la place pour optimiser les tables de Huffman du JPEG
    /// produit : l'encodeur garde alors tous les blocs de l'image (128
    /// octets par bloc, 6 blocs par 16 × 16 pixels en 4:2:0, 4 en gris),
    /// sinon il écrit au fil des lignes.
    fn check(&self) -> Result<bool, Refusal> {
        let (dw, dh, c) = (
            u64::from(self.decoded.0),
            u64::from(self.decoded.1),
            u64::from(self.decoded.2),
        );
        let (tw, th) = fit(self.full.0, self.full.1, self.side);
        let (tw, th) = (u64::from(tw), u64::from(th));
        let decoded = dw * dh * c;
        let target = tw * th * c;
        // Réduction : l'image cible, les poids de chaque axe (un flottant
        // par pixel source, une entrée par pixel cible), deux lignes.
        let resize = if (dw, dh) == (tw, th) {
            0
        } else {
            target + 4 * (dw + dh) + 32 * (tw + th) + 8 * tw * c
        };
        // Redressement, retrait de l'alpha : une copie de l'image cible.
        let copy = if self.orientation != 1 || c == 2 || c == 4 {
            target
        } else {
            0
        };
        let out = (self.max_bytes as u64).min(target + (64 << 10));
        let blocks = tw.div_ceil(16) * th.div_ceil(16) * if c == 1 { 4 } else { 6 } * 128;
        let stages = [self.decode, decoded + resize, target + copy, target + out];
        if stages.iter().any(|&s| s > MAX_MEMORY - SLACK) {
            return Err(TOO_COSTLY);
        }
        Ok(target + out + blocks <= MAX_MEMORY - SLACK)
    }
}

/// Part de `MAX_MEMORY` laissée aux tampons qu'aucune étape ne compte
/// (lignes de l'encodeur, allocateur) : mesuré, la pointe d'une étape
/// estimée juste sous la borne la dépassait de 1 Mio au plus.
const SLACK: u64 = 2 << 20;

fn check_size(width: u32, height: u32) -> Result<(), Refusal> {
    if width == 0 || height == 0 {
        return Err(Refusal::NotAnImage("the image has no pixel"));
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(Refusal::TooLarge("the image has more than 50 million pixels"));
    }
    Ok(())
}

const TOO_COSTLY: Refusal = Refusal::TooLarge("reducing the image would take more than 64 MiB");

fn decode_jpeg(input: &[u8], side: u32, max_bytes: usize) -> Result<Decoded, Refusal> {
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
    let (sw, sh) = ((p.width * idct).div_ceil(8), (p.height * idct).div_ceil(8));
    let optimize = Plan {
        decode: p.memory(idct),
        decoded: (sw, sh, if p.sampling.len() == 1 { 1 } else { 3 }),
        full: (p.width, p.height),
        side,
        orientation: p.orientation,
        max_bytes,
    }
    .check()?;
    // Une donnée codée qui ne couvre pas l'image annoncée : fichier tronqué
    // ou en-tête menteur, refusé sans être décodé.
    p.covers()?;
    let bad = |_| Refusal::NotAnImage("the JPEG could not be decoded");
    let mut d = jpeg_decoder::Decoder::new(Cursor::new(input));
    d.set_max_decoding_buffer_size(MAX_MEMORY as usize);
    d.scale(sw as u16, sh as u16).map_err(bad)?;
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
    let icc = d
        .icc_profile()
        .filter(|p| p.len() <= MAX_ICC)
        .and_then(|p| icc::clean(&p));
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
        optimize,
    })
}

/// Parcours des blocs d'une PNG jusqu'à `IDAT` : le profil `iCCP`,
/// décompressé à `MAX_ICC` au plus (au-delà, il n'est pas lu : 113 Ko de
/// PNG décompressaient 63 Mio de profil, rapport n° 45), et la mémoire des
/// blocs `eXIf`, que le décodeur tient deux fois.
fn png_metadata(input: &[u8]) -> (Option<Vec<u8>>, u64) {
    let mut at = 8usize;
    let (mut icc, mut exif) = (None, 0u64);
    while let Some(head) = input.get(at..at + 8) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let Some(data) = input.get(at + 8..(at + 8).saturating_add(len)) else {
            break;
        };
        match &head[4..8] {
            b"IDAT" | b"IEND" => break,
            b"eXIf" => exif += 2 * len as u64,
            b"iCCP" if icc.is_none() => {
                // Nom (1 à 79 octets), NUL, méthode 0, flux zlib.
                icc = data
                    .iter()
                    .position(|&b| b == 0)
                    .filter(|&n| (1..80).contains(&n) && data.get(n + 1) == Some(&0))
                    .and_then(|n| fdeflate::decompress_to_vec_bounded(data.get(n + 2..)?, MAX_ICC).ok())
                    .and_then(|p| icc::clean(&p));
            }
            _ => {}
        }
        at += 12 + len;
    }
    (icc, exif)
}

fn decode_png(input: &[u8], side: u32, max_bytes: usize) -> Result<Decoded, Refusal> {
    let bad = |_| Refusal::NotAnImage("the PNG could not be decoded");
    let mut d = png::Decoder::new_with_limits(
        Cursor::new(input),
        png::Limits {
            bytes: MAX_MEMORY as usize,
        },
    );
    d.set_transformations(png::Transformations::normalize_to_color8());
    d.set_ignore_text_chunk(true);
    // Le profil est lu par `png_metadata`, borné.
    d.set_ignore_iccp_chunk(true);
    let mut r = d.read_info().map_err(bad)?;
    let info = r.info();
    if info.animation_control.is_some() {
        return Err(Refusal::NotAnImage("animated images are not read"));
    }
    let (w, h) = (info.width, info.height);
    check_size(w, h)?;
    let orientation = info.exif_metadata.as_deref().map_or(1, exif::orientation);
    let (icc, exif_bytes) = png_metadata(input);
    let size = r.output_buffer_size().ok_or(TOO_COSTLY)?;
    let (color, _) = r.output_color_type();
    let channels = color.samples() as u8;
    // Le décodeur tient deux lignes et ses tampons de décompression.
    let line = u64::from(w) * u64::from(channels) * 2 + (256 << 10);
    let optimize = Plan {
        decode: size as u64 + 2 * line + exif_bytes,
        decoded: (w, h, u32::from(channels)),
        full: (w, h),
        side,
        orientation,
        max_bytes,
    }
    .check()?;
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
        optimize,
    })
}

fn decode_webp(input: &[u8], side: u32, max_bytes: usize) -> Result<Decoded, Refusal> {
    let bad = |_| Refusal::NotAnImage("the WebP image could not be decoded");
    let mut d = image_webp::WebPDecoder::new(Cursor::new(input)).map_err(bad)?;
    if d.is_animated() {
        return Err(Refusal::NotAnImage("animated images are not read"));
    }
    let (w, h) = d.dimensions();
    check_size(w, h)?;
    let size = d.output_buffer_size().ok_or(TOO_COSTLY)?;
    let channels = if d.has_alpha() { 4 } else { 3 };
    // Tampons du décodeur par pixel, d'après les pointes mesurées (rapport
    // n° 45). Avec perte : plans Y, U, V (1,5), plus le plan alpha (1), et
    // une copie des données compressées. Sans perte : les pixels ARVB (4 ;
    // c'est l'image de sortie elle-même quand elle a de l'alpha), ses
    // transformations et ses tables (1).
    let px = u64::from(w) * u64::from(h);
    let compressed = input.len() as u64;
    let buffers = match (d.is_lossy(), channels == 4) {
        (true, false) => 3 * px / 2 + compressed,
        (true, true) => 5 * px / 2 + compressed,
        (false, false) => 5 * px,
        (false, true) => px,
    };
    // Profil et EXIF : 64 Kio au plus chacun, sinon ils ne sont pas lus.
    d.set_memory_limit(MAX_ICC);
    let orientation = d.exif_metadata().ok().flatten().map_or(1, |e| exif::orientation(&e));
    let icc = d.icc_profile().ok().flatten().and_then(|p| icc::clean(&p));
    let optimize = Plan {
        decode: size as u64 + buffers,
        decoded: (w, h, channels as u32),
        full: (w, h),
        side,
        orientation,
        max_bytes,
    }
    .check()?;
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
        optimize,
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
    reduce_within(input, side, usize::MAX)
}

/// `reduce`, pour un fichier produit de `max_bytes` octets au plus : au-delà,
/// l'encodage s'arrête (`Refusal::Oversized`), sans écrire le reste.
pub fn reduce_within(input: &[u8], side: u32, max_bytes: usize) -> Result<Reduced, Refusal> {
    let side = side.clamp(SIDE_MIN, SIDE_MAX);
    if input.len() > MAX_INPUT_BYTES {
        return Err(Refusal::TooLarge("the image is larger than 64 MiB"));
    }
    let d = if input.starts_with(&[0xFF, 0xD8, 0xFF]) {
        decode_jpeg(input, side, max_bytes)?
    } else if input.starts_with(b"\x89PNG\r\n\x1a\n") {
        decode_png(input, side, max_bytes)?
    } else if readable(input) {
        decode_webp(input, side, max_bytes)?
    } else {
        return Err(Refusal::NotAnImage("only JPEG, PNG and WebP images are read"));
    };
    let Decoded {
        pixels,
        full,
        orientation,
        icc,
        optimize,
    } = d;
    let (tw, th) = fit(full.0, full.1, side);
    // L'image décodée est rendue dès qu'elle est réduite.
    let px = if (pixels.width, pixels.height) == (tw, th) {
        pixels
    } else {
        let small = resize(&pixels, tw, th);
        drop(pixels);
        small
    };
    let px = orient(px, orientation);
    encode(px, icc.as_deref(), optimize, max_bytes)
}

/// Fichier produit, borné : une écriture qui le ferait dépasser échoue.
struct Bounded {
    bytes: Vec<u8>,
    max: usize,
    over: bool,
}

impl std::io::Write for Bounded {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.bytes.len().saturating_add(buf.len()) > self.max {
            self.over = true;
            return Err(std::io::Error::other("the reduced image is larger than the limit"));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn encode(px: Pixels, icc: Option<&[u8]>, optimize: bool, max_bytes: usize) -> Result<Reduced, Refusal> {
    let mut out = Bounded {
        bytes: Vec::new(),
        max: max_bytes,
        over: false,
    };
    match encode_into(px, icc, optimize, &mut out) {
        Err(_) if out.over => Err(Refusal::Oversized),
        r => r.map(|(format, width, height)| Reduced {
            bytes: out.bytes,
            format,
            width,
            height,
        }),
    }
}

fn encode_into(
    px: Pixels,
    icc: Option<&[u8]>,
    optimize: bool,
    out: &mut Bounded,
) -> Result<(Format, u32, u32), Refusal> {
    let failed = |_| Refusal::NotAnImage("the image could not be encoded");
    let px = if px.translucent() { px } else { px.drop_alpha() };
    let (width, height) = (px.width, px.height);
    let format = match px.channels {
        1 | 3 => {
            let mut e = jpeg_encoder::Encoder::new(&mut *out, JPEG_QUALITY);
            e.set_optimized_huffman_tables(optimize);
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
            let mut e = png::Encoder::new(&mut *out, width, height);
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
    Ok((format, width, height))
}

/// Le processus de réduction (`lingot __reduce-image <côté> <taille au plus
/// du fichier produit> <octets de l'image>`) : l'image sur l'entrée
/// standard, exactement le nombre d'octets annoncé ; sur la sortie, un
/// octet puis le reste : `j` ou `p` et l'image (JPEG, PNG), `n`
/// (`not_an_image`) ou `l` (`file_too_large`) et la raison, `o` (image
/// réduite plus grande que la taille admise). Code de sortie 0 dans ces cas ;
/// toute autre issue (panique, signal, délai, mémoire refusée) est lue par
/// le serveur comme `not_an_image`.
pub mod worker {
    use std::io::{Read, Write};

    /// Arguments du processus : côté, taille au plus du fichier produit,
    /// octets de l'image reçue (au plus `MAX_INPUT_BYTES`).
    pub fn args(args: &[String]) -> Option<(u32, usize, usize)> {
        let [side, max, len] = args else {
            return None;
        };
        let len = len.parse::<usize>().ok().filter(|&n| n <= super::MAX_INPUT_BYTES)?;
        Some((side.parse().ok()?, max.parse().ok()?, len))
    }

    pub fn run(side: u32, max_bytes: usize, len: usize) -> i32 {
        // Exactement la taille annoncée : ni réallocation, ni octet de plus.
        let mut input = Vec::with_capacity(len);
        if std::io::stdin()
            .lock()
            .take(len as u64)
            .read_to_end(&mut input)
            .is_err()
            || input.len() != len
        {
            return 2;
        }
        let out = encode(super::reduce_within(&input, side, max_bytes));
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
            Err(super::Refusal::Oversized) => b"o".to_vec(),
        }
    }

    /// L'octet de tête d'une réponse, lu par le serveur avant le reste :
    /// `Some(format)` si une image suit, sinon le refus. La raison d'un
    /// refus n'est pas lue (le texte vient d'un autre processus).
    pub fn head(tag: Option<u8>) -> Result<super::Format, super::Refusal> {
        match tag {
            Some(b'j') => Ok(super::Format::Jpeg),
            Some(b'p') => Ok(super::Format::Png),
            Some(b'l') => Err(super::Refusal::TooLarge("the image is too large to be reduced")),
            Some(b'o') => Err(super::Refusal::Oversized),
            _ => Err(super::Refusal::NotAnImage("the image could not be read")),
        }
    }

    /// Lecture d'une réponse entière.
    pub fn decode(out: &[u8]) -> Result<(super::Format, &[u8]), super::Refusal> {
        let format = head(out.first().copied())?;
        match &out[1..] {
            [] => Err(super::Refusal::NotAnImage("the image could not be read")),
            img => Ok((format, img)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un bloc iCCP qui se décompresse en 63 Mio (rapport n° 45, D2) :
    /// la décompression s'arrête à `MAX_ICC`, le profil est ignoré.
    #[test]
    fn a_profile_is_not_inflated_beyond_its_bound() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus/png_iccp_bomb.png");
        let bomb = std::fs::read(path).unwrap();
        let at = bomb.windows(4).position(|w| w == b"iCCP").unwrap();
        let len = u32::from_be_bytes(bomb[at - 4..at].try_into().unwrap()) as usize;
        let data = &bomb[at + 4..at + 4 + len];
        let n = data.iter().position(|&b| b == 0).unwrap();
        let z = &data[n + 2..];
        // Le flux fait bien plus de 64 Kio, et même de 1 Mio.
        assert!(fdeflate::decompress_to_vec_bounded(z, 1 << 20).is_err());
        assert!(fdeflate::decompress_to_vec_bounded(z, MAX_ICC).is_err());
        assert_eq!(png_metadata(&bomb), (None, 0));
    }
}

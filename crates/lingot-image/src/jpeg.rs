//! Parcours des marqueurs d'un JPEG avant tout décodage : dimensions,
//! composantes, codage, nombre de passes, orientation EXIF, fin d'image.
//! Rien n'est alloué d'après le contenu : le décodeur n'est appelé que sur un
//! fichier dont la forme et le coût sont déjà connus.

use crate::{MAX_JPEG_SCANS, Refusal};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Probe {
    pub width: u32,
    pub height: u32,
    /// Facteurs d'échantillonnage (horizontal, vertical) de chaque composante.
    pub sampling: Vec<(u8, u8)>,
    pub progressive: bool,
    pub scans: usize,
    pub orientation: u8,
    /// Identifiant de chaque composante (même ordre que `sampling`).
    pub ids: Vec<u8>,
    /// Chaque passe : composantes, début de la bande spectrale, bit de
    /// raffinement (`Ah`), octets codés (bourrage et remises à zéro compris).
    pub passes: Vec<Pass>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pass {
    pub components: Vec<u8>,
    pub ss: u8,
    pub ah: u8,
    pub bytes: usize,
}

fn be16(b: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?])))
}

/// En-tête d'image lu dans SOF : largeur, hauteur, échantillonnage,
/// progressif, identifiants des composantes.
type Frame = (u32, u32, Vec<(u8, u8)>, bool, Vec<u8>);

const BAD: Refusal = Refusal::NotAnImage("the JPEG is malformed");
const CUT: Refusal = Refusal::NotAnImage("the JPEG is truncated");

pub fn probe(b: &[u8]) -> Result<Probe, Refusal> {
    if !b.starts_with(&[0xFF, 0xD8]) {
        return Err(BAD);
    }
    let mut pos = 2;
    let mut frame: Option<Frame> = None;
    let mut scans = 0usize;
    let mut orientation = 0u8;
    let mut passes: Vec<Pass> = Vec::new();
    loop {
        if pos >= b.len() {
            return Err(CUT);
        }
        if b[pos] != 0xFF {
            return Err(BAD);
        }
        while b.get(pos) == Some(&0xFF) {
            pos += 1;
        }
        let Some(&m) = b.get(pos) else {
            return Err(CUT);
        };
        pos += 1;
        match m {
            0xD9 => break,
            0xD0..=0xD7 | 0x01 => continue,
            0x00 | 0xD8 => return Err(BAD),
            _ => {}
        }
        let len = be16(b, pos).ok_or(CUT)?;
        if len < 2 {
            return Err(BAD);
        }
        let seg = b.get(pos + 2..pos + len).ok_or(CUT)?;
        match m {
            // Séquentiel (de base ou étendu) et progressif, codage de Huffman.
            0xC0..=0xC2 => {
                if frame.is_some() || seg.len() < 6 {
                    return Err(BAD);
                }
                if seg[0] != 8 {
                    return Err(Refusal::NotAnImage("only 8-bit JPEG images are read"));
                }
                let height = be16(seg, 1).ok_or(BAD)? as u32;
                let width = be16(seg, 3).ok_or(BAD)? as u32;
                let n = usize::from(seg[5]);
                if width == 0 || height == 0 {
                    return Err(BAD);
                }
                if n != 1 && n != 3 {
                    return Err(Refusal::NotAnImage(
                        "only grayscale and color (YCbCr) JPEG images are read",
                    ));
                }
                if seg.len() < 6 + 3 * n {
                    return Err(BAD);
                }
                let mut sampling = Vec::with_capacity(n);
                let mut ids = Vec::with_capacity(n);
                for i in 0..n {
                    let hv = seg[6 + 3 * i + 1];
                    let (h, v) = (hv >> 4, hv & 15);
                    if !(1..=4).contains(&h) || !(1..=4).contains(&v) {
                        return Err(BAD);
                    }
                    sampling.push((h, v));
                    ids.push(seg[6 + 3 * i]);
                }
                frame = Some((width, height, sampling, m == 0xC2, ids));
            }
            // Sans perte, hiérarchique, arithmétique : jamais produits par un
            // appareil photo ni un navigateur.
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                return Err(Refusal::NotAnImage(
                    "this JPEG coding is not read: use baseline or progressive",
                ));
            }
            0xE1 if orientation == 0 && seg.starts_with(b"Exif\0\0") => {
                orientation = crate::exif::orientation(&seg[6..]);
            }
            0xDA => {
                if frame.is_none() {
                    return Err(BAD);
                }
                scans += 1;
                if scans > MAX_JPEG_SCANS {
                    return Err(Refusal::NotAnImage("the JPEG has too many scans"));
                }
                // En-tête de passe : Ns, (Cs, Td/Ta) × Ns, Ss, Se, Ah/Al.
                let ns = usize::from(*seg.first().ok_or(BAD)?);
                if ns == 0 || seg.len() < 1 + 2 * ns + 3 {
                    return Err(BAD);
                }
                let components: Vec<u8> = (0..ns).map(|i| seg[1 + 2 * i]).collect();
                let (ss, ah) = (seg[1 + 2 * ns], seg[3 + 2 * ns] >> 4);
                pos += len;
                let start = pos;
                // Données codées : jusqu'au prochain marqueur qui n'est ni un
                // octet bourré (FF 00) ni une remise à zéro (FF D0 à D7).
                loop {
                    let Some(i) = b.get(pos..).and_then(|r| r.iter().position(|&x| x == 0xFF)) else {
                        return Err(CUT);
                    };
                    pos += i;
                    match b.get(pos + 1) {
                        None => return Err(CUT),
                        Some(0x00 | 0xD0..=0xD7) => pos += 2,
                        Some(0xFF) => pos += 1,
                        Some(_) => break,
                    }
                }
                passes.push(Pass {
                    components,
                    ss,
                    ah,
                    bytes: pos - start,
                });
                continue;
            }
            _ => {}
        }
        pos += len;
    }
    let (width, height, sampling, progressive, ids) = frame.ok_or(BAD)?;
    if scans == 0 {
        return Err(BAD);
    }
    Ok(Probe {
        width,
        height,
        sampling,
        progressive,
        scans,
        orientation: orientation.max(1),
        ids,
        passes,
    })
}

impl Probe {
    /// Blocs de 8 × 8 de la composante de rang `i`, sans le remplissage d'une
    /// passe entrelacée : le plus petit nombre qu'une passe doit coder.
    fn blocks(&self, i: usize) -> u64 {
        let hmax = u64::from(self.sampling.iter().map(|s| s.0).max().unwrap_or(1));
        let vmax = u64::from(self.sampling.iter().map(|s| s.1).max().unwrap_or(1));
        let (h, v) = self.sampling[i];
        let cw = (u64::from(self.width) * u64::from(h)).div_ceil(hmax);
        let ch = (u64::from(self.height) * u64::from(v)).div_ceil(vmax);
        cw.div_ceil(8) * ch.div_ceil(8)
    }

    /// La donnée codée couvre-t-elle l'image annoncée ? Chaque bloc coûte au
    /// moins un code : en séquentiel, un code DC et une fin de bloc (EOB),
    /// soit 2 bits au moins par bloc ; dans la passe DC d'un JPEG progressif,
    /// 1 bit au moins (un code de catégorie, ou le bit de raffinement). Une
    /// passe plus courte n'a pas pu être écrite par un encodeur : c'est un
    /// fichier tronqué ou dont l'en-tête ment (630 octets qui annoncent
    /// 7071 × 7071), que le décodeur compléterait de gris à grand coût
    /// (rapport n° 45). Chaque composante doit aussi recevoir sa passe DC
    /// (progressif) ou une passe (séquentiel). Les passes AC d'un JPEG
    /// progressif n'ont pas de plancher : une suite de blocs vides tient en
    /// quelques bits (EOBRUN).
    pub fn covers(&self) -> Result<(), Refusal> {
        let index = |id: u8| self.ids.iter().position(|&c| c == id).ok_or(BAD);
        let mut seen = vec![false; self.ids.len()];
        for p in &self.passes {
            let mut blocks = 0u64;
            for &id in &p.components {
                blocks += self.blocks(index(id)?);
            }
            // Bits au moins par bloc dans cette passe.
            let bits = match (self.progressive, p.ss) {
                (false, _) => 2,
                (true, 0) => 1,
                (true, _) => 0,
            };
            if (p.bytes as u64) * 8 < blocks * bits {
                return Err(CUT);
            }
            if bits > 0 && (!self.progressive || p.ah == 0) {
                for &id in &p.components {
                    seen[index(id)?] = true;
                }
            }
        }
        if seen.iter().any(|s| !s) {
            return Err(CUT);
        }
        Ok(())
    }

    /// Mémoire que le décodeur demande pour sortir l'image au facteur
    /// `idct` / 8 : plans des composantes, image entrelacée, et, pour un
    /// JPEG progressif, tous les coefficients de l'image entière.
    pub fn memory(&self, idct: u32) -> u64 {
        let hmax = u64::from(self.sampling.iter().map(|s| s.0).max().unwrap_or(1));
        let vmax = u64::from(self.sampling.iter().map(|s| s.1).max().unwrap_or(1));
        let mcus_x = u64::from(self.width).div_ceil(8 * hmax);
        let mcus_y = u64::from(self.height).div_ceil(8 * vmax);
        let k = u64::from(idct);
        let mut total = 0u64;
        for &(h, v) in &self.sampling {
            let blocks = mcus_x * u64::from(h) * mcus_y * u64::from(v);
            total += blocks * k * k;
            if self.progressive {
                total += blocks * 64 * 2;
            }
        }
        let out_w = (u64::from(self.width) * k).div_ceil(8);
        let out_h = (u64::from(self.height) * k).div_ceil(8);
        total + out_w * out_h * self.sampling.len() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(m: u8, body: &[u8]) -> Vec<u8> {
        let mut v = vec![0xFF, m];
        v.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
        v.extend_from_slice(body);
        v
    }

    fn jpeg(sof: u8, w: u16, h: u16, scans: usize, eoi: bool) -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8];
        let mut f = vec![8];
        f.extend_from_slice(&h.to_be_bytes());
        f.extend_from_slice(&w.to_be_bytes());
        f.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
        v.extend(seg(sof, &f));
        for _ in 0..scans {
            v.extend(seg(0xDA, &[1, 1, 0, 0, 63, 0]));
            v.extend_from_slice(&[0x12, 0xFF, 0x00, 0x34, 0xFF, 0xD0, 0x56]);
        }
        if eoi {
            v.extend_from_slice(&[0xFF, 0xD9]);
        }
        v
    }

    #[test]
    fn reads_the_frame_and_counts_scans() {
        let p = probe(&jpeg(0xC2, 4000, 3000, 10, true)).unwrap();
        assert_eq!((p.width, p.height, p.scans, p.progressive), (4000, 3000, 10, true));
        assert_eq!(p.sampling, vec![(2, 2), (1, 1), (1, 1)]);
        assert_eq!(p.orientation, 1);
    }

    #[test]
    fn refuses_truncated_odd_and_costly_files() {
        assert_eq!(probe(&jpeg(0xC0, 10, 10, 1, false)), Err(CUT));
        assert!(probe(&jpeg(0xC3, 10, 10, 1, true)).is_err());
        assert!(probe(&jpeg(0xC9, 10, 10, 1, true)).is_err());
        assert!(probe(&jpeg(0xC0, 0, 10, 1, true)).is_err());
        assert!(probe(&jpeg(0xC2, 10, 10, MAX_JPEG_SCANS + 1, true)).is_err());
        assert!(probe(&jpeg(0xC2, 10, 10, MAX_JPEG_SCANS, true)).is_ok());
        assert!(probe(b"\xFF\xD8").is_err());
        assert!(probe(b"\xFF\xD8\xFF\xD9").is_err());
        let mut no_frame = vec![0xFF, 0xD8];
        no_frame.extend(seg(0xDA, &[1, 1, 0, 0, 63, 0]));
        no_frame.extend_from_slice(&[0xFF, 0xD9]);
        assert!(probe(&no_frame).is_err());
    }

    #[test]
    fn progressive_coefficients_count_in_the_memory() {
        let base = probe(&jpeg(0xC0, 4000, 3000, 1, true)).unwrap();
        let prog = probe(&jpeg(0xC2, 4000, 3000, 1, true)).unwrap();
        // Au quart : de l'ordre de 1000 × 750 × 1,5 octets de plans, plus la
        // sortie en RVB.
        assert!(base.memory(2) < 6 << 20, "{}", base.memory(2));
        // Les coefficients de l'image entière : 2 octets par coefficient.
        assert!(prog.memory(2) > 30 << 20, "{}", prog.memory(2));
    }
}

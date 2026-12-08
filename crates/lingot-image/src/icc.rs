//! Profil de couleur ICC d'une image reçue : validé, puis reconstruit avec
//! ses seules balises colorimétriques (rapport n° 45).
//!
//! Un profil peut porter du texte libre (`desc`, `cprt`), le fabricant, le
//! modèle et parfois le numéro de série d'un écran (`dmnd`, `dmdd`, `mmod`,
//! champs de l'en-tête), des balises privées, ou n'importe quels octets.
//! Recopié tel quel, il traverserait la réduction. Seul un profil « matrice
//! et courbes » (celui des photos : sRGB, Display P3, Adobe RGB, gris
//! gamma) est gardé, reconstruit avec les primaires (`rXYZ`, `gXYZ`,
//! `bXYZ`), le blanc (`wtpt`), l'adaptation (`chad`) et les courbes de
//! tonalité (`rTRC`, `gTRC`, `bTRC`, `kTRC`), une description fixe et un
//! en-tête dont tout champ libre est remis à zéro. Les couleurs restent
//! justes ; rien d'autre ne passe. Un profil illisible, ou qui ne se décrit
//! que par des tables (`A2B0`...), est retiré : l'image est alors lue comme
//! sRGB, ce que fait aussi un navigateur sans profil.

/// Points d'une courbe `curv`, au plus (4 096 : 8 Kio ; un profil courant
/// en a 1, 256 ou 1 024).
const MAX_CURVE_POINTS: usize = 4096;
/// Balises lues dans la table, au plus.
const MAX_TAGS: usize = 100;

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// La donnée d'une balise, son type validé, coupée à sa longueur exacte.
fn tag<'a>(p: &'a [u8], table: &[(u32, usize, usize)], sig: &[u8; 4]) -> Option<&'a [u8]> {
    let sig = u32::from_be_bytes(*sig);
    let &(_, off, len) = table.iter().find(|t| t.0 == sig)?;
    let d = p.get(off..off.checked_add(len)?)?;
    if d.len() < 8 || d[4..8] != [0; 4] {
        return None;
    }
    let exact = match &d[0..4] {
        b"XYZ " => 20,
        b"sf32" => 44,
        b"curv" => {
            let n = be32(d, 8)? as usize;
            if n > MAX_CURVE_POINTS {
                return None;
            }
            12 + 2 * n
        }
        b"para" => {
            let params = match u16::from_be_bytes([*d.get(8)?, *d.get(9)?]) {
                0 => 1,
                1 => 3,
                2 => 4,
                3 => 5,
                4 => 7,
                _ => return None,
            };
            12 + 4 * params
        }
        _ => return None,
    };
    d.get(..exact)
}

/// Le profil reconstruit, ou `None` : profil illisible, d'un autre espace
/// que RVB ou gris, ou sans les balises d'un profil matrice et courbes.
pub fn clean(p: &[u8]) -> Option<Vec<u8>> {
    let size = be32(p, 0)? as usize;
    if size < 132 || size > p.len() || &p[36..40] != b"acsp" || &p[20..24] != b"XYZ " {
        return None;
    }
    let p = &p[..size];
    if !matches!(&p[12..16], b"mntr" | b"scnr" | b"spac") {
        return None;
    }
    let v4 = match p[8] {
        2 => false,
        4 => true,
        _ => return None,
    };
    let count = be32(p, 128)? as usize;
    if count > MAX_TAGS {
        return None;
    }
    let mut table = Vec::with_capacity(count);
    for i in 0..count {
        let at = 132 + 12 * i;
        table.push((be32(p, at)?, be32(p, at + 4)? as usize, be32(p, at + 8)? as usize));
    }
    let need: &[(&[u8; 4], bool)] = match &p[16..20] {
        b"RGB " => &[
            (b"rXYZ", true),
            (b"gXYZ", true),
            (b"bXYZ", true),
            (b"rTRC", false),
            (b"gTRC", false),
            (b"bTRC", false),
            (b"wtpt", true),
        ],
        b"GRAY" => &[(b"kTRC", false), (b"wtpt", true)],
        _ => return None,
    };
    let mut tags: Vec<([u8; 4], &[u8])> = Vec::new();
    for &(sig, xyz) in need {
        let d = tag(p, &table, sig)?;
        // Un XYZ est un XYZ, une courbe est `curv` ou `para`.
        if xyz != (&d[0..4] == b"XYZ ") {
            return None;
        }
        tags.push((*sig, d));
    }
    if let Some(d) = tag(p, &table, b"chad").filter(|d| &d[0..4] == b"sf32") {
        tags.push((*b"chad", d));
    }
    let desc = description(v4);
    tags.push((*b"desc", &desc));
    Some(write(&p[16..20], v4, &tags))
}

/// Description fixe : `mluc` (v4) ou `desc` (v2), « Lingot ».
fn description(v4: bool) -> Vec<u8> {
    let text = b"Lingot";
    let mut d = Vec::new();
    if v4 {
        d.extend_from_slice(b"mluc\0\0\0\0");
        d.extend_from_slice(&1u32.to_be_bytes());
        d.extend_from_slice(&12u32.to_be_bytes());
        d.extend_from_slice(b"enUS");
        d.extend_from_slice(&((2 * text.len()) as u32).to_be_bytes());
        d.extend_from_slice(&28u32.to_be_bytes());
        for &c in text {
            d.extend_from_slice(&[0, c]);
        }
    } else {
        d.extend_from_slice(b"desc\0\0\0\0");
        d.extend_from_slice(&((text.len() + 1) as u32).to_be_bytes());
        d.extend_from_slice(text);
        d.push(0);
        // Unicode (langue, longueur), ScriptCode (code, longueur, 67 octets).
        d.extend_from_slice(&[0; 8]);
        d.extend_from_slice(&[0; 3]);
        d.extend_from_slice(&[0; 67]);
    }
    d
}

fn write(space: &[u8], v4: bool, tags: &[([u8; 4], &[u8])]) -> Vec<u8> {
    let mut out = vec![0u8; 128];
    out[8..12].copy_from_slice(if v4 { &[4, 0x30, 0, 0] } else { &[2, 0x10, 0, 0] });
    out[12..16].copy_from_slice(b"mntr");
    out[16..20].copy_from_slice(space);
    out[20..24].copy_from_slice(b"XYZ ");
    out[36..40].copy_from_slice(b"acsp");
    // Illuminant D50 de la connexion des profils.
    out[68..72].copy_from_slice(&0x0000_F6D6u32.to_be_bytes());
    out[72..76].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    out[76..80].copy_from_slice(&0x0000_D32Du32.to_be_bytes());
    out.extend_from_slice(&(tags.len() as u32).to_be_bytes());
    let table_at = out.len();
    out.resize(table_at + 12 * tags.len(), 0);
    // Données à la suite, alignées sur 4 octets ; une donnée identique (les
    // trois courbes d'un profil sRGB) n'est écrite qu'une fois.
    let mut placed: Vec<(&[u8], usize)> = Vec::new();
    for (i, (sig, data)) in tags.iter().enumerate() {
        let off = match placed.iter().find(|p| p.0 == *data) {
            Some(p) => p.1,
            None => {
                while !out.len().is_multiple_of(4) {
                    out.push(0);
                }
                let off = out.len();
                out.extend_from_slice(data);
                placed.push((data, off));
                off
            }
        };
        let e = table_at + 12 * i;
        out[e..e + 4].copy_from_slice(sig);
        out[e + 4..e + 8].copy_from_slice(&(off as u32).to_be_bytes());
        out[e + 8..e + 12].copy_from_slice(&(data.len() as u32).to_be_bytes());
    }
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
    let size = out.len() as u32;
    out[0..4].copy_from_slice(&size.to_be_bytes());
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn xyz(x: u32, y: u32, z: u32) -> Vec<u8> {
        let mut d = b"XYZ \0\0\0\0".to_vec();
        for v in [x, y, z] {
            d.extend_from_slice(&v.to_be_bytes());
        }
        d
    }

    fn text(t: &str) -> Vec<u8> {
        let mut d = b"text\0\0\0\0".to_vec();
        d.extend_from_slice(t.as_bytes());
        d.push(0);
        d
    }

    /// Un profil RVB matrice et courbes, avec ce qu'un profil d'écran
    /// calibré porte de personnel : description, copyright, modèle et
    /// numéro de série, fabricant et modèle dans l'en-tête.
    pub(crate) fn display_profile(v4: bool) -> Vec<u8> {
        let gamma = b"curv\0\0\0\0\0\0\0\x01\x02\x33".to_vec();
        let mut para = b"para\0\0\0\0\0\x03\0\0".to_vec();
        for v in [0x0002_6666u32, 0xF2A7, 0x0D59, 0x13D0, 0x0A3D] {
            para.extend_from_slice(&v.to_be_bytes());
        }
        let trc = if v4 { para } else { gamma };
        let tags: Vec<(&[u8; 4], Vec<u8>)> = vec![
            (b"desc", text("Ecran de Marie, calibre le 3 mai")),
            (b"cprt", text("SECRET-COPYRIGHT")),
            (b"dmnd", text("SECRET-MAKER")),
            (b"dmdd", text("SECRET-SERIAL-XK42")),
            (b"rXYZ", xyz(0xA0, 0x51, 0x02)),
            (b"gXYZ", xyz(0x5A, 0x9D, 0x12)),
            (b"bXYZ", xyz(0x2A, 0x10, 0xB7)),
            (b"wtpt", xyz(0xF6D6, 0x10000, 0xD32D)),
            (b"rTRC", trc.clone()),
            (b"gTRC", trc.clone()),
            (b"bTRC", trc),
        ];
        let mut p = vec![0u8; 128];
        p[4..8].copy_from_slice(b"appl");
        p[8] = if v4 { 4 } else { 2 };
        p[12..16].copy_from_slice(b"mntr");
        p[16..20].copy_from_slice(b"RGB ");
        p[20..24].copy_from_slice(b"XYZ ");
        p[36..40].copy_from_slice(b"acsp");
        p[48..52].copy_from_slice(b"SECR");
        p[52..56].copy_from_slice(b"MDL7");
        p.extend_from_slice(&(tags.len() as u32).to_be_bytes());
        let mut data = Vec::new();
        let base = 132 + 12 * tags.len();
        for (sig, d) in &tags {
            p.extend_from_slice(*sig);
            p.extend_from_slice(&((base + data.len()) as u32).to_be_bytes());
            p.extend_from_slice(&(d.len() as u32).to_be_bytes());
            data.extend_from_slice(d);
            while data.len() % 4 != 0 {
                data.push(0);
            }
        }
        p.extend_from_slice(&data);
        let n = p.len() as u32;
        p[0..4].copy_from_slice(&n.to_be_bytes());
        p
    }

    fn contains(hay: &[u8], needle: &[u8]) -> bool {
        hay.windows(needle.len()).any(|w| w == needle)
    }

    #[test]
    fn only_the_colour_tags_are_kept() {
        for v4 in [false, true] {
            let src = display_profile(v4);
            let out = clean(&src).expect("a matrix profile is kept");
            for secret in [
                &b"Marie"[..],
                b"SECRET",
                b"XK42",
                b"appl",
                b"SECR",
                b"MDL7",
                b"dmdd",
                b"cprt",
            ] {
                assert!(!contains(&out, secret), "{v4}: {}", String::from_utf8_lossy(secret));
            }
            // Les primaires et les courbes sont celles d'origine.
            for sig in [b"rXYZ", b"gXYZ", b"bXYZ", b"wtpt", b"rTRC"] {
                let table: Vec<(u32, usize, usize)> = (0..be32(&src, 128).unwrap() as usize)
                    .map(|i| {
                        let at = 132 + 12 * i;
                        (
                            be32(&src, at).unwrap(),
                            be32(&src, at + 4).unwrap() as usize,
                            be32(&src, at + 8).unwrap() as usize,
                        )
                    })
                    .collect();
                assert!(contains(&out, tag(&src, &table, sig).unwrap()));
            }
            // Le profil reconstruit est lui-même valide, et stable.
            assert_eq!(clean(&out).as_deref(), Some(out.as_slice()));
            assert!(out.len() < 512, "{}", out.len());
        }
    }

    #[test]
    fn anything_else_is_dropped() {
        assert_eq!(clean(b"<html><script>alert(1)</script></html>"), None);
        let good = display_profile(false);
        // Signature, espace de connexion, taille, version.
        for (at, v) in [(36, b'x'), (20, b'L'), (16, b'C'), (8, 5)] {
            let mut p = good.clone();
            p[at] = v;
            assert_eq!(clean(&p), None, "byte {at}");
        }
        let mut long = good.clone();
        long[0..4].copy_from_slice(&((good.len() + 1) as u32).to_be_bytes());
        assert_eq!(clean(&long), None);
        // Une charge ajoutée après la taille déclarée ne passe pas.
        let mut tail = good.clone();
        tail.extend_from_slice(b"SECRET-ICC-PAYLOAD");
        let out = clean(&tail).unwrap();
        assert!(!contains(&out, b"SECRET"));
        // Une courbe démesurée, une balise hors du profil : retiré.
        let mut far = good.clone();
        let rxyz = (0..11).find(|i| &far[132 + 12 * i..136 + 12 * i] == b"rXYZ").unwrap();
        far[136 + 12 * rxyz..140 + 12 * rxyz].copy_from_slice(&0xFFFF_0000u32.to_be_bytes());
        assert_eq!(clean(&far), None);
        assert_eq!(clean(&good[..200]), None);
    }
}

//! Lecture de la seule orientation dans un bloc EXIF (TIFF). Le reste du
//! bloc, position GPS comprise, n'est jamais lu ni recopié : l'image
//! réencodée n'en porte rien.

/// Orientation EXIF (étiquette 0x0112 du premier répertoire), de 1 à 8 ;
/// 1 (aucune transformation) si le bloc est absent, mal formé ou hors bornes.
/// `tiff` commence à l'en-tête TIFF (`II*\0` ou `MM\0*`).
pub fn orientation(tiff: &[u8]) -> u8 {
    read(tiff).filter(|o| (1..=8).contains(o)).unwrap_or(1)
}

fn read(t: &[u8]) -> Option<u8> {
    let little = match t.get(0..4)? {
        [b'I', b'I', 42, 0] => true,
        [b'M', b'M', 0, 42] => false,
        _ => return None,
    };
    let u16_at = |at: usize| -> Option<u16> {
        let b = t.get(at..at.checked_add(2)?)?;
        Some(if little {
            u16::from_le_bytes([b[0], b[1]])
        } else {
            u16::from_be_bytes([b[0], b[1]])
        })
    };
    let u32_at = |at: usize| -> Option<u32> {
        let b = t.get(at..at.checked_add(4)?)?;
        Some(if little {
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        } else {
            u32::from_be_bytes([b[0], b[1], b[2], b[3]])
        })
    };
    let ifd = usize::try_from(u32_at(4)?).ok()?;
    let count = usize::from(u16_at(ifd)?);
    // Un répertoire tient dans le bloc : 12 octets par entrée.
    for i in 0..count.min(512) {
        let e = ifd.checked_add(2)?.checked_add(i * 12)?;
        if u16_at(e)? != 0x0112 {
            continue;
        }
        // Type SHORT (3), une valeur, rangée dans le champ de valeur.
        if u16_at(e + 2)? != 3 || u32_at(e + 4)? != 1 {
            return None;
        }
        return u8::try_from(u16_at(e + 8)?).ok();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(little: bool, entries: &[(u16, u16, u32, u16)]) -> Vec<u8> {
        let mut t = Vec::new();
        let w16 = |t: &mut Vec<u8>, v: u16| {
            if little {
                t.extend_from_slice(&v.to_le_bytes())
            } else {
                t.extend_from_slice(&v.to_be_bytes())
            }
        };
        let w32 = |t: &mut Vec<u8>, v: u32| {
            if little {
                t.extend_from_slice(&v.to_le_bytes())
            } else {
                t.extend_from_slice(&v.to_be_bytes())
            }
        };
        t.extend_from_slice(if little { b"II" } else { b"MM" });
        w16(&mut t, 42);
        w32(&mut t, 8);
        w16(&mut t, entries.len() as u16);
        for &(tag, ty, n, v) in entries {
            w16(&mut t, tag);
            w16(&mut t, ty);
            w32(&mut t, n);
            w16(&mut t, v);
            w16(&mut t, 0);
        }
        w32(&mut t, 0);
        t
    }

    #[test]
    fn reads_the_orientation_in_both_byte_orders() {
        for little in [true, false] {
            let t = block(little, &[(0x010F, 2, 4, 0), (0x0112, 3, 1, 6)]);
            assert_eq!(orientation(&t), 6);
        }
    }

    #[test]
    fn anything_else_is_no_rotation() {
        assert_eq!(orientation(b""), 1);
        assert_eq!(orientation(b"II*\0\xff\xff\xff\xff"), 1);
        assert_eq!(orientation(&block(true, &[(0x0112, 3, 1, 9)])), 1);
        assert_eq!(orientation(&block(true, &[(0x0112, 4, 1, 6)])), 1);
        assert_eq!(orientation(&block(true, &[(0x0112, 3, 2, 6)])), 1);
        assert_eq!(orientation(&block(true, &[(0x8825, 4, 1, 100)])), 1);
        let mut cut = block(false, &[(0x0112, 3, 1, 8)]);
        cut.truncate(14);
        assert_eq!(orientation(&cut), 1);
    }
}

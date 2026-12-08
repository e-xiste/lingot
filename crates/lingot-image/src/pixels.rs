//! Pixels décodés : réduction par moyenne de surface et orientation.

/// Image décodée, 8 bits par canal : 1 (gris), 2 (gris et alpha), 3 (RVB)
/// ou 4 (RVBA) canaux, lignes contiguës.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub channels: u8,
    pub data: Vec<u8>,
}

impl Pixels {
    fn alpha(&self) -> Option<usize> {
        match self.channels {
            2 => Some(1),
            4 => Some(3),
            _ => None,
        }
    }

    /// Vrai si un pixel au moins n'est pas entièrement opaque.
    pub fn translucent(&self) -> bool {
        let Some(a) = self.alpha() else {
            return false;
        };
        let c = usize::from(self.channels);
        self.data.chunks_exact(c).any(|p| p[a] != 255)
    }

    /// Retire le canal alpha (image opaque).
    pub fn drop_alpha(self) -> Pixels {
        let Some(a) = self.alpha() else {
            return self;
        };
        let c = usize::from(self.channels);
        let mut data = Vec::with_capacity(self.data.len() / c * a);
        for p in self.data.chunks_exact(c) {
            data.extend_from_slice(&p[..a]);
        }
        Pixels {
            width: self.width,
            height: self.height,
            channels: self.channels - 1,
            data,
        }
    }
}

/// Dimensions qui tiennent dans un carré de `side` px, proportions gardées,
/// jamais agrandies.
pub fn fit(width: u32, height: u32, side: u32) -> (u32, u32) {
    if width <= side && height <= side {
        return (width, height);
    }
    let scale = |other: u32, long: u32| -> u32 {
        let v = (u64::from(other) * u64::from(side) + u64::from(long) / 2) / u64::from(long);
        (v as u32).clamp(1, side)
    };
    if width >= height {
        (side, scale(height, width))
    } else {
        (scale(width, height), side)
    }
}

/// Part de chaque pixel source dans un pixel cible, sur un axe : pour chaque
/// pixel cible, le premier pixel source et les poids (de somme 1).
fn spans(src: u32, dst: u32) -> Vec<(usize, Vec<f32>)> {
    let ratio = f64::from(src) / f64::from(dst);
    (0..dst)
        .map(|i| {
            let a = f64::from(i) * ratio;
            let b = (f64::from(i + 1) * ratio).min(f64::from(src));
            let first = (a.floor() as usize).min(src as usize - 1);
            let last = ((b.ceil() as usize).max(first + 1)).min(src as usize);
            let mut w: Vec<f32> = (first..last)
                .map(|p| {
                    let lo = a.max(p as f64);
                    let hi = b.min(p as f64 + 1.0);
                    (hi - lo).max(0.0) as f32
                })
                .collect();
            let sum: f32 = w.iter().sum();
            if sum > 0.0 {
                w.iter_mut().for_each(|x| *x /= sum);
            } else {
                w = vec![1.0];
            }
            (first, w)
        })
        .collect()
}

/// Réduit (ou, d'un pixel ou deux, agrandit) l'image à `width` × `height`
/// par moyenne des surfaces couvertes. Avec un canal alpha, les couleurs sont
/// pondérées par l'opacité : un pixel transparent ne teinte pas ses voisins.
/// Mémoire : l'image cible et deux lignes.
pub fn resize(src: &Pixels, width: u32, height: u32) -> Pixels {
    let c = usize::from(src.channels);
    let alpha = src.alpha();
    let (sw, tw) = (src.width as usize, width as usize);
    let xs = spans(src.width, width);
    let ys = spans(src.height, height);
    let mut out = vec![0u8; tw * height as usize * c];
    // Ligne source réduite en largeur (couleurs prémultipliées par l'alpha).
    let mut row = vec![0f32; tw * c];
    let mut row_of = usize::MAX;
    let mut acc = vec![0f32; tw * c];
    let line = |y: usize, row: &mut [f32]| {
        let s = &src.data[y * sw * c..(y + 1) * sw * c];
        for (x, (first, w)) in xs.iter().enumerate() {
            let o = &mut row[x * c..(x + 1) * c];
            o.iter_mut().for_each(|v| *v = 0.0);
            let s = &s[first * c..(first + w.len()) * c];
            match alpha {
                None => {
                    for (p, wk) in s.chunks_exact(c).zip(w) {
                        for (o, &v) in o.iter_mut().zip(p) {
                            *o += wk * f32::from(v);
                        }
                    }
                }
                Some(a) => {
                    for (p, wk) in s.chunks_exact(c).zip(w) {
                        let op = wk * f32::from(p[a]) / 255.0;
                        for (ch, (o, &v)) in o.iter_mut().zip(p).enumerate() {
                            *o += f32::from(v) * if ch == a { *wk } else { op };
                        }
                    }
                }
            }
        }
    };
    for (y, (first, w)) in ys.iter().enumerate() {
        acc.iter_mut().for_each(|v| *v = 0.0);
        for (k, wk) in w.iter().enumerate() {
            if row_of != first + k {
                line(first + k, &mut row);
                row_of = first + k;
            }
            for (a, r) in acc.iter_mut().zip(&row) {
                *a += wk * r;
            }
        }
        let o = &mut out[y * tw * c..(y + 1) * tw * c];
        // Arrondi au plus proche ; `as u8` sature à 0 et 255.
        let byte = |v: f32| (v + 0.5) as u8;
        match alpha {
            None => {
                for (o, &v) in o.iter_mut().zip(&acc) {
                    *o = byte(v);
                }
            }
            Some(a) => {
                for (o, px) in o.chunks_exact_mut(c).zip(acc.chunks_exact(c)) {
                    let op = px[a] / 255.0;
                    for (ch, (o, &v)) in o.iter_mut().zip(px).enumerate() {
                        *o = byte(if ch == a {
                            v
                        } else if op > 0.0 {
                            v / op
                        } else {
                            0.0
                        });
                    }
                }
            }
        }
    }
    Pixels {
        width,
        height,
        channels: src.channels,
        data: out,
    }
}

/// Applique l'orientation EXIF (1 à 8) : l'image rendue est droite et ne
/// dépend plus d'une étiquette que le navigateur lirait ou non.
pub fn orient(src: Pixels, orientation: u8) -> Pixels {
    if !(2..=8).contains(&orientation) {
        return src;
    }
    let (w, h) = (src.width as usize, src.height as usize);
    let c = usize::from(src.channels);
    let swap = orientation >= 5;
    let (ow, oh) = if swap { (h, w) } else { (w, h) };
    let mut out = vec![0u8; src.data.len()];
    for y in 0..oh {
        for x in 0..ow {
            let (sx, sy) = match orientation {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            let s = (sy * w + sx) * c;
            let d = (y * ow + x) * c;
            out[d..d + c].copy_from_slice(&src.data[s..s + c]);
        }
    }
    Pixels {
        width: ow as u32,
        height: oh as u32,
        channels: src.channels,
        data: out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(w: u32, h: u32, f: impl Fn(u32, u32) -> u8) -> Pixels {
        let mut data = Vec::new();
        for y in 0..h {
            for x in 0..w {
                data.push(f(x, y));
            }
        }
        Pixels {
            width: w,
            height: h,
            channels: 1,
            data,
        }
    }

    #[test]
    fn fit_keeps_proportions_and_never_enlarges() {
        assert_eq!(fit(4000, 3000, 1600), (1600, 1200));
        assert_eq!(fit(3000, 4000, 1600), (1200, 1600));
        assert_eq!(fit(800, 600, 1600), (800, 600));
        assert_eq!(fit(1600, 1600, 1600), (1600, 1600));
        assert_eq!(fit(20000, 1, 256), (256, 1));
        assert_eq!(fit(1, 20000, 256), (1, 256));
    }

    #[test]
    fn halving_averages_each_square() {
        let src = gray(4, 2, |x, _| if x < 2 { 0 } else { 200 });
        let out = resize(&src, 2, 1);
        assert_eq!(out.data, vec![0, 200]);
        let src = gray(3, 1, |x, _| [0, 90, 180][x as usize]);
        // 3 → 2 : chaque cible couvre un pixel et demi.
        assert_eq!(resize(&src, 2, 1).data, vec![30, 150]);
    }

    #[test]
    fn transparent_pixels_do_not_darken_their_neighbours() {
        let src = Pixels {
            width: 2,
            height: 1,
            channels: 4,
            data: vec![255, 0, 0, 255, 0, 0, 0, 0],
        };
        let out = resize(&src, 1, 1);
        assert_eq!(out.data, vec![255, 0, 0, 128]);
        assert!(out.translucent());
        assert_eq!(out.drop_alpha().data, vec![255, 0, 0]);
    }

    #[test]
    fn orientations_put_the_top_left_pixel_where_exif_says() {
        // 3 × 2, la valeur dit la position : 10 * y + x.
        let src = gray(3, 2, |x, y| (10 * y + x) as u8);
        let cases: [(u8, (u32, u32), [u8; 6]); 8] = [
            (1, (3, 2), [0, 1, 2, 10, 11, 12]),
            (2, (3, 2), [2, 1, 0, 12, 11, 10]),
            (3, (3, 2), [12, 11, 10, 2, 1, 0]),
            (4, (3, 2), [10, 11, 12, 0, 1, 2]),
            (5, (2, 3), [0, 10, 1, 11, 2, 12]),
            (6, (2, 3), [10, 0, 11, 1, 12, 2]),
            (7, (2, 3), [12, 2, 11, 1, 10, 0]),
            (8, (2, 3), [2, 12, 1, 11, 0, 10]),
        ];
        for (o, dims, data) in cases {
            let out = orient(src.clone(), o);
            assert_eq!((out.width, out.height), dims, "orientation {o}");
            assert_eq!(out.data, data, "orientation {o}");
        }
    }
}

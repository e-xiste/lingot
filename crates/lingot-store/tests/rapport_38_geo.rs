//! Rapport 38 (8 décembre 2026) : couverture de l'index géographique.
//!
//! Tout point (coordonnées `decimal(6)`) dont la distance arrondie au centre
//! est au plus le rayon doit tomber dans un intervalle de la couverture du
//! disque (`circle_boxes` puis `cover`) ; tout point d'un rectangle dans la
//! couverture du rectangle. Centres aux pôles, près des pôles, sur et près de
//! l'antiméridien, à l'équateur ; rayons de 0 m à 1 000 km ; points tirés au
//! hasard autour du centre et sur le bord du disque.

use lingot_store::geo::{circle_boxes, cover, distance_m, grid_lat, grid_lon, morton, rect_boxes};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn snap(x: f64) -> i64 {
    (x * 1e6).round() as i64
}

fn covered(ranges: &[(u64, u64)], lat: i64, lon: i64) -> bool {
    let m = morton(grid_lat(lat, 6).unwrap(), grid_lon(lon, 6).unwrap());
    ranges.iter().any(|&(a, b)| a <= m && m <= b)
}

fn wrap(lon: f64) -> f64 {
    let mut l = lon;
    while l > 180.0 {
        l -= 360.0;
    }
    while l < -180.0 {
        l += 360.0;
    }
    l
}

#[test]
fn every_point_within_the_radius_falls_in_the_cover() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let centres = [
        (0.0, 0.0),
        (90.0, 0.0),
        (-90.0, 123.0),
        (89.999, 45.0),
        (-89.95, -170.0),
        (0.0, 180.0),
        (0.0, -180.0),
        (45.0, 179.999),
        (-60.0, -179.9),
        (80.0, 10.0),
        (85.0, 179.0),
        (48.85, 2.35),
    ];
    let radii = [0u64, 1, 37, 100, 999, 5_000, 50_000, 333_333, 1_000_000];
    let mut checked = 0u64;
    for &(clat, clon) in &centres {
        let (cl, co) = (snap(clat) as f64 / 1e6, snap(clon) as f64 / 1e6);
        for &r in &radii {
            let ranges = cover(&circle_boxes(cl, co, r));
            let dd = (r as f64 + 10.0) / 6_371_000.0 * 180.0 / std::f64::consts::PI;
            for k in 0..4000 {
                // Moitié au hasard autour du centre, moitié près du bord.
                let (lat, lon) = if k % 2 == 0 {
                    let lat = (cl + (rng.unit() * 2.0 - 1.0) * dd * 1.2).clamp(-90.0, 90.0);
                    let span = if lat.abs() > 60.0 { 180.0 } else { (dd * 3.0).min(180.0) };
                    (lat, wrap(co + (rng.unit() * 2.0 - 1.0) * span))
                } else {
                    // Destination à la distance r ± 2 m, cap au hasard.
                    let d = (r as f64 + (rng.unit() * 4.0 - 2.0)).max(0.0) / 6_371_000.0;
                    let b = rng.unit() * 2.0 * std::f64::consts::PI;
                    let (p1, l1) = (cl.to_radians(), co.to_radians());
                    let p2 = (p1.sin() * d.cos() + p1.cos() * d.sin() * b.cos())
                        .clamp(-1.0, 1.0)
                        .asin();
                    let l2 = l1 + (b.sin() * d.sin() * p1.cos()).atan2(d.cos() - p1.sin() * p2.sin());
                    (p2.to_degrees().clamp(-90.0, 90.0), wrap(l2.to_degrees()))
                };
                let (la, lo) = (snap(lat), snap(lon));
                let dist = distance_m(cl, co, la as f64 / 1e6, lo as f64 / 1e6);
                if dist <= r {
                    checked += 1;
                    assert!(
                        covered(&ranges, la, lo),
                        "centre ({cl}, {co}) r {r} m: point ({la}, {lo}) at {dist} m not covered"
                    );
                }
            }
        }
    }
    assert!(checked > 10_000, "{checked}");
}

#[test]
fn every_point_of_a_rectangle_falls_in_the_cover() {
    let mut rng = Rng(42);
    let rects = [
        (-90.0, -180.0, 90.0, 180.0),
        (10.0, 170.0, 20.0, -170.0),
        (89.0, 179.999999, 90.0, -179.999999),
        (-1.0, -1.0, 1.0, 1.0),
        (0.0, 180.0, 0.0, -180.0),
        (-90.0, 0.0, -89.999999, 0.000001),
    ];
    for &(s, w, n, e) in &rects {
        let (s6, w6, n6, e6) = (snap(s), snap(w), snap(n), snap(e));
        let ranges = cover(&rect_boxes((s6, 6), (w6, 6), (n6, 6), (e6, 6)));
        for _ in 0..20_000 {
            let la = s6 + (rng.next() % ((n6 - s6) as u64 + 1)) as i64;
            let lo = if w6 <= e6 {
                w6 + (rng.next() % ((e6 - w6) as u64 + 1)) as i64
            } else if rng.next().is_multiple_of(2) {
                w6 + (rng.next() % ((180_000_000 - w6) as u64 + 1)) as i64
            } else {
                -180_000_000 + (rng.next() % ((e6 + 180_000_000) as u64 + 1)) as i64
            };
            assert!(covered(&ranges, la, lo), "rect {s},{w},{n},{e}: ({la}, {lo})");
        }
    }
}

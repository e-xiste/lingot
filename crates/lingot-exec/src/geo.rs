//! Exécution d'une recherche géographique : zone demandée, validée, puis
//! lue par l'index de cellules (`lingot_store::geo`) et filtrée exactement.
//!
//! - `within(x.lat, x.lon, lat, lon, km)` : distance orthodromique arrondie
//!   au mètre, au plus `km` kilomètres (exactement : `distance ≤ ⌊km × 1000⌋`
//!   mètres). Trié par distance, la zone est lue par disques de rayon
//!   croissant (1/256 du rayon, au moins 100 m, puis doublé, quadruplé tant
//!   que rien n'est trouvé) : la première page ne lit que le voisinage du
//!   centre.
//! - `inside(x.lat, x.lon, south, west, north, east)` : comparaisons exactes
//!   des décimaux ; `west > east` passe l'antiméridien.
//!
//! Un argument nul : aucune ligne. Latitude hors de [−90, 90], longitude hors
//! de [−180, 180], rayon nul, négatif ou de plus de 1 000 km, `south > north`
//! : `invalid_param`.

use crate::eval::{Exec, ExecError};
use lingot_check::ir::GeoShape;
use lingot_store::geo::{self, GridBox, RADIUS_MAX_KM};
use lingot_store::value::pow10;
use lingot_store::{Reader, prefix_end};
use std::ops::Bound;

/// Une zone demandée, validée.
pub(crate) enum Area {
    /// Centre en degrés, rayon en mètres (distance arrondie comprise).
    Circle { lat: f64, lon: f64, r_m: u64 },
    /// Bornes exactes `(valeur rangée, échelle)`.
    Rect {
        south: (i64, u8),
        west: (i64, u8),
        north: (i64, u8),
        east: (i64, u8),
    },
}

fn invalid() -> ExecError {
    ExecError::Failed("invalid_param".into())
}

impl Area {
    /// La zone des arguments `vals` (`(valeur rangée, échelle)`, dans l'ordre
    /// de l'appel), ou `invalid_param`.
    pub(crate) fn new(shape: GeoShape, vals: &[(i64, u8)]) -> Result<Area, ExecError> {
        let lat_ok = |v: (i64, u8)| geo::in_bounds(v.0, v.1, 90);
        let lon_ok = |v: (i64, u8)| geo::in_bounds(v.0, v.1, 180);
        match (shape, vals) {
            (GeoShape::Within, &[lat, lon, km]) => {
                if !lat_ok(lat) || !lon_ok(lon) {
                    return Err(invalid());
                }
                if geo::cmp_dec(km.0, km.1, 0, 0).is_le() || geo::cmp_dec(km.0, km.1, RADIUS_MAX_KM, 0).is_gt() {
                    return Err(invalid());
                }
                // Mètres entiers : une distance arrondie au mètre est au plus
                // le rayon si et seulement si elle est au plus sa partie
                // entière.
                let r_m = (i128::from(km.0) * 1000 / i128::from(pow10(km.1))) as u64;
                Ok(Area::Circle {
                    lat: geo::degrees(lat.0, lat.1),
                    lon: geo::degrees(lon.0, lon.1),
                    r_m,
                })
            }
            (GeoShape::Inside, &[south, west, north, east]) => {
                if !lat_ok(south) || !lat_ok(north) || !lon_ok(west) || !lon_ok(east) {
                    return Err(invalid());
                }
                if geo::cmp_dec(south.0, south.1, north.0, north.1).is_gt() {
                    return Err(invalid());
                }
                Ok(Area::Rect {
                    south,
                    west,
                    north,
                    east,
                })
            }
            _ => Err(invalid()),
        }
    }

    /// Le rectangle contient-il ce point (coordonnées rangées, échelles) ?
    pub(crate) fn rect_has(&self, lat: (i64, u8), lon: (i64, u8)) -> bool {
        let Area::Rect {
            south,
            west,
            north,
            east,
        } = self
        else {
            return false;
        };
        let c = |a: (i64, u8), b: (i64, u8)| geo::cmp_dec(a.0, a.1, b.0, b.1);
        if c(lat, *south).is_lt() || c(lat, *north).is_gt() {
            return false;
        }
        if c(*west, *east).is_le() {
            c(lon, *west).is_ge() && c(lon, *east).is_le()
        } else {
            c(lon, *west).is_ge() || c(lon, *east).is_le()
        }
    }

    /// Zones de la grille à lire : pour un cercle, celles du rayon `r_m`.
    pub(crate) fn boxes(&self, r_m: u64) -> Vec<GridBox> {
        match self {
            Area::Circle { lat, lon, .. } => geo::circle_boxes(*lat, *lon, r_m),
            Area::Rect {
                south,
                west,
                north,
                east,
            } => geo::rect_boxes(*south, *west, *north, *east),
        }
    }
}

/// Lit les entrées de l'index `tree` dans la partition `part` dont la clé de
/// Morton tombe dans `ranges` : chaque intervalle compte pour une lecture
/// (le saut), chaque entrée pour une autre. `f` reçoit `(id, latitude,
/// longitude)` rangées.
pub(crate) fn scan<R: Reader>(
    ex: &Exec<'_, R>,
    tree: usize,
    part: &[u8],
    ranges: &[(u64, u64)],
    f: &mut dyn FnMut(u64, i64, i64),
) -> Result<(), ExecError> {
    let end = prefix_end(part);
    let mut lo = Vec::with_capacity(part.len() + 8);
    let mut hi = Vec::with_capacity(part.len() + 8);
    for &(a, b) in ranges {
        ex.read_one()?;
        lo.clear();
        lo.extend_from_slice(part);
        geo::push_morton(&mut lo, a);
        let upper = if b == u64::MAX {
            match &end {
                Some(e) => Bound::Excluded(e.as_slice()),
                None => Bound::Unbounded,
            }
        } else {
            hi.clear();
            hi.extend_from_slice(part);
            geo::push_morton(&mut hi, b + 1);
            Bound::Excluded(hi.as_slice())
        };
        let mut failure = None;
        ex.r.scan(tree, Bound::Included(&lo), upper, &mut |k, v| {
            if let Err(e) = ex.read_one() {
                failure = Some(e);
                return Ok(false);
            }
            if let Some((id, lat, lon)) = geo::read_entry(k, v) {
                f(id, lat, lon);
            }
            Ok(true)
        })?;
        if let Some(e) = failure {
            return Err(e);
        }
    }
    Ok(())
}

/// Premier rayon lu d'une recherche triée par distance : 1/256 du rayon,
/// au moins 100 m, et au moins la distance du curseur.
pub(crate) fn first_ring(r_m: u64, resume: u64) -> u64 {
    (r_m / 256).max(100).max(resume).min(r_m)
}

/// Rayon suivant, jusqu'au rayon demandé : le double, le quadruple tant
/// qu'aucune ligne n'a été trouvée (campagne).
pub(crate) fn next_ring(r: u64, r_m: u64, found_any: bool) -> u64 {
    let k = if found_any { 2 } else { 4 };
    r.saturating_mul(k).max(r + 1).min(r_m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_are_validated() {
        let ok = |shape, v: &[(i64, u8)]| Area::new(shape, v).is_ok();
        assert!(ok(GeoShape::Within, &[(48_850_000, 6), (2_350_000, 6), (5, 0)]));
        assert!(ok(GeoShape::Within, &[(90, 0), (-180, 0), (1000, 0)]));
        assert!(!ok(GeoShape::Within, &[(90_000_001, 6), (0, 0), (5, 0)]));
        assert!(!ok(GeoShape::Within, &[(0, 0), (180_001, 3), (5, 0)]));
        assert!(!ok(GeoShape::Within, &[(0, 0), (0, 0), (0, 0)]));
        assert!(!ok(GeoShape::Within, &[(0, 0), (0, 0), (-1, 2)]));
        assert!(!ok(GeoShape::Within, &[(0, 0), (0, 0), (1_000_001, 3)]));
        assert!(ok(GeoShape::Within, &[(0, 0), (0, 0), (1, 9)]));
        assert!(ok(GeoShape::Inside, &[(-90, 0), (-180, 0), (90, 0), (180, 0)]));
        assert!(ok(GeoShape::Inside, &[(0, 0), (170, 0), (10, 0), (-170, 0)]));
        assert!(!ok(GeoShape::Inside, &[(10, 0), (0, 0), (0, 0), (10, 0)]));
        assert!(!ok(GeoShape::Inside, &[(0, 0), (-181, 0), (10, 0), (10, 0)]));
        let Ok(Area::Circle { r_m, .. }) = Area::new(GeoShape::Within, &[(0, 0), (0, 0), (12_3456, 4)]) else {
            panic!()
        };
        assert_eq!(r_m, 12_345);
    }

    #[test]
    fn rectangles_compare_exactly() {
        let a = Area::new(GeoShape::Inside, &[(10, 0), (170, 0), (20, 0), (-170, 0)]).unwrap();
        assert!(a.rect_has((15, 0), (175_000_000, 6)));
        assert!(a.rect_has((15, 0), (-175, 0)));
        assert!(a.rect_has((10_000_000, 6), (170, 0)));
        assert!(!a.rect_has((9_999_999, 6), (170, 0)));
        assert!(!a.rect_has((15, 0), (0, 0)));
        assert!(!a.rect_has((15, 0), (-169_999_999, 6)));
    }

    #[test]
    fn rings_grow_to_the_radius() {
        assert_eq!(first_ring(50_000, 0), 195);
        assert_eq!(first_ring(1_000, 0), 100);
        assert_eq!(first_ring(50, 0), 50);
        assert_eq!(first_ring(50_000, 7_000), 7_000);
        assert_eq!(next_ring(195, 50_000, true), 390);
        assert_eq!(next_ring(195, 50_000, false), 780);
        assert_eq!(next_ring(40_000, 50_000, true), 50_000);
        assert_eq!(next_ring(0, 50_000, true), 1);
    }
}

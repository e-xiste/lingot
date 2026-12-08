//! Recherche géographique : index de cellules déduit des vues qui cherchent
//! par `within(x.lat, x.lon, :lat, :lon, :km)` ou `inside(x.lat, x.lon,
//! :south, :west, :north, :east)` (8 décembre 2026).
//!
//! Un point est un couple de colonnes `decimal(s)` (latitude, longitude, en
//! degrés). Il est rangé sur une grille de 2^32 × 2^32 cases (latitude de
//! −90 à 90, longitude de −180 à 180), et les deux coordonnées de sa case
//! sont entrelacées bit à bit (courbe de Morton, ou « Z-order ») : deux points
//! proches ont le plus souvent des clés proches, et toute cellule d'un niveau
//! plus grossier est un intervalle de clés. Un index géographique est un arbre
//! `i/<table>/<partition>+geo(<lat>,<lon>)` :
//!
//! ```text
//! clé    = colonnes de partition encodées (comme un index), clé de Morton
//!          (8 octets, gros-boutiste), `id` (8 octets)
//! valeur = latitude puis longitude, telles que rangées (entiers mis à
//!          l'échelle de leur colonne, 8 octets chacun)
//! ```
//!
//! La valeur porte les coordonnées exactes : le filtre exact se fait sans
//! charger la ligne. Une ligne dont une coordonnée est nulle ou hors des
//! bornes (latitude hors de [−90, 90], longitude hors de [−180, 180]) n'a pas
//! d'entrée : aucune recherche ne la trouve. Le contenu de l'arbre ne dépend
//! que des lignes : une reconstruction rend le même arbre, octet pour octet.
//!
//! Distance. Orthodromique (haversine) sur une sphère de rayon 6 371 km, en
//! `f64`, arrondie au mètre le plus proche (moitié loin de zéro). Les sinus,
//! cosinus et arcsinus sont calculés ici par des séries à nombre de termes
//! fixe, sans la bibliothèque mathématique du système : seules l'addition, la
//! multiplication, la division et la racine carrée (exactement arrondies par
//! IEEE 754) servent, dans un ordre fixe. Le résultat est donc le même, au
//! bit près, sur toute machine. Écart avec l'ellipsoïde WGS 84 : jusqu'à
//! 0,5 %.

use crate::db::{StoreError, WriteTx};
use crate::schema::TableDef;
use crate::search::{SearchDef, part_key};
use crate::value::{ColType, Value, pow10};

/// Rayon de la sphère terrestre, en mètres.
pub const EARTH_RADIUS_M: f64 = 6_371_000.0;
/// Plus grand rayon de `within(...)`, en kilomètres. Au-delà, `invalid_param`.
pub const RADIUS_MAX_KM: i64 = 1_000;
/// Cellules au plus dans la couverture d'une zone : le niveau de la grille
/// est le plus fin qui la couvre en au plus autant de cellules.
pub const COVER_CELLS_MAX: u64 = 32;
/// Échelle de `distance` : des kilomètres à trois décimales (le mètre).
pub const DISTANCE_SCALE: u8 = 3;

const PI: f64 = std::f64::consts::PI;
const HALF_PI: f64 = std::f64::consts::FRAC_PI_2;
const DEG: f64 = PI / 180.0;

/// `sin x` pour `|x| ≤ π/2` : série de Taylor jusqu'à `x^23` (reste
/// inférieur à 1e-20), forme de Horner.
pub fn sin_det(x: f64) -> f64 {
    let x2 = x * x;
    let mut acc = 0.0;
    let mut k = 11u32;
    loop {
        acc = acc * x2 + SIN_COEF[k as usize];
        if k == 0 {
            break;
        }
        k -= 1;
    }
    acc * x
}

/// `cos x` pour `|x| ≤ π/2` : série de Taylor jusqu'à `x^22`.
pub fn cos_det(x: f64) -> f64 {
    let x2 = x * x;
    let mut acc = 0.0;
    let mut k = 11u32;
    loop {
        acc = acc * x2 + COS_COEF[k as usize];
        if k == 0 {
            break;
        }
        k -= 1;
    }
    acc
}

/// `(-1)^k / (2k+1)!`.
const SIN_COEF: [f64; 12] = {
    let mut c = [0.0; 12];
    let mut f = 1.0;
    let mut k = 0;
    while k < 12 {
        if k > 0 {
            f *= ((2 * k) * (2 * k + 1)) as f64;
        }
        c[k] = if k % 2 == 0 { 1.0 / f } else { -1.0 / f };
        k += 1;
    }
    c
};

/// `(-1)^k / (2k)!`.
const COS_COEF: [f64; 12] = {
    let mut c = [0.0; 12];
    let mut f = 1.0;
    let mut k = 0;
    while k < 12 {
        if k > 0 {
            f *= ((2 * k - 1) * (2 * k)) as f64;
        }
        c[k] = if k % 2 == 0 { 1.0 / f } else { -1.0 / f };
        k += 1;
    }
    c
};

/// `asin x` pour `0 ≤ x ≤ 1/2` : série entière, 30 termes (reste inférieur
/// à 1e-19).
fn asin_series(x: f64) -> f64 {
    let x2 = x * x;
    let mut sum = 0.0;
    let mut p = x;
    let mut c = 1.0;
    let mut n = 0u32;
    while n < 30 {
        sum += c * p;
        p *= x2;
        let a = f64::from(2 * n + 1);
        c = c * (a * a) / (f64::from(2 * n + 2) * f64::from(2 * n + 3));
        n += 1;
    }
    sum
}

/// `asin x` pour `0 ≤ x ≤ 1` : la série au-dessous de 1/2, sinon
/// `π/2 − 2 asin(√((1−x)/2))`.
pub fn asin_det(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.5 {
        asin_series(x)
    } else {
        HALF_PI - 2.0 * asin_series(((1.0 - x) * 0.5).sqrt())
    }
}

/// Degrés d'un décimal rangé (`raw` à l'échelle `scale`).
pub fn degrees(raw: i64, scale: u8) -> f64 {
    raw as f64 / pow10(scale) as f64
}

/// Angle au centre entre deux points (degrés), en radians.
pub fn angle(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let mut dl = lon2 - lon1;
    if dl > 180.0 {
        dl -= 360.0;
    } else if dl < -180.0 {
        dl += 360.0;
    }
    let s1 = sin_det((lat2 - lat1) * DEG * 0.5);
    let s2 = sin_det(dl * DEG * 0.5);
    let h = s1 * s1 + cos_det(lat1 * DEG) * cos_det(lat2 * DEG) * (s2 * s2);
    2.0 * asin_det(h.clamp(0.0, 1.0).sqrt())
}

/// Distance entre deux points (degrés), en mètres arrondis au plus proche.
pub fn distance_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> u64 {
    (angle(lat1, lon1, lat2, lon2) * EARTH_RADIUS_M).round() as u64
}

/// `raw` (échelle `scale`) est-il dans `[-bound, bound]` degrés ?
pub fn in_bounds(raw: i64, scale: u8, bound: i64) -> bool {
    let b = i128::from(bound) * i128::from(pow10(scale));
    (-b..=b).contains(&i128::from(raw))
}

/// Compare deux décimaux d'échelles quelconques, exactement.
pub fn cmp_dec(a: i64, sa: u8, b: i64, sb: u8) -> std::cmp::Ordering {
    let (a, b) = (i128::from(a), i128::from(b));
    let (pa, pb) = (i128::from(pow10(sa)), i128::from(pow10(sb)));
    (a * pb).cmp(&(b * pa))
}

/// Case de la grille d'une coordonnée exacte : `floor((v + bound) × 2^32 /
/// (2 × bound))`, la borne haute ramenée dans la dernière case. `None` hors
/// de `[-bound, bound]`.
fn grid_exact(raw: i64, scale: u8, bound: i64) -> Option<u32> {
    let p = i128::from(pow10(scale));
    let v = i128::from(raw) + i128::from(bound) * p;
    let span = 2 * i128::from(bound) * p;
    if v < 0 || v > span {
        return None;
    }
    Some(((v << 32) / span).min(i128::from(u32::MAX)) as u32)
}

/// Case de la grille d'une latitude exacte.
pub fn grid_lat(raw: i64, scale: u8) -> Option<u32> {
    grid_exact(raw, scale, 90)
}

/// Case de la grille d'une longitude exacte.
pub fn grid_lon(raw: i64, scale: u8) -> Option<u32> {
    grid_exact(raw, scale, 180)
}

/// Case d'une coordonnée en degrés `f64` (bornes d'une zone), ramenée dans
/// la grille.
fn grid_f(deg: f64, bound: f64) -> u32 {
    let v = ((deg + bound) / (2.0 * bound) * 4_294_967_296.0).floor();
    if v <= 0.0 {
        0
    } else if v >= 4_294_967_295.0 {
        u32::MAX
    } else {
        v as u32
    }
}

/// Écarte les bits de `v` : bit `i` → bit `2i`.
fn spread(v: u32) -> u64 {
    let mut x = u64::from(v);
    x = (x | (x << 16)) & 0x0000_FFFF_0000_FFFF;
    x = (x | (x << 8)) & 0x00FF_00FF_00FF_00FF;
    x = (x | (x << 4)) & 0x0F0F_0F0F_0F0F_0F0F;
    x = (x | (x << 2)) & 0x3333_3333_3333_3333;
    x = (x | (x << 1)) & 0x5555_5555_5555_5555;
    x
}

/// Clé de Morton d'une case : bits de latitude aux rangs impairs, de
/// longitude aux rangs pairs.
pub fn morton(lat: u32, lon: u32) -> u64 {
    (spread(lat) << 1) | spread(lon)
}

/// Une zone de la grille, bornes comprises.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridBox {
    pub lat0: u32,
    pub lat1: u32,
    pub lon0: u32,
    pub lon1: u32,
}

/// Intervalles de clés de Morton (bornes comprises), rangés et fusionnés,
/// qui couvrent `boxes` : au niveau le plus fin où la couverture compte au
/// plus `COVER_CELLS_MAX` cellules.
pub fn cover(boxes: &[GridBox]) -> Vec<(u64, u64)> {
    let count = |shift: u32| -> u64 {
        boxes
            .iter()
            .map(|b| {
                let h = (u64::from(b.lat1) >> shift) - (u64::from(b.lat0) >> shift) + 1;
                let w = (u64::from(b.lon1) >> shift) - (u64::from(b.lon0) >> shift) + 1;
                h.saturating_mul(w)
            })
            .fold(0u64, u64::saturating_add)
    };
    let mut shift = 0u32;
    while shift < 32 && count(shift) > COVER_CELLS_MAX {
        shift += 1;
    }
    if shift == 32 {
        return vec![(0, u64::MAX)];
    }
    let mut ranges: Vec<(u64, u64)> = Vec::new();
    for b in boxes {
        for y in (b.lat0 >> shift)..=(b.lat1 >> shift) {
            for x in (b.lon0 >> shift)..=(b.lon1 >> shift) {
                let lo = morton(y, x) << (2 * shift);
                let hi = lo | ((1u64 << (2 * shift)) - 1);
                ranges.push((lo, hi));
            }
        }
    }
    ranges.sort_unstable();
    let mut out: Vec<(u64, u64)> = Vec::with_capacity(ranges.len());
    for (lo, hi) in ranges {
        match out.last_mut() {
            Some(last) if lo <= last.1.saturating_add(1) => last.1 = last.1.max(hi),
            _ => out.push((lo, hi)),
        }
    }
    out
}

/// Zone exacte d'un rectangle (bornes en décimaux rangés, chacune à son
/// échelle) : une zone, deux si le rectangle passe l'antiméridien (`west >
/// east`). Les bornes sont supposées valides.
pub fn rect_boxes(south: (i64, u8), west: (i64, u8), north: (i64, u8), east: (i64, u8)) -> Vec<GridBox> {
    let g = |v: (i64, u8), f: fn(i64, u8) -> Option<u32>| f(v.0, v.1).unwrap_or(0);
    let (lat0, lat1) = (g(south, grid_lat), g(north, grid_lat));
    let (lon0, lon1) = (g(west, grid_lon), g(east, grid_lon));
    if cmp_dec(west.0, west.1, east.0, east.1).is_le() {
        vec![GridBox { lat0, lat1, lon0, lon1 }]
    } else {
        vec![
            GridBox {
                lat0,
                lat1,
                lon0,
                lon1: u32::MAX,
            },
            GridBox {
                lat0,
                lat1,
                lon0: 0,
                lon1,
            },
        ]
    }
}

/// Zone qui contient tout point à au plus `r_m` mètres (distance arrondie)
/// de `(lat, lon)` (degrés) : la boîte englobante de la calotte, élargie
/// d'une marge, découpée à l'antiméridien ; toute la largeur quand la
/// calotte contient un pôle.
pub fn circle_boxes(lat: f64, lon: f64, r_m: u64) -> Vec<GridBox> {
    // Une distance arrondie de `r_m` mètres vient d'un angle de moins de
    // `(r_m + 0.5) / R` ; marge d'un mètre et d'un milliardième relatif.
    let d = ((r_m as f64 + 1.5) / EARTH_RADIUS_M) * (1.0 + 1e-9) + 1e-12;
    let dd = d / DEG;
    let (south, north) = (lat - dd, lat + dd);
    let lat0 = grid_f(south.max(-90.0), 90.0);
    let lat1 = grid_f(north.min(90.0), 90.0);
    let full = |lat0, lat1| {
        vec![GridBox {
            lat0,
            lat1,
            lon0: 0,
            lon1: u32::MAX,
        }]
    };
    if north >= 90.0 || south <= -90.0 || d >= HALF_PI {
        return full(lat0, lat1);
    }
    let c = cos_det(lat * DEG);
    let s = sin_det(d) / c;
    if s >= 1.0 {
        return full(lat0, lat1);
    }
    let dl = (asin_det(s) * (1.0 + 1e-9) + 1e-12) / DEG;
    let (west, east) = (lon - dl, lon + dl);
    if west < -180.0 || east > 180.0 {
        if dl >= 180.0 {
            return full(lat0, lat1);
        }
        // Passe l'antiméridien : deux zones.
        let (w, e) = if west < -180.0 {
            (west + 360.0, east)
        } else {
            (west, east - 360.0)
        };
        return vec![
            GridBox {
                lat0,
                lat1,
                lon0: grid_f(w, 180.0),
                lon1: u32::MAX,
            },
            GridBox {
                lat0,
                lat1,
                lon0: 0,
                lon1: grid_f(e, 180.0),
            },
        ];
    }
    vec![GridBox {
        lat0,
        lat1,
        lon0: grid_f(west, 180.0),
        lon1: grid_f(east, 180.0),
    }]
}

/// Échelle d'une colonne de coordonnée (`decimal(s)` ; un `int` vaut 0).
pub fn scale_of(t: &TableDef, col: usize) -> u8 {
    match t.cols[col].ty {
        ColType::Decimal(s) => s,
        _ => 0,
    }
}

/// Le point d'une ligne : coordonnées rangées et clé de Morton. `None` si
/// une coordonnée est nulle ou hors des bornes.
pub fn row_point(t: &TableDef, def: &SearchDef, vals: &[Value]) -> Option<(i64, i64, u64)> {
    let (Value::Int(lat), Value::Int(lon)) = (&vals[def.cols[0]], &vals[def.cols[1]]) else {
        return None;
    };
    let gy = grid_lat(*lat, scale_of(t, def.cols[0]))?;
    let gx = grid_lon(*lon, scale_of(t, def.cols[1]))?;
    Some((*lat, *lon, morton(gy, gx)))
}

/// Clé et valeur d'une entrée.
fn entry(part: &[u8], lat: i64, lon: i64, m: u64, id: u64, key: &mut Vec<u8>, val: &mut Vec<u8>) {
    key.clear();
    key.extend_from_slice(part);
    key.extend_from_slice(&m.to_be_bytes());
    key.extend_from_slice(&id.to_be_bytes());
    val.clear();
    val.extend_from_slice(&lat.to_be_bytes());
    val.extend_from_slice(&lon.to_be_bytes());
}

/// Lit une entrée : `(id, latitude, longitude)` rangées.
pub fn read_entry(key: &[u8], val: &[u8]) -> Option<(u64, i64, i64)> {
    let id = u64::from_be_bytes(key.get(key.len().checked_sub(8)?..)?.try_into().ok()?);
    let lat = i64::from_be_bytes(val.get(..8)?.try_into().ok()?);
    let lon = i64::from_be_bytes(val.get(8..16)?.try_into().ok()?);
    Some((id, lat, lon))
}

/// Ajoute à `out` le début de clé d'une clé de Morton, après la partition.
pub fn push_morton(out: &mut Vec<u8>, m: u64) {
    out.extend_from_slice(&m.to_be_bytes());
}

/// Ajoute l'entrée d'une ligne à un index géographique.
pub fn insert_row(w: &WriteTx, t: &TableDef, def: &SearchDef, vals: &[Value], id: u64) -> Result<(), StoreError> {
    let Some((lat, lon, m)) = row_point(t, def, vals) else {
        return Ok(());
    };
    let mut part = Vec::new();
    part_key(def, vals, &mut part);
    let (mut key, mut val) = (Vec::new(), Vec::new());
    entry(&part, lat, lon, m, id, &mut key, &mut val);
    w.put(def.tree, &key, &val)
}

/// Retire l'entrée d'une ligne d'un index géographique.
pub fn delete_row(w: &WriteTx, t: &TableDef, def: &SearchDef, vals: &[Value], id: u64) -> Result<(), StoreError> {
    let Some((lat, lon, m)) = row_point(t, def, vals) else {
        return Ok(());
    };
    let mut part = Vec::new();
    part_key(def, vals, &mut part);
    let (mut key, mut val) = (Vec::new(), Vec::new());
    entry(&part, lat, lon, m, id, &mut key, &mut val);
    w.del(def.tree, &key)?;
    Ok(())
}

/// Met l'entrée d'une ligne modifiée à jour : rien si ni les coordonnées ni
/// la partition n'ont changé.
pub fn update_row(
    w: &WriteTx,
    t: &TableDef,
    def: &SearchDef,
    old: &[Value],
    new: &[Value],
    id: u64,
) -> Result<(), StoreError> {
    let touched = def
        .cols
        .iter()
        .chain(def.part.iter().map(|k| &k.col))
        .any(|&c| old[c] != new[c]);
    if !touched {
        return Ok(());
    }
    delete_row(w, t, def, old, id)?;
    insert_row(w, t, def, new, id)
}

/// Reconstruit un index géographique à partir des lignes (`(id, ligne
/// encodée)`), sans journal d'annulation : entrées rangées en mémoire, puis
/// écrites dans l'ordre des clés.
pub fn rebuild(w: &WriteTx, t: &TableDef, def: &SearchDef, rows: &[(u64, Vec<u8>)]) -> Result<(), StoreError> {
    w.clear(def.tree)?;
    let mut entries: Vec<(Vec<u8>, [u8; 16])> = Vec::new();
    let mut part = Vec::new();
    let (mut key, mut val) = (Vec::new(), Vec::new());
    for (id, row) in rows {
        let vals = t.layout.decode(row, *id);
        let Some((lat, lon, m)) = row_point(t, def, &vals) else {
            continue;
        };
        part_key(def, &vals, &mut part);
        entry(&part, lat, lon, m, *id, &mut key, &mut val);
        let mut v = [0u8; 16];
        v.copy_from_slice(&val);
        entries.push((key.clone(), v));
    }
    entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    for (k, v) in &entries {
        w.put_raw(def.tree, k, v)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigonometry_matches_the_system_library() {
        let mut x = -HALF_PI;
        while x <= HALF_PI {
            assert!((sin_det(x) - x.sin()).abs() < 1e-15, "sin {x}");
            assert!((cos_det(x) - x.cos()).abs() < 1e-15, "cos {x}");
            x += 0.001;
        }
        let mut y = 0.0;
        while y <= 1.0 {
            assert!((asin_det(y) - y.asin()).abs() < 1e-14, "asin {y}");
            y += 0.0005;
        }
        assert_eq!(asin_det(1.0), HALF_PI);
        assert_eq!(asin_det(0.0), 0.0);
    }

    #[test]
    fn distances_are_great_circle_metres() {
        // Paris (Notre-Dame) – Londres (Charing Cross) : ≈ 343,6 km.
        let d = distance_m(48.853, 2.3499, 51.5073, -0.12755);
        assert!((343_000..345_000).contains(&d), "{d}");
        // Un degré de latitude : π R / 180.
        assert_eq!(distance_m(10.0, 20.0, 11.0, 20.0), 111_195);
        // Antiméridien : 179,9 E et 179,9 O sont à 0,2° l'un de l'autre.
        assert_eq!(distance_m(0.0, 179.9, 0.0, -179.9), distance_m(0.0, -0.1, 0.0, 0.1));
        // Pôle : toutes les longitudes s'y rejoignent.
        assert_eq!(distance_m(90.0, 0.0, 90.0, 123.0), 0);
        // Par le pôle : 89 N 0 E et 89 N 180 E sont à 2° l'un de l'autre.
        assert!(distance_m(89.0, 0.0, 89.0, 180.0).abs_diff(distance_m(0.0, 0.0, 2.0, 0.0)) <= 1);
        // Antipodes : la moitié du tour.
        assert_eq!(distance_m(0.0, 0.0, 0.0, 180.0), (PI * EARTH_RADIUS_M).round() as u64);
        assert_eq!(distance_m(1.5, 2.5, 1.5, 2.5), 0);
    }

    #[test]
    fn grid_is_exact_and_monotonic() {
        assert_eq!(grid_lat(-90_000_000, 6), Some(0));
        assert_eq!(grid_lat(90_000_000, 6), Some(u32::MAX));
        assert_eq!(grid_lat(0, 6), Some(1 << 31));
        assert_eq!(grid_lat(90_000_001, 6), None);
        assert_eq!(grid_lon(-180_000_001, 6), None);
        assert_eq!(grid_lon(180, 0), Some(u32::MAX));
        assert_eq!(grid_lon(0, 9), Some(1 << 31));
        // Même valeur à deux échelles : même case.
        assert_eq!(grid_lat(4_885_000, 5), grid_lat(48_850_000, 6));
        let mut last = 0;
        for raw in (-90_000..=90_000).step_by(7) {
            let g = grid_lat(raw, 3).unwrap();
            assert!(g >= last);
            last = g;
        }
    }

    #[test]
    fn morton_ranges_cover_cells() {
        assert_eq!(morton(0, 0), 0);
        assert_eq!(morton(1, 0), 2);
        assert_eq!(morton(0, 1), 1);
        assert_eq!(morton(u32::MAX, u32::MAX), u64::MAX);
        // Toute la grille : une cellule.
        let all = GridBox {
            lat0: 0,
            lat1: u32::MAX,
            lon0: 0,
            lon1: u32::MAX,
        };
        assert_eq!(cover(&[all]), vec![(0, u64::MAX)]);
        // Un point : une cellule du niveau le plus fin.
        let m = morton(12345, 67890);
        let one = GridBox {
            lat0: 12345,
            lat1: 12345,
            lon0: 67890,
            lon1: 67890,
        };
        assert_eq!(cover(&[one]), vec![(m, m)]);
        // Toute case de la zone tombe dans un intervalle ; au plus 32
        // cellules.
        let b = GridBox {
            lat0: 1_000_000,
            lat1: 1_000_900,
            lon0: 5_000_000,
            lon1: 5_003_000,
        };
        let r = cover(&[b]);
        assert!(r.len() <= COVER_CELLS_MAX as usize);
        for y in (b.lat0..=b.lat1).step_by(37) {
            for x in (b.lon0..=b.lon1).step_by(41) {
                let m = morton(y, x);
                assert!(r.iter().any(|&(lo, hi)| lo <= m && m <= hi));
            }
        }
        assert!(r.windows(2).all(|p| p[0].1 < p[1].0));
    }

    #[test]
    fn circles_cross_the_antimeridian_and_the_poles() {
        // Près de l'antiméridien : deux zones.
        assert_eq!(circle_boxes(0.0, 179.99, 5_000).len(), 2);
        assert_eq!(circle_boxes(0.0, -179.99, 5_000).len(), 2);
        assert_eq!(circle_boxes(0.0, 10.0, 5_000).len(), 1);
        // Près du pôle : toute la largeur.
        let b = circle_boxes(89.99, 0.0, 5_000);
        assert_eq!((b.len(), b[0].lon0, b[0].lon1, b[0].lat1), (1, 0, u32::MAX, u32::MAX));
        let b = circle_boxes(-89.99, 0.0, 5_000);
        assert_eq!((b[0].lon0, b[0].lat0), (0, 0));
    }

    #[test]
    fn rectangles_cross_the_antimeridian() {
        let b = rect_boxes((10, 0), (170, 0), (20, 0), (-170, 0));
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].lon1, u32::MAX);
        assert_eq!(b[1].lon0, 0);
        assert_eq!(rect_boxes((10, 0), (-10, 0), (20, 0), (10, 0)).len(), 1);
    }
}

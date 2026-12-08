//! Fichier des séries de la supervision : `<dossier>/.<fichier>.monitor`, à
//! côté du fichier de données, en `0600`.
//!
//! Un fichier à part, et non un arbre de la base : il n'entre dans aucune
//! transaction des requêtes, ne grossit ni ne fragmente la base, ne part
//! pas dans les sauvegardes, et se supprime sans risque (la supervision
//! repart vide). Écrit toutes les cinq minutes et à l'arrêt propre, par
//! renommage d'un fichier temporaire : jamais à moitié écrit.
//!
//! Format binaire, petit-boutiste, versionné (`MAGIC`). Un fichier
//! illisible, d'une autre version ou d'une autre forme est ignoré.
//!
//! Taille maximale : séries du serveur 2 520 cases × 200 octets
//! (504 000 octets), plus 256 routes au plus × (228 cases × 56 octets +
//! nom), plus 50 erreurs et 20 requêtes lentes : moins de 4 Mo.

use super::series::{G, MAX_ROUTE_SERIES, R, RES, ROUTE_RES, RouteSeries, Series};
use super::{ErrorEntry, Kind, SlowEntry};
use std::path::{Path, PathBuf};

const MAGIC: &[u8] = b"LINGOTMON1\n";
/// Nom de route gardé au plus, en octets.
const NAME_MAX: usize = 512;
/// Une route dont la dernière case a plus de sept jours n'est pas gardée.
const ROUTE_STALE_SECS: u64 = 7 * 86_400;

/// Le fichier des séries d'une base : `<dossier>/.<fichier>.monitor`.
pub fn file_path(data_path: &str) -> PathBuf {
    let data = Path::new(data_path);
    let name = data
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    data.with_file_name(format!(".{name}.monitor"))
}

struct Out(Vec<u8>);

impl Out {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn str(&mut self, s: &str) {
        let mut end = s.len().min(NAME_MAX);
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        self.u16(end as u16);
        self.0.extend_from_slice(&s.as_bytes()[..end]);
    }
}

struct In<'a>(&'a [u8]);

impl In<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        if self.0.len() < n {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn str(&mut self) -> Option<String> {
        let n = self.u16()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
    /// Un nombre d'éléments, borné par `max`.
    fn count(&mut self, max: usize) -> Option<usize> {
        let n = self.u32()? as usize;
        (n <= max).then_some(n)
    }
}

/// Ce que le fichier garde.
pub struct Saved {
    pub series: Series,
    pub errors: Vec<ErrorEntry>,
    pub slow: Vec<SlowEntry>,
}

pub fn encode(series: &Series, errors: &[ErrorEntry], slow: &[SlowEntry], now_secs: u64) -> Vec<u8> {
    let mut o = Out(Vec::with_capacity(64 * 1024));
    o.0.extend_from_slice(MAGIC);
    o.u64(now_secs);
    o.u32(G as u32);
    o.u32(R as u32);
    o.u32(series.global.len() as u32);
    for ring in &series.global {
        let e = ring.entries();
        o.u64(ring.step);
        o.u32(e.len() as u32);
        for (idx, v) in e {
            o.u64(idx);
            v.iter().for_each(|x| o.u64(*x));
        }
    }
    let fresh: Vec<&RouteSeries> = series
        .routes
        .iter()
        .filter(|s| {
            s.rings
                .iter()
                .flat_map(|r| r.entries().last().map(|(i, _)| (i + 1) * r.step))
                .any(|end| end + ROUTE_STALE_SECS >= now_secs)
        })
        .take(MAX_ROUTE_SERIES)
        .collect();
    o.u32(fresh.len() as u32);
    for s in fresh {
        o.str(&s.name);
        o.str(s.kind.name());
        o.u32(s.rings.len() as u32);
        for ring in &s.rings {
            let e = ring.entries();
            o.u64(ring.step);
            o.u32(e.len() as u32);
            for (idx, v) in e {
                o.u64(idx);
                v.iter().for_each(|x| o.u64(*x));
            }
        }
    }
    o.u32(errors.len() as u32);
    for e in errors {
        o.u64(e.fingerprint);
        o.str(&e.route);
        o.u16(e.status);
        o.str(&e.code);
        o.str(&e.message);
        o.u64(e.count);
        o.u64(e.request);
        o.u64(e.first as u64);
        o.u64(e.last as u64);
    }
    o.u32(slow.len() as u32);
    for s in slow {
        o.str(&s.route);
        o.u16(s.status);
        o.u64(s.total_us);
        o.u64(s.read_us);
        o.u64(s.write_us);
        o.u64(s.other_us);
        o.u64(s.at as u64);
        o.u64(s.request);
    }
    o.u8(0xee);
    o.0
}

pub fn decode(bytes: &[u8]) -> Option<Saved> {
    let mut i = In(bytes);
    if i.take(MAGIC.len())? != MAGIC {
        return None;
    }
    let _saved = i.u64()?;
    if i.u32()? as usize != G || i.u32()? as usize != R {
        return None;
    }
    let mut series = Series::empty();
    let n = i.count(RES.len())?;
    for _ in 0..n {
        let step = i.u64()?;
        let ring = RES.iter().position(|(s, _)| *s == step)?;
        let count = i.count(RES[ring].1)?;
        for _ in 0..count {
            let idx = i.u64()?;
            let mut v = [0u64; G];
            for x in v.iter_mut() {
                *x = i.u64()?;
            }
            series.global[ring].put(idx, v);
        }
    }
    let n = i.count(MAX_ROUTE_SERIES)?;
    for _ in 0..n {
        let name = i.str()?;
        let kind = Kind::from_name(&i.str()?);
        let mut s = RouteSeries::new(name, kind);
        let rings = i.count(ROUTE_RES.len())?;
        for _ in 0..rings {
            let step = i.u64()?;
            let ring = ROUTE_RES.iter().position(|(st, _)| *st == step)?;
            let count = i.count(ROUTE_RES[ring].1)?;
            for _ in 0..count {
                let idx = i.u64()?;
                let mut v = [0u64; R];
                for x in v.iter_mut() {
                    *x = i.u64()?;
                }
                s.rings[ring].put(idx, v);
            }
        }
        series.routes.push(s);
    }
    let mut errors = Vec::new();
    for _ in 0..i.count(super::ERRORS_KEEP)? {
        errors.push(ErrorEntry {
            fingerprint: i.u64()?,
            route: i.str()?,
            status: i.u16()?,
            code: i.str()?,
            message: i.str()?,
            count: i.u64()?,
            request: i.u64()?,
            first: i.u64()? as i64,
            last: i.u64()? as i64,
        });
    }
    let mut slow = Vec::new();
    for _ in 0..i.count(super::SLOW_KEEP * 2)? {
        slow.push(SlowEntry {
            route: i.str()?,
            status: i.u16()?,
            total_us: i.u64()?,
            read_us: i.u64()?,
            write_us: i.u64()?,
            other_us: i.u64()?,
            at: i.u64()? as i64,
            request: i.u64()?,
        });
    }
    if i.u8()? != 0xee || !i.0.is_empty() {
        return None;
    }
    Some(Saved { series, errors, slow })
}

/// Écrit le fichier : un temporaire privé, puis renommage.
pub fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("monitor.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_data()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_reads_back_what_was_written() {
        let mut s = Series::empty();
        s.global[0].put(170_000_000, [7; G]);
        s.global[2].put(470_000, [3; G]);
        let mut rs = RouteSeries::new("GET /items/{id}".into(), Kind::Page);
        rs.rings[0].put(28_000_000, [1, 0, 0, 0, 900, 1200]);
        s.routes.push(rs);
        let errors = vec![ErrorEntry {
            fingerprint: 42,
            route: "GET /items/{id}".into(),
            status: 500,
            code: "internal".into(),
            message: "storage error: …".into(),
            count: 3,
            request: 77,
            first: 1,
            last: 2,
        }];
        let slow = vec![SlowEntry {
            route: "POST /_action/save".into(),
            status: 303,
            total_us: 9000,
            read_us: 0,
            write_us: 8000,
            other_us: 1000,
            at: 5,
            request: 78,
        }];
        let bytes = encode(&s, &errors, &slow, 28_000_000 * 60);
        let back = decode(&bytes).expect("readable");
        assert_eq!(back.series.global[0].get(170_000_000), Some(&[7; G]));
        assert_eq!(back.series.global[2].get(470_000), Some(&[3; G]));
        assert_eq!(back.series.routes.len(), 1);
        assert_eq!(back.series.routes[0].rings[0].get(28_000_000).unwrap()[4], 900);
        assert_eq!(back.errors, errors);
        assert_eq!(back.slow, slow);
        // Tronqué, ou d'une autre version : ignoré.
        assert!(decode(&bytes[..bytes.len() - 1]).is_none());
        let mut other = bytes.clone();
        other[9] = b'9';
        assert!(decode(&other).is_none());
    }

    #[test]
    fn a_full_file_stays_under_four_megabytes() {
        let mut s = Series::empty();
        for (r, (_, cap)) in RES.iter().enumerate() {
            for i in 0..*cap as u64 {
                s.global[r].put(1_000_000 + i, [u64::MAX; G]);
            }
        }
        for n in 0..(MAX_ROUTE_SERIES + 50) {
            let mut rs = RouteSeries::new(format!("GET /{}", "x".repeat(200 + n)), Kind::Api);
            for (r, (step, cap)) in ROUTE_RES.iter().enumerate() {
                let now_idx = 2_000_000_000 / step;
                for i in 0..*cap as u64 {
                    rs.rings[r].put(now_idx - i, [u64::MAX; R]);
                }
            }
            s.routes.push(rs);
        }
        let bytes = encode(&s, &[], &[], 2_000_000_000);
        assert!(bytes.len() < 4_000_000, "{} bytes", bytes.len());
        let back = decode(&bytes).unwrap();
        assert_eq!(back.series.routes.len(), MAX_ROUTE_SERIES);
    }

    #[test]
    fn stale_routes_are_dropped() {
        let mut s = Series::empty();
        let mut rs = RouteSeries::new("GET /old".into(), Kind::Page);
        rs.rings[1].put(10, [1; R]);
        s.routes.push(rs);
        let back = decode(&encode(&s, &[], &[], 1_000_000_000)).unwrap();
        assert!(back.series.routes.is_empty());
    }
}

//! Fuseau horaire de l'application : sert à `today()`, à `extract`, à
//! `date(...)` et au passage d'une date à un instant. Lit les fichiers TZif
//! du système (`/usr/share/zoneinfo`), sans dépendance.

use std::sync::{Arc, RwLock};

const ZONEINFO: &str = "/usr/share/zoneinfo";

/// Règle de changement d'heure POSIX `Mm.w.d/heure`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rule {
    month: i64,
    week: i64,
    weekday: i64,
    /// Seconde locale du jour où le changement a lieu.
    at: i64,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Tz {
    /// (instant UTC en secondes, décalage en secondes à partir de cet instant)
    transitions: Vec<(i64, i32)>,
    /// Décalage avant la première transition.
    first: i32,
    /// Après la dernière transition : (décalage d'hiver, d'été, début, fin de l'été).
    rule: Option<(i32, i32, Rule, Rule)>,
}

/// `None` : UTC. Le fuseau est partagé, jamais copié : une exécution le
/// prend une fois (`current`) et le lit ensuite sans verrou.
static CURRENT: RwLock<Option<Arc<Tz>>> = RwLock::new(None);

fn be32(b: &[u8]) -> i32 {
    i32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn year_of(days: i64) -> i64 {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    yoe + era * 400 + i64::from(m <= 2)
}

impl Rule {
    /// Seconde locale (depuis l'époque) du changement pour l'année `y`.
    fn local_second(&self, y: i64) -> i64 {
        let first = days_from_civil(y, self.month, 1);
        // 1970-01-01 est un jeudi (4).
        let wd = (first + 4).rem_euclid(7);
        let mut day = first + (self.weekday - wd).rem_euclid(7) + (self.week - 1) * 7;
        let next = if self.month == 12 {
            days_from_civil(y + 1, 1, 1)
        } else {
            days_from_civil(y, self.month + 1, 1)
        };
        while day >= next {
            day -= 7;
        }
        day * 86_400 + self.at
    }
}

/// `[+-]hh[:mm[:ss]]` : rend les secondes et le reste.
fn posix_time(s: &str) -> Option<(i64, &str)> {
    let (sign, s) = match s.as_bytes().first()? {
        b'-' => (-1, &s[1..]),
        b'+' => (1, &s[1..]),
        _ => (1, s),
    };
    let end = s.find(|c: char| !c.is_ascii_digit() && c != ':').unwrap_or(s.len());
    let mut total = 0;
    for (i, part) in s[..end].split(':').enumerate() {
        let n: i64 = part.parse().ok()?;
        total += n * [3600, 60, 1].get(i)?;
    }
    Some((sign * total, &s[end..]))
}

fn posix_name(s: &str) -> Option<&str> {
    if let Some(rest) = s.strip_prefix('<') {
        return rest.find('>').map(|i| &rest[i + 1..]);
    }
    let end = s.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(s.len());
    (end >= 3).then(|| &s[end..])
}

fn posix_rule(s: &str) -> Option<Rule> {
    let s = s.strip_prefix('M')?;
    let (date, time) = s.split_once('/').unwrap_or((s, "2"));
    let mut it = date.split('.');
    let month = it.next()?.parse().ok()?;
    let week = it.next()?.parse().ok()?;
    let weekday = it.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=5).contains(&week) || !(0..=6).contains(&weekday) {
        return None;
    }
    Some(Rule {
        month,
        week,
        weekday,
        at: posix_time(time)?.0,
    })
}

/// Décalage d'hiver, décalage d'été, règles de début et de fin de l'été.
type Posix = (i32, i32, Option<(Rule, Rule)>);

/// Chaîne POSIX du pied de fichier : `CET-1CEST,M3.5.0,M10.5.0/3`.
fn posix(s: &str) -> Option<Posix> {
    let rest = posix_name(s)?;
    let (std, rest) = posix_time(rest)?;
    let std = -std as i32;
    if rest.is_empty() {
        return Some((std, std, None));
    }
    let rest = posix_name(rest)?;
    let (dst, rest) = if rest.starts_with(',') {
        (std + 3600, rest)
    } else {
        let (d, r) = posix_time(rest)?;
        (-d as i32, r)
    };
    let mut rules = rest.strip_prefix(',')?.split(',');
    let (a, b) = (posix_rule(rules.next()?)?, posix_rule(rules.next()?)?);
    Some((std, dst, Some((a, b))))
}

impl Tz {
    /// Analyse un fichier TZif (versions 2 et suivantes).
    pub fn parse(data: &[u8]) -> Option<Tz> {
        let header = |d: &[u8]| -> Option<[usize; 6]> {
            if d.len() < 44 || &d[..4] != b"TZif" {
                return None;
            }
            let mut c = [0usize; 6];
            for (i, v) in c.iter_mut().enumerate() {
                *v = be32(&d[20 + i * 4..]) as u32 as usize;
            }
            Some(c)
        };
        let [isut, isstd, leap, time, typ, chars] = header(data)?;
        if data[4] < b'2' {
            return None;
        }
        let v1 = 44 + time * 5 + typ * 6 + chars + leap * 8 + isstd + isut;
        let d = data.get(v1..)?;
        let [isut, isstd, leap, time, typ, chars] = header(d)?;
        let body = 44;
        let end = body + time * 9 + typ * 6 + chars + leap * 12 + isstd + isut;
        if d.len() < end || typ == 0 {
            return None;
        }
        let types = &d[body + time * 9..];
        let off = |i: usize| -> Option<i32> { (i < typ).then(|| be32(&types[i * 6..])) };
        let mut transitions = Vec::with_capacity(time);
        for i in 0..time {
            let at = i64::from_be_bytes(d[body + i * 8..body + i * 8 + 8].try_into().ok()?);
            transitions.push((at, off(d[body + time * 8 + i] as usize)?));
        }
        let footer = std::str::from_utf8(&d[end..]).ok()?;
        let footer = footer.trim_matches('\n');
        let mut tz = Tz {
            transitions,
            first: off(0)?,
            rule: None,
        };
        match posix(footer) {
            Some((std, dst, Some((a, b)))) => tz.rule = Some((std, dst, a, b)),
            Some((std, _, None)) => {
                // Décalage fixe après la dernière transition.
                let last = tz.transitions.last().map_or(i64::MIN, |t| t.0);
                if tz.transitions.last().map(|t| t.1) != Some(std) {
                    tz.transitions.push((last.saturating_add(1), std));
                }
            }
            None => {}
        }
        Some(tz)
    }

    /// Charge un fuseau par son nom IANA (`Europe/Paris`). `UTC` ne lit rien.
    pub fn load(name: &str) -> Result<Tz, String> {
        if name == "UTC" {
            return Ok(Tz::default());
        }
        let valid = !name.is_empty()
            && !name.starts_with('/')
            && !name.contains("..")
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+'));
        if !valid {
            return Err(format!("`{name}` is not a time zone name"));
        }
        let data = std::fs::read(format!("{ZONEINFO}/{name}"))
            .map_err(|_| format!("time zone `{name}` is not installed in {ZONEINFO}"))?;
        Tz::parse(&data).ok_or_else(|| format!("time zone file `{name}` cannot be read"))
    }

    /// Décalage par rapport à UTC, en secondes, à l'instant `secs`.
    pub fn offset_at(&self, secs: i64) -> i32 {
        let last = self.transitions.last();
        if let (Some((std, dst, start, end)), true) = (&self.rule, last.is_none_or(|t| secs >= t.0)) {
            let year = year_of((secs + i64::from(*std)).div_euclid(86_400));
            let s = start.local_second(year) - i64::from(*std);
            let e = end.local_second(year) - i64::from(*dst);
            let summer = if s < e {
                secs >= s && secs < e
            } else {
                secs >= s || secs < e
            };
            return if summer { *dst } else { *std };
        }
        match self.transitions.partition_point(|t| t.0 <= secs) {
            0 => self.first,
            i => self.transitions[i - 1].1,
        }
    }
}

/// Fixe le fuseau du processus.
pub fn set(tz: Tz) {
    let tz = (tz != Tz::default()).then(|| Arc::new(tz));
    match CURRENT.write() {
        Ok(mut c) => *c = tz,
        Err(p) => *p.into_inner() = tz,
    }
}

/// Fuseau du processus ; `None` pour UTC. Un seul verrou, pris ici : les
/// fonctions ci-dessous lisent ensuite ce fuseau autant de fois qu'il faut.
pub fn current() -> Option<Arc<Tz>> {
    match CURRENT.read() {
        Ok(c) => c.clone(),
        Err(_) => None,
    }
}

/// Décalage courant du fuseau du processus, en secondes.
pub fn offset_at(secs: i64) -> i32 {
    match CURRENT.read() {
        Ok(c) => c.as_ref().map_or(0, |t| t.offset_at(secs)),
        Err(_) => 0,
    }
}

/// Seconde locale (comptée comme si le fuseau était UTC) d'un instant en
/// microsecondes. `tz` absent : UTC.
pub fn local_secs(tz: Option<&Tz>, micros: i64) -> i64 {
    let secs = micros.div_euclid(1_000_000);
    secs + tz.map_or(0, |t| i64::from(t.offset_at(secs)))
}

/// Jour d'un instant dans le fuseau `tz`.
pub fn day_of(tz: Option<&Tz>, micros: i64) -> i32 {
    local_secs(tz, micros).div_euclid(86_400) as i32
}

/// Instant, en secondes, où commence le jour `day` dans le fuseau `tz` :
/// minuit local. Si minuit existe deux fois (recul d'heure), le premier ; s'il
/// n'existe pas (avance d'heure à minuit), l'instant du changement.
pub fn day_start(tz: Option<&Tz>, day: i32) -> i64 {
    from_local(tz, i64::from(day) * 86_400)
}

/// Instant, en secondes, dont l'heure locale dans le fuseau `tz` est `local`
/// (secondes comptées comme si le fuseau était UTC). Si cette heure existe
/// deux fois (recul d'heure), le premier instant ; si elle n'existe pas
/// (avance d'heure), l'instant décalé d'autant après le changement (02:30
/// devient 03:30).
pub fn from_local(tz: Option<&Tz>, local: i64) -> i64 {
    let Some(tz) = tz else { return local };
    // Décalages en vigueur la veille et le lendemain : un changement d'heure
    // au plus les sépare.
    let before = local - i64::from(tz.offset_at(local - 86_400));
    let after = local - i64::from(tz.offset_at(local + 86_400));
    let exact = |u: i64| u + i64::from(tz.offset_at(u)) == local;
    if exact(before) || !exact(after) { before } else { after }
}

impl Tz {
    /// Fuseau décrit par une chaîne POSIX seule (`CET-1CEST,M3.5.0,M10.5.0/3`),
    /// sans fichier : la règle vaut pour toutes les années.
    pub fn from_posix(s: &str) -> Option<Tz> {
        let (std, dst, rules) = posix(s)?;
        Some(Tz {
            transitions: Vec::new(),
            first: std,
            rule: rules.map(|(a, b)| (std, dst, a, b)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(y: i64, m: i64, d: i64, h: i64) -> i64 {
        days_from_civil(y, m, d) * 86_400 + h * 3600
    }

    #[test]
    fn posix_rules_follow_european_summer_time() {
        let (std, dst, rules) = posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
        let (a, b) = rules.unwrap();
        let tz = Tz {
            transitions: Vec::new(),
            first: std,
            rule: Some((std, dst, a, b)),
        };
        // 2026 : été du 29 mars 01:00 UTC au 25 octobre 01:00 UTC.
        assert_eq!(tz.offset_at(ts(2026, 3, 29, 0)), 3600);
        assert_eq!(tz.offset_at(ts(2026, 3, 29, 1)), 7200);
        assert_eq!(tz.offset_at(ts(2026, 10, 25, 0)), 7200);
        assert_eq!(tz.offset_at(ts(2026, 10, 25, 1)), 3600);
        assert_eq!(tz.offset_at(ts(2026, 12, 5, 0)), 3600);
        // Hémisphère sud : l'été chevauche le nouvel an.
        let (std, dst, rules) = posix("AEST-10AEDT,M10.1.0,M4.1.0/3").unwrap();
        let (a, b) = rules.unwrap();
        let tz = Tz {
            transitions: Vec::new(),
            first: std,
            rule: Some((std, dst, a, b)),
        };
        assert_eq!(tz.offset_at(ts(2026, 1, 15, 0)), 39_600);
        assert_eq!(tz.offset_at(ts(2026, 7, 15, 0)), 36_000);
        // Décalages négatifs et noms entre chevrons.
        assert_eq!(posix("EST5EDT,M3.2.0,M11.1.0").unwrap().0, -18_000);
        assert_eq!(posix("<-03>3").unwrap(), (-10_800, -10_800, None));
    }

    #[test]
    fn system_zone_files_are_read_when_present() {
        assert_eq!(Tz::load("UTC").unwrap().offset_at(0), 0);
        assert!(Tz::load("../etc/passwd").is_err());
        assert!(Tz::load("Nowhere/City").is_err());
        if let Ok(tz) = Tz::load("Europe/Paris") {
            assert_eq!(tz.offset_at(ts(2026, 7, 1, 12)), 7200);
            assert_eq!(tz.offset_at(ts(2026, 12, 5, 0)), 3600);
            assert_eq!(tz.offset_at(ts(1995, 1, 15, 0)), 3600);
        }
        if let Ok(tz) = Tz::load("Asia/Tokyo") {
            assert_eq!(tz.offset_at(ts(2026, 7, 1, 12)), 32_400);
        }
    }

    #[test]
    fn a_local_hour_becomes_its_instant() {
        let day = |y, m, d| days_from_civil(y, m, d) * 86_400;
        let paris = Tz::from_posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
        let tz = Some(&paris);
        let h = 3600;
        // 9 h locales : 07:00 UTC en été, 08:00 en hiver, y compris les deux
        // jours de changement d'heure (rapport n° 9 du testeur).
        assert_eq!(from_local(tz, day(2026, 3, 29) + 9 * h), ts(2026, 3, 29, 7));
        assert_eq!(from_local(tz, day(2026, 10, 25) + 9 * h), ts(2026, 10, 25, 8));
        assert_eq!(from_local(tz, day(2026, 12, 7) + 9 * h), ts(2026, 12, 7, 8));
        // 02:30 n'existe pas le 29 mars : 03:30, soit 01:30 UTC.
        assert_eq!(
            from_local(tz, day(2026, 3, 29) + 2 * h + 1800),
            ts(2026, 3, 29, 1) + 1800
        );
        // 02:30 existe deux fois le 25 octobre : la première, 00:30 UTC.
        assert_eq!(
            from_local(tz, day(2026, 10, 25) + 2 * h + 1800),
            ts(2026, 10, 25, 0) + 1800
        );
        assert_eq!(from_local(None, day(2026, 3, 29) + 9 * h), ts(2026, 3, 29, 9));
    }

    #[test]
    fn days_start_at_local_midnight() {
        let day = |y, m, d| days_from_civil(y, m, d) as i32;
        // UTC : minuit.
        assert_eq!(day_start(None, day(2026, 3, 29)), ts(2026, 3, 29, 0));
        let paris = Tz::from_posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
        let tz = Some(&paris);
        // Hiver : UTC+1 ; été : UTC+2. Le 29 mars 2026 dure 23 heures, le
        // 25 octobre 25 heures.
        assert_eq!(day_start(tz, day(2026, 3, 29)), ts(2026, 3, 28, 23));
        assert_eq!(day_start(tz, day(2026, 3, 30)), ts(2026, 3, 29, 22));
        assert_eq!(day_start(tz, day(2026, 10, 25)), ts(2026, 10, 24, 22));
        assert_eq!(day_start(tz, day(2026, 10, 26)), ts(2026, 10, 25, 23));
        assert_eq!(day_start(tz, day(2026, 7, 1)), ts(2026, 6, 30, 22));
        // Aller et retour : le début d'un jour est dans ce jour, la seconde
        // d'avant dans le précédent.
        for d in day(2026, 1, 1)..day(2027, 1, 2) {
            let start = day_start(tz, d);
            assert_eq!(day_of(tz, start * 1_000_000), d);
            assert_eq!(day_of(tz, start * 1_000_000 - 1), d - 1);
        }
        // Avance d'heure à minuit (pas de 00:00 ce jour-là) : le jour commence
        // à l'instant du changement. Recul à minuit : au premier des deux minuits.
        let gap = Tz::from_posix("<-03>3<-02>,M9.1.0/0,M4.1.0/0").unwrap();
        let tz = Some(&gap);
        for d in day(2026, 1, 1)..day(2027, 1, 2) {
            let start = day_start(tz, d);
            assert_eq!(day_of(tz, start * 1_000_000), d, "{d}");
            assert_eq!(day_of(tz, start * 1_000_000 - 1), d - 1, "{d}");
        }
        assert_eq!(day_start(tz, day(2026, 9, 6)), ts(2026, 9, 6, 3));
        assert_eq!(local_secs(tz, ts(2026, 9, 6, 3) * 1_000_000), ts(2026, 9, 6, 1));
    }
}

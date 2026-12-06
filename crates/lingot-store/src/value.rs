//! Valeurs et types du langage, avec leur forme texte (URL, formulaire, JSON).

use std::cmp::Ordering;

/// Type d'une colonne ou d'un paramètre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColType {
    Id,
    Int,
    Bool,
    Text,
    Date,
    Timestamp,
    /// Indice de l'énumération dans le schéma.
    Enum(u16),
    /// Durée : type d'expression seulement, que le compilateur ne donne
    /// jamais à une colonne ni à un paramètre. À l'exécution, c'est un
    /// `Value::Int` en microsecondes, l'unité des `timestamp`.
    Interval,
}

/// Une valeur à l'exécution.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Id(u64),
    Int(i64),
    Bool(bool),
    Text(Box<str>),
    /// Jours depuis le 1970-01-01.
    Date(i32),
    /// Microsecondes depuis l'époque Unix, UTC.
    Ts(i64),
    /// Rang de la valeur dans son énumération.
    Enum(u8),
    /// Lignes imbriquées (`array(select ...)`, lignes d'une vue).
    List(Vec<Vec<Value>>),
}

impl Value {
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    pub fn text(s: &str) -> Value {
        Value::Text(s.into())
    }

    /// Compare deux valeurs de même type. `None` si l'une est nulle.
    pub fn compare(&self, other: &Value) -> Option<Ordering> {
        Some(match (self, other) {
            (Value::Id(a), Value::Id(b)) => a.cmp(b),
            (Value::Int(a), Value::Int(b)) => a.cmp(b),
            (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
            (Value::Text(a), Value::Text(b)) => a.as_bytes().cmp(b.as_bytes()),
            (Value::Date(a), Value::Date(b)) => a.cmp(b),
            (Value::Ts(a), Value::Ts(b)) => a.cmp(b),
            (Value::Enum(a), Value::Enum(b)) => a.cmp(b),
            _ => return None,
        })
    }
}

/// Jours depuis l'époque pour une date civile (calendrier grégorien proleptique).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = (m as u64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe as i64 - 719468
}

/// Date civile pour un nombre de jours depuis l'époque.
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

fn digits(b: &[u8]) -> Option<u32> {
    if b.is_empty() || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut n = 0u32;
    for c in b {
        n = n.checked_mul(10)?.checked_add((c - b'0') as u32)?;
    }
    Some(n)
}

/// Bornes d'une date, en jours depuis l'époque : `0000-01-01` et
/// `9999-12-31`, ce que la forme `AAAA-MM-JJ` sait écrire.
pub const DATE_MIN: i32 = -719_528;
pub const DATE_MAX: i32 = 2_932_896;

/// Bornes d'un instant, en microsecondes : les mêmes années que les dates.
pub const TS_MIN: i64 = DATE_MIN as i64 * 86_400_000_000;
pub const TS_MAX: i64 = (DATE_MAX as i64 + 1) * 86_400_000_000 - 1;

/// Lit `AAAA-MM-JJ`.
pub fn parse_date(s: &str) -> Option<i32> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y = digits(&b[0..4])? as i64;
    let m = digits(&b[5..7])?;
    let d = digits(&b[8..10])?;
    if !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m) {
        return None;
    }
    Some(days_from_civil(y, m, d) as i32)
}

pub fn format_date(days: i32, out: &mut String) {
    let (y, m, d) = civil_from_days(days as i64);
    push_num(out, y.max(0) as u64, 4);
    out.push('-');
    push_num(out, m as u64, 2);
    out.push('-');
    push_num(out, d as u64, 2);
}

fn push_num(out: &mut String, n: u64, width: usize) {
    let mut buf = [b'0'; 20];
    let mut i = 20;
    let mut n = n;
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    while 20 - i < width {
        i -= 1;
    }
    out.push_str(std::str::from_utf8(&buf[i..]).unwrap_or("0"));
}

/// Lit un instant RFC 3339 : `AAAA-MM-JJTHH:MM:SS[.fraction](Z|±HH:MM)`.
pub fn parse_timestamp(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 || !(b[10] == b'T' || b[10] == b't' || b[10] == b' ') {
        return None;
    }
    let days = parse_date(&s[0..10])? as i64;
    if b[13] != b':' || b[16] != b':' {
        return None;
    }
    let h = digits(&b[11..13])? as i64;
    let mi = digits(&b[14..16])? as i64;
    let sec = digits(&b[17..19])? as i64;
    if h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    let mut i = 19;
    let mut micros = 0i64;
    if b[i] == b'.' {
        i += 1;
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            if i - start < 6 {
                micros = micros * 10 + (b[i] - b'0') as i64;
            }
            i += 1;
        }
        if i == start {
            return None;
        }
        for _ in (i - start)..6 {
            micros *= 10;
        }
    }
    if i >= b.len() {
        return None;
    }
    let offset_secs = match b[i] {
        b'Z' | b'z' if i + 1 == b.len() => 0,
        sign @ (b'+' | b'-') if i + 6 == b.len() && b[i + 3] == b':' => {
            let oh = digits(&b[i + 1..i + 3])? as i64;
            let om = digits(&b[i + 4..i + 6])? as i64;
            if oh > 23 || om > 59 {
                return None;
            }
            let o = oh * 3600 + om * 60;
            if sign == b'+' { o } else { -o }
        }
        _ => return None,
    };
    Some((days * 86400 + h * 3600 + mi * 60 + sec - offset_secs) * 1_000_000 + micros)
}

pub fn format_timestamp(micros: i64, out: &mut String) {
    let secs = micros.div_euclid(1_000_000);
    let frac = micros.rem_euclid(1_000_000);
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    format_date(days as i32, out);
    out.push('T');
    push_num(out, (rem / 3600) as u64, 2);
    out.push(':');
    push_num(out, (rem % 3600 / 60) as u64, 2);
    out.push(':');
    push_num(out, (rem % 60) as u64, 2);
    if frac != 0 {
        out.push('.');
        push_num(out, frac as u64, 6);
    }
    out.push('Z');
}

/// Instant courant, en microsecondes.
pub fn now_micros() -> i64 {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_micros() as i64,
        Err(_) => 0,
    }
}

/// Jour d'un instant dans le fuseau de l'application (UTC par défaut).
pub fn day_of(micros: i64) -> i32 {
    let secs = micros.div_euclid(1_000_000);
    (secs + i64::from(crate::tz::offset_at(secs))).div_euclid(86_400) as i32
}

/// Lit la forme texte d'une valeur de type `ty`. `enums[i]` liste les valeurs
/// de l'énumération `i`.
pub fn parse_text(ty: ColType, s: &str, enums: &[Vec<String>]) -> Option<Value> {
    Some(match ty {
        ColType::Id => {
            if s.is_empty() || s.len() > 20 || !s.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            Value::Id(s.parse().ok()?)
        }
        ColType::Int => {
            let d = s.strip_prefix('-').unwrap_or(s);
            if d.is_empty() || !d.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            Value::Int(s.parse().ok()?)
        }
        ColType::Bool => match s {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ => return None,
        },
        ColType::Text => Value::text(s),
        ColType::Date => Value::Date(parse_date(s)?),
        ColType::Timestamp => Value::Ts(parse_timestamp(s)?),
        // Une durée n'a pas de forme texte : elle n'entre ni ne sort.
        ColType::Interval => return None,
        ColType::Enum(e) => {
            let rank = enums.get(e as usize)?.iter().position(|v| v == s)?;
            Value::Enum(rank as u8)
        }
    })
}

/// Écrit la forme texte d'une valeur scalaire. Rien pour `null` et les listes.
pub fn write_text(v: &Value, ty: ColType, enums: &[Vec<String>], out: &mut String) {
    match v {
        Value::Null | Value::List(_) => {}
        Value::Id(n) => push_num(out, *n, 1),
        Value::Int(n) => {
            if *n < 0 {
                out.push('-');
            }
            push_num(out, n.unsigned_abs(), 1);
        }
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Text(s) => out.push_str(s),
        Value::Date(d) => format_date(*d, out),
        Value::Ts(t) => format_timestamp(*t, out),
        Value::Enum(r) => {
            if let ColType::Enum(e) = ty
                && let Some(name) = enums.get(e as usize).and_then(|vs| vs.get(*r as usize))
            {
                out.push_str(name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        for (s, days) in [
            ("1970-01-01", 0),
            ("1970-01-02", 1),
            ("2000-02-29", 11016),
            ("2026-12-04", 20791),
        ] {
            assert_eq!(parse_date(s), Some(days), "{s}");
            let mut out = String::new();
            format_date(days, &mut out);
            assert_eq!(out, s);
        }
        for bad in [
            "2026-02-30",
            "2026-13-01",
            "2026-1-01",
            "26-01-01",
            "2026/01/01",
            "",
            "2025-02-29",
        ] {
            assert_eq!(parse_date(bad), None, "{bad}");
        }
        for d in (-800_000..800_000).step_by(997) {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
    }

    #[test]
    fn timestamps_round_trip() {
        let t = parse_timestamp("2026-11-03T10:15:00Z").unwrap();
        let mut out = String::new();
        format_timestamp(t, &mut out);
        assert_eq!(out, "2026-11-03T10:15:00Z");
        assert_eq!(parse_timestamp("2026-11-03T12:15:00+02:00"), Some(t));
        assert_eq!(parse_timestamp("2026-11-03T10:15:00.5Z"), Some(t + 500_000));
        let mut out = String::new();
        format_timestamp(t + 500_000, &mut out);
        assert_eq!(out, "2026-11-03T10:15:00.500000Z");
        assert_eq!(parse_timestamp("1970-01-01T00:00:00Z"), Some(0));
        for bad in ["2026-11-03", "2026-11-03T10:15:00", "2026-11-03T25:00:00Z", "x"] {
            assert_eq!(parse_timestamp(bad), None, "{bad}");
        }
        assert_eq!(day_of(t), parse_date("2026-11-03").unwrap());
    }

    #[test]
    fn text_forms() {
        let enums = vec![vec!["low".to_string(), "high".to_string()]];
        assert_eq!(parse_text(ColType::Id, "42", &enums), Some(Value::Id(42)));
        assert_eq!(parse_text(ColType::Id, "-1", &enums), None);
        assert_eq!(parse_text(ColType::Id, "1 OR 1=1", &enums), None);
        assert_eq!(parse_text(ColType::Int, "-7", &enums), Some(Value::Int(-7)));
        assert_eq!(parse_text(ColType::Int, "+7", &enums), None);
        assert_eq!(parse_text(ColType::Bool, "true", &enums), Some(Value::Bool(true)));
        assert_eq!(parse_text(ColType::Bool, "1", &enums), None);
        assert_eq!(parse_text(ColType::Enum(0), "high", &enums), Some(Value::Enum(1)));
        assert_eq!(parse_text(ColType::Enum(0), "urgent", &enums), None);
        let mut out = String::new();
        write_text(&Value::Enum(1), ColType::Enum(0), &enums, &mut out);
        write_text(&Value::Int(-12), ColType::Int, &enums, &mut out);
        write_text(&Value::Id(0), ColType::Id, &enums, &mut out);
        assert_eq!(out, "high-120");
    }
}

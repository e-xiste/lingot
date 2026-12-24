//! Valeurs et types du langage, avec leur forme texte (URL, formulaire, JSON).

use std::cmp::Ordering;
use std::sync::Arc;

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
    /// Fichier téléversé : colonne ou paramètre d'action. Ni clé, ni tri, ni
    /// comparaison : le compilateur ne le laisse lire que par `file_name`,
    /// `file_size` et `file_type`.
    File,
    /// `decimal(s)` : nombre à virgule fixe, `s` chiffres après la virgule
    /// (1 à `DECIMAL_MAX_SCALE`). À l'exécution, c'est un `Value::Int` mis à
    /// l'échelle (`12.50` en `decimal(2)` vaut 1250) : même rangement, même
    /// clé d'index et même ordre qu'un `int`. Seul le type dit où est la
    /// virgule ; jamais de flottant.
    Decimal(u8),
    /// `json` : un document JSON (toute valeur racine). À l'exécution, c'est
    /// un `Value::Text` qui porte sa forme compacte (`lingot_syntax::json::
    /// canonical`) : rangé comme un texte, il n'est ni clé, ni tri, ni
    /// comparaison ; le compilateur ne le laisse lire que par `json_text`,
    /// `json_int`, `json_decimal`, `json_bool` et `json_get`.
    Json,
}

/// Plus grande échelle d'un `decimal(s)`.
pub const DECIMAL_MAX_SCALE: u8 = 9;

/// `10^k`, pour `k` jusqu'à 18.
pub const fn pow10(k: u8) -> i64 {
    10i64.pow(k as u32)
}

/// Lit un décimal d'échelle `scale` : `-?[0-9]+(\.[0-9]{1,scale})?`. Ni
/// exposant, ni espace, ni virgule, ni signe `+`, ni séparateur ; plus de
/// `scale` décimales est refusé, jamais arrondi. `None` aussi quand la valeur
/// ne tient pas sur 64 bits.
pub fn parse_decimal(s: &str, scale: u8) -> Option<i64> {
    let (neg, body) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s),
    };
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    let all_digits = |t: &str| !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit());
    if !all_digits(int) {
        return None;
    }
    let frac = match frac {
        Some(f) if !all_digits(f) || f.len() > usize::from(scale) => return None,
        Some(f) => f,
        None => "",
    };
    // Accumulé en négatif : `i64::MIN` se lit sans débordement.
    let mut n = 0i64;
    for c in int.bytes().chain(frac.bytes()) {
        n = n.checked_mul(10)?.checked_sub(i64::from(c - b'0'))?;
    }
    for _ in frac.len()..usize::from(scale) {
        n = n.checked_mul(10)?;
    }
    if neg { Some(n) } else { n.checked_neg() }
}

/// Écrit un décimal : toujours `scale` décimales, point décimal (`12.50`,
/// `0.05`, `-3.00`).
pub fn format_decimal(n: i64, scale: u8, out: &mut String) {
    if n < 0 {
        out.push('-');
    }
    let abs = n.unsigned_abs();
    let unit = 10u64.pow(u32::from(scale));
    push_num(out, abs / unit, 1);
    if scale > 0 {
        out.push('.');
        push_num(out, abs % unit, usize::from(scale));
    }
}

/// Quotient arrondi au plus proche, la moitié loin de zéro (`0.5` donne 1,
/// `-0.5` donne -1, `2.5` donne 3). `None` : diviseur nul, ou résultat hors
/// des 64 bits.
pub fn round_div(num: i128, den: i128) -> Option<i64> {
    if den == 0 {
        return None;
    }
    let (q, r) = (num / den, num % den);
    // `|r| * 2 >= |den|` sans débordement : les opérandes viennent de
    // produits de deux `i64` au plus.
    let away = r.unsigned_abs() * 2 >= den.unsigned_abs();
    let q = if away {
        if (num < 0) == (den < 0) { q + 1 } else { q - 1 }
    } else {
        q
    };
    i64::try_from(q).ok()
}

/// Type reconnu au début du contenu d'un fichier, jamais à son nom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Unknown,
    Pdf,
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl FileKind {
    /// Reconnaît le type aux premiers octets du contenu.
    pub fn sniff(content: &[u8]) -> FileKind {
        if content.starts_with(b"%PDF-") {
            FileKind::Pdf
        } else if content.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
            FileKind::Png
        } else if content.starts_with(&[0xFF, 0xD8, 0xFF]) {
            FileKind::Jpeg
        } else if content.starts_with(b"GIF87a") || content.starts_with(b"GIF89a") {
            FileKind::Gif
        } else if content.len() >= 12 && &content[..4] == b"RIFF" && &content[8..12] == b"WEBP" {
            FileKind::Webp
        } else {
            FileKind::Unknown
        }
    }

    /// Valeur de `file_type(f)` ; `None` pour un type non reconnu.
    pub fn name(self) -> Option<&'static str> {
        Some(match self {
            FileKind::Unknown => return None,
            FileKind::Pdf => "pdf",
            FileKind::Png => "png",
            FileKind::Jpeg => "jpeg",
            FileKind::Gif => "gif",
            FileKind::Webp => "webp",
        })
    }

    /// `Content-Type` d'un téléchargement : jamais un type exécutable.
    pub fn content_type(self) -> &'static str {
        match self {
            FileKind::Unknown => "application/octet-stream",
            FileKind::Pdf => "application/pdf",
            FileKind::Png => "image/png",
            FileKind::Jpeg => "image/jpeg",
            FileKind::Gif => "image/gif",
            FileKind::Webp => "image/webp",
        }
    }

    pub fn code(self) -> u8 {
        match self {
            FileKind::Unknown => 0,
            FileKind::Pdf => 1,
            FileKind::Png => 2,
            FileKind::Jpeg => 3,
            FileKind::Gif => 4,
            FileKind::Webp => 5,
        }
    }

    pub fn from_code(c: u8) -> FileKind {
        match c {
            1 => FileKind::Pdf,
            2 => FileKind::Png,
            3 => FileKind::Jpeg,
            4 => FileKind::Gif,
            5 => FileKind::Webp,
            _ => FileKind::Unknown,
        }
    }
}

/// Nombre maximal de caractères du nom d'un fichier. 1 024 depuis le
/// 24 décembre 2026 (issue #11) : à 255, un nom plus long arrivait tronqué à
/// l'action, qui ne pouvait pas le refuser ; elle décide désormais
/// (`check length(file_name(:f)) <= 255 else 'name_too_long'`). Seul
/// l'export, qui écrit sur disque, raccourcit à 255 octets.
pub const FILE_NAME_MAX_CHARS: usize = 1024;

/// Nom d'affichage d'un fichier : le dernier segment du nom d'origine (tout ce
/// qui précède le dernier `/` ou `\` est retiré), sans caractère de contrôle
/// ni marque de sens d'écriture (un nom ne s'affiche pas à l'envers), tronqué
/// à `FILE_NAME_MAX_CHARS` caractères. Jamais un chemin.
pub fn clean_file_name(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or("");
    last.chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
        .take(FILE_NAME_MAX_CHARS)
        .collect()
}

/// Un fichier. Dans une ligne : une référence (`blob`), le nom, la taille et
/// le type reconnu, sans le contenu. Dans un paramètre d'action : le contenu,
/// que l'écriture de la ligne range dans l'arbre des fichiers.
#[derive(Clone, Debug, PartialEq)]
pub struct FileValue {
    /// Clé du contenu dans l'arbre des fichiers ; 0 tant qu'il n'est pas rangé.
    pub blob: u64,
    pub name: Box<str>,
    /// Taille du contenu, en octets.
    pub size: u64,
    pub kind: FileKind,
    /// Le contenu, pour un fichier reçu en mémoire et pas encore rangé :
    /// l'écriture de la ligne le range dans le magasin d'objets.
    pub content: Option<Arc<[u8]>>,
    /// L'empreinte d'un fichier reçu déjà rangé dans le magasin (reçu en
    /// flux par le serveur), pas encore référencé par une ligne.
    pub object: Option<crate::objects::Sha>,
}

impl FileValue {
    /// Un fichier reçu : nom nettoyé, type reconnu au contenu.
    pub fn received(raw_name: &str, content: &[u8]) -> FileValue {
        FileValue {
            blob: 0,
            name: clean_file_name(raw_name).into(),
            size: content.len() as u64,
            kind: FileKind::sniff(content),
            content: Some(content.into()),
            object: None,
        }
    }

    /// Un fichier reçu en flux, déjà rangé dans le magasin sous `sha`.
    pub fn placed(raw_name: &str, sha: crate::objects::Sha, size: u64, kind: FileKind) -> FileValue {
        FileValue {
            blob: 0,
            name: clean_file_name(raw_name).into(),
            size,
            kind,
            content: None,
            object: Some(sha),
        }
    }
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
    /// Fichier téléversé.
    File(Box<FileValue>),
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
/// de l'énumération `i`. Le document `null` d'un `json` donne `Value::Null`,
/// comme le `null` de l'API (rapport n° 29, M3) : l'appelant le traite comme
/// une valeur absente.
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
        // Un fichier n'a pas de forme texte : il arrive par un formulaire.
        ColType::Interval | ColType::File => return None,
        ColType::Enum(e) => {
            let rank = enums.get(e as usize)?.iter().position(|v| v == s)?;
            Value::Enum(rank as u8)
        }
        ColType::Decimal(scale) => Value::Int(parse_decimal(s, scale)?),
        // Le texte d'un document : analysé, rangé sous forme compacte.
        ColType::Json => match lingot_syntax::json::canonical(s)? {
            doc if doc == "null" => Value::Null,
            doc => Value::Text(doc.into()),
        },
    })
}

/// Écrit la forme texte d'une valeur scalaire. Rien pour `null` et les listes.
/// Un `Value::Int` de type `decimal(s)` s'écrit avec sa virgule.
pub fn write_text(v: &Value, ty: ColType, enums: &[Vec<String>], out: &mut String) {
    match v {
        Value::Null | Value::List(_) | Value::File(_) => {}
        Value::Id(n) => push_num(out, *n, 1),
        Value::Int(n) => match ty {
            ColType::Decimal(scale) => format_decimal(*n, scale, out),
            _ => {
                if *n < 0 {
                    out.push('-');
                }
                push_num(out, n.unsigned_abs(), 1);
            }
        },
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
    fn file_type_is_sniffed_from_the_first_bytes() {
        let cases: [(&[u8], Option<&str>); 14] = [
            (b"%PDF-1.7\n", Some("pdf")),
            (b"%PDF-", Some("pdf")),
            (b"%PDF", None),
            (b" %PDF-1.7", None),
            (b"\x89PNG\r\n\x1a\n\0\0", Some("png")),
            (b"\x89PNG\r\n\x1a", None),
            (b"\xff\xd8\xff\xe0", Some("jpeg")),
            (b"\xff\xd8", None),
            (b"GIF87a", Some("gif")),
            (b"GIF89a..", Some("gif")),
            (b"GIF88a", None),
            (b"RIFF\x01\x02\x03\x04WEBPVP8 ", Some("webp")),
            (b"RIFF\x01\x02\x03\x04WAVE", None),
            (b"<!doctype html><script>", None),
        ];
        for (content, kind) in cases {
            assert_eq!(FileKind::sniff(content).name(), kind, "{content:?}");
        }
        assert_eq!(FileKind::sniff(b"").name(), None);
        // Un type non reconnu n'est jamais servi sous un type affichable.
        assert_eq!(FileKind::Unknown.content_type(), "application/octet-stream");
        for k in [
            FileKind::Unknown,
            FileKind::Pdf,
            FileKind::Png,
            FileKind::Jpeg,
            FileKind::Gif,
            FileKind::Webp,
        ] {
            assert_eq!(FileKind::from_code(k.code()), k);
            assert!(!k.content_type().contains("html") && !k.content_type().contains("svg"));
        }
        assert_eq!(FileKind::from_code(200), FileKind::Unknown);
    }

    #[test]
    fn file_names_are_display_text() {
        for (raw, clean) in [
            ("a.pdf", "a.pdf"),
            ("../../etc/passwd", "passwd"),
            ("C:\\x\\y.pdf", "y.pdf"),
            ("/a/b\\c/d.png", "d.png"),
            ("dir/", ""),
            ("..", ".."),
            ("a\r\nb\tc\0d\u{7f}e\u{85}.pdf", "abcde.pdf"),
            ("a\"b'<>&.pdf", "a\"b'<>&.pdf"),
            ("fdp.\u{202e}exe", "fdp.exe"),
            ("été 文.pdf", "été 文.pdf"),
        ] {
            assert_eq!(clean_file_name(raw), clean, "{raw:?}");
        }
        // Règle changée le 24 décembre 2026 (issue #11) : 1 024 caractères.
        assert_eq!(clean_file_name(&"é".repeat(300)).chars().count(), 300);
        assert_eq!(clean_file_name(&"é".repeat(1100)).chars().count(), 1024);
        let f = FileValue::received("x/../y.pdf", b"\x89PNG\r\n\x1a\n");
        assert_eq!((&*f.name, f.size, f.kind, f.blob), ("y.pdf", 8, FileKind::Png, 0));
    }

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

    #[test]
    fn decimals_parse_strictly() {
        for (s, scale, n) in [
            ("12.50", 2, 1250),
            ("12.5", 2, 1250),
            ("12", 2, 1200),
            ("0.05", 2, 5),
            ("-0.5", 2, -50),
            ("-3", 2, -300),
            ("-0.00", 2, 0),
            ("007.10", 2, 710),
            ("1.2345", 4, 12345),
            ("0.000000001", 9, 1),
            ("92233720368547758.07", 2, i64::MAX),
            ("-92233720368547758.08", 2, i64::MIN),
            ("9223372036.854775807", 9, i64::MAX),
            ("-9223372036.854775808", 9, i64::MIN),
        ] {
            assert_eq!(parse_decimal(s, scale), Some(n), "{s}");
            assert_eq!(parse_text(ColType::Decimal(scale), s, &[]), Some(Value::Int(n)), "{s}");
        }
        for bad in [
            "",
            "-",
            ".",
            ".5",
            "3.",
            "-.5",
            "+1.5",
            "1.234",
            "1.2.3",
            "1,5",
            "1 000",
            "1_000",
            "1e2",
            "1.5e1",
            "1E2",
            " 1.5",
            "1.5 ",
            "1.5\n",
            "--1",
            "1-",
            "0x10",
            "NaN",
            "inf",
            "١.٥",
            "1.٥",
            "12.50€",
            "1'000.00",
            "1.-5",
            "92233720368547758.08",
            "-92233720368547758.09",
            "99999999999999999999",
            "1.000",
        ] {
            assert_eq!(parse_decimal(bad, 2), None, "{bad:?}");
            assert_eq!(parse_text(ColType::Decimal(2), bad, &[]), None, "{bad:?}");
        }
        // Plus de décimales que l'échelle : refusé, même quand ce sont des zéros.
        assert_eq!(parse_decimal("1.50", 1), None);
        assert_eq!(parse_decimal("1.5", 1), Some(15));
    }

    #[test]
    fn decimals_print_every_digit() {
        for (n, scale, s) in [
            (1250, 2, "12.50"),
            (5, 2, "0.05"),
            (-300, 2, "-3.00"),
            (-5, 2, "-0.05"),
            (0, 2, "0.00"),
            (12345, 4, "1.2345"),
            (1, 9, "0.000000001"),
            (i64::MAX, 2, "92233720368547758.07"),
            (i64::MIN, 2, "-92233720368547758.08"),
            (i64::MIN, 9, "-9223372036.854775808"),
        ] {
            let mut out = String::new();
            write_text(&Value::Int(n), ColType::Decimal(scale), &[], &mut out);
            assert_eq!(out, s);
            // Ce qui est écrit se relit à l'identique.
            assert_eq!(parse_decimal(&out, scale), Some(n));
        }
        // Un `int` garde sa forme.
        let mut out = String::new();
        write_text(&Value::Int(1250), ColType::Int, &[], &mut out);
        assert_eq!(out, "1250");
    }

    /// Un `json` se lit sur son texte, se range compact et s'écrit tel quel.
    #[test]
    fn json_values_are_stored_compact() {
        let v = parse_text(ColType::Json, " { \"a\" : [1, \"x\"] } ", &[]);
        assert_eq!(v, Some(Value::text(r#"{"a":[1,"x"]}"#)));
        let mut out = String::new();
        write_text(&v.unwrap(), ColType::Json, &[], &mut out);
        assert_eq!(out, r#"{"a":[1,"x"]}"#);
        for bad in ["", "{", "{\"a\":1,\"a\":1}", "abc", "[1,]"] {
            assert_eq!(parse_text(ColType::Json, bad, &[]), None, "{bad}");
        }
        assert_eq!(parse_text(ColType::Json, "\"\"", &[]), Some(Value::text("\"\"")));
    }

    /// Le document `null` est la valeur nulle, quel que soit le canal
    /// (rapport n° 29, M3) ; la chaîne `"null"` reste un document.
    #[test]
    fn the_null_document_is_the_null_value() {
        assert_eq!(parse_text(ColType::Json, "null", &[]), Some(Value::Null));
        assert_eq!(parse_text(ColType::Json, " null\n", &[]), Some(Value::Null));
        assert_eq!(
            parse_text(ColType::Json, "\"null\"", &[]),
            Some(Value::text("\"null\""))
        );
        assert_eq!(parse_text(ColType::Json, "[null]", &[]), Some(Value::text("[null]")));
    }

    #[test]
    fn round_div_rounds_half_away_from_zero() {
        // 0.5, -0.5, 2.5, 2.4999 et leurs voisins, comme quotients.
        for (num, den, q) in [
            (5i128, 10i128, 1i64),
            (-5, 10, -1),
            (25, 10, 3),
            (-25, 10, -3),
            (24_999, 10_000, 2),
            (-24_999, 10_000, -2),
            (4, 10, 0),
            (-4, 10, 0),
            (15, 10, 2),
            (14, 10, 1),
            (0, 7, 0),
            (1, 3, 0),
            (2, 3, 1),
            (-2, 3, -1),
            (2, -3, -1),
            (-2, -3, 1),
            (1, 2, 1),
            (-1, 2, -1),
            (1, -2, -1),
            (7, 1, 7),
        ] {
            assert_eq!(round_div(num, den), Some(q), "{num} / {den}");
        }
        assert_eq!(round_div(1, 0), None);
        // Bornes de `i64`.
        let (max, min) = (i128::from(i64::MAX), i128::from(i64::MIN));
        assert_eq!(round_div(max, 1), Some(i64::MAX));
        assert_eq!(round_div(min, 1), Some(i64::MIN));
        assert_eq!(round_div(max + 1, 1), None);
        assert_eq!(round_div(min - 1, 1), None);
        assert_eq!(round_div(max * 10 + 4, 10), Some(i64::MAX));
        assert_eq!(round_div(max * 10 + 5, 10), None);
        assert_eq!(round_div(min * 10 - 4, 10), Some(i64::MIN));
        assert_eq!(round_div(min * 10 - 5, 10), None);
        assert_eq!(round_div(max, 10), Some(922_337_203_685_477_581));
        assert_eq!(round_div(min, 10), Some(-922_337_203_685_477_581));
        assert_eq!(round_div(max, 2), Some(4_611_686_018_427_387_904));
        assert_eq!(round_div(min, -1), None);
        assert_eq!(pow10(0), 1);
        assert_eq!(pow10(18), 1_000_000_000_000_000_000);
    }
}

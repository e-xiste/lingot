//! Traductions (8 décembre 2026) : langues connues de Lingot, catalogues de
//! messages `messages/<code>.toml`, vérification croisée des catalogues et
//! des gabarits, mise en forme des nombres et des dates d'une langue.
//!
//! Tout est décidé à la compilation : chaque clé appelée existe dans chaque
//! langue avec les mêmes paramètres, chaque clé déclarée est appelée, et une
//! application à plusieurs langues n'écrit aucun texte en dur dans ses
//! gabarits. À l'exécution, il ne reste qu'à choisir la langue de la
//! requête et à assembler des morceaux déjà découpés.

use lingot_syntax::diag::clip;
use lingot_syntax::template::Template;
use lingot_syntax::{Diagnostic, Span};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Règle du pluriel d'une langue, sur les nombres entiers (formes `one` et
/// `other` seulement : les langues qui en ont d'autres sont hors v0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plural {
    /// Une seule forme, `other` (japonais, chinois, coréen).
    Other,
    /// `one` pour 1 (et -1), `other` sinon.
    One,
    /// `one` pour 0 et 1, `other` sinon (français, portugais).
    ZeroOne,
}

/// Une langue que Lingot sait servir : règle du pluriel, séparateurs des
/// nombres, noms des mois et formes d'une date (motifs : `{d}` jour, `{m}`
/// mois en chiffres, `{M}` nom du mois, `{y}` année, `{H}` heure 0-23,
/// `{HH}` sur deux chiffres, `{h}` heure 1-12, `{mm}` minutes, `{a}`
/// AM ou PM).
#[derive(Debug)]
pub struct Locale {
    pub code: &'static str,
    pub plural: Plural,
    pub decimal: &'static str,
    pub group: &'static str,
    /// Nombre de chiffres de la partie entière à partir duquel les groupes
    /// de trois sont séparés (4, ou 5 en espagnol : `1234`, `12.345`).
    pub min_group: usize,
    pub months: [&'static str; 12],
    pub date: &'static str,
    pub datetime: &'static str,
}

/// Une devise de `{{money}}` : code ISO 4217, symbole écrit, décimales de sa
/// plus petite unité.
pub struct Currency {
    pub code: &'static str,
    pub symbol: &'static str,
    pub decimals: u8,
}

/// Les devises de `{{money}}`.
pub const CURRENCIES: &[Currency] = &[
    Currency {
        code: "EUR",
        symbol: "€",
        decimals: 2,
    },
    Currency {
        code: "USD",
        symbol: "$",
        decimals: 2,
    },
    Currency {
        code: "GBP",
        symbol: "£",
        decimals: 2,
    },
    Currency {
        code: "CHF",
        symbol: "CHF",
        decimals: 2,
    },
    Currency {
        code: "CAD",
        symbol: "CA$",
        decimals: 2,
    },
    Currency {
        code: "AUD",
        symbol: "A$",
        decimals: 2,
    },
    Currency {
        code: "JPY",
        symbol: "¥",
        decimals: 0,
    },
    Currency {
        code: "CNY",
        symbol: "CN¥",
        decimals: 2,
    },
    Currency {
        code: "KRW",
        symbol: "₩",
        decimals: 0,
    },
    Currency {
        code: "SEK",
        symbol: "SEK",
        decimals: 2,
    },
    Currency {
        code: "NOK",
        symbol: "NOK",
        decimals: 2,
    },
    Currency {
        code: "DKK",
        symbol: "DKK",
        decimals: 2,
    },
    Currency {
        code: "PLN",
        symbol: "PLN",
        decimals: 2,
    },
    Currency {
        code: "BRL",
        symbol: "R$",
        decimals: 2,
    },
    Currency {
        code: "MXN",
        symbol: "MX$",
        decimals: 2,
    },
    Currency {
        code: "INR",
        symbol: "₹",
        decimals: 2,
    },
    Currency {
        code: "MAD",
        symbol: "MAD",
        decimals: 2,
    },
    Currency {
        code: "XOF",
        symbol: "F\u{202f}CFA",
        decimals: 0,
    },
];

const NO_MONTHS: [&str; 12] = ["", "", "", "", "", "", "", "", "", "", "", ""];

/// Les langues de v0, données tirées de CLDR (formes longues).
pub const LOCALES: &[Locale] = &[
    Locale {
        code: "en",
        plural: Plural::One,
        decimal: ".",
        group: ",",
        min_group: 4,
        months: [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ],
        date: "{M} {d}, {y}",
        datetime: "{M} {d}, {y} at {h}:{mm} {a}",
    },
    Locale {
        code: "fr",
        plural: Plural::ZeroOne,
        decimal: ",",
        group: "\u{202f}",
        min_group: 4,
        months: [
            "janvier",
            "février",
            "mars",
            "avril",
            "mai",
            "juin",
            "juillet",
            "août",
            "septembre",
            "octobre",
            "novembre",
            "décembre",
        ],
        date: "{d} {M} {y}",
        datetime: "{d} {M} {y} à {HH}:{mm}",
    },
    Locale {
        code: "de",
        plural: Plural::One,
        decimal: ",",
        group: ".",
        min_group: 4,
        months: [
            "Januar",
            "Februar",
            "März",
            "April",
            "Mai",
            "Juni",
            "Juli",
            "August",
            "September",
            "Oktober",
            "November",
            "Dezember",
        ],
        date: "{d}. {M} {y}",
        datetime: "{d}. {M} {y} um {HH}:{mm}",
    },
    Locale {
        code: "es",
        plural: Plural::One,
        decimal: ",",
        group: ".",
        min_group: 5,
        months: [
            "enero",
            "febrero",
            "marzo",
            "abril",
            "mayo",
            "junio",
            "julio",
            "agosto",
            "septiembre",
            "octubre",
            "noviembre",
            "diciembre",
        ],
        date: "{d} de {M} de {y}",
        datetime: "{d} de {M} de {y}, {H}:{mm}",
    },
    Locale {
        code: "it",
        plural: Plural::One,
        decimal: ",",
        group: ".",
        min_group: 4,
        months: [
            "gennaio",
            "febbraio",
            "marzo",
            "aprile",
            "maggio",
            "giugno",
            "luglio",
            "agosto",
            "settembre",
            "ottobre",
            "novembre",
            "dicembre",
        ],
        date: "{d} {M} {y}",
        datetime: "{d} {M} {y}, {HH}:{mm}",
    },
    Locale {
        code: "pt",
        plural: Plural::ZeroOne,
        decimal: ",",
        group: ".",
        min_group: 4,
        months: [
            "janeiro",
            "fevereiro",
            "março",
            "abril",
            "maio",
            "junho",
            "julho",
            "agosto",
            "setembro",
            "outubro",
            "novembro",
            "dezembro",
        ],
        date: "{d} de {M} de {y}",
        datetime: "{d} de {M} de {y} às {HH}:{mm}",
    },
    Locale {
        code: "nl",
        plural: Plural::One,
        decimal: ",",
        group: ".",
        min_group: 4,
        months: [
            "januari",
            "februari",
            "maart",
            "april",
            "mei",
            "juni",
            "juli",
            "augustus",
            "september",
            "oktober",
            "november",
            "december",
        ],
        date: "{d} {M} {y}",
        datetime: "{d} {M} {y} om {HH}:{mm}",
    },
    Locale {
        code: "ja",
        plural: Plural::Other,
        decimal: ".",
        group: ",",
        min_group: 4,
        months: NO_MONTHS,
        date: "{y}年{m}月{d}日",
        datetime: "{y}年{m}月{d}日 {H}:{mm}",
    },
    Locale {
        code: "zh",
        plural: Plural::Other,
        decimal: ".",
        group: ",",
        min_group: 4,
        months: NO_MONTHS,
        date: "{y}年{m}月{d}日",
        datetime: "{y}年{m}月{d}日 {HH}:{mm}",
    },
    Locale {
        code: "ko",
        plural: Plural::Other,
        decimal: ".",
        group: ",",
        min_group: 4,
        months: NO_MONTHS,
        date: "{y}년 {m}월 {d}일",
        datetime: "{y}년 {m}월 {d}일 {H}:{mm}",
    },
];

/// Rang d'une langue connue.
pub fn locale(code: &str) -> Option<usize> {
    LOCALES.iter().position(|l| l.code == code)
}

/// Les codes connus, pour les messages : `en`, `fr`, ...
pub fn known_codes() -> String {
    LOCALES
        .iter()
        .map(|l| format!("`{}`", l.code))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Les chiffres décimaux de `n`, sans allocation.
fn digits(mut n: u64, buf: &mut [u8; 20]) -> &str {
    let mut at = buf.len();
    loop {
        at -= 1;
        buf[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    // Des chiffres ASCII : toujours de l'UTF-8.
    std::str::from_utf8(&buf[at..]).unwrap_or("")
}

fn push_grouped(loc: &Locale, digits: &str, out: &mut String) {
    if digits.len() < loc.min_group {
        out.push_str(digits);
        return;
    }
    let head = digits.len() % 3;
    if head > 0 {
        out.push_str(&digits[..head]);
    }
    for (i, chunk) in digits.as_bytes()[head..].chunks(3).enumerate() {
        if head > 0 || i > 0 {
            out.push_str(loc.group);
        }
        // Des chiffres ASCII : toujours de l'UTF-8.
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
    }
}

impl Locale {
    /// Formes de pluriel qu'un catalogue de cette langue écrit.
    pub fn forms(&self) -> &'static [&'static str] {
        match self.plural {
            Plural::Other => &["other"],
            Plural::One | Plural::ZeroOne => &["one", "other"],
        }
    }

    /// Rang, dans [`Locale::forms`], de la forme qui convient à `n`.
    pub fn plural_form(&self, n: i64) -> usize {
        let a = n.unsigned_abs();
        match self.plural {
            Plural::Other => 0,
            Plural::One => usize::from(a != 1),
            Plural::ZeroOne => usize::from(a > 1),
        }
    }

    /// Un entier, groupé par milliers.
    pub fn int(&self, n: i64, out: &mut String) {
        if n < 0 {
            out.push('-');
        }
        let mut buf = [0u8; 20];
        push_grouped(self, digits(n.unsigned_abs(), &mut buf), out);
    }

    /// Un `decimal(scale)` (valeur mise à l'échelle), toutes ses décimales
    /// écrites.
    pub fn decimal(&self, n: i64, scale: u8, out: &mut String) {
        if n < 0 {
            out.push('-');
        }
        let abs = n.unsigned_abs();
        let unit = 10u64.pow(u32::from(scale));
        let mut buf = [0u8; 20];
        push_grouped(self, digits(abs / unit, &mut buf), out);
        if scale > 0 {
            out.push_str(self.decimal);
            let frac = digits(abs % unit, &mut buf);
            for _ in frac.len()..usize::from(scale) {
                out.push('0');
            }
            out.push_str(frac);
        }
    }

    /// Un montant (`{{money}}`, 15 décembre 2026) : `n` compté dans la plus
    /// petite unité de la devise, écrit avec ses décimales et son symbole,
    /// à la place que la langue lui donne (`€19.90`, `19,90 €`, `€ 19,90`).
    pub fn money(&self, n: i64, cur: &Currency, out: &mut String) {
        let amount = |out: &mut String| self.decimal(n.unsigned_abs() as i64, cur.decimals, out);
        if n < 0 {
            out.push('-');
        }
        // Une valeur absolue hors de `i64` (`i64::MIN`) : écrite large.
        let amount = |out: &mut String| {
            if n == i64::MIN {
                self.wide(i128::from(n).abs(), cur.decimals, out)
            } else {
                amount(out)
            }
        };
        match self.code {
            // Symbole devant, collé ; un code de trois lettres garde une espace.
            "en" | "ja" | "zh" | "ko" => {
                out.push_str(cur.symbol);
                if cur.symbol.len() == 3 && cur.symbol.is_ascii() {
                    out.push('\u{a0}');
                }
                amount(out);
            }
            "nl" => {
                out.push_str(cur.symbol);
                out.push('\u{a0}');
                amount(out);
            }
            _ => {
                amount(out);
                out.push('\u{a0}');
                out.push_str(cur.symbol);
            }
        }
    }

    /// Une somme plus large qu'un `i64` (rapport n° 69, A-m5) : la valeur
    /// exacte d'un `int` (`scale` 0) ou d'un `decimal(scale)`, groupée.
    pub fn wide(&self, n: i128, scale: u8, out: &mut String) {
        if n < 0 {
            out.push('-');
        }
        let all = n.unsigned_abs().to_string();
        let scale = usize::from(scale);
        let (int, frac) = if all.len() > scale {
            all.split_at(all.len() - scale)
        } else {
            ("0", all.as_str())
        };
        push_grouped(self, int, out);
        if scale > 0 {
            out.push_str(self.decimal);
            for _ in frac.len()..scale {
                out.push('0');
            }
            out.push_str(frac);
        }
    }

    /// Tranche 6 (12 décembre 2026), pour l'agenda : le nom court d'un jour
    /// de la semaine (0 : lundi), tiré de CLDR.
    pub fn weekday(&self, day: usize) -> &'static str {
        let names: [&str; 7] = match self.code {
            "fr" => ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."],
            "de" => ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
            "es" => ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"],
            "it" => ["lun", "mar", "mer", "gio", "ven", "sab", "dom"],
            "pt" => ["seg.", "ter.", "qua.", "qui.", "sex.", "sáb.", "dom."],
            "nl" => ["ma", "di", "wo", "do", "vr", "za", "zo"],
            "ja" => ["月", "火", "水", "木", "金", "土", "日"],
            "zh" => ["周一", "周二", "周三", "周四", "周五", "周六", "周日"],
            "ko" => ["월", "화", "수", "목", "금", "토", "일"],
            _ => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
        };
        names[day % 7]
    }

    /// Le mois et l'année d'un jour : « décembre 2026 ».
    pub fn month_year(&self, days: i32, out: &mut String) {
        let pat = match self.code {
            "es" | "pt" => "{M} de {y}",
            "ja" | "zh" => "{y}年{m}月",
            "ko" => "{y}년 {m}월",
            _ => "{M} {y}",
        };
        self.pattern(pat, i64::from(days) * 86_400, out);
    }

    /// Une heure du jour, en secondes depuis minuit, à la minute, comme
    /// l'écrit [`Locale::datetime`] (12 heures en anglais).
    pub fn time(&self, secs: i64, out: &mut String) {
        let pat = match self.datetime.find('{').map(|_| self.datetime) {
            Some(p) if p.contains("{a}") => "{h}:{mm} {a}",
            Some(p) if p.contains("{HH}") => "{HH}:{mm}",
            _ => "{H}:{mm}",
        };
        self.pattern(pat, secs.rem_euclid(86_400), out);
    }

    /// Une date (jours depuis le 1970-01-01).
    pub fn date(&self, days: i32, out: &mut String) {
        self.pattern(self.date, i64::from(days) * 86_400, out);
    }

    /// Un instant, en secondes locales (l'heure du fuseau de l'application
    /// comptée comme si c'était UTC), à la minute.
    pub fn datetime(&self, local_secs: i64, out: &mut String) {
        self.pattern(self.datetime, local_secs, out);
    }

    fn pattern(&self, pat: &str, secs: i64, out: &mut String) {
        let (y, m, d) = lingot_store::value::civil_from_days(secs.div_euclid(86_400));
        let rem = secs.rem_euclid(86_400);
        let (hour, minute) = (rem / 3600, rem % 3600 / 60);
        use std::fmt::Write;
        let mut rest = pat;
        // `write!` dans une `String` n'échoue pas, et n'alloue rien d'autre.
        while let Some(at) = rest.find('{') {
            out.push_str(&rest[..at]);
            let Some(end) = rest[at..].find('}') else { break };
            let _ = match &rest[at + 1..at + end] {
                "d" => write!(out, "{d}"),
                "m" => write!(out, "{m}"),
                "M" => {
                    out.push_str(self.months[(m as usize).saturating_sub(1).min(11)]);
                    Ok(())
                }
                "y" => write!(out, "{y}"),
                "H" => write!(out, "{hour}"),
                "HH" => write!(out, "{hour:02}"),
                "h" => write!(out, "{}", if hour % 12 == 0 { 12 } else { hour % 12 }),
                "mm" => write!(out, "{minute:02}"),
                "a" => {
                    out.push_str(if hour < 12 { "AM" } else { "PM" });
                    Ok(())
                }
                _ => Ok(()),
            };
            rest = &rest[at + end + 1..];
        }
        out.push_str(rest);
    }
}

/// Morceau d'un message compilé.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Text(String),
    /// Paramètre, par son rang dans [`MsgKey::params`].
    Arg(usize),
}

/// Une clé de message, commune à toutes les langues.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsgKey {
    pub name: String,
    /// Paramètres, triés par nom ; `count` compris pour un pluriel.
    pub params: Vec<String>,
    /// Message au pluriel : rang de `count` dans `params`.
    pub count: Option<usize>,
}

/// Les messages d'une langue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lang {
    pub code: String,
    /// Rang dans [`LOCALES`].
    pub locale: usize,
    /// Par clé (rang dans [`I18n::keys`]), ses formes (une seule, ou celles
    /// de [`Locale::forms`] pour un pluriel), chacune en morceaux.
    pub msgs: Vec<Vec<Vec<Part>>>,
}

/// Les traductions d'une application : `[i18n]` et ses catalogues.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct I18n {
    /// Triées par nom.
    pub keys: Vec<MsgKey>,
    /// Dans l'ordre de `languages` : la première est la langue par défaut.
    pub langs: Vec<Lang>,
}

impl I18n {
    pub fn key(&self, name: &str) -> Option<usize> {
        self.keys.binary_search_by(|k| k.name.as_str().cmp(name)).ok()
    }

    pub fn lang(&self, code: &str) -> Option<usize> {
        self.langs.iter().position(|l| l.code == code)
    }
}

/// Ce que la compilation des pages sait des messages.
#[derive(Clone, Debug, Default)]
pub enum Keys {
    /// Aucune section `[i18n]`.
    #[default]
    Absent,
    /// Catalogues fautifs : leurs erreurs suffisent, les appels ne sont pas
    /// jugés.
    Broken,
    Ready(I18n),
}

// Bornes d'un catalogue.
pub const CATALOG_MAX_BYTES: usize = 1 << 20;
pub const CATALOG_MAX_KEYS: usize = 10_000;
pub const MESSAGE_MAX_CHARS: usize = 2_000;
pub const KEY_MAX_CHARS: usize = 120;
pub const MESSAGE_MAX_PARAMS: usize = 10;

/// Formes de pluriel de CLDR que v0 n'a pas.
const OTHER_FORMS: &[&str] = &["zero", "two", "few", "many"];

#[derive(Clone, Debug)]
enum Raw {
    Text(String),
    Arg(String),
}

/// Une entrée lue : (morceaux, ligne).
type Entry = (Vec<Raw>, u32);

/// Les messages d'une langue, regroupés : clé de base → (pluriel ?, formes
/// par nom (`""` pour un message simple), ligne de la première entrée).
struct Grouped {
    keys: BTreeMap<String, (bool, BTreeMap<String, Entry>, u32)>,
}

fn is_ident(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Lit la valeur entre guillemets d'une ligne, après `=`. Rend le texte et
/// ce qui suit le guillemet fermant.
fn quoted(val: &str) -> Result<(String, &str), (String, String)> {
    let Some(body) = val.strip_prefix('"') else {
        return Err((
            "a message is a string in double quotes".into(),
            "write `key = \"text\"`; single quotes and multi-line strings are not accepted".into(),
        ));
    };
    if body.starts_with("\"\"") {
        return Err((
            "multi-line strings are not accepted".into(),
            "write the message on one line: `key = \"text\"`".into(),
        ));
    }
    let mut out = String::new();
    let mut chars = body.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Ok((out, &body[i + 1..])),
            '\\' => match chars.next() {
                Some((_, '"')) => out.push('"'),
                Some((_, '\\')) => out.push('\\'),
                _ => {
                    return Err((
                        "unknown escape in a message".into(),
                        "the escapes are `\\\"` and `\\\\`; write any other character as it is".into(),
                    ));
                }
            },
            c if c.is_control() => {
                return Err((
                    "control character in a message".into(),
                    "a message is one line of text: remove tabs and control characters".into(),
                ));
            }
            c => out.push(c),
        }
    }
    Err((
        "the string is never closed".into(),
        "close the message with `\"` on the same line".into(),
    ))
}

/// Découpe un message en texte et paramètres `{nom}`.
fn pieces(text: &str) -> Result<Vec<Raw>, (String, String)> {
    let mut out = Vec::new();
    let mut lit = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '{' {
            let end = rest.find('}');
            let name = end.map(|e| &rest[1..e]);
            match name {
                Some(n) if is_ident(n) => {
                    if !lit.is_empty() {
                        out.push(Raw::Text(std::mem::take(&mut lit)));
                    }
                    out.push(Raw::Arg(n.to_string()));
                    rest = &rest[n.len() + 2..];
                    continue;
                }
                _ => {
                    return Err((
                        "`{` does not start a parameter".into(),
                        "a parameter is `{name}`: lowercase letters, digits and `_`; a literal brace cannot be written, rephrase the message".into(),
                    ));
                }
            }
        }
        if c == '}' {
            return Err((
                "`}` without a matching `{`".into(),
                "a parameter is `{name}`; a literal brace cannot be written, rephrase the message".into(),
            ));
        }
        if c == '<'
            && rest[1..]
                .chars()
                .next()
                .is_some_and(|n| n.is_ascii_alphabetic() || n == '/' || n == '!')
        {
            return Err((
                "a message holds HTML markup".into(),
                "a message is plain text, escaped when it is written: keep the tags in the template and translate the text inside them, one message per piece".into(),
            ));
        }
        lit.push(c);
        rest = &rest[c.len_utf8()..];
    }
    if !lit.is_empty() {
        out.push(Raw::Text(lit));
    }
    Ok(out)
}

/// Lit un catalogue. Les erreurs sont des E0109 ; `None` si le fichier en a.
fn parse_catalog(file: u32, fname: &str, src: &str, errs: &mut Vec<Diagnostic>) -> Option<BTreeMap<String, Entry>> {
    let mut fail = |line: usize, msg: String, fix: String| {
        errs.push(Diagnostic::new(
            "E0109",
            fname,
            Span::new(file, line as u32 + 1, 1),
            msg,
            fix,
        ));
    };
    if src.len() > CATALOG_MAX_BYTES {
        fail(
            0,
            format!("catalog `{fname}` is larger than 1 MiB"),
            "split long texts into shorter messages; a catalog holds at most 10000 messages".into(),
        );
        return None;
    }
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut out: BTreeMap<String, Entry> = BTreeMap::new();
    let mut ok = true;
    for (ln, raw) in src.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            fail(
                ln,
                format!("section `{}` in a catalog", clip(line)),
                "write every key in full on its own line, without sections: `home.title = \"...\"`".into(),
            );
            ok = false;
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            fail(
                ln,
                format!("cannot read line `{}`", clip(line)),
                "write `section.name = \"text\"`".into(),
            );
            ok = false;
            continue;
        };
        let (key, val) = (key.trim(), val.trim());
        let valid = !key.is_empty() && key.len() <= KEY_MAX_CHARS && key.split('.').all(is_ident);
        if !valid {
            fail(
                ln,
                format!("`{}` is not a message key", clip(key)),
                format!(
                    "a key is lowercase words joined by dots, such as `home.title` or `post.likes.one` ({KEY_MAX_CHARS} characters at most, no quotes)"
                ),
            );
            ok = false;
            continue;
        }
        if let Some(last) = key.rsplit('.').next()
            && OTHER_FORMS.contains(&last)
        {
            fail(
                ln,
                format!("plural form `{last}` in key `{key}`"),
                "a plural message has the forms `one` and `other` (only `other` in `ja`, `zh`, `ko`); rename the key if it is not a plural form".into(),
            );
            ok = false;
            continue;
        }
        let (text, after) = match quoted(val) {
            Ok(v) => v,
            Err((m, f)) => {
                fail(ln, format!("`{key}`: {m}"), f);
                ok = false;
                continue;
            }
        };
        let after = after.trim();
        if !after.is_empty() && !after.starts_with('#') {
            fail(
                ln,
                format!("unexpected `{}` after the message `{key}`", clip(after)),
                "end the line after the closing quote, or with a comment `# ...`".into(),
            );
            ok = false;
            continue;
        }
        if text.trim().is_empty() {
            fail(
                ln,
                format!("message `{key}` is empty"),
                "write the text of the message; a message that shows nothing is not needed, remove its key and its uses".into(),
            );
            ok = false;
            continue;
        }
        if text.chars().count() > MESSAGE_MAX_CHARS {
            fail(
                ln,
                format!("message `{key}` is longer than {MESSAGE_MAX_CHARS} characters"),
                "split it into several messages".into(),
            );
            ok = false;
            continue;
        }
        let parts = match pieces(&text) {
            Ok(p) => p,
            Err((m, f)) => {
                fail(ln, format!("`{key}`: {m}"), f);
                ok = false;
                continue;
            }
        };
        let names: BTreeSet<&str> = parts
            .iter()
            .filter_map(|p| match p {
                Raw::Arg(n) => Some(n.as_str()),
                Raw::Text(_) => None,
            })
            .collect();
        if names.len() > MESSAGE_MAX_PARAMS {
            fail(
                ln,
                format!("message `{key}` has more than {MESSAGE_MAX_PARAMS} parameters"),
                "split it into several messages".into(),
            );
            ok = false;
            continue;
        }
        if out.contains_key(key) {
            fail(ln, format!("key `{key}` appears twice"), "keep one line per key".into());
            ok = false;
            continue;
        }
        if out.len() >= CATALOG_MAX_KEYS {
            fail(
                ln,
                format!("more than {CATALOG_MAX_KEYS} messages"),
                "remove the messages that no template uses".into(),
            );
            return None;
        }
        out.insert(key.to_string(), (parts, ln as u32 + 1));
    }
    // Une clé n'est jamais le début d'une autre (`a` et `a.b`) : le
    // fichier reste du TOML valide.
    let keys: Vec<&String> = out.keys().collect();
    for w in keys.windows(2) {
        if w[1].starts_with(w[0].as_str()) && w[1].as_bytes().get(w[0].len()) == Some(&b'.') {
            let line = out[w[1]].1 as usize - 1;
            fail(
                line,
                format!("key `{}` extends key `{}`", w[1], w[0]),
                format!(
                    "a key is either a message or the start of other keys: rename `{}`, for example `{}.title`",
                    w[0], w[0]
                ),
            );
            ok = false;
        }
    }
    ok.then_some(out)
}

/// Regroupe les entrées d'une langue par clé de base.
fn group(entries: BTreeMap<String, Entry>) -> Grouped {
    let mut keys: BTreeMap<String, (bool, BTreeMap<String, Entry>, u32)> = BTreeMap::new();
    for (key, entry) in entries {
        let (base, form) = match key.rsplit_once('.') {
            Some((b, f)) if f == "one" || f == "other" => (b.to_string(), f.to_string()),
            _ => (key.clone(), String::new()),
        };
        let plural = !form.is_empty();
        let line = entry.1;
        let slot = keys.entry(base).or_insert((plural, BTreeMap::new(), line));
        slot.2 = slot.2.min(line);
        slot.1.insert(form, entry);
    }
    Grouped { keys }
}

/// Paramètres d'un message dans une langue : ceux de ses formes, et `count`
/// pour un pluriel.
fn params_of(plural: bool, forms: &BTreeMap<String, Entry>) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = forms
        .values()
        .flat_map(|(parts, _)| parts.iter())
        .filter_map(|p| match p {
            Raw::Arg(n) => Some(n.clone()),
            Raw::Text(_) => None,
        })
        .collect();
    if plural {
        out.insert("count".into());
    }
    out
}

fn list(set: &BTreeSet<String>) -> String {
    if set.is_empty() {
        return "no parameter".into();
    }
    set.iter().map(|p| format!("`{{{p}}}`")).collect::<Vec<_>>().join(", ")
}

/// Lit et vérifie `[i18n]`, les catalogues et ce que les gabarits en
/// font : E0109 (catalogue), E0228 (catalogues entre eux, clé inutilisée),
/// E0515 (lien de langue, `<html lang>`), E0516 (texte en dur).
///
/// `catalogs` : (nom du fichier dans `messages/`, contenu, rang du fichier
/// dans la liste des fichiers).
#[allow(clippy::too_many_arguments)]
pub fn load(
    languages: Option<&[String]>,
    config_failed: bool,
    toml: Option<&str>,
    toml_file: u32,
    catalogs: &[(String, String, u32)],
    unreadable: &[String],
    templates: &HashMap<String, (Template, u32)>,
    templates_failed: bool,
    csv_views: &[String],
    files: &[String],
    errs: &mut Vec<Diagnostic>,
) -> Keys {
    // `lingot.toml` fautif (`languages` invalide compris) : son erreur
    // suffit ; ni les catalogues, ni les liens, ni les appels ne sont jugés
    // (après le rapport n° 43, plus d'erreurs en cascade).
    if languages.is_none() && config_failed {
        return Keys::Broken;
    }
    let fname = |f: u32| files.get(f as usize).map_or("", |s| s.as_str()).to_string();
    let mut names: Vec<&String> = templates.keys().collect();
    names.sort();
    let tpls: Vec<&(Template, u32)> = names.iter().map(|n| &templates[*n]).collect();
    // Liens de langue et `<html>`, d'abord : ils ne dépendent que de la
    // configuration.
    for (t, file) in &tpls {
        for (code, span) in &t.langs {
            let declared = languages.is_some_and(|l| l.iter().any(|c| c == code));
            if !declared {
                errs.push(Diagnostic::new(
                    "E0515",
                    &fname(*file),
                    *span,
                    format!("language link names `{code}`, which `[i18n] languages` does not declare"),
                    match languages {
                        Some(l) => format!(
                            "link to a declared language ({}), or add `{code}` to `languages` in `lingot.toml` with its catalog `messages/{code}.toml`",
                            l.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", ")
                        ),
                        None => format!(
                            "declare the languages in `lingot.toml`: `[i18n]` then `languages = \"<default> {code}\"`, with one catalog `messages/<code>.toml` each"
                        ),
                    },
                ));
            }
        }
        if languages.is_some() {
            for (ok, span) in &t.html {
                if !ok {
                    errs.push(Diagnostic::new(
                        "E0515",
                        &fname(*file),
                        *span,
                        "`<html>` of a multilingual application does not carry the language of the page",
                        "write `<html lang=\"{{request.lang}}\">`: the browser, screen readers and search engines read the language there",
                    ));
                }
            }
        }
    }
    let Some(languages) = languages else {
        for (name, _, file) in catalogs {
            errs.push(Diagnostic::new(
                "E0109",
                &fname(*file),
                Span::new(*file, 1, 1),
                format!("catalog `messages/{name}`, but `lingot.toml` declares no language"),
                "declare the languages in `lingot.toml`: `[i18n]` then `languages = \"en fr\"` (the first is the default), or remove the folder `messages/`",
            ));
        }
        return Keys::Absent;
    };
    let before = errs.len();
    // Texte en dur : une application à plusieurs langues n'en écrit pas.
    if languages.len() > 1 {
        let default = &languages[0];
        // Ce que les feuilles de style de l'application montrent par
        // `attr()` et `var()` (rapport n° 44, B9), de proche en proche
        // (`--a: var(--b)`), d'un gabarit à l'autre.
        let mut shown: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut todo: Vec<&str> = tpls
            .iter()
            .flat_map(|(t, _)| t.css_reads.iter().map(String::as_str))
            .collect();
        while let Some(k) = todo.pop() {
            if shown.insert(k) {
                for (t, _) in &tpls {
                    todo.extend(t.css_links.iter().filter(|(a, _)| a == k).map(|(_, b)| b.as_str()));
                }
            }
        }
        for (t, file) in &tpls {
            let deferred = t
                .deferred_texts
                .iter()
                .filter(|(key, _, _)| shown.contains(key.as_str()))
                .map(|(_, excerpt, span)| (excerpt, span));
            for (excerpt, span) in t.texts.iter().map(|(e, s)| (e, s)).chain(deferred) {
                errs.push(Diagnostic::new(
                    "E0516",
                    &fname(*file),
                    *span,
                    format!("text `{excerpt}` is written in a template of a multilingual application"),
                    format!(
                        "move it to the catalogs: add a key such as `section.name = \"{}\"` to `messages/{default}.toml` and its translation to every other catalog, then write `{{{{t 'section.name'}}}}` here",
                        excerpt.trim_end_matches('…').replace('"', "\\\"")
                    ),
                ));
            }
            // Rapport n° 53, point 4 : une description ou une balise de
            // partage écrite en dur. Refusée depuis le rapport n° 52 (B5),
            // ce qui casse une application qui l'écrivait : la correction
            // nomme la clé à créer et la balise réécrite.
            for (meta, excerpt, span) in &t.meta_texts {
                let attr = if meta.starts_with("og:") { "property" } else { "name" };
                let key = format!("meta.{}", meta.replace(':', "_"));
                let name = fname(*file);
                let stem = name
                    .strip_prefix("templates/")
                    .unwrap_or(&name)
                    .trim_end_matches(".html")
                    .to_string();
                let whole = if excerpt.ends_with('…') {
                    " (the whole text)"
                } else {
                    ""
                };
                errs.push(Diagnostic::new(
                    "E0516",
                    &name,
                    *span,
                    format!(
                        "text `{excerpt}` is written in `<meta {attr}=\"{meta}\">` of a multilingual application"
                    ),
                    format!(
                        "search engines and social networks show it in the language of the page: add the key `{key} = \"{}\"`{whole} to `messages/{default}.toml` and its translation to every other catalog, then write `<meta {attr}=\"{meta}\" content=\"{{{{t '{key}'}}}}\">`; or write one template per language (`{stem}.{default}.html`...). A literal text here is refused since 9 December 2026",
                        excerpt.trim_end_matches('…').replace('"', "\\\"")
                    ),
                ));
            }
        }
    }
    // Ligne de `languages` dans `lingot.toml`, pour un catalogue absent.
    let lang_line = toml
        .and_then(|t| {
            t.lines()
                .position(|l| l.trim_start().starts_with("languages") && l.contains('='))
        })
        .map_or(1, |l| l as u32 + 1);
    let mut parsed: Vec<Option<(Grouped, u32)>> = Vec::new();
    parsed.resize_with(languages.len(), || None);
    let mut broken = false;
    for (name, text, file) in catalogs {
        if let Some(entry) = name.strip_suffix('/') {
            // Dossier, lien ou fichier spécial : jamais suivi ni lu.
            errs.push(Diagnostic::new(
                "E0109",
                &fname(*file),
                Span::new(*file, 1, 1),
                format!("`messages/{entry}` is not the catalog of a declared language: it is a folder, a link or a special file"),
                format!("replace `messages/{entry}` with a regular file: Lingot reads no link and no folder in `messages/`"),
            ));
            broken = true;
            continue;
        }
        let code = name.strip_suffix(".toml").filter(|c| !c.contains('/'));
        let Some(li) = code.and_then(|c| languages.iter().position(|l| l == c)) else {
            let fix = match code {
                Some(c) if locale(c).is_some() => {
                    format!("add `{c}` to `languages` in `lingot.toml`, or remove `messages/{name}`")
                }
                _ => format!(
                    "`messages/` holds one file `<code>.toml` per declared language ({}); remove `messages/{name}`",
                    languages
                        .iter()
                        .map(|c| format!("`{c}.toml`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            };
            errs.push(Diagnostic::new(
                "E0109",
                &fname(*file),
                Span::new(*file, 1, 1),
                format!("`messages/{name}` is not the catalog of a declared language"),
                fix,
            ));
            broken = true;
            continue;
        };
        match parse_catalog(*file, &fname(*file), text, errs) {
            Some(entries) => parsed[li] = Some((group(entries), *file)),
            None => broken = true,
        }
    }
    for (li, code) in languages.iter().enumerate() {
        // Un catalogue présent mais illisible (E0107), ou qui n'est pas un
        // fichier ordinaire, a déjà son erreur.
        let named = |n: &str| n == format!("{code}.toml") || n == format!("{code}.toml/");
        if parsed[li].is_none()
            && !catalogs.iter().any(|c| named(&c.0))
            && !unreadable
                .iter()
                .any(|u| u.strip_prefix("messages/").is_some_and(named))
        {
            errs.push(Diagnostic::new(
                "E0109",
                &fname(toml_file),
                Span::new(toml_file, lang_line, 1),
                format!("language `{code}` has no catalog `messages/{code}.toml`"),
                format!(
                    "create `messages/{code}.toml` next to `templates/`, with one line `section.name = \"text\"` per message"
                ),
            ));
            broken = true;
        }
    }
    if broken {
        return Keys::Broken;
    }
    let parsed: Vec<(Grouped, u32)> = parsed.into_iter().flatten().collect();
    // Formes du pluriel de chaque langue.
    for (li, (g, file)) in parsed.iter().enumerate() {
        let loc = &LOCALES[locale(&languages[li]).unwrap_or(0)];
        for (base, (plural, forms, line)) in &g.keys {
            if !plural {
                continue;
            }
            let have: Vec<&str> = forms.keys().map(|s| s.as_str()).collect();
            if have != loc.forms() {
                errs.push(Diagnostic::new(
                    "E0109",
                    &fname(*file),
                    Span::new(*file, *line, 1),
                    format!(
                        "plural message `{base}` has the forms {} in `{}`",
                        have.iter().map(|f| format!("`{f}`")).collect::<Vec<_>>().join(", "),
                        languages[li]
                    ),
                    format!(
                        "in `{}`, a plural message has exactly the forms {}: write {}; or rename the key if it is not a plural: `one` and `other` are reserved for plural forms",
                        languages[li],
                        loc.forms()
                            .iter()
                            .map(|f| format!("`{f}`"))
                            .collect::<Vec<_>>()
                            .join(" and "),
                        loc.forms()
                            .iter()
                            .map(|f| format!("`{base}.{f} = \"...\"`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
            }
        }
    }
    if errs.len() > before {
        return Keys::Broken;
    }
    // Les clés de toutes les langues, et ce que chacune déclare.
    let all: BTreeSet<&String> = parsed.iter().flat_map(|(g, _)| g.keys.keys()).collect();
    // Un appel direct d'une forme (`post.likes.one`) compte pour sa clé :
    // l'appel est jugé ensuite (E0227, forme plurielle appelée directement)
    // au lieu d'une « clé inutilisée » trompeuse (après le rapport n° 43).
    let used: BTreeSet<&str> = tpls
        .iter()
        .flat_map(|(t, _)| t.messages.iter().map(|m| m.0.as_str()))
        .flat_map(|k| {
            let base = k
                .rsplit_once('.')
                .filter(|(_, f)| *f == "one" || *f == "other")
                .map(|b| b.0);
            std::iter::once(k).chain(base)
        })
        .collect();
    let mut keys: Vec<MsgKey> = Vec::new();
    for base in &all {
        // La première langue qui a la clé sert de modèle.
        let Some(first) = parsed.iter().position(|(g, _)| g.keys.contains_key(*base)) else {
            continue;
        };
        let (fg, ffile) = &parsed[first];
        let (fplural, fforms, fline) = &fg.keys[*base];
        let fparams = params_of(*fplural, fforms);
        let mut consistent = true;
        for (li, (g, file)) in parsed.iter().enumerate() {
            match g.keys.get(*base) {
                None => {
                    // Dite dans le catalogue à qui elle manque, là où
                    // l'écrire : après la clé qui la précède dans l'ordre
                    // alphabétique (ligne 1 sinon) ; le texte à traduire et
                    // sa ligne sont dans la correction (après le rapport n° 43).
                    let at = g
                        .keys
                        .range::<String, _>(..(*base).clone())
                        .next_back()
                        .map_or(1, |k| k.1.2);
                    let model: String = fforms
                        .values()
                        .next()
                        .map(|(parts, _)| {
                            parts
                                .iter()
                                .map(|p| match p {
                                    Raw::Text(t) => t.clone(),
                                    Raw::Arg(n) => format!("{{{n}}}"),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    errs.push(Diagnostic::new(
                        "E0228",
                        &fname(*file),
                        Span::new(*file, at, 1),
                        format!(
                            "message `{base}` is missing from `messages/{}.toml` (`messages/{}.toml`, line {fline}: \"{}\")",
                            languages[li],
                            languages[first],
                            clip(&model)
                        ),
                        format!(
                            "add its translation to `messages/{}.toml`{}, or remove `{base}` from every catalog",
                            languages[li],
                            if *fplural {
                                format!(
                                    " ({})",
                                    LOCALES[locale(&languages[li]).unwrap_or(0)]
                                        .forms()
                                        .iter()
                                        .map(|f| format!("`{base}.{f}`"))
                                        .collect::<Vec<_>>()
                                        .join(" and ")
                                )
                            } else {
                                format!(": `{base} = \"...\"`")
                            }
                        ),
                    ));
                    consistent = false;
                }
                Some((plural, forms, line)) => {
                    if plural != fplural {
                        errs.push(Diagnostic::new(
                            "E0228",
                            &fname(*file),
                            Span::new(*file, *line, 1),
                            format!(
                                "message `{base}` is {} in `{}` and {} in `{}`",
                                if *plural { "plural" } else { "not plural" },
                                languages[li],
                                if *fplural { "plural" } else { "not plural" },
                                languages[first]
                            ),
                            "a message is plural (`.one`, `.other`) in every language or in none: the template passes `count` to all of them".to_string(),
                        ));
                        consistent = false;
                        continue;
                    }
                    let params = params_of(*plural, forms);
                    if params != fparams {
                        errs.push(Diagnostic::new(
                            "E0228",
                            &fname(*file),
                            Span::new(*file, *line, 1),
                            format!(
                                "message `{base}` uses {} in `{}` but {} in `{}`",
                                list(&params),
                                languages[li],
                                list(&fparams),
                                languages[first]
                            ),
                            "every translation of a message uses the same parameters, since one call passes them to all languages: rename or add the missing `{name}`".to_string(),
                        ));
                        consistent = false;
                    }
                }
            }
        }
        // `csv.<vue>.<colonne>` : en-tête d'un export `download ... as csv`
        // de cette vue, jugé avec les colonnes de la vue (`pages`).
        let csv_header = base
            .strip_prefix("csv.")
            .and_then(|r| r.split_once('.'))
            .is_some_and(|(v, _)| csv_views.iter().any(|c| c == v));
        // Rapport n° 50, A1 : quand un gabarit est refusé, ses clés ne sont
        // pas lues ; « inutilisée » serait faux, et masquait la vraie erreur
        // sous la limite de `lingot_check`.
        if !used.contains(base.as_str()) && !csv_header && !templates_failed {
            errs.push(Diagnostic::new(
                "E0228",
                &fname(*ffile),
                Span::new(*ffile, *fline, 1),
                format!("message `{base}` is used by no template"),
                format!(
                    "write `{{{{t '{base}'{}}}}}` where it belongs, each `...` a path of the page, or remove `{base}` from every catalog",
                    fparams.iter().map(|p| format!(" {p}=...")).collect::<String>()
                ),
            ));
            consistent = false;
        }
        if consistent {
            let params: Vec<String> = fparams.into_iter().collect();
            let count = fplural.then(|| params.iter().position(|p| p == "count")).flatten();
            keys.push(MsgKey {
                name: base.to_string(),
                params,
                count,
            });
        }
    }
    if errs.len() > before {
        return Keys::Broken;
    }
    let langs = languages
        .iter()
        .zip(&parsed)
        .map(|(code, (g, _))| {
            let loc = locale(code).unwrap_or(0);
            let msgs = keys
                .iter()
                .map(|k| {
                    let (_, forms, _) = &g.keys[&k.name];
                    let order: Vec<&str> = if k.count.is_some() {
                        LOCALES[loc].forms().to_vec()
                    } else {
                        vec![""]
                    };
                    order
                        .iter()
                        .map(|f| {
                            forms[*f]
                                .0
                                .iter()
                                .map(|p| match p {
                                    Raw::Text(t) => Part::Text(t.clone()),
                                    Raw::Arg(n) => Part::Arg(k.params.iter().position(|x| x == n).unwrap_or(0)),
                                })
                                .collect()
                        })
                        .collect()
                })
                .collect();
            Lang {
                code: code.clone(),
                locale: loc,
                msgs,
            }
        })
        .collect();
    Keys::Ready(I18n { keys, langs })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_takes_the_place_its_language_gives_the_symbol() {
        let cur = |code: &str| CURRENCIES.iter().find(|c| c.code == code).unwrap();
        let money = |lang: &str, n: i64, code: &str| {
            let mut out = String::new();
            LOCALES[locale(lang).unwrap()].money(n, cur(code), &mut out);
            out
        };
        assert_eq!(money("en", 1990, "EUR"), "€19.90");
        assert_eq!(money("fr", 1990, "EUR"), "19,90\u{a0}€");
        assert_eq!(money("de", 123456789, "EUR"), "1.234.567,89\u{a0}€");
        assert_eq!(money("nl", 5, "EUR"), "€\u{a0}0,05");
        assert_eq!(money("en", -1990, "USD"), "-$19.90");
        assert_eq!(money("fr", -5, "USD"), "-0,05\u{a0}$");
        assert_eq!(money("en", 1990, "CHF"), "CHF\u{a0}19.90");
        assert_eq!(money("ja", 1990, "JPY"), "¥1,990");
        assert_eq!(money("fr", 0, "EUR"), "0,00\u{a0}€");
        assert_eq!(money("en", i64::MAX, "EUR"), "€92,233,720,368,547,758.07");
        assert_eq!(money("en", i64::MIN, "EUR"), "-€92,233,720,368,547,758.08");
        // Un code par devise, sans doublon.
        let mut codes: Vec<&str> = CURRENCIES.iter().map(|c| c.code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), CURRENCIES.len());
    }

    fn loc(code: &str) -> &'static Locale {
        &LOCALES[locale(code).unwrap()]
    }

    #[test]
    fn numbers_are_grouped_as_each_language_writes_them() {
        let f = |code: &str, n: i64| {
            let mut s = String::new();
            loc(code).int(n, &mut s);
            s
        };
        assert_eq!(f("en", 1234567), "1,234,567");
        assert_eq!(f("en", 999), "999");
        assert_eq!(f("en", -1000), "-1,000");
        assert_eq!(f("fr", 1234567), "1\u{202f}234\u{202f}567");
        assert_eq!(f("de", 1000), "1.000");
        // Espagnol : pas de séparateur sous cinq chiffres.
        assert_eq!(f("es", 1234), "1234");
        assert_eq!(f("es", 12345), "12.345");
        assert_eq!(f("ja", 100000), "100,000");
        assert_eq!(f("en", i64::MIN), "-9,223,372,036,854,775,808");
        let d = |code: &str, n: i64, s: u8| {
            let mut out = String::new();
            loc(code).decimal(n, s, &mut out);
            out
        };
        assert_eq!(d("en", 123456, 2), "1,234.56");
        assert_eq!(d("fr", 123456, 2), "1\u{202f}234,56");
        assert_eq!(d("de", -5, 2), "-0,05");
        assert_eq!(d("en", 7, 0), "7");
    }

    #[test]
    fn dates_follow_the_long_form_of_each_language() {
        // 2026-12-08 : 20 795 jours après le 1970-01-01.
        let day = 20_795;
        let f = |code: &str| {
            let mut s = String::new();
            loc(code).date(day, &mut s);
            s
        };
        assert_eq!(f("en"), "December 8, 2026");
        assert_eq!(f("fr"), "8 décembre 2026");
        assert_eq!(f("de"), "8. Dezember 2026");
        assert_eq!(f("es"), "8 de diciembre de 2026");
        assert_eq!(f("pt"), "8 de dezembro de 2026");
        assert_eq!(f("ja"), "2026年12月8日");
        assert_eq!(f("ko"), "2026년 12월 8일");
        let t = |code: &str, secs: i64| {
            let mut s = String::new();
            loc(code).datetime(secs, &mut s);
            s
        };
        let base = i64::from(day) * 86_400;
        assert_eq!(t("en", base + 14 * 3600 + 5 * 60), "December 8, 2026 at 2:05 PM");
        assert_eq!(t("en", base + 5 * 60), "December 8, 2026 at 12:05 AM");
        assert_eq!(t("en", base + 12 * 3600), "December 8, 2026 at 12:00 PM");
        assert_eq!(t("fr", base + 9 * 3600 + 7 * 60 + 59), "8 décembre 2026 à 09:07");
        assert_eq!(t("de", base + 23 * 3600 + 59 * 60), "8. Dezember 2026 um 23:59");
        assert_eq!(t("zh", base + 8 * 3600), "2026年12月8日 08:00");
    }

    /// Le rendu écrit nombres et dates sans les échapper (après le rapport
    /// n° 43) : aucune donnée des langues n'a de caractère à échapper.
    #[test]
    fn locale_data_needs_no_escaping() {
        let bad = |s: &str| s.contains(['<', '>', '&', '"', '\'', '`', '\u{2068}', '\u{2069}']);
        for l in LOCALES {
            for s in [l.decimal, l.group, l.date, l.datetime].iter().chain(l.months.iter()) {
                assert!(!bad(s), "{}: {s}", l.code);
            }
        }
        let mut buf = [0u8; 20];
        assert_eq!(digits(0, &mut buf), "0");
        assert_eq!(digits(u64::MAX, &mut buf), "18446744073709551615");
    }

    #[test]
    fn plural_forms_follow_each_language() {
        assert_eq!(loc("en").plural_form(1), 0);
        assert_eq!(loc("en").plural_form(0), 1);
        assert_eq!(loc("en").plural_form(-1), 0);
        assert_eq!(loc("en").plural_form(2), 1);
        assert_eq!(loc("fr").plural_form(0), 0);
        assert_eq!(loc("fr").plural_form(1), 0);
        assert_eq!(loc("fr").plural_form(2), 1);
        assert_eq!(loc("ja").plural_form(1), 0);
        assert_eq!(loc("ja").forms(), &["other"]);
        assert_eq!(loc("pt").forms(), &["one", "other"]);
    }

    #[test]
    fn a_message_is_cut_into_text_and_parameters() {
        let p = pieces("Hello {name}, {count} new").unwrap();
        assert_eq!(p.len(), 5);
        assert!(matches!(&p[1], Raw::Arg(n) if n == "name"));
        for bad in ["a {", "a {B}", "a }", "{}", "<b>x</b>", "a </i>", "<!-- c -->"] {
            assert!(pieces(bad).is_err(), "{bad}");
        }
        // Un `<` suivi d'une espace ou d'un chiffre n'est pas une balise.
        assert!(pieces("a < b, 1<2").is_ok());
    }

    #[test]
    fn a_catalog_is_one_key_and_one_string_per_line() {
        let mut errs = Vec::new();
        let ok = parse_catalog(
            0,
            "messages/en.toml",
            "\u{feff}# comment\nhome.title = \"Home\" # trailing\nquote = \"say \\\"hi\\\" \\\\ ok\"\n\npost.likes.one = \"{count} like\"\npost.likes.other = \"{count} likes\"\n",
            &mut errs,
        )
        .unwrap();
        assert!(errs.is_empty(), "{errs:?}");
        assert_eq!(ok.len(), 4);
        assert!(matches!(&ok["quote"].0[0], Raw::Text(t) if t == "say \"hi\" \\ ok"));
        let bad = [
            "[home]\ntitle = \"x\"",
            "Home = \"x\"",
            "\"home\" = \"x\"",
            "home = 'x'",
            "home = \"\"\"x\"\"\"",
            "home = \"x",
            "home = \"x\\n\"",
            "home = \"x\" y",
            "home = \"  \"",
            "home = \"x\"\nhome = \"y\"",
            "home = \"x\"\nhome.title = \"y\"",
            "count.few = \"x\"",
            "home = \"<b>x</b>\"",
            "home",
        ];
        for src in bad {
            let mut errs = Vec::new();
            assert!(parse_catalog(0, "messages/en.toml", src, &mut errs).is_none(), "{src}");
            assert!(
                errs.iter().all(|e| e.code == "E0109" && !e.fix.is_empty()),
                "{src}: {errs:?}"
            );
        }
    }
}

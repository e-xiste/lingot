//! Langue d'une requête (8 décembre 2026) : préférence posée par
//! `/_lingot/lang/<code>` (cookie `lingot_lang`), sinon `Accept-Language`,
//! sinon la première langue déclarée. Et l'écriture d'un message compilé.

use lingot_check::i18n::{I18n, LOCALES, Locale, Part};
use lingot_check::ir::ColType;
use lingot_store::value::{Value, write_text};
use std::borrow::Cow;

/// Isolement bidirectionnel d'un paramètre texte (FSI, PDI) : un titre qui
/// porte U+202E ne retourne pas la suite du message (après le rapport
/// n° 43, comme Fluent).
pub const FSI: char = '\u{2068}';
pub const PDI: char = '\u{2069}';

/// Cookie de la langue choisie : le code d'une langue déclarée.
pub const LANG_COOKIE: &str = "lingot_lang";

/// Durée du cookie : un an.
pub const LANG_COOKIE_SECONDS: i64 = 365 * 24 * 3600;

/// Taille lue d'un en-tête `Accept-Language`, et nombre d'entrées lues.
const ACCEPT_MAX_BYTES: usize = 1024;
const ACCEPT_MAX_ENTRIES: usize = 32;

/// La langue de la requête : rang dans `i18n.langs`.
pub fn choose(i18n: &I18n, cookie: Option<&str>, accept: &str) -> usize {
    if let Some(i) = cookie.and_then(|c| i18n.lang(c)) {
        return i;
    }
    negotiate(i18n, accept).unwrap_or(0)
}

/// La meilleure langue déclarée d'un `Accept-Language` : par poids
/// décroissant (à poids égal, dans l'ordre de l'en-tête), la langue exacte,
/// sinon sa langue de base (`fr-CH` donne `fr`). `*` et les poids nuls ne
/// choisissent rien.
pub fn negotiate(i18n: &I18n, accept: &str) -> Option<usize> {
    let accept = if accept.len() > ACCEPT_MAX_BYTES {
        // Coupé sur une virgule : une entrée n'est jamais tronquée.
        let cut = accept[..ACCEPT_MAX_BYTES].rfind(',').unwrap_or(0);
        &accept[..cut]
    } else {
        accept
    };
    // (poids en millièmes, rang dans l'en-tête, langue)
    let mut found: Vec<(u16, usize, usize)> = Vec::new();
    for (rank, entry) in accept.split(',').take(ACCEPT_MAX_ENTRIES).enumerate() {
        let mut parts = entry.split(';');
        let tag = parts.next().unwrap_or("").trim().to_ascii_lowercase();
        let mut q = 1000u16;
        for p in parts {
            let p = p.trim();
            if let Some(v) = p.strip_prefix("q=").or_else(|| p.strip_prefix("Q=")) {
                q = parse_q(v.trim()).unwrap_or(0);
            }
        }
        if q == 0 || tag.is_empty() || tag == "*" {
            continue;
        }
        let base = tag.split('-').next().unwrap_or("");
        let hit = i18n
            .lang(&tag)
            .or_else(|| i18n.lang(base))
            .filter(|_| tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
        if let Some(i) = hit {
            found.push((q, rank, i));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    found.first().map(|f| f.2)
}

/// Un poids `q` (RFC 9110) : `0` à `1`, trois décimales au plus, en
/// millièmes.
fn parse_q(v: &str) -> Option<u16> {
    let (int, frac) = v.split_once('.').unwrap_or((v, ""));
    if frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let f: u16 = format!("{frac:0<3}").parse().ok()?;
    match int {
        "0" => Some(f),
        "1" if f == 0 => Some(1000),
        _ => None,
    }
}

/// Un paramètre texte dont les isolements bidi s'équilibrent (rapport
/// n° 44, B6) : un PDI (U+2069) sans isolement ouvert avant lui dans la
/// donnée est retiré (il fermerait celui de Lingot, et un U+202E qui le
/// suit retournerait le reste du message) ; un isolement ouvert (U+2066,
/// U+2067, U+2068) et jamais fermé est fermé à la fin (sinon le PDI de
/// Lingot le fermerait à la place du sien). Les plongements et forçages
/// (U+202A à U+202E) restent : le PDI final les termine tous (UAX #9,
/// règle X6a), et un U+202C de trop n'y peut rien (X7). La donnée garde
/// ses isolements bien formés, utiles à un texte bidirectionnel.
pub fn balanced(t: &str) -> Cow<'_, str> {
    if !t.contains(['\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}']) {
        return Cow::Borrowed(t);
    }
    let mut out = String::with_capacity(t.len() + 3);
    let mut open = 0usize;
    for c in t.chars() {
        match c {
            '\u{2066}'..='\u{2068}' => open += 1,
            '\u{2069}' if open == 0 => continue,
            '\u{2069}' => open -= 1,
            _ => {}
        }
        out.push(c);
    }
    out.extend(std::iter::repeat_n(PDI, open));
    Cow::Owned(out)
}

/// Échappement d'un morceau de message selon le contexte de la sortie.
pub type Escape = fn(&str, &mut String);

/// Écrit une valeur de paramètre dans la forme de la langue. Nombres et
/// dates sont écrits tels quels : chiffres, séparateurs et noms de mois des
/// [`LOCALES`] n'ont aucun caractère à échapper (vérifié par un test).
fn arg(loc: &Locale, v: &Value, ty: ColType, enums: &[Vec<String>], esc: Escape, isolate: bool, out: &mut String) {
    match (v, ty) {
        (Value::Null, _) => {}
        (Value::Int(n), ColType::Decimal(s)) => loc.decimal(*n, s, out),
        (Value::Int(n), _) => loc.int(*n, out),
        (Value::Date(d), _) => loc.date(*d, out),
        (Value::Ts(t), _) => {
            let tz = lingot_store::tz::current();
            loc.datetime(lingot_store::tz::local_secs(tz.as_deref(), *t), out)
        }
        (Value::Text(t), _) => {
            if isolate {
                out.push(FSI);
                esc(&balanced(t), out);
                out.push(PDI);
            } else {
                esc(t, out);
            }
        }
        (v, ty) => {
            let mut s = String::new();
            write_text(v, ty, enums, &mut s);
            esc(&s, out);
        }
    }
}

/// Écrit un message dans `out`, sans chaîne intermédiaire : le texte du
/// catalogue et les paramètres texte passent par `esc`, chaque paramètre
/// texte entre [`FSI`] et [`PDI`] si `isolate`. `arg(i)` rend le `i`-ième
/// paramètre (après le rapport n° 43 : ni `String` ni `Vec` par appel).
#[allow(clippy::too_many_arguments)]
pub fn write_message<'v>(
    i18n: &I18n,
    lang: usize,
    key: usize,
    nargs: usize,
    arg_at: impl Fn(usize) -> (Cow<'v, Value>, ColType),
    enums: &[Vec<String>],
    esc: Escape,
    isolate: bool,
    out: &mut String,
) {
    let lang = &i18n.langs[lang.min(i18n.langs.len() - 1)];
    let loc = &LOCALES[lang.locale];
    let forms = &lang.msgs[key];
    let form = match i18n.keys[key].count.filter(|c| *c < nargs).map(|c| arg_at(c).0) {
        Some(v) => match &*v {
            Value::Int(n) => loc.plural_form(*n),
            // `count` nul : la forme générale.
            _ => forms.len() - 1,
        },
        None => 0,
    };
    for part in &forms[form.min(forms.len() - 1)] {
        match part {
            Part::Text(t) => esc(t, out),
            Part::Arg(i) if *i < nargs => {
                let (v, ty) = arg_at(*i);
                arg(loc, &v, ty, enums, esc, isolate, out);
            }
            Part::Arg(_) => {}
        }
    }
}

/// Le texte d'un message, non échappé et sans isolement.
pub fn message(i18n: &I18n, lang: usize, key: usize, args: &[(&Value, ColType)], enums: &[Vec<String>]) -> String {
    let mut out = String::new();
    write_message(
        i18n,
        lang,
        key,
        args.len(),
        |i| (Cow::Borrowed(args[i].0), args[i].1),
        enums,
        |t, out| out.push_str(t),
        false,
        &mut out,
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use lingot_check::i18n::{Lang, MsgKey};

    fn i18n(codes: &[&str]) -> I18n {
        I18n {
            keys: Vec::new(),
            langs: codes
                .iter()
                .map(|c| Lang {
                    code: c.to_string(),
                    locale: lingot_check::i18n::locale(c).unwrap(),
                    msgs: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn accept_language_picks_the_best_declared_language() {
        let i = i18n(&["fr", "en", "de"]);
        assert_eq!(negotiate(&i, "en-US,en;q=0.9,fr;q=0.8"), Some(1));
        assert_eq!(negotiate(&i, "fr-CH, fr;q=0.9, en;q=0.8, de;q=0.7, *;q=0.5"), Some(0));
        assert_eq!(negotiate(&i, "it, de;q=0.5"), Some(2));
        assert_eq!(negotiate(&i, "de;q=0.5, en;q=0.5"), Some(2));
        assert_eq!(negotiate(&i, "de;q=0.4, en;q=0.5"), Some(1));
        assert_eq!(negotiate(&i, "en;q=0, de;q=0.001"), Some(2));
        assert_eq!(negotiate(&i, "*"), None);
        assert_eq!(negotiate(&i, ""), None);
        assert_eq!(negotiate(&i, "it, es"), None);
        // Poids mal formé : l'entrée ne compte pas.
        assert_eq!(negotiate(&i, "en;q=2, de;q=0.1"), Some(2));
        assert_eq!(negotiate(&i, "en;q=0.1234"), None);
        // Étiquette étrange : ignorée.
        assert_eq!(negotiate(&i, "en_US"), None);
        // En-tête démesuré : lu jusqu'à 1 Kio, sans tronquer une entrée.
        let long = format!("{}de", "xx,".repeat(400));
        assert_eq!(negotiate(&i, &long), None);
        let many = format!("{}de", "xx,".repeat(40));
        assert_eq!(negotiate(&i, &many), None);
        assert_eq!(choose(&i, Some("en"), "de"), 1);
        assert_eq!(choose(&i, Some("it"), "de"), 2);
        assert_eq!(choose(&i, None, "it"), 0);
    }

    #[test]
    fn a_message_picks_its_plural_form_and_formats_its_values() {
        let mut i = i18n(&["fr", "en"]);
        i.keys.push(MsgKey {
            name: "likes".into(),
            params: vec!["count".into(), "when".into()],
            count: Some(0),
        });
        let fr = vec![
            vec![Part::Arg(0), Part::Text(" j'aime, le ".into()), Part::Arg(1)],
            vec![Part::Arg(0), Part::Text(" j'aime, le ".into()), Part::Arg(1)],
        ];
        let en = vec![
            vec![Part::Arg(0), Part::Text(" like".into())],
            vec![Part::Arg(0), Part::Text(" likes".into())],
        ];
        i.langs[0].msgs.push(fr);
        i.langs[1].msgs.push(en);
        let day = Value::Date(20_795);
        let n = |k: i64| Value::Int(k);
        let (one, many, null) = (n(1), n(1234), Value::Null);
        fn args<'v>(c: &'v Value, day: &'v Value) -> Vec<(&'v Value, ColType)> {
            vec![(c, ColType::Int), (day, ColType::Date)]
        }
        assert_eq!(
            message(&i, 0, 0, &args(&one, &day), &[]),
            "1 j'aime, le 8 décembre 2026"
        );
        assert_eq!(message(&i, 1, 0, &args(&one, &day), &[]), "1 like");
        assert_eq!(message(&i, 1, 0, &args(&many, &day), &[]), "1,234 likes");
        assert_eq!(
            message(&i, 0, 0, &args(&many, &day), &[]),
            "1\u{202f}234 j'aime, le 8 décembre 2026"
        );
        assert_eq!(message(&i, 1, 0, &args(&null, &day), &[]), " likes");
    }

    /// Rapport n° 44, B6 : un PDI de la donnée ne ferme plus l'isolement de
    /// Lingot ; un isolement ouvert de la donnée est fermé ; une donnée
    /// bien formée reste telle quelle.
    #[test]
    fn data_isolates_are_balanced() {
        assert_eq!(balanced("\u{2069}\u{202e}gnp.exe"), "\u{202e}gnp.exe");
        assert_eq!(balanced("\u{2067}abc"), "\u{2067}abc\u{2069}");
        assert_eq!(balanced("a\u{2066}b\u{2069}c\u{2069}\u{2069}"), "a\u{2066}b\u{2069}c");
        assert!(matches!(balanced("plain \u{202e}text"), Cow::Borrowed(_)));
    }
}

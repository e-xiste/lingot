//! Règles de texte du cahier que la source Lingot n'écrit pas : retrait des
//! seuls blancs ASCII, fins de ligne, mots-clés en lettres Unicode, adresse,
//! terme de recherche.

use lingot_kit::{Json, json};

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\n'
}

/// Fins de ligne normalisées (`\r\n`, `\r` -> `\n`), espaces, tabulations et
/// sauts de ligne de début et de fin retirés.
fn clean(t: &str) -> String {
    let n = t.replace("\r\n", "\n").replace('\r', "\n");
    n.trim_matches(is_blank).to_string()
}

/// Le texte nettoyé s'il diffère, sinon `null` : la valeur s'écrit alors
/// `coalesce(:fixed, :param)` et un long texte va tel quel à sa colonne.
fn fix(t: &str) -> Option<String> {
    let c = clean(t);
    if c == t { None } else { Some(c) }
}

/// Minuscules simples, caractère par caractère.
fn lower1(t: &str) -> String {
    t.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}

fn keyword(t: &str) -> Option<String> {
    let w = lower1(&clean(t));
    let n = w.chars().count();
    if !(1..=30).contains(&n) {
        return None;
    }
    if w
        .chars()
        .all(|c| c.is_alphabetic() || c.is_numeric() || c == '-' || c == '_')
    {
        Some(w)
    } else {
        None
    }
}

/// Mot-clé valide en minuscules, ou `null`.
fn kw(t: &str) -> Option<String> {
    keyword(t)
}

/// Liste JSON de mots-clés : valides, en minuscules, doublons fusionnés,
/// 10 au plus. Sinon `null`.
fn kw_list(doc: &str) -> Option<Json> {
    let v = json::parse(doc)?;
    let mut out: Vec<String> = Vec::new();
    if !matches!(v, json::Value::Arr(_)) {
        return None;
    }
    for item in v.items() {
        let s = item.as_str()?;
        let w = keyword(s)?;
        if !out.contains(&w) {
            out.push(w);
        }
    }
    if out.len() > 10 {
        return None;
    }
    let mut s = String::from("[");
    for (i, w) in out.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        json::write_str(&mut s, w);
    }
    s.push(']');
    Some(Json(s))
}

/// Un `@` précédé et suivi d'au moins un caractère, sans espace.
fn email_ok(t: &str) -> bool {
    if t.chars().any(char::is_whitespace) {
        return false;
    }
    let chars: Vec<char> = t.chars().collect();
    let n = chars.len();
    chars
        .iter()
        .enumerate()
        .any(|(i, c)| *c == '@' && i > 0 && i + 1 < n)
}

/// Terme de 2 à 100 caractères, 1 à 5 mots de 2 caractères au moins.
fn search_ok(q: &str) -> bool {
    let q = clean(q);
    let n = q.chars().count();
    if !(2..=100).contains(&n) {
        return false;
    }
    let words: Vec<&str> = q.split(is_blank).filter(|w| !w.is_empty()).collect();
    (1..=5).contains(&words.len()) && words.iter().all(|w| w.chars().count() >= 2)
}

lingot_kit::export! {
    fn clean(t: text) -> text;
    fn fix(t: text) -> text;
    fn kw(t: text) -> text;
    fn kw_list(doc: json) -> json;
    fn email_ok(t: text) -> bool;
    fn search_ok(q: text) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_trims_ascii_blanks_only() {
        assert_eq!(clean("  a\r\nb\r c \t\n"), "a\nb\n c");
        assert_eq!(clean("\u{a0}x\u{a0}"), "\u{a0}x\u{a0}");
    }

    #[test]
    fn fix_only_when_changed() {
        assert_eq!(fix("abc"), None);
        assert_eq!(fix(" abc"), Some("abc".into()));
        assert_eq!(fix("a\r\nb"), Some("a\nb".into()));
    }

    #[test]
    fn keywords() {
        assert_eq!(kw(" Réunion "), Some("réunion".into()));
        assert_eq!(kw("a_b-9"), Some("a_b-9".into()));
        assert_eq!(kw("a b"), None);
        assert_eq!(kw("a.b"), None);
        assert_eq!(kw(""), None);
        assert_eq!(kw(&"x".repeat(31)), None);
        assert_eq!(kw("ÉTÉ"), Some("été".into()));
    }

    #[test]
    fn keyword_lists() {
        assert_eq!(kw_list(r#"["A","a","b"]"#).unwrap().0, r#"["a","b"]"#);
        assert_eq!(kw_list("[]").unwrap().0, "[]");
        assert!(kw_list(r#"["a b"]"#).is_none());
        assert!(kw_list(r#""a""#).is_none());
        assert!(kw_list(r#"[1]"#).is_none());
        let eleven: Vec<String> = (0..11).map(|i| format!("\"k{i}\"")).collect();
        assert!(kw_list(&format!("[{}]", eleven.join(","))).is_none());
    }

    #[test]
    fn emails() {
        assert!(email_ok("a@b"));
        assert!(!email_ok("@b"));
        assert!(!email_ok("a@"));
        assert!(!email_ok("a b@c"));
        assert!(!email_ok("ab"));
    }

    #[test]
    fn search_terms() {
        assert!(search_ok("ois"));
        assert!(search_ok(" ab  cd "));
        assert!(!search_ok("a"));
        assert!(!search_ok("ab c"));
        assert!(!search_ok("aa bb cc dd ee ff"));
        assert!(!search_ok(&"a".repeat(101)));
    }
}

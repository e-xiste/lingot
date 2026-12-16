//! Extension `txt` de l'application Notes : les règles de texte du cahier
//! que les fonctions intégrées de Lingot n'expriment pas (3.1, 3.5, 3.7).

use lingot_kit::{Json, json};

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\n' || c == '\r'
}

/// 3.1 : fins de ligne normalisées, puis retrait des espaces, tabulations
/// et sauts de ligne de début et de fin (et d'eux seuls : `trim` de Lingot
/// retire aussi les autres blancs Unicode).
fn app_trim(t: &str) -> String {
    let t = t.replace("\r\n", "\n").replace('\r', "\n");
    t.trim_matches(is_blank).to_string()
}

/// 3.1 : minuscules, conversion simple caractère par caractère.
fn lower_simple(t: &str) -> String {
    t.chars()
        .map(|c| {
            let mut l = c.to_lowercase();
            match (l.next(), l.next()) {
                (Some(x), None) => x,
                _ => c,
            }
        })
        .collect()
}

/// 3.5 : mot-clé en minuscules, 1 à 30 lettres, chiffres, `-` ou `_` ;
/// `None` s'il est invalide.
fn kw_norm(w: &str) -> Option<String> {
    let w = lower_simple(&app_trim(w));
    let n = w.chars().count();
    if n < 1 || n > 30 {
        return None;
    }
    if !w.chars().all(|c| c.is_alphabetic() || c.is_numeric() || c == '-' || c == '_') {
        return None;
    }
    Some(w)
}

fn app_kw(w: &str) -> Option<String> {
    kw_norm(w)
}

/// Liste de mots-clés de l'API : une liste de textes valides, doublons
/// fusionnés, 10 au plus ; `None` sinon.
fn app_kw_list(doc: &str) -> Option<Json> {
    let v = json::parse(doc)?;
    if !matches!(v, json::Value::Arr(_)) {
        return None;
    }
    let mut words: Vec<String> = Vec::new();
    for item in v.items() {
        let w = kw_norm(item.as_str()?)?;
        if !words.contains(&w) {
            words.push(w);
        }
    }
    if words.len() > 10 {
        return None;
    }
    let mut out = String::from("[");
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        json::write_str(&mut out, w);
    }
    out.push(']');
    Some(Json(out))
}

fn enc(out: &mut String, s: &str) {
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'~' {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
}

/// 3.7 : terme de 2 à 100 caractères, 1 à 5 mots séparés par espace,
/// tabulation ou saut de ligne, chacun de 2 caractères au moins. Rend la
/// chaîne de requête de la page de recherche (`q=...&w1=...`), ou `None`.
fn app_search_qs(q: &str) -> Option<String> {
    let t = app_trim(q);
    let n = t.chars().count();
    if !(2..=100).contains(&n) {
        return None;
    }
    let words: Vec<&str> = t.split(is_blank).filter(|w| !w.is_empty()).collect();
    if words.is_empty() || words.len() > 5 || words.iter().any(|w| w.chars().count() < 2) {
        return None;
    }
    let mut out = String::from("q=");
    enc(&mut out, &t);
    for (i, w) in words.iter().enumerate() {
        out.push_str(&format!("&w{}=", i + 1));
        enc(&mut out, w);
    }
    Some(out)
}

lingot_kit::export! {
    fn app_trim(t: text) -> text;
    fn app_kw(w: text) -> text;
    fn app_kw_list(doc: json) -> json;
    fn app_search_qs(q: text) -> text;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_keeps_other_blanks() {
        assert_eq!(app_trim("\u{a0}x\u{a0}"), "\u{a0}x\u{a0}");
        assert_eq!(app_trim(" \t a\r\nb \n"), "a\nb");
    }

    #[test]
    fn keywords() {
        assert_eq!(kw_norm(" Réunion "), Some("réunion".into()));
        assert_eq!(kw_norm("δέλτα-2_x"), Some("δέλτα-2_x".into()));
        assert_eq!(kw_norm("😀"), None);
        assert_eq!(kw_norm("a b"), None);
        assert_eq!(kw_norm(&"x".repeat(31)), None);
        assert_eq!(app_kw_list("[\"A\",\"a\",\"b\"]").map(|j| j.0), Some("[\"a\",\"b\"]".into()));
        assert!(app_kw_list("\"abc\"").is_none());
        assert!(app_kw_list("[1]").is_none());
    }

    #[test]
    fn search_terms() {
        assert_eq!(app_search_qs(" ab\tcd\nef "), Some("q=ab%09cd%0Aef&w1=ab&w2=cd&w3=ef".into()));
        assert!(app_search_qs("a").is_none());
        assert!(app_search_qs("ab c").is_none());
        assert!(app_search_qs("aa bb cc dd ee ff").is_none());
        assert_eq!(app_search_qs("50% _x"), Some("q=50%25%20_x&w1=50%25&w2=_x".into()));
    }
}

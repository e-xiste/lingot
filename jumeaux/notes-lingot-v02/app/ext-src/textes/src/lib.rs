//! Extension `textes` : règles de texte que la source Lingot n'écrit pas
//! (lettre Unicode, nom de fichier sans chemin, mots d'une recherche).

use lingot_kit::{Json, json};

fn blank(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\n' || c == '\r'
}

/// Minuscule simple, caractère par caractère.
fn lower1(c: char) -> char {
    let mut it = c.to_lowercase();
    let first = it.next().unwrap_or(c);
    if it.next().is_some() { c } else { first }
}

/// Mot-clé en minuscules, ou `None` s'il est invalide (un blanc l'est).
fn kw(w: &str) -> Option<String> {
    let w: String = w.chars().map(lower1).collect();
    let n = w.chars().count();
    if n == 0 || n > 30 {
        return None;
    }
    if w.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
        Some(w)
    } else {
        None
    }
}

/// Champ du formulaire : blancs de début et de fin retirés d'abord.
fn app_keyword(w: &str) -> Option<String> {
    kw(w.trim_matches(blank))
}

/// Liste JSON de mots-clés : normalisée, doublons fusionnés, 10 au plus.
fn app_keywords(doc: &str) -> Option<Json> {
    let v = json::parse(doc)?;
    if !matches!(v, json::Value::Arr(_)) {
        return None;
    }
    let mut words: Vec<String> = Vec::new();
    for item in v.items() {
        let w = kw(item.as_str()?)?;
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

/// Nom d'un fichier envoyé : la partie après le dernier `/` ou `\`.
fn app_basename(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    if base.is_empty() { None } else { Some(base.to_string()) }
}

/// Terme de recherche valable (3.7) : 2 à 100 caractères, 1 à 5 mots de 2 caractères au moins.
fn app_search_ok(q: &str) -> bool {
    let q = q.replace("\r\n", "\n");
    let t = q.trim_matches(blank);
    let n = t.chars().count();
    if !(2..=100).contains(&n) {
        return false;
    }
    let words: Vec<&str> = t.split(blank).filter(|w| !w.is_empty()).collect();
    !words.is_empty() && words.len() <= 5 && words.iter().all(|w| w.chars().count() >= 2)
}

lingot_kit::export! {
    fn app_keyword(w: text) -> text;
    fn app_keywords(doc: json) -> json;
    fn app_basename(name: text) -> text;
    fn app_search_ok(q: text) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keywords() {
        assert_eq!(app_keyword(" Réunion "), Some("réunion".into()));
        assert_eq!(kw(" a"), None);
        assert_eq!(kw("ÉTÉ_2027-x"), Some("été_2027-x".into()));
        assert_eq!(kw("δοκιμή"), Some("δοκιμή".into()));
        assert_eq!(kw("a b"), None);
        assert_eq!(kw("x!"), None);
        assert_eq!(kw(""), None);
        assert_eq!(kw(&"a".repeat(31)), None);
        assert_eq!(kw(&"é".repeat(30)), Some("é".repeat(30)));
        let j = app_keywords(r#"["A","a","b"]"#).unwrap();
        assert_eq!(j.0, r#"["a","b"]"#);
        assert!(app_keywords(r#"["a b"]"#).is_none());
        assert!(app_keywords(r#""a""#).is_none());
        assert!(app_keywords(r#"[1]"#).is_none());
        assert!(app_keywords(r#"["1","2","3","4","5","6","7","8","9","10","11"]"#).is_none());
        assert_eq!(app_keywords("[]").unwrap().0, "[]");
    }

    #[test]
    fn names_and_terms() {
        assert_eq!(app_basename("C:\\x\\a.txt"), Some("a.txt".into()));
        assert_eq!(app_basename("d/e/f.pdf"), Some("f.pdf".into()));
        assert_eq!(app_basename("dir/"), None);
        assert!(app_search_ok("ois"));
        assert!(app_search_ok("  carnet  oiseaux "));
        assert!(!app_search_ok("a"));
        assert!(!app_search_ok("ab c"));
        assert!(!app_search_ok("aa bb cc dd ee ff"));
    }
}

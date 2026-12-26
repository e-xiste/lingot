//! Extension `norm` : ce que la source Lingot n'écrit pas.
//! Normalisation des textes (cahier 3.1), mots-clés (3.5), nom de fichier
//! sans chemin (3.8), terme de recherche (3.7).

use lingot_kit::{Json, json};

/// Fins de ligne `\r\n` et `\r` en `\n`, puis retrait des espaces,
/// tabulations et sauts de ligne de début et de fin.
fn app_clean(t: &str) -> String {
    let t = t.replace("\r\n", "\n").replace('\r', "\n");
    t.trim_matches(|c| c == ' ' || c == '\t' || c == '\n').to_string()
}

/// Minuscule simple, caractère par caractère.
fn lower_simple(t: &str) -> String {
    t.chars()
        .map(|c| {
            // U+0130 : minuscule simple « i » (UnicodeData), la complète en a deux.
            if c == '\u{130}' {
                return 'i';
            }
            let mut l = c.to_lowercase();
            match (l.next(), l.next()) {
                (Some(x), None) => x,
                _ => c,
            }
        })
        .collect()
}

fn word(w: &str) -> Option<String> {
    let w = lower_simple(&app_clean(w));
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

/// Un mot-clé en minuscules, ou `null` s'il est invalide.
fn app_word(w: &str) -> Option<String> {
    word(w)
}

/// Une liste JSON de mots-clés : minuscules, doublons fusionnés, triée par
/// points de code ; `null` si ce n'est pas un tableau de textes valides ou
/// s'il reste plus de 10 mots.
fn app_words(doc: &str) -> Option<Json> {
    let v = json::parse(doc)?;
    let json::Value::Arr(items) = v else {
        return None;
    };
    let mut out: Vec<String> = Vec::new();
    for it in &items {
        let w = word(it.as_str()?)?;
        if !out.contains(&w) {
            out.push(w);
        }
    }
    if out.len() > 10 {
        return None;
    }
    out.sort();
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

/// Nom du fichier sans chemin : la partie après le dernier `/` ou `\`.
fn app_basename(name: &str) -> String {
    match name.rfind(['/', '\\']) {
        Some(i) => name[i + 1..].to_string(),
        None => name.to_string(),
    }
}

/// Terme de recherche admis : 2 à 100 caractères après retrait des blancs,
/// 1 à 5 mots (découpés aux espaces, tabulations, sauts de ligne), chacun de
/// 2 caractères au moins.
fn app_q_ok(q: &str) -> bool {
    let q = app_clean(q);
    let n = q.chars().count();
    if !(2..=100).contains(&n) {
        return false;
    }
    let words: Vec<&str> = q
        .split(|c| c == ' ' || c == '\t' || c == '\n')
        .filter(|w| !w.is_empty())
        .collect();
    (1..=5).contains(&words.len()) && words.iter().all(|w| w.chars().count() >= 2)
}

lingot_kit::export! {
    fn app_clean(t: text) -> text;
    fn app_word(w: text) -> text;
    fn app_words(doc: json) -> json;
    fn app_basename(name: text) -> text;
    fn app_q_ok(q: text) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean() {
        assert_eq!(app_clean(" \r\n a\r\nb\rc \t\n"), "a\nb\nc");
    }

    #[test]
    fn words() {
        assert_eq!(app_word(" Réunion "), Some("réunion".into()));
        assert_eq!(app_word("a b"), None);
        assert_eq!(app_word("İstanbul"), Some("istanbul".into()));
        assert_eq!(app_word("x_y-2"), Some("x_y-2".into()));
        assert_eq!(app_word(&"a".repeat(31)), None);
        assert_eq!(
            app_words(r#"["B","a","b"]"#).map(|j| j.0),
            Some(r#"["a","b"]"#.into())
        );
        assert!(app_words(r#"["a b"]"#).is_none());
        assert!(app_words(r#"{"a":1}"#).is_none());
        assert_eq!(app_words("[]").map(|j| j.0), Some("[]".into()));
    }

    #[test]
    fn misc() {
        assert_eq!(app_basename("C:\\x\\y.txt"), "y.txt");
        assert_eq!(app_basename("a/b/"), "");
        assert!(app_q_ok("ois"));
        assert!(!app_q_ok("a"));
        assert!(!app_q_ok("ab c"));
        assert!(!app_q_ok("aa bb cc dd ee ff"));
    }
}

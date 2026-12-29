//! Mots-clés (cahier, 3.5) : ce que la source Lingot ne sait pas écrire,
//! « toute lettre Unicode ».

use lingot_kit::{Json, json};

/// Retrait des seuls espaces, tabulations et sauts de ligne de début et de fin (3.1).
fn strip(s: &str) -> &str {
    s.trim_matches(|c| c == ' ' || c == '\t' || c == '\n' || c == '\r')
}

/// Minuscules simples, caractère par caractère (3.1).
fn lower(s: &str) -> String {
    s.chars()
        .map(|c| {
            let mut l = c.to_lowercase();
            match (l.next(), l.next()) {
                (Some(x), None) => x,
                _ => c,
            }
        })
        .collect()
}

/// Le mot normalisé, ou rien s'il est invalide : 1 à 30 caractères,
/// lettres, chiffres, `-` et `_`.
fn word(w: &str) -> Option<String> {
    let w = lower(strip(w));
    let n = w.chars().count();
    if n == 0 || n > 30 {
        return None;
    }
    if !w.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    Some(w)
}

fn kw_word(w: &str) -> Option<String> {
    word(w)
}

/// Une liste JSON de mots : normalisée, doublons fusionnés, 10 au plus ;
/// rien si ce n'est pas un tableau de textes valides.
fn kw_list(doc: &str) -> Option<Json> {
    let v = json::parse(doc)?;
    let json::Value::Arr(items) = v else { return None };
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

lingot_kit::export! {
    fn kw_word(w: text) -> text;
    fn kw_list(doc: json) -> json;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!(word(" Réunion "), Some("réunion".into()));
        assert_eq!(word("日本語"), Some("日本語".into()));
        assert_eq!(word("à-faire_2"), Some("à-faire_2".into()));
        assert_eq!(word("a b"), None);
        assert_eq!(word("😀"), None);
        assert_eq!(word("a\u{a0}"), None);
        assert_eq!(word(""), None);
        assert_eq!(word(&"é".repeat(30)), Some("é".repeat(30)));
        assert_eq!(word(&"é".repeat(31)), None);
    }

    #[test]
    fn lists() {
        assert_eq!(kw_list(r#"["A","a","b"]"#).map(|j| j.0), Some(r#"["a","b"]"#.into()));
        assert!(kw_list(r#""a""#).is_none());
        assert!(kw_list(r#"{"a":1}"#).is_none());
        assert!(kw_list(r#"[1]"#).is_none());
        assert!(kw_list(r#"["ok","pas bon"]"#).is_none());
        assert_eq!(kw_list("[]").map(|j| j.0), Some("[]".into()));
    }
}

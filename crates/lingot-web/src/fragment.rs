//! Fragments d'une page, pour le module `form` (interface riche, tranche 1,
//! 9 décembre 2026).
//!
//! Après un envoi sans rechargement, le module relit la page avec l'en-tête
//! `X-Lingot-Form: <action> <rang>`. Le serveur la rend comme toujours (même
//! gabarit, mêmes règles, message de l'action lu une fois), puis n'en garde
//! que ce que le module remplace : le formulaire envoyé, les zones
//! `lingot-live` et les notifications `ui="toast"` hors de lui. Chaque
//! morceau part dans un `<template data-part>`, que le navigateur lit dans
//! tout contexte (un `<tbody lingot-live>` reste un `<tbody>`).
//!
//! La page est le HTML que Lingot vient d'écrire : balises bien formées,
//! attributs entre guillemets, texte échappé. La lecture ici suit les
//! balises sans rien interpréter d'autre.

/// Éléments sans balise fermante.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr",
];

/// Une balise lue.
struct Tag<'a> {
    name: String,
    start: usize,
    /// Après `>`.
    end: usize,
    closing: bool,
    self_closing: bool,
    attrs: Vec<(String, &'a str)>,
}

impl Tag<'_> {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == name).map(|a| a.1)
    }
}

/// La balise suivante à partir de `from`, commentaires et texte brut
/// (`<script>`, `<style>`, `<textarea>`, `<title>`) passés.
fn next_tag(html: &str, mut from: usize) -> Option<Tag<'_>> {
    let b = html.as_bytes();
    loop {
        let at = from + html.get(from..)?.find('<')?;
        let rest = &html[at..];
        if let Some(body) = rest.strip_prefix("<!--") {
            from = at + 4 + body.find("-->").map_or(body.len(), |e| e + 3);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            from = at + rest.find('>').map_or(rest.len(), |e| e + 1);
            continue;
        }
        let closing = rest.starts_with("</");
        let name_at = at + if closing { 2 } else { 1 };
        if !b.get(name_at).is_some_and(u8::is_ascii_alphabetic) {
            from = at + 1;
            continue;
        }
        let mut i = name_at;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' && b[i] != b'/' {
            i += 1;
        }
        let name = html[name_at..i].to_ascii_lowercase();
        let mut attrs = Vec::new();
        let mut self_closing = false;
        loop {
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= b.len() {
                return None;
            }
            if b[i] == b'>' {
                i += 1;
                break;
            }
            if b[i] == b'/' {
                self_closing = true;
                i += 1;
                continue;
            }
            let k = i;
            while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/') {
                i += 1;
            }
            let key = html[k..i].to_ascii_lowercase();
            let mut value = "";
            if b.get(i) == Some(&b'=') {
                i += 1;
                match b.get(i) {
                    Some(&q) if q == b'"' || q == b'\'' => {
                        let v = i + 1;
                        let e = v + html[v..].find(q as char)?;
                        value = &html[v..e];
                        i = e + 1;
                    }
                    _ => {
                        let v = i;
                        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                            i += 1;
                        }
                        value = &html[v..i];
                    }
                }
            }
            if !key.is_empty() {
                attrs.push((key, value));
            }
        }
        let mut tag = Tag {
            name,
            start: at,
            end: i,
            closing,
            self_closing,
            attrs,
        };
        // Texte brut : jusqu'à la balise fermante de même nom.
        if !closing && matches!(tag.name.as_str(), "script" | "style" | "textarea" | "title") {
            let close = format!("</{}", tag.name);
            if let Some(e) = html[tag.end..].to_ascii_lowercase().find(&close) {
                tag.end += e;
            }
        }
        return Some(tag);
    }
}

/// Fin de l'élément ouvert par `open` : après sa balise fermante.
fn element_end(html: &str, open: &Tag<'_>) -> usize {
    if open.self_closing || VOID.contains(&open.name.as_str()) {
        return open.end;
    }
    let mut depth = 1usize;
    let mut at = open.end;
    while let Some(t) = next_tag(html, at) {
        at = t.end;
        if t.name != open.name {
            continue;
        }
        if t.closing {
            depth -= 1;
            if depth == 0 {
                return t.end;
            }
        } else if !t.self_closing {
            depth += 1;
        }
    }
    html.len()
}

/// `X-Lingot-Form: <action> <rang>` : l'action (lettres, chiffres, `_`) et
/// le rang du formulaire parmi ceux de cette action (à partir de 1).
pub fn parse_header(v: &str) -> Option<(&str, u32)> {
    let (a, k) = v.trim().split_once(' ')?;
    let ok = !a.is_empty() && a.len() <= 64 && a.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
    let k: u32 = k.trim().parse().ok().filter(|k| *k >= 1)?;
    ok.then_some((a, k))
}

/// Le fragment de `html` pour le formulaire de rang `rank` de l'action
/// `action` : `<template data-part="form" data-count="n">` (le formulaire,
/// vide s'il n'est plus rendu ; `n` : formulaires de cette action dans la
/// page), puis un `<template data-part="live">` par zone et un
/// `<template data-part="toast">` par notification hors du formulaire.
pub fn cut(html: &str, action: &str, rank: u32) -> String {
    let target = format!("/_action/{action}");
    let mut count = 0u32;
    let mut form: Option<(usize, usize)> = None;
    let mut at = 0;
    while let Some(t) = next_tag(html, at) {
        at = t.end;
        if !t.closing && t.name == "form" && t.attr("action") == Some(target.as_str()) {
            count += 1;
            if count == rank {
                form = Some((t.start, element_end(html, &t)));
            }
        }
    }
    let mut out = String::with_capacity(html.len() / 2);
    out.push_str(&format!("<template data-part=\"form\" data-count=\"{count}\">"));
    if let Some((s, e)) = form {
        out.push_str(&html[s..e]);
    }
    out.push_str("</template>");
    let mut at = 0;
    while let Some(t) = next_tag(html, at) {
        at = t.end;
        if t.closing || form.is_some_and(|(s, e)| t.start >= s && t.start < e) {
            continue;
        }
        let part = if t.attr("lingot-live").is_some() {
            "live"
        } else if t
            .attr("class")
            .is_some_and(|c| c.split_ascii_whitespace().any(|c| c == "ui-toast"))
        {
            "toast"
        } else {
            continue;
        };
        let end = element_end(html, &t);
        out.push_str(&format!("<template data-part=\"{part}\">"));
        out.push_str(&html[t.start..end]);
        out.push_str("</template>");
        at = end;
    }
    out
}

/// Champs que Lingot pose dans chaque formulaire : ils ne désignent pas une
/// ligne.
const OWN: &[&str] = &["_csrf", "_back", "_then", "_form"];

/// Comme [`cut`], mais le formulaire est celui de l'action dont les champs
/// cachés ressemblent le plus aux champs envoyés (`sent`) : le plus de
/// paires égales, à égalité le plus proche du rang `rank` (rapport n° 54,
/// M3). Un autre visiteur qui ajoute ou retire une ligne change les rangs,
/// pas l'identifiant caché d'une ligne.
///
/// Rapport n° 57, G2 : seul est retenu un formulaire dont chaque champ
/// caché envoyé est égal à la valeur envoyée, sauf les paramètres de
/// version de l'action (`versions`, que l'écriture change) et les champs de
/// Lingot. Une ligne qui a quitté la page (tri, filtre, page suivante) ne
/// fait donc jamais rendre le formulaire d'une autre ligne, même de version
/// égale : le fragment n'a alors aucun formulaire, et le module `form`
/// recharge la page. Rend aussi le rang retenu (0 : aucun).
pub fn cut_matching(
    html: &str,
    action: &str,
    rank: u32,
    sent: &[(String, String)],
    versions: &[&str],
) -> (String, u32) {
    let target = format!("/_action/{action}");
    let wanted: Vec<(&str, String)> = sent
        .iter()
        .filter(|(k, _)| !OWN.contains(&k.as_str()))
        .map(|(k, v)| {
            let mut e = String::with_capacity(v.len());
            crate::text::esc_attr(v, &mut e);
            (k.as_str(), e)
        })
        .collect();
    let mut best: Option<(usize, u32, u32)> = None;
    let mut count = 0u32;
    let mut at = 0;
    while let Some(t) = next_tag(html, at) {
        at = t.end;
        if t.closing || t.name != "form" || t.attr("action") != Some(target.as_str()) {
            continue;
        }
        count += 1;
        let end = element_end(html, &t);
        let mut score = 0usize;
        let mut same_row = true;
        let mut i = t.end;
        while let Some(x) = next_tag(html, i) {
            if x.start >= end {
                break;
            }
            i = x.end;
            if x.closing || x.name != "input" || x.attr("type") != Some("hidden") {
                continue;
            }
            let (Some(n), Some(v)) = (x.attr("name"), x.attr("value")) else {
                continue;
            };
            // La dernière valeur envoyée sous ce nom est celle que l'action
            // a lue.
            let Some((_, w)) = wanted.iter().rev().find(|(k, _)| *k == n) else {
                continue;
            };
            if w == v {
                score += 1;
            } else if !versions.contains(&n) {
                same_row = false;
            }
        }
        if !same_row {
            continue;
        }
        let distance = count.abs_diff(rank);
        if best.is_none_or(|(s, d, _)| score > s || (score == s && distance < d)) {
            best = Some((score, distance, count));
        }
    }
    let chosen = best.map_or(0, |b| b.2);
    // Rang 0 : aucun formulaire de la page n'est rendu.
    (cut(html, action, chosen), chosen)
}

/// Le formulaire d'un fragment rendu pour un refus (rapport n° 55, m8) :
/// rien n'a été écrit, ses champs cachés reprennent les valeurs envoyées
/// (`sent`) au lieu de celles de la lecture neuve, où un autre visiteur a pu
/// changer la version. Seuls les champs cachés envoyés changent ; les
/// champs de Lingot (`_csrf`...) restent.
pub fn keep_sent_hidden(fragment: &str, sent: &[(String, String)]) -> String {
    let Some(start) = fragment.find("<template data-part=\"form\"") else {
        return fragment.to_string();
    };
    let end = fragment[start..]
        .find("</template>")
        .map_or(fragment.len(), |e| start + e);
    let mut out = String::with_capacity(fragment.len());
    let mut copied = 0;
    let mut at = start;
    while let Some(t) = next_tag(fragment, at) {
        if t.start >= end {
            break;
        }
        at = t.end;
        if t.closing || t.name != "input" || t.attr("type") != Some("hidden") {
            continue;
        }
        let (Some(name), Some(value)) = (t.attr("name"), t.attr("value")) else {
            continue;
        };
        if OWN.contains(&name) {
            continue;
        }
        let Some((_, v)) = sent.iter().rev().find(|(k, _)| k == name) else {
            continue;
        };
        let mut escaped = String::with_capacity(v.len());
        crate::text::esc_attr(v, &mut escaped);
        if escaped == value {
            continue;
        }
        // La valeur est une tranche de `fragment` : sa place s'en déduit.
        let from = value.as_ptr() as usize - fragment.as_ptr() as usize;
        out.push_str(&fragment[copied..from]);
        out.push_str(&escaped);
        copied = from + value.len();
    }
    out.push_str(&fragment[copied..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "<!doctype html><html><head><title>A <b></title></head><body>\
<!-- <form action=\"/_action/save\"> -->\
<ul lingot-live><li><form method=\"post\" action=\"/_action/del\"><button>x</button></form></li><ul><li>n</li></ul></ul>\
<form method=\"post\" action=\"/_action/save\" class=\"ui-form\"><input name=\"a\" value=\"1 &lt; 2\"><textarea name=\"b\"></form></textarea><div ui-x class=\"ui-toast\">in</div></form>\
<form method=\"post\" action=\"/_action/save\" class=\"ui-form\"><input name=\"a\"><br/></form>\
<table><tbody lingot-live><tr><td>1</td></tr></tbody></table>\
<div class=\"ui-toast ui-toast-success\" role=\"status\"><p>Saved.</p></div><img src=\"/x\" alt=\"\">\
</body></html>";

    #[test]
    fn a_refusal_gives_back_the_hidden_fields_as_sent() {
        let f = "<template data-part=\"form\" data-count=\"1\"><form action=\"/_action/save\"><input type=\"hidden\" name=\"_csrf\" value=\"new\"><input type=\"hidden\" name=\"id\" value=\"2\"><input type=\"hidden\" name=\"version\" value=\"3\"><textarea name=\"body\">B</textarea></form></template><template data-part=\"live\"><ul lingot-live><li><input type=\"hidden\" name=\"version\" value=\"3\"></li></ul></template>";
        let sent = vec![
            ("_csrf".to_string(), "old".to_string()),
            ("id".to_string(), "2".to_string()),
            ("version".to_string(), "1\"<".to_string()),
            ("body".to_string(), "A".to_string()),
        ];
        let g = keep_sent_hidden(f, &sent);
        assert!(g.contains("name=\"version\" value=\"1&quot;&lt;\""), "{g}");
        assert!(g.contains("name=\"_csrf\" value=\"new\""), "{g}");
        assert!(g.contains("name=\"id\" value=\"2\""), "{g}");
        // Hors du formulaire (une zone), rien ne change.
        assert!(
            g.ends_with("<li><input type=\"hidden\" name=\"version\" value=\"3\"></li></ul></template>"),
            "{g}"
        );
        assert_eq!(keep_sent_hidden("<p>x</p>", &sent), "<p>x</p>");
    }

    #[test]
    fn the_sent_form_the_zones_and_the_toasts_outside_it() {
        let f = cut(PAGE, "save", 1);
        assert_eq!(
            f,
            "<template data-part=\"form\" data-count=\"2\"><form method=\"post\" action=\"/_action/save\" class=\"ui-form\"><input name=\"a\" value=\"1 &lt; 2\"><textarea name=\"b\"></form></textarea><div ui-x class=\"ui-toast\">in</div></form></template>\
<template data-part=\"live\"><ul lingot-live><li><form method=\"post\" action=\"/_action/del\"><button>x</button></form></li><ul><li>n</li></ul></ul></template>\
<template data-part=\"live\"><tbody lingot-live><tr><td>1</td></tr></tbody></template>\
<template data-part=\"toast\"><div class=\"ui-toast ui-toast-success\" role=\"status\"><p>Saved.</p></div></template>"
        );
        let g = cut(PAGE, "save", 2);
        assert!(g.starts_with("<template data-part=\"form\" data-count=\"2\"><form method=\"post\" action=\"/_action/save\" class=\"ui-form\"><input name=\"a\"><br/></form></template>"));
        // Un formulaire qui n'est plus rendu : la partie est vide, le compte
        // dit pourquoi.
        let h = cut(PAGE, "save", 3);
        assert!(
            h.starts_with("<template data-part=\"form\" data-count=\"2\"></template><template data-part=\"live\">")
        );
        assert!(cut(PAGE, "nothing", 1).starts_with("<template data-part=\"form\" data-count=\"0\"></template>"));
    }

    #[test]
    fn the_sent_form_is_found_by_its_hidden_fields_not_its_rank() {
        let page = "<body>\
<form method=\"post\" action=\"/_action/edit\"><input type=\"hidden\" name=\"_form\" value=\"1\"><input type=\"hidden\" name=\"id\" value=\"7\"><input type=\"hidden\" name=\"version\" value=\"3\"><input name=\"a\"></form>\
<form method=\"post\" action=\"/_action/edit\"><input type=\"hidden\" name=\"_form\" value=\"2\"><input type=\"hidden\" name=\"id\" value=\"5\"><input type=\"hidden\" name=\"version\" value=\"9\"><input name=\"a\"></form>\
<form method=\"post\" action=\"/_action/edit\"><input type=\"hidden\" name=\"_form\" value=\"3\"><input type=\"hidden\" name=\"id\" value=\"a&amp;b\"><input name=\"a\"></form>\
</body>";
        let sent = |id: &str, v: &str| {
            vec![
                ("_form".to_string(), "1".to_string()),
                ("id".to_string(), id.to_string()),
                ("version".to_string(), v.to_string()),
                ("a".to_string(), "x".to_string()),
            ]
        };
        // Rang 1 envoyé, mais la ligne 5 est maintenant la deuxième ; sa
        // version a changé (l'action l'a écrite).
        let v = &["version"];
        let (f, k) = cut_matching(page, "edit", 1, &sent("5", "10"), v);
        assert_eq!(k, 2);
        assert!(f.contains("value=\"5\""), "{f}");
        assert!(f.starts_with("<template data-part=\"form\" data-count=\"3\">"));
        // Valeur échappée dans la page.
        assert_eq!(cut_matching(page, "edit", 1, &sent("a&b", "0"), v).1, 3);
        // Révisé le 10 décembre 2026 (rapport n° 57, G2) : rien de commun,
        // aucun formulaire, et non plus celui du rang envoyé.
        let (f, k) = cut_matching(page, "edit", 2, &sent("99", "0"), v);
        assert_eq!(k, 0);
        assert_eq!(f.matches("<form").count(), 0, "{f}");
        assert!(
            f.starts_with("<template data-part=\"form\" data-count=\"3\"></template>"),
            "{f}"
        );
        assert_eq!(cut_matching(page, "edit", 9, &sent("99", "0"), v).1, 0);
        assert_eq!(cut_matching(page, "other", 1, &sent("5", "0"), v).1, 0);
        // Sans paramètre de version connu, la version désigne aussi la
        // ligne : une version différente n'est pas la même ligne.
        assert_eq!(cut_matching(page, "edit", 1, &sent("5", "10"), &[]).1, 0);
        assert_eq!(cut_matching(page, "edit", 1, &sent("5", "9"), &[]).1, 2);
    }

    /// Rapport n° 57, G2 : la ligne 1, renommée, a quitté la page triée ;
    /// la ligne 3 a la même version. Son formulaire n'est pas rendu à la
    /// place, même au rang envoyé.
    #[test]
    fn a_row_that_left_the_page_never_gives_the_form_of_another_row() {
        let row = |id: u32, ver: u32| {
            format!(
                "<form method=\"post\" action=\"/_action/rename\"><input type=\"hidden\" name=\"_csrf\" value=\"c\"><input type=\"hidden\" name=\"id\" value=\"{id}\"><input type=\"hidden\" name=\"version\" value=\"{ver}\"><input name=\"title\"></form>"
            )
        };
        let page = format!("<body><table>{}{}{}</table></body>", row(3, 0), row(2, 1), row(4, 0));
        let sent = vec![
            ("_csrf".to_string(), "c".to_string()),
            ("id".to_string(), "1".to_string()),
            ("version".to_string(), "0".to_string()),
            ("title".to_string(), "Zulu".to_string()),
        ];
        let (f, k) = cut_matching(&page, "rename", 1, &sent, &["version"]);
        assert_eq!(k, 0);
        assert!(!f.contains("name=\"id\""), "{f}");
        // Deux champs cachés d'identité (un jeton et un `id`) : les deux
        // doivent être égaux.
        let page = "<form method=\"post\" action=\"/_action/r\"><input type=\"hidden\" name=\"token\" value=\"t\"><input type=\"hidden\" name=\"id\" value=\"2\"><input type=\"hidden\" name=\"version\" value=\"1\"></form>";
        let sent = |tok: &str, id: &str| {
            vec![
                ("token".to_string(), tok.to_string()),
                ("id".to_string(), id.to_string()),
                ("version".to_string(), "0".to_string()),
            ]
        };
        assert_eq!(cut_matching(page, "r", 1, &sent("t", "2"), &["version"]).1, 1);
        assert_eq!(cut_matching(page, "r", 1, &sent("u", "2"), &["version"]).1, 0);
        assert_eq!(cut_matching(page, "r", 1, &sent("t", "3"), &["version"]).1, 0);
    }

    #[test]
    fn the_header_names_an_action_and_a_rank() {
        assert_eq!(parse_header("save_note 2"), Some(("save_note", 2)));
        assert_eq!(parse_header("save_note 0"), None);
        assert_eq!(parse_header("save note"), None);
        assert_eq!(parse_header("../x 1"), None);
        assert_eq!(parse_header("save"), None);
    }
}

//! Lecture, élagage et minification du CSS des composants.
//!
//! Un analyseur juste assez grand pour le CSS que Lingot embarque : des
//! règles, des blocs `@media` ou `@supports` qui contiennent des règles,
//! des commentaires. Une règle ne reste que si chacun des sélecteurs gardés
//! ne nomme que des classes employées.

use std::collections::BTreeSet;

/// Un élément d'une feuille.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// `sélecteurs { déclarations }`.
    Rule { selectors: String, body: String },
    /// `@media ... { éléments }` (ou `@supports`, `@layer` à bloc).
    Block { prelude: String, items: Vec<Item> },
    /// Une autre règle `@` (`@keyframes`, `@font-face`), gardée telle quelle.
    At(String),
}

/// Retire les commentaires `/* */`, hors chaînes.
pub fn strip_comments(css: &str) -> String {
    let b = css.as_bytes();
    let mut out = String::with_capacity(css.len());
    let mut i = 0;
    let mut quote: Option<u8> = None;
    let mut start = 0;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = quote {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if c == b'"' || c == b'\'' {
            quote = Some(c);
            i += 1;
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            out.push_str(&css[start..i]);
            i = css[i + 2..].find("*/").map_or(b.len(), |e| i + 2 + e + 2);
            start = i;
            continue;
        }
        i += 1;
    }
    out.push_str(&css[start.min(css.len())..]);
    out
}

/// Fin du bloc `{ ... }` ouvert juste avant `from` : l'indice de `}`.
fn block_end(s: &str, from: usize) -> usize {
    let b = s.as_bytes();
    let mut depth = 1;
    let mut i = from;
    let mut quote: Option<u8> = None;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = quote {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
        } else if c == b'"' || c == b'\'' {
            quote = Some(c);
        } else if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            depth -= 1;
            if depth == 0 {
                return i;
            }
        }
        i += 1;
    }
    b.len()
}

/// Lit une feuille sans commentaires.
pub fn parse(css: &str) -> Vec<Item> {
    let css = strip_comments(css);
    parse_items(&css)
}

fn parse_items(s: &str) -> Vec<Item> {
    let mut items = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let Some(open) = rest.find(['{', ';']) else {
            break;
        };
        let prelude = rest[..open].trim();
        if rest.as_bytes()[open] == b';' {
            // `@import ...;` et autres instructions : gardées.
            if !prelude.is_empty() {
                items.push(Item::At(format!("{prelude};")));
            }
            i += open + 1;
            continue;
        }
        let body_start = i + open + 1;
        let end = block_end(s, body_start);
        let body = &s[body_start..end.min(s.len())];
        if let Some(at) = prelude.strip_prefix('@') {
            let kw = at.split(|c: char| c.is_whitespace() || c == '(').next().unwrap_or("");
            if matches!(kw, "media" | "supports" | "layer" | "container" | "starting-style") {
                items.push(Item::Block {
                    prelude: prelude.to_string(),
                    items: parse_items(body),
                });
            } else {
                items.push(Item::At(format!("{prelude}{{{body}}}")));
            }
        } else if !prelude.is_empty() {
            items.push(Item::Rule {
                selectors: prelude.to_string(),
                body: body.trim().to_string(),
            });
        }
        i = end + 1;
    }
    items
}

/// Coupe une liste de sélecteurs à ses virgules de premier niveau.
pub fn split_selectors(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    for c in s.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(cur.trim().to_string());
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// Classes nommées par un sélecteur (`.a:hover > .b` → `a`, `b`).
pub fn classes(selector: &str) -> Vec<String> {
    let mut out = Vec::new();
    let b: Vec<char> = selector.chars().collect();
    let mut i = 0;
    while i < b.len() {
        if b[i] == '\\' {
            i += 2;
            continue;
        }
        if b[i] == '[' {
            // Valeur d'attribut : ses points ne sont pas des classes.
            while i < b.len() && b[i] != ']' {
                i += 1;
            }
            continue;
        }
        if b[i] == '.'
            && b.get(i + 1)
                .is_some_and(|c| c.is_alphabetic() || *c == '-' || *c == '_' || *c == '\\')
        {
            let mut name = String::new();
            i += 1;
            while i < b.len() {
                let c = b[i];
                if c == '\\' && i + 1 < b.len() {
                    name.push(b[i + 1]);
                    i += 2;
                    continue;
                }
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    name.push(c);
                    i += 1;
                } else {
                    break;
                }
            }
            out.push(name);
            continue;
        }
        i += 1;
    }
    out
}

/// Garde ce dont chaque classe est dans `used` ; une règle sans classe
/// reste.
pub fn prune(items: Vec<Item>, used: &BTreeSet<String>) -> Vec<Item> {
    let mut out = Vec::new();
    for item in items {
        match item {
            Item::Rule { selectors, body } => {
                let kept: Vec<String> = split_selectors(&selectors)
                    .into_iter()
                    .filter(|s| classes(s).iter().all(|c| used.contains(c)))
                    .collect();
                if !kept.is_empty() {
                    out.push(Item::Rule {
                        selectors: kept.join(","),
                        body,
                    });
                }
            }
            Item::Block { prelude, items } => {
                let items = prune(items, used);
                if !items.is_empty() {
                    out.push(Item::Block { prelude, items });
                }
            }
            // Une animation d'un composant (`@keyframes ui-toast`) suit la
            // classe de même nom.
            Item::At(a) => {
                let name = a.strip_prefix("@keyframes").map(|r| {
                    r.trim_start()
                        .split(|c: char| c.is_whitespace() || c == '{')
                        .next()
                        .unwrap_or("")
                });
                if name.is_none_or(|n| !n.starts_with(crate::CLASS_PREFIX) || used.contains(n)) {
                    out.push(Item::At(a));
                }
            }
        }
    }
    out
}

/// Les groupes de classes d'un sélecteur qui visent un même élément
/// (`.a.b:hover > .c` → [`a`, `b`], [`c`]) ; ce que `:not(...)` écarte
/// n'en est pas.
fn compounds(selector: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut depth, mut skip) = (0i32, 0i32);
    for c in selector.chars() {
        match c {
            '(' | '[' => {
                depth += 1;
                if skip > 0 || cur.ends_with(":not") {
                    skip += 1;
                }
            }
            ')' | ']' => {
                depth -= 1;
                skip = (skip - 1).max(0);
            }
            ' ' | '>' | '+' | '~' if depth == 0 => {
                out.push(classes(&cur));
                cur.clear();
                continue;
            }
            _ => {}
        }
        if skip == 0 || c == '(' {
            cur.push(c);
        }
    }
    out.push(classes(&cur));
    out
}

/// Garde, d'un composant dont les options se combinent sur un même élément
/// (`.ui-button-outlined.ui-button-danger`), les règles dont un élément de
/// l'application porte toutes les classes : `together` liste les classes
/// de chaque élément (12 décembre 2026). Une règle d'une seule classe par
/// élément visé reste, [`prune`] la juge.
pub fn prune_together(items: Vec<Item>, together: &BTreeSet<Vec<String>>) -> Vec<Item> {
    let met = |group: &Vec<String>| group.len() < 2 || together.iter().any(|e| group.iter().all(|c| e.contains(c)));
    let mut out = Vec::new();
    for item in items {
        match item {
            Item::Rule { selectors, body } => {
                let kept: Vec<String> = split_selectors(&selectors)
                    .into_iter()
                    .filter(|s| compounds(s).iter().all(met))
                    .collect();
                if !kept.is_empty() {
                    out.push(Item::Rule {
                        selectors: kept.join(","),
                        body,
                    });
                }
            }
            Item::Block { prelude, items } => {
                let items = prune_together(items, together);
                if !items.is_empty() {
                    out.push(Item::Block { prelude, items });
                }
            }
            at => out.push(at),
        }
    }
    out
}

/// Remplace chaque `dt('clé')` d'un texte par ce que rend `f`.
pub fn replace_dt<E>(text: &str, f: &mut impl FnMut(&str) -> Result<String, E>) -> Result<String, E> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("dt(") {
        // `dt(` dans un mot plus long (`width(`) n'est pas un appel.
        let before = rest[..at].chars().last();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '-' || c == '_') {
            out.push_str(&rest[..at + 3]);
            rest = &rest[at + 3..];
            continue;
        }
        out.push_str(&rest[..at]);
        let after = &rest[at + 3..];
        let Some(close) = after.find(')') else {
            out.push_str(&rest[at..]);
            return Ok(out);
        };
        let key = after[..close].trim().trim_matches(|c| c == '\'' || c == '"');
        out.push_str(&f(key)?);
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Applique `f` à chaque corps de règle (et prélude de bloc).
pub fn map_bodies<E>(items: Vec<Item>, f: &mut impl FnMut(&str) -> Result<String, E>) -> Result<Vec<Item>, E> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        out.push(match item {
            Item::Rule { selectors, body } => Item::Rule {
                selectors,
                body: f(&body)?,
            },
            Item::Block { prelude, items } => Item::Block {
                prelude,
                items: map_bodies(items, f)?,
            },
            Item::At(a) => Item::At(f(&a)?),
        });
    }
    Ok(out)
}

/// Écrit des éléments, minifiés.
pub fn write(items: &[Item], out: &mut String) {
    for item in items {
        match item {
            Item::Rule { selectors, body } => {
                let body = minify(body);
                if body.is_empty() {
                    continue;
                }
                out.push_str(&minify(selectors));
                out.push('{');
                out.push_str(&body);
                out.push('}');
            }
            Item::Block { prelude, items } => {
                let mut inner = String::new();
                write(items, &mut inner);
                if inner.is_empty() {
                    continue;
                }
                out.push_str(&minify(prelude));
                out.push('{');
                out.push_str(&inner);
                out.push('}');
            }
            Item::At(a) => out.push_str(&minify(a)),
        }
    }
}

/// Minifie un morceau de CSS sans commentaires : blancs réduits à un
/// espace, ôtés autour de `{ } ; , >` et après `:`, dernier `;` d'un bloc
/// retiré. Les chaînes et les blancs significatifs (`calc(a + b)`,
/// combinateur descendant) restent.
pub fn minify(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut chars = css.chars().peekable();
    let mut pending_space = false;
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            out.push(c);
            if c == '\\' {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            } else if c == q {
                quote = None;
            }
            continue;
        }
        if c.is_whitespace() {
            pending_space = true;
            continue;
        }
        let tight = |x: char| matches!(x, '{' | '}' | ';' | ',' | '>' | ':' | '(' | '=');
        if pending_space {
            let prev = out.chars().last();
            let drop_before = matches!(c, '{' | '}' | ';' | ',' | '>' | ')' | '!');
            let drop_after = prev.is_none_or(tight);
            if !drop_before && !drop_after {
                out.push(' ');
            }
            pending_space = false;
        }
        if c == '}' && out.ends_with(';') {
            out.pop();
        }
        if c == '"' || c == '\'' {
            quote = Some(c);
        }
        out.push(c);
    }
    if out.ends_with(';') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn rules_are_kept_only_when_all_their_classes_are_used() {
        let css = "/* c */ .a { color: red; }\n.a.b, .c { margin: 0 }\nbody{x:y}\n@media (width >= 40rem) { .b { p: 1 } }\n@keyframes k { from { opacity: 0 } }";
        let mut out = String::new();
        write(&prune(parse(css), &used(&["a", "c"])), &mut out);
        assert_eq!(out, ".a{color:red}.c{margin:0}body{x:y}@keyframes k{from{opacity:0}}");
    }

    #[test]
    fn component_animations_and_starting_styles_follow_their_classes() {
        let css = "@keyframes ui-a { to { x: 1 } } @keyframes ui-b { to { x: 2 } } @starting-style { .ui-a { o: 0 } .ui-b { o: 1 } }";
        let mut out = String::new();
        write(&prune(parse(css), &used(&["ui-a"])), &mut out);
        assert_eq!(out, "@keyframes ui-a{to{x:1}}@starting-style{.ui-a{o:0}}");
    }

    #[test]
    fn class_names_are_read_with_escapes_and_pseudo_classes() {
        assert_eq!(classes(".md\\:p-4:hover > .x-y"), vec!["md:p-4", "x-y"]);
        assert_eq!(classes("input[type='x.y'].z"), vec!["z"]);
        assert_eq!(split_selectors(".a:is(.b, .c), .d"), vec![".a:is(.b, .c)", ".d"]);
        assert_eq!(classes("0.5rem"), Vec::<String>::new());
    }

    #[test]
    fn dt_calls_are_replaced() {
        let r: Result<String, ()> = replace_dt("a: dt('x.y') calc(dt(\"z\") / 2); width(1)", &mut |k| {
            Ok(format!("<{k}>"))
        });
        assert_eq!(r.unwrap(), "a: <x.y> calc(<z> / 2); width(1)");
    }

    #[test]
    fn minification_keeps_what_matters() {
        assert_eq!(
            minify(".a  .b > .c , .d { margin: 0 ;  width: calc(100% - 2px) ; }"),
            ".a .b>.c,.d{margin:0;width:calc(100% - 2px)}"
        );
        assert_eq!(minify("content: ' a  b ';"), "content:' a  b '");
        assert_eq!(minify("@media (width >= 40rem)"), "@media (width>=40rem)");
        assert_eq!(minify(".a :not(.b)"), ".a :not(.b)");
    }
}

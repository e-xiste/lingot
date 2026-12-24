//! Coloration des blocs de code d'un gabarit (`{{#code lingot}} ... {{/code}}`,
//! 9 décembre 2026).
//!
//! Le code est un texte littéral du gabarit : il est coloré une fois, à la
//! compilation, et sort comme un `<pre class="code" data-lang="..."><code>`
//! dont chaque caractère est échappé. Les seules balises produites sont des
//! `<span class="t-c|t-s|t-p|t-k">` (commentaire, chaîne, paramètre ou
//! balise de gabarit, mot-clé), les classes de `site/build.py`.
//!
//! Analyseurs écrits à la main, sans expression régulière : chacun rend, sur
//! les exemples du site, la même coloration que `site/build.py`.

/// Langages admis, dans l'ordre où le diagnostic les cite.
pub const LANGUAGES: &[&str] = &["lingot", "html", "sh", "toml", "json", "css", "text"];

/// Mots-clés du langage Lingot (ceux de `site/build.py`).
const KEYWORDS: &[&str] = &[
    "select",
    "from",
    "where",
    "join",
    "left",
    "on",
    "and",
    "or",
    "not",
    "is",
    "null",
    "in",
    "exists",
    "between",
    "as",
    "order",
    "group",
    "by",
    "limit",
    "page",
    "insert",
    "update",
    "delete",
    "into",
    "values",
    "set",
    "returning",
    "table",
    "enum",
    "view",
    "action",
    "policy",
    "predicate",
    "columns",
    "expose",
    "render",
    "layout",
    "load",
    "begin",
    "end",
    "check",
    "else",
    "let",
    "return",
    "returns",
    "one",
    "primary",
    "key",
    "references",
    "unique",
    "default",
    "cascade",
    "restrict",
    "conflict",
    "do",
    "nothing",
    "filter",
    "public",
    "authenticated",
    "get",
    "post",
    "status",
    "asc",
    "desc",
    "nulls",
    "first",
    "last",
    "true",
    "false",
    "array",
    "put",
    "patch",
    "case",
    "when",
    "then",
    "operator",
    "unscoped",
    "schedule",
    "every",
    "interval",
    "scan",
    "max",
    "function",
    "effect",
    "perform",
    "retry",
    "header",
    "download",
    "migrate",
    "drop",
    "rename",
    "column",
    "batches",
    "excluded",
    "cache",
];

/// Classe d'un morceau coloré.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Commentaire.
    C,
    /// Chaîne.
    S,
    /// Paramètre (`:nom`), balise de gabarit (`{{...}}`), clé JSON.
    P,
    /// Mot-clé.
    K,
}

impl Kind {
    fn class(self) -> &'static str {
        match self {
            Kind::C => "t-c",
            Kind::S => "t-s",
            Kind::P => "t-p",
            Kind::K => "t-k",
        }
    }
}

/// Échappe un texte pour le contenu d'un élément : `&`, `<`, `>`, `"`, `'`.
pub fn escape(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            c => out.push(c),
        }
    }
}

/// Le bloc entier, `<pre class="code" data-lang="..."><code>...</code></pre>`.
/// `lang` est un des `LANGUAGES`.
pub fn block(code: &str, lang: &str) -> String {
    let mut out = String::with_capacity(code.len() * 2 + 64);
    out.push_str("<pre class=\"code\" data-lang=\"");
    out.push_str(lang);
    out.push_str("\"><code>");
    highlight_into(&mut out, code, lang);
    out.push_str("</code></pre>");
    out
}

/// Le code coloré et échappé, sans l'enveloppe.
pub fn highlight(code: &str, lang: &str) -> String {
    let mut out = String::with_capacity(code.len() * 2);
    highlight_into(&mut out, code, lang);
    out
}

fn highlight_into(out: &mut String, code: &str, lang: &str) {
    let spans = match lang {
        "lingot" => lingot(code),
        "html" => template(code),
        "sh" => shell(code),
        "toml" => toml(code),
        "json" => json(code),
        "css" => css(code),
        _ => Vec::new(),
    };
    let mut pos = 0;
    for (start, end, kind) in spans {
        escape(out, &code[pos..start]);
        out.push_str("<span class=\"");
        out.push_str(kind.class());
        out.push_str("\">");
        escape(out, &code[start..end]);
        out.push_str("</span>");
        pos = end;
    }
    escape(out, &code[pos..]);
}

type Spans = Vec<(usize, usize, Kind)>;

/// Caractère de mot, au sens de `\w` (Unicode) : lettre, chiffre, `_`.
fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Fin de ligne à partir de `i` (position du `\n`, ou la fin).
fn line_end(s: &str, i: usize) -> usize {
    s[i..].find('\n').map_or(s.len(), |k| i + k)
}

/// `"..."` sur une ligne, depuis le guillemet en `i` : fin exclusive.
fn double_quoted(s: &str, i: usize) -> Option<usize> {
    let rest = &s[i + 1..];
    let k = rest.find(['"', '\n'])?;
    (rest.as_bytes()[k] == b'"').then_some(i + 1 + k + 1)
}

/// `'...'` avec `''` pour une apostrophe, sur une ligne, comme
/// `'(?:[^'\n]|'')*'` : la fermeture la plus lointaine.
fn single_quoted(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut j = i + 1;
    let mut last = None;
    while j < b.len() && b[j] != b'\n' {
        if b[j] == b'\'' {
            if b.get(j + 1) == Some(&b'\'') {
                last = Some(j + 1);
                j += 2;
                continue;
            }
            return Some(j + 1);
        }
        j += 1;
    }
    last
}

fn lingot(s: &str) -> Spans {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut prev_word = false;
    while i < s.len() {
        let c = s[i..].chars().next().unwrap_or(' ');
        if s[i..].starts_with("--") {
            let e = line_end(s, i);
            out.push((i, e, Kind::C));
            i = e;
            prev_word = false;
            continue;
        }
        let quoted = match c {
            '\'' => single_quoted(s, i),
            '"' => double_quoted(s, i),
            _ => None,
        };
        if let Some(e) = quoted {
            out.push((i, e, Kind::S));
            prev_word = false;
            i = e;
            continue;
        }
        if c == ':'
            && let Some(&n) = b.get(i + 1)
            && (n.is_ascii_lowercase() || n == b'_')
        {
            let mut e = i + 2;
            while e < b.len() && (b[e].is_ascii_lowercase() || b[e].is_ascii_digit() || b[e] == b'_') {
                e += 1;
            }
            out.push((i, e, Kind::P));
            // Le dernier caractère du paramètre est un caractère de mot.
            prev_word = true;
            i = e;
            continue;
        }
        if word(c) && !prev_word {
            let e = s[i..].find(|x: char| !word(x)).map_or(s.len(), |k| i + k);
            if KEYWORDS.contains(&&s[i..e]) {
                out.push((i, e, Kind::K));
            }
            prev_word = true;
            i = e;
            continue;
        }
        prev_word = word(c);
        i += c.len_utf8();
    }
    out
}

/// Gabarit : `{{...}}` sur une ligne, et les attributs `lingot-*`.
fn template(s: &str) -> Spans {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if s[i..].starts_with("{{") {
            let e = line_end(s, i);
            if let Some(k) = s[i + 2..e].find("}}") {
                let end = i + 2 + k + 2;
                out.push((i, end, Kind::P));
                i = end;
                continue;
            }
        }
        if s[i..].starts_with("lingot-") && b.get(i + 7).is_some_and(u8::is_ascii_lowercase) {
            let mut e = i + 8;
            while e < b.len() && b[e].is_ascii_lowercase() {
                e += 1;
            }
            out.push((i, e, Kind::K));
            i = e;
            continue;
        }
        i += s[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// Shell : une ligne qui commence par `#`.
fn shell(s: &str) -> Spans {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let e = line_end(s, i);
        if s[i..e].starts_with('#') {
            out.push((i, e, Kind::C));
        }
        i = e + 1;
    }
    out
}

/// TOML : commentaires, chaînes, en-têtes de section `[nom]` en début de
/// ligne.
fn toml(s: &str) -> Spans {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'#' => {
                let e = line_end(s, i);
                out.push((i, e, Kind::C));
                i = e;
                continue;
            }
            b'"' => {
                if let Some(e) = double_quoted(s, i) {
                    out.push((i, e, Kind::S));
                    i = e;
                    continue;
                }
            }
            b'[' if i == 0 || b[i - 1] == b'\n' => {
                let mut e = i + 1;
                while e < b.len() && b[e].is_ascii_lowercase() {
                    e += 1;
                }
                if e > i + 1 && b.get(e) == Some(&b']') {
                    out.push((i, e + 1, Kind::K));
                    i = e + 1;
                    continue;
                }
            }
            _ => {}
        }
        i += s[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// JSON : clés (`t-p`), chaînes (`t-s`), `true`, `false`, `null` (`t-k`).
fn json(s: &str) -> Spans {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'"' {
            // Une chaîne JSON : `\"` ne la ferme pas.
            let mut chars = s[i + 1..].char_indices();
            let mut close = None;
            while let Some((k, c)) = chars.next() {
                match c {
                    '"' => {
                        close = Some(i + 1 + k + 1);
                        break;
                    }
                    '\n' => break,
                    '\\' => {
                        chars.next();
                    }
                    _ => {}
                }
            }
            if let Some(end) = close {
                let after = s[end..].trim_start_matches([' ', '\t']);
                let kind = if after.starts_with(':') { Kind::P } else { Kind::S };
                out.push((i, end, kind));
                i = end;
                continue;
            }
            i += 1;
            continue;
        }
        if b[i].is_ascii_lowercase() && (i == 0 || !word(char::from(b[i - 1]))) {
            let mut e = i;
            while e < b.len() && b[e].is_ascii_alphanumeric() {
                e += 1;
            }
            if matches!(&s[i..e], "true" | "false" | "null") {
                out.push((i, e, Kind::K));
            }
            i = e;
            continue;
        }
        i += s[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// CSS : commentaires `/* */` et chaînes.
fn css(s: &str) -> Spans {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if s[i..].starts_with("/*") {
            let e = s[i + 2..].find("*/").map_or(s.len(), |k| i + 2 + k + 2);
            out.push((i, e, Kind::C));
            i = e;
            continue;
        }
        if b[i] == b'"' || b[i] == b'\'' {
            let q = b[i];
            if let Some(k) = s[i + 1..].find(|c: char| c as u32 == u32::from(q) || c == '\n')
                && b[i + 1 + k] == q
            {
                out.push((i, i + k + 2, Kind::S));
                i += k + 2;
                continue;
            }
        }
        i += s[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lingot_colors_comments_strings_params_and_keywords() {
        let h = highlight(
            "-- notes\nview v(id id) as select n.id from notes n where n.id = :id and n.t = 'it''s';",
            "lingot",
        );
        assert_eq!(
            h,
            "<span class=\"t-c\">-- notes</span>\n<span class=\"t-k\">view</span> v(id id) <span class=\"t-k\">as</span> <span class=\"t-k\">select</span> n.id <span class=\"t-k\">from</span> notes n <span class=\"t-k\">where</span> n.id = <span class=\"t-p\">:id</span> <span class=\"t-k\">and</span> n.t = <span class=\"t-s\">&#x27;it&#x27;&#x27;s&#x27;</span>;"
        );
    }

    #[test]
    fn keywords_are_whole_words_only() {
        assert_eq!(
            highlight("inserted selection endless", "lingot"),
            "inserted selection endless"
        );
        assert_eq!(highlight("viewé", "lingot"), "viewé");
        assert_eq!(highlight("x:view", "lingot"), "x<span class=\"t-p\">:view</span>");
    }

    #[test]
    fn an_unclosed_quote_is_plain_text() {
        assert_eq!(highlight("'abc\n'", "lingot"), "&#x27;abc\n&#x27;");
        // La fermeture la plus lointaine : `'a''` se lit `'a'` suivi de `'`.
        assert_eq!(
            highlight("'a'' b", "lingot"),
            "<span class=\"t-s\">&#x27;a&#x27;</span>&#x27; b"
        );
    }

    #[test]
    fn templates_color_tags_and_lingot_attributes() {
        assert_eq!(
            highlight("<form lingot-action=\"x\">{{t 'a'}}</form>", "html"),
            "&lt;form <span class=\"t-k\">lingot-action</span>=&quot;x&quot;&gt;<span class=\"t-p\">{{t &#x27;a&#x27;}}</span>&lt;/form&gt;"
        );
        // `{{` sans fermeture sur la ligne : du texte.
        assert_eq!(highlight("{{a\n}}", "html"), "{{a\n}}");
    }

    #[test]
    fn shell_toml_json_css() {
        assert_eq!(
            highlight("# c\nls # no", "sh"),
            "<span class=\"t-c\"># c</span>\nls # no"
        );
        assert_eq!(
            highlight("[ui]\nx = \"a\" # b", "toml"),
            "<span class=\"t-k\">[ui]</span>\nx = <span class=\"t-s\">&quot;a&quot;</span> <span class=\"t-c\"># b</span>"
        );
        assert_eq!(
            highlight("{\"a\": \"b\\\"\", \"c\": true}", "json"),
            "{<span class=\"t-p\">&quot;a&quot;</span>: <span class=\"t-s\">&quot;b\\&quot;&quot;</span>, <span class=\"t-p\">&quot;c&quot;</span>: <span class=\"t-k\">true</span>}"
        );
        assert_eq!(
            highlight("a { content: \"x\"; } /* c */", "css"),
            "a { content: <span class=\"t-s\">&quot;x&quot;</span>; } <span class=\"t-c\">/* c */</span>"
        );
    }

    #[test]
    fn text_is_only_escaped_and_nothing_escapes_the_block() {
        let b = block("</code></pre><script>alert(1)</script>", "text");
        assert_eq!(
            b,
            "<pre class=\"code\" data-lang=\"text\"><code>&lt;/code&gt;&lt;/pre&gt;&lt;script&gt;alert(1)&lt;/script&gt;</code></pre>"
        );
        for lang in LANGUAGES {
            let h = highlight("<b onclick=\"x\">'&amp;'</b> -- <i>", lang);
            assert!(
                !h.contains("<b") && !h.contains("<i") && !h.contains("&amp;'"),
                "{lang}: {h}"
            );
        }
    }
}

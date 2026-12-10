//! Markdown restreint (interface riche, tranche 2, 10 décembre 2026).
//!
//! Le texte riche d'une application se stocke en Markdown, dans une colonne
//! `text`, et se rend côté serveur par `{{markdown x}}` en un HTML que ce
//! module garantit : chaque caractère venu du texte est échappé, et les
//! seules balises écrites sont celles de la liste fermée ci-dessous, sans
//! autre attribut que `href` (vérifié) et `rel` (fixe) d'un lien, et `start`
//! (un entier) d'une liste numérotée.
//!
//! - Blocs : paragraphes (séparés par une ligne vide), titres `##` et `###`
//!   (`<h2>`, `<h3>` ; `#` et `####` restent du texte : le `<h1>` est celui
//!   de la page), listes à puces (`-`, `*`, `+`) et numérotées (`1.`, `1)`),
//!   d'un seul niveau, citation (`>`), code entre deux lignes ```` ``` ````.
//! - En ligne : `**gras**`, `*italique*` (aussi `__` et `_`, pas au milieu
//!   d'un mot), `` `code` ``, `[texte](adresse)`, échappement par `\`.
//! - Adresse d'un lien : `https://...`, ou relative (`/a`, `a/b`, `#x`,
//!   `?q`, `./a`, `../a`), sans schéma, sans `//` en tête, sans blanc, sans
//!   caractère de contrôle ni `\`, `<`, `>`, `"`, `'`, `` ` ``. Une autre
//!   adresse laisse le texte tel qu'écrit, échappé. `rel="nofollow ugc"`.
//!
//! Ni HTML brut (`<b>` reste `&lt;b&gt;`), ni image, ni tableau, ni lien
//! automatique : le plus strict. Temps linéaire : une recherche de fermeture
//! qui échoue n'est jamais refaite (`Memo`), l'imbrication s'arrête à
//! `MAX_DEPTH`.

/// Imbrication au plus des éléments en ligne (gras dans un lien...).
const MAX_DEPTH: usize = 4;
/// Longueur au plus d'une adresse de lien.
const MAX_URL: usize = 2048;

/// Ce que nomme `data-markdown-labels`, dans l'ordre : la barre d'outils,
/// ses boutons, l'aperçu. Les textes sont ceux de l'application ; ces mots
/// anglais ne servent qu'aux messages du compilateur.
pub const LABELS: &[&str] = &[
    "Formatting",
    "Bold",
    "Italic",
    "Link",
    "Heading",
    "Bulleted list",
    "Numbered list",
    "Quote",
    "Code",
    "Preview",
];

/// Balises que le rendu écrit, et elles seules (vérifié par les tests).
pub const TAGS: &[&str] = &[
    "p",
    "h2",
    "h3",
    "ul",
    "ol",
    "li",
    "blockquote",
    "pre",
    "code",
    "strong",
    "em",
    "a",
];

/// Rend `src` en HTML sûr, ajouté à `out`.
pub fn render(src: &str, out: &mut String) {
    let lines: Vec<&str> = src.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let mut i = 0;
    let mut para: Vec<&str> = Vec::new();
    let flush = |para: &mut Vec<&str>, out: &mut String| {
        if !para.is_empty() {
            out.push_str("<p>");
            inline(&para.join("\n"), out);
            out.push_str("</p>\n");
            para.clear();
        }
    };
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_start_matches(' ');
        let indent = line.len() - t.len();
        if t.trim().is_empty() {
            flush(&mut para, out);
            i += 1;
            continue;
        }
        if indent < 4 && t.starts_with("```") {
            flush(&mut para, out);
            i += 1;
            let start = i;
            while i < lines.len() && !lines[i].trim_start_matches(' ').starts_with("```") {
                i += 1;
            }
            out.push_str("<pre><code>");
            for (k, l) in lines[start..i].iter().enumerate() {
                if k > 0 {
                    out.push('\n');
                }
                escape(l, out);
            }
            out.push_str("</code></pre>\n");
            i += 1;
            continue;
        }
        if indent < 4
            && let Some((level, text)) = heading(t)
        {
            flush(&mut para, out);
            out.push_str(if level == 2 { "<h2>" } else { "<h3>" });
            inline(text, out);
            out.push_str(if level == 2 { "</h2>\n" } else { "</h3>\n" });
            i += 1;
            continue;
        }
        if indent < 4 && t.starts_with('>') {
            flush(&mut para, out);
            out.push_str("<blockquote>");
            let mut inner: Vec<&str> = Vec::new();
            while i < lines.len() {
                let q = lines[i].trim_start_matches(' ');
                let Some(rest) = q.strip_prefix('>') else { break };
                let rest = rest.strip_prefix(' ').unwrap_or(rest);
                if rest.trim().is_empty() {
                    flush(&mut inner, out);
                } else {
                    inner.push(rest);
                }
                i += 1;
            }
            flush(&mut inner, out);
            out.push_str("</blockquote>\n");
            continue;
        }
        if indent < 4
            && let Some((ordered, start, _)) = item(t)
        {
            flush(&mut para, out);
            if ordered {
                if start == 1 {
                    out.push_str("<ol>");
                } else {
                    out.push_str(&format!("<ol start=\"{start}\">"));
                }
            } else {
                out.push_str("<ul>");
            }
            while i < lines.len() {
                let l = lines[i].trim_start_matches(' ');
                let Some((o, _, text)) = item(l).filter(|x| x.0 == ordered) else {
                    break;
                };
                let _ = o;
                let mut body = vec![text];
                i += 1;
                // Suite de l'élément : une ligne en retrait, non vide.
                while i < lines.len() {
                    let next = lines[i];
                    let nt = next.trim_start_matches(' ');
                    if next.len() - nt.len() >= 2 && !nt.trim().is_empty() {
                        body.push(nt);
                        i += 1;
                    } else {
                        break;
                    }
                }
                out.push_str("<li>");
                inline(&body.join("\n"), out);
                out.push_str("</li>");
            }
            out.push_str(if ordered { "</ol>\n" } else { "</ul>\n" });
            continue;
        }
        para.push(t);
        i += 1;
    }
    flush(&mut para, out);
}

/// `## titre` ou `### titre` : (niveau, texte).
fn heading(t: &str) -> Option<(u8, &str)> {
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    if !(2..=3).contains(&hashes) {
        return None;
    }
    let rest = &t[hashes..];
    if !rest.starts_with(' ') {
        return None;
    }
    let text = rest.trim();
    // `## Titre ##` : les `#` de fin ne sont pas du texte.
    let text = text.trim_end_matches('#').trim_end();
    if text.is_empty() {
        return None;
    }
    Some((hashes as u8, text))
}

/// Un élément de liste : (numérotée, premier numéro, texte).
fn item(t: &str) -> Option<(bool, u32, &str)> {
    for m in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(m)
            && !rest.trim().is_empty()
        {
            return Some((false, 1, rest.trim_start()));
        }
    }
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=9).contains(&digits) {
        let rest = &t[digits..];
        if let Some(text) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))
            && !text.trim().is_empty()
        {
            let n: u32 = t[..digits].parse().unwrap_or(1);
            return Some((true, n, text.trim_start()));
        }
    }
    None
}

/// Échappe un texte pour le contenu d'un élément ou un attribut entre
/// guillemets.
pub fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            // Un caractère de contrôle (hors saut de ligne et tabulation)
            // n'a rien à faire dans une page : remplacé.
            c if c.is_control() && c != '\n' && c != '\t' => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
}

/// L'adresse d'un lien est-elle admise ?
pub fn safe_url(u: &str) -> bool {
    if u.is_empty() || u.len() > MAX_URL {
        return false;
    }
    if u.chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\\' | '<' | '>' | '"' | '\'' | '`'))
    {
        return false;
    }
    if let Some(rest) = u.strip_prefix("https://") {
        return rest.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '[');
    }
    if u.starts_with("//") {
        return false;
    }
    // Relative : rien avant le premier `/`, `?` ou `#` ne nomme un schéma.
    let head = u.split(['/', '?', '#']).next().unwrap_or("");
    !head.contains(':')
}

/// Recherches de fermeture qui ont échoué : (marque, position de départ).
/// Une recherche plus loin échouerait aussi.
#[derive(Default)]
struct Memo {
    failed: Vec<(&'static str, usize)>,
}

impl Memo {
    fn known_bad(&self, mark: &'static str, from: usize) -> bool {
        self.failed.iter().any(|&(m, p)| m == mark && from >= p)
    }
    fn fail(&mut self, mark: &'static str, from: usize) {
        if !self.known_bad(mark, from) {
            self.failed.retain(|&(m, _)| m != mark);
            self.failed.push((mark, from));
        }
    }
}

fn inline(s: &str, out: &mut String) {
    let chars: Vec<char> = s.chars().collect();
    // Le `]` suivant chaque position (non échappé) : un lien se lit en temps
    // constant, même après mille `[` sans fermeture.
    let mut next_close = vec![usize::MAX; chars.len() + 1];
    for i in (0..chars.len()).rev() {
        next_close[i] = if chars[i] == ']' && (i == 0 || chars[i - 1] != '\\') {
            i
        } else {
            next_close[i + 1]
        };
    }
    // La fin d'une adresse : le premier `)` ou blanc suivant.
    let mut next_stop = vec![usize::MAX; chars.len() + 1];
    for i in (0..chars.len()).rev() {
        next_stop[i] = if chars[i] == ')' || chars[i].is_whitespace() {
            i
        } else {
            next_stop[i + 1]
        };
    }
    let mut ctx = Ctx {
        c: &chars,
        next_close: &next_close,
        next_stop: &next_stop,
    };
    spans(&mut ctx, 0, chars.len(), 0, false, out);
}

/// Ce que partagent les appels de `spans` d'un même texte.
struct Ctx<'a> {
    c: &'a [char],
    next_close: &'a [usize],
    next_stop: &'a [usize],
}

fn is_punct(c: char) -> bool {
    c.is_ascii_punctuation()
}

/// La fermeture d'une marque d'emphase (`**`, `*`, `__`, `_`) après `from`,
/// avant `end`.
fn closer(c: &[char], from: usize, end: usize, mark: &str) -> Option<usize> {
    let m: Vec<char> = mark.chars().collect();
    let n = m.len();
    let mut k = from;
    // Une longueur de code sans fermeture n'est cherchée qu'une fois.
    let mut no_code = [false; 4];
    while k + n <= end {
        if c[k] == '\\' {
            k += 2;
            continue;
        }
        if c[k] == '`' {
            // Un code en ligne ne contient pas de marque.
            let run = c[k..end].iter().take_while(|&&x| x == '`').count();
            if run <= 3 && !no_code[run] {
                if let Some(close) = code_end(c, k + run, end, run) {
                    k = close + run;
                    continue;
                }
                no_code[run] = true;
            }
            k += run;
            continue;
        }
        if c[k..k + n] == m[..] {
            let before = c[k - 1];
            let after = if k + n < end { c.get(k + n).copied() } else { None };
            let same_after = after == Some(m[0]);
            let flank = !before.is_whitespace() && !same_after;
            let word_ok = m[0] != '_' || after.is_none_or(|a| !a.is_alphanumeric());
            if flank && word_ok && k > from {
                return Some(k);
            }
            if same_after {
                // `***` : avance d'un caractère à la fois.
                k += 1;
                continue;
            }
        }
        k += 1;
    }
    None
}

/// Fin d'un code en ligne ouvert par `run` accents graves.
fn code_end(c: &[char], from: usize, end: usize, run: usize) -> Option<usize> {
    let mut k = from;
    while k < end {
        if c[k] == '`' {
            let r = c[k..end].iter().take_while(|&&x| x == '`').count();
            if r == run {
                return Some(k);
            }
            k += r;
        } else {
            k += 1;
        }
    }
    None
}

/// Rend `c[from..end]` en ligne.
fn spans(ctx: &mut Ctx, from: usize, end: usize, depth: usize, in_link: bool, out: &mut String) {
    let c = ctx.c;
    // Une recherche de fermeture vaut pour cet intervalle seulement.
    let mut memo = Memo::default();
    let memo = &mut memo;
    let mut k = from;
    let mut text = String::new();
    let flush = |text: &mut String, out: &mut String| {
        escape(text, out);
        text.clear();
    };
    while k < end {
        let ch = c[k];
        if ch == '\\' && k + 1 < end && is_punct(c[k + 1]) {
            text.push(c[k + 1]);
            k += 2;
            continue;
        }
        if ch == '`' {
            let run = c[k..end].iter().take_while(|&&x| x == '`').count();
            let mark: &'static str = match run {
                1 => "`",
                2 => "``",
                _ => "```",
            };
            if run <= 3 && !memo.known_bad(mark, k + run) {
                if let Some(close) = code_end(c, k + run, end, run) {
                    flush(&mut text, out);
                    let inner: String = c[k + run..close].iter().collect();
                    let inner = inner.replace('\n', " ");
                    let inner = if inner.len() > 1 && inner.starts_with(' ') && inner.ends_with(' ') {
                        &inner[1..inner.len() - 1]
                    } else {
                        &inner
                    };
                    out.push_str("<code>");
                    escape(inner, out);
                    out.push_str("</code>");
                    k = close + run;
                    continue;
                }
                memo.fail(mark, k + run);
            }
            text.extend(&c[k..k + run]);
            k += run;
            continue;
        }
        if (ch == '*' || ch == '_') && depth < MAX_DEPTH {
            let double = c.get(k + 1) == Some(&ch) && k + 1 < end;
            let mark: &'static str = match (ch, double) {
                ('*', true) => "**",
                ('*', false) => "*",
                ('_', true) => "__",
                _ => "_",
            };
            let n = mark.len();
            let next = c.get(k + n).copied().filter(|_| k + n < end);
            let prev = if k > 0 { Some(c[k - 1]) } else { None };
            let opens =
                next.is_some_and(|x| !x.is_whitespace()) && (ch != '_' || prev.is_none_or(|p| !p.is_alphanumeric()));
            if opens && !memo.known_bad(mark, k + n) {
                if let Some(close) = closer(c, k + n, end, mark) {
                    flush(&mut text, out);
                    let (open_tag, close_tag) = if n == 2 {
                        ("<strong>", "</strong>")
                    } else {
                        ("<em>", "</em>")
                    };
                    out.push_str(open_tag);
                    spans(ctx, k + n, close, depth + 1, in_link, out);
                    out.push_str(close_tag);
                    k = close + n;
                    continue;
                }
                memo.fail(mark, k + n);
            }
            text.extend(&c[k..k + n]);
            k += n;
            continue;
        }
        if ch == '[' && !in_link && depth < MAX_DEPTH {
            let j = ctx.next_close[k + 1];
            if j < end && j > k + 1 && c.get(j + 1) == Some(&'(') {
                let e = ctx.next_stop[j + 2];
                let url_end = (e < end && c[e] == ')').then_some(e);
                if let Some(url_end) = url_end {
                    let url: String = c[j + 2..url_end].iter().collect();
                    if safe_url(&url) {
                        flush(&mut text, out);
                        out.push_str("<a href=\"");
                        escape(&url, out);
                        out.push_str("\" rel=\"nofollow ugc\">");
                        spans(ctx, k + 1, j, depth + 1, true, out);
                        out.push_str("</a>");
                        k = url_end + 1;
                        continue;
                    }
                }
            }
        }
        text.push(ch);
        k += 1;
    }
    flush(&mut text, out);
}

/// Rend `src` dans une chaîne neuve.
pub fn to_html(src: &str) -> String {
    let mut out = String::with_capacity(src.len() + src.len() / 4 + 16);
    render(src, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn md(s: &str) -> String {
        to_html(s)
    }

    #[test]
    fn blocks() {
        assert_eq!(md("Hello\nworld"), "<p>Hello\nworld</p>\n");
        assert_eq!(md("## Plan\n\nText"), "<h2>Plan</h2>\n<p>Text</p>\n");
        assert_eq!(md("### Step ###"), "<h3>Step</h3>\n");
        assert_eq!(md("# Title"), "<p># Title</p>\n");
        assert_eq!(md("#### Deep"), "<p>#### Deep</p>\n");
        assert_eq!(md("- a\n- b"), "<ul><li>a</li><li>b</li></ul>\n");
        assert_eq!(md("1. a\n2. b"), "<ol><li>a</li><li>b</li></ol>\n");
        assert_eq!(md("3) c"), "<ol start=\"3\"><li>c</li></ol>\n");
        assert_eq!(md("- a\n  more\n- b"), "<ul><li>a\nmore</li><li>b</li></ul>\n");
        assert_eq!(
            md("> quoted\n> still"),
            "<blockquote><p>quoted\nstill</p>\n</blockquote>\n"
        );
        assert_eq!(
            md("```\nfn main() {}\n<b>\n```\nafter"),
            "<pre><code>fn main() {}\n&lt;b&gt;</code></pre>\n<p>after</p>\n"
        );
        assert_eq!(md("- a\n1. b"), "<ul><li>a</li></ul>\n<ol><li>b</li></ol>\n");
        assert_eq!(md(""), "");
        assert_eq!(md("\r\n\r\nx\r\n"), "<p>x</p>\n");
    }

    #[test]
    fn inlines() {
        assert_eq!(
            md("**bold** and *it*"),
            "<p><strong>bold</strong> and <em>it</em></p>\n"
        );
        assert_eq!(md("__b__ _i_"), "<p><strong>b</strong> <em>i</em></p>\n");
        assert_eq!(md("snake_case_name"), "<p>snake_case_name</p>\n");
        assert_eq!(md("2 * 3 * 4"), "<p>2 * 3 * 4</p>\n");
        assert_eq!(md("`a*b*`"), "<p><code>a*b*</code></p>\n");
        assert_eq!(md("``a ` b``"), "<p><code>a ` b</code></p>\n");
        assert_eq!(md("\\*not\\*"), "<p>*not*</p>\n");
        assert_eq!(
            md("[Lingot](https://lingot.run/docs)"),
            "<p><a href=\"https://lingot.run/docs\" rel=\"nofollow ugc\">Lingot</a></p>\n"
        );
        assert_eq!(
            md("[**b**](/notes/1?x=1&y=2#t)"),
            "<p><a href=\"/notes/1?x=1&amp;y=2#t\" rel=\"nofollow ugc\"><strong>b</strong></a></p>\n"
        );
        assert_eq!(md("[a b](#x)"), "<p><a href=\"#x\" rel=\"nofollow ugc\">a b</a></p>\n");
        assert_eq!(md("[a [b] c](#x)"), "<p>[a [b] c](#x)</p>\n");
        assert_eq!(md("**unclosed"), "<p>**unclosed</p>\n");
        assert_eq!(md("***both***"), "<p><strong><em>both</em></strong></p>\n");
    }

    #[test]
    fn urls() {
        for ok in [
            "https://a.b/c?d#e",
            "/a",
            "a/b",
            "#x",
            "?q=1",
            "./a",
            "../a",
            "notes",
            "/x:y",
        ] {
            assert!(safe_url(ok), "{ok}");
        }
        for bad in [
            "javascript:alert(1)",
            "JAVASCRIPT:alert(1)",
            "java\tscript:alert(1)",
            " javascript:x",
            "data:text/html,<script>",
            "vbscript:x",
            "http://a.b",
            "//evil.example/x",
            "/\\evil",
            "https://",
            "https:/x",
            "mailto:a@b.c",
            "a\"onmouseover=x",
            "x'y",
            "a`b",
            "",
            "\u{0}javascript:x",
        ] {
            assert!(!safe_url(bad), "{bad:?}");
        }
        // `javascript&colon;` est sûr comme chemin relatif (aucun `:`), et
        // son `&` est échappé : le navigateur ne lit pas `:`.
        assert!(!md("[x](javascript&colon;alert(1))").contains("href=\"javascript:"));
    }

    /// Attaques : aucune balise hors de la liste, aucun attribut hors de
    /// `href`, `rel`, `start`, aucun `href` refusé par `safe_url`.
    #[test]
    fn attacks_produce_only_the_closed_set() {
        let attacks = [
            "<script>alert(1)</script>",
            "<img src=x onerror=alert(1)>",
            "[x](javascript:alert(1))",
            "[x](JavaScript:alert(1))",
            "[x](java\nscript:alert(1))",
            "[x]( javascript:alert(1))",
            "[x](https://a.b\"onmouseover=\"alert(1))",
            "[x](https://a.b'onmouseover='alert(1))",
            "[x](/a style=color:red)",
            "[x](data:text/html;base64,PHNjcmlwdD4=)",
            "**<b onclick=x>**",
            "`<script>`",
            "```\n</code></pre><script>x</script>\n```",
            "<style>body{}</style>",
            "<a href=\"javascript:x\">x</a>",
            "&lt;script&gt;",
            "[<script>](/x)",
            "[x](/x)<svg/onload=alert(1)>",
            "> <iframe src=x>",
            "- <object data=x>",
            "## <h1>x</h1>",
            "[x](/x\u{0}y)",
            "\u{202e}[x](/y)",
            "[a](https://x.y)[b](//evil)",
            "[x](vbscript:msgbox(1))",
            "\\<script>",
            "1. <meta http-equiv=refresh content=0>",
        ];
        for a in attacks {
            let html = md(a);
            check_closed(&html, a);
            let low = html.to_ascii_lowercase();
            assert!(!low.contains("<script"), "{a:?} → {html}");
            assert!(!low.contains("href=\"javascript"), "{a:?} → {html}");
            assert!(!low.contains("<style"), "{a:?} → {html}");
        }
    }

    /// Parcourt le HTML rendu : chaque balise est de `TAGS`, chaque
    /// attribut `href` (admis), `rel` ou `start`.
    fn check_closed(html: &str, src: &str) {
        let mut rest = html;
        while let Some(at) = rest.find('<') {
            let tail = &rest[at + 1..];
            let end = tail
                .find('>')
                .unwrap_or_else(|| panic!("unclosed tag in {html} ({src:?})"));
            let tag = &tail[..end];
            let tag = tag.strip_prefix('/').unwrap_or(tag);
            let mut parts = tag.splitn(2, ' ');
            let name = parts.next().unwrap_or("");
            assert!(TAGS.contains(&name), "tag `{name}` in {html} ({src:?})");
            if let Some(attrs) = parts.next() {
                let mut a = attrs;
                while !a.is_empty() {
                    let eq = a.find("=\"").unwrap_or_else(|| panic!("attr in {html}"));
                    let key = a[..eq].trim();
                    let vend = a[eq + 2..].find('"').unwrap() + eq + 2;
                    let val = &a[eq + 2..vend];
                    match key {
                        "href" => assert!(safe_url(&val.replace("&amp;", "&")), "href {val} ({src:?})"),
                        "rel" => assert_eq!(val, "nofollow ugc"),
                        "start" => assert!(val.bytes().all(|b| b.is_ascii_digit())),
                        k => panic!("attribute `{k}` in {html} ({src:?})"),
                    }
                    a = a[vend + 1..].trim_start();
                }
            }
            rest = &tail[end + 1..];
        }
    }

    /// Un générateur simple (sans dépendance) : des textes faits des
    /// caractères qui comptent, rendus dans la liste fermée.
    #[test]
    fn random_texts_stay_in_the_closed_set() {
        let alphabet: Vec<char> = "*_`[]()<>\"'&\\#->1. \n:/javascript onerror=ahttps".chars().collect();
        let mut x: u64 = 0x2545_f491_4f6c_dd1d;
        for _ in 0..4000 {
            let len = (x % 60) as usize;
            let mut s = String::new();
            for _ in 0..len {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                s.push(alphabet[(x % alphabet.len() as u64) as usize]);
            }
            let html = md(&s);
            check_closed(&html, &s);
            assert!(!html.to_ascii_lowercase().contains("href=\"javascript"), "{s:?}");
        }
    }

    /// Temps linéaire : 200 000 marques sans fermeture.
    #[test]
    fn pathological_inputs_stay_fast() {
        for unit in ["**a ", "*a ", "_a ", "`a ", "[a ", "[a](", "***", "a_b_"] {
            let s = unit.repeat(50_000);
            let t = std::time::Instant::now();
            let html = md(&s);
            assert!(html.len() >= s.len());
            assert!(t.elapsed().as_millis() < 2000, "{unit}: {:?}", t.elapsed());
        }
    }
}

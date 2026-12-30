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
//! automatique : le plus strict. Le mode éditorial ([`render_editorial`],
//! 30 décembre 2026), qu'un gabarit déclare pour le texte d'une rédaction,
//! ajoute des liens sans `rel`, des images de même origine et des tableaux
//! simples (`EDITORIAL_TAGS`), avec les mêmes garanties.
//!
//! Temps linéaire en la taille du texte, pour tout texte (rapport n° 57,
//! G1) :
//! - une recherche de fermeture d'emphase ou de code qui échoue n'est
//!   jamais refaite (`Memo`), l'imbrication s'arrête à `MAX_DEPTH` ;
//! - un lien se juge en temps constant : fermeture `]`, fin d'adresse,
//!   caractère refusé, longueur en octets et schéma sont lus dans des
//!   tables calculées une fois par texte, sans copier l'adresse ; un `]`
//!   dont le lien a été refusé l'est pour tous les `[` qui le partagent ;
//! - un compteur d'opérations borne le travail à `FUEL_PER_CHAR` par
//!   caractère : au-delà, plus aucune marque n'est cherchée et le reste
//!   s'écrit en texte échappé. Les tests vérifient que ce budget n'est
//!   jamais atteint sur les entrées pathologiques connues : il ne sert que
//!   de garantie contre une entrée qu'on n'aurait pas imaginée.
//!
//! Caractères invisibles et de direction (rapport n° 57, m7) : refusés dans
//! une adresse (le lien reste du texte) ; dans le texte, les forçages de
//! direction (U+202A à U+202E, U+2066 à U+2069) sont retirés, les marques
//! LRM, RLM et les liants sans largeur restent (écritures, émojis).

/// Imbrication au plus des éléments en ligne (gras dans un lien...).
const MAX_DEPTH: usize = 4;
/// Longueur au plus d'une adresse de lien.
const MAX_URL: usize = 2048;
/// Opérations au plus par caractère du texte, au-delà d'une base fixe.
const FUEL_PER_CHAR: usize = 64;
const FUEL_BASE: usize = 4096;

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

/// Balises qu'ajoute le mode éditorial (`{{markdown x editorial}}`,
/// 30 décembre 2026) : images de même origine, figure et légende, tableaux.
pub const EDITORIAL_TAGS: &[&str] = &[
    "img",
    "figure",
    "figcaption",
    "table",
    "thead",
    "tbody",
    "tr",
    "th",
    "td",
];

/// Longueur au plus d'un titre d'image (sa légende), en caractères.
const MAX_TITLE: usize = 300;

/// Rend `src` en HTML sûr, ajouté à `out`.
pub fn render(src: &str, out: &mut String) {
    render_counted(src, out, FUEL_PER_CHAR, false);
}

/// Rend un texte éditorial (`{{markdown x editorial}}`, 30 décembre 2026) :
/// le même HTML garanti, plus des liens sans `rel="nofollow ugc"`, des
/// images de même origine (`![alt](/img/x.webp "légende"){width=800
/// height=450}`, une figure quand l'image est seule dans son paragraphe) et
/// des tableaux simples. Le texte vient de l'application (rédaction), pas
/// d'un visiteur : c'est le gabarit qui le déclare.
pub fn render_editorial(src: &str, out: &mut String) {
    render_counted(src, out, FUEL_PER_CHAR, true);
}

/// Ce qu'a coûté un rendu : opérations comptées, et budget épuisé ou non.
#[derive(Default, Debug, Clone, Copy)]
struct Stats {
    ops: usize,
    exhausted: bool,
}

fn render_counted(src: &str, out: &mut String, per_char: usize, editorial: bool) -> Stats {
    let mut stats = Stats::default();
    let st = &mut stats;
    let lines: Vec<&str> = src.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let mut i = 0;
    let mut para: Vec<&str> = Vec::new();
    let flush = |para: &mut Vec<&str>, out: &mut String, st: &mut Stats| {
        if !para.is_empty() {
            let text = para.join("\n");
            // Une image seule dans son paragraphe : une figure.
            if editorial && let Some(img) = lone_image(&text) {
                out.push_str("<figure>");
                img.write(out);
                if let Some(t) = &img.title {
                    out.push_str("<figcaption>");
                    escape(t, out);
                    out.push_str("</figcaption>");
                }
                out.push_str("</figure>\n");
            } else {
                out.push_str("<p>");
                inline(&text, out, st, per_char, editorial);
                out.push_str("</p>\n");
            }
            para.clear();
        }
    };
    while i < lines.len() {
        st.ops += 1;
        let line = lines[i];
        let t = line.trim_start_matches(' ');
        let indent = line.len() - t.len();
        if t.trim().is_empty() {
            flush(&mut para, out, st);
            i += 1;
            continue;
        }
        if indent < 4 && t.starts_with("```") {
            flush(&mut para, out, st);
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
            flush(&mut para, out, st);
            out.push_str(if level == 2 { "<h2>" } else { "<h3>" });
            inline(text, out, st, per_char, editorial);
            out.push_str(if level == 2 { "</h2>\n" } else { "</h3>\n" });
            i += 1;
            continue;
        }
        if indent < 4 && t.starts_with('>') {
            flush(&mut para, out, st);
            out.push_str("<blockquote>");
            let mut inner: Vec<&str> = Vec::new();
            while i < lines.len() {
                let q = lines[i].trim_start_matches(' ');
                let Some(rest) = q.strip_prefix('>') else { break };
                let rest = rest.strip_prefix(' ').unwrap_or(rest);
                if rest.trim().is_empty() {
                    flush(&mut inner, out, st);
                } else {
                    inner.push(rest);
                }
                i += 1;
            }
            flush(&mut inner, out, st);
            out.push_str("</blockquote>\n");
            continue;
        }
        if editorial && indent < 4 && t.starts_with('|') && i + 1 < lines.len() && table_rule(lines[i + 1].trim()) {
            flush(&mut para, out, st);
            out.push_str("<table><thead><tr>");
            for cell in cells(t) {
                out.push_str("<th>");
                inline(cell, out, st, per_char, editorial);
                out.push_str("</th>");
            }
            out.push_str("</tr></thead><tbody>");
            i += 2;
            while i < lines.len() {
                let row = lines[i].trim();
                if !row.starts_with('|') {
                    break;
                }
                st.ops += 1;
                out.push_str("<tr>");
                for cell in cells(row) {
                    out.push_str("<td>");
                    inline(cell, out, st, per_char, editorial);
                    out.push_str("</td>");
                }
                out.push_str("</tr>");
                i += 1;
            }
            out.push_str("</tbody></table>\n");
            continue;
        }
        if indent < 4
            && let Some((ordered, start, _)) = item(t)
        {
            flush(&mut para, out, st);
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
                inline(&body.join("\n"), out, st, per_char, editorial);
                out.push_str("</li>");
            }
            out.push_str(if ordered { "</ol>\n" } else { "</ul>\n" });
            continue;
        }
        para.push(t);
        i += 1;
    }
    flush(&mut para, out, st);
    stats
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
            // Un forçage de direction retourne l'affichage du texte qui
            // suit (`U+202E gpj.exe` se lit « exe.jpg ») : retiré (m7).
            c if bidi_override(c) => {}
            c => out.push(c),
        }
    }
}

/// Forçages et isolats de direction (U+202A à U+202E, U+2066 à U+2069).
fn bidi_override(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Caractères sans rendu, ou qui changent le sens de l'affichage : aucun
/// n'a sa place dans une adresse (rapport n° 57, m7).
fn invisible(c: char) -> bool {
    bidi_override(c)
        || matches!(
            c,
            '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}' | '\u{ffa0}'
        )
}

/// Un caractère qui refuse une adresse où qu'il soit.
fn url_bad_char(c: char) -> bool {
    c.is_control() || c.is_whitespace() || invisible(c) || matches!(c, '\\' | '<' | '>' | '"' | '\'' | '`')
}

/// L'adresse d'un lien est-elle admise ?
pub fn safe_url(u: &str) -> bool {
    if u.is_empty() || u.len() > MAX_URL {
        return false;
    }
    if u.chars().any(url_bad_char) {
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

/// La position suivante (à partir de chaque position) où `pick` est vrai,
/// ou `usize::MAX`.
fn next_where(c: &[char], pick: impl Fn(usize) -> bool) -> Vec<usize> {
    let mut next = vec![usize::MAX; c.len() + 1];
    for i in (0..c.len()).rev() {
        next[i] = if pick(i) { i } else { next[i + 1] };
    }
    next
}

fn inline(s: &str, out: &mut String, stats: &mut Stats, per_char: usize, editorial: bool) {
    let chars: Vec<char> = s.chars().collect();
    let t = Tables::new(&chars, editorial);
    let mut ctx = Ctx {
        c: &chars,
        t: &t,
        ops: 0,
        fuel: FUEL_BASE + per_char * chars.len(),
        exhausted: false,
        editorial,
    };
    spans(&mut ctx, 0, chars.len(), 0, false, out);
    stats.ops += ctx.ops;
    stats.exhausted |= ctx.exhausted;
}

/// Tables d'un texte, calculées une fois : un lien ou une image se juge
/// ensuite en temps constant, même après mille `[` qui partagent le même
/// `]`.
struct Tables {
    /// Le `]` suivant (non échappé).
    next_close: Vec<usize>,
    /// La fin d'une adresse : le premier `)` ou blanc suivant.
    next_stop: Vec<usize>,
    /// Le premier caractère refusé dans une adresse.
    next_bad: Vec<usize>,
    /// Le premier `:`, `/`, `?` ou `#` : la tête d'une adresse relative.
    next_head: Vec<usize>,
    /// Mode éditorial seulement : le `"` suivant (fin d'un titre d'image)
    /// et le `}` suivant (fin d'une taille) ; vides sinon.
    next_quote: Vec<usize>,
    next_brace: Vec<usize>,
    /// Position en octets de chaque caractère.
    bytes: Vec<usize>,
}

impl Tables {
    fn new(c: &[char], editorial: bool) -> Tables {
        let mut bytes = Vec::with_capacity(c.len() + 1);
        let mut b = 0;
        bytes.push(0);
        for ch in c {
            b += ch.len_utf8();
            bytes.push(b);
        }
        Tables {
            next_close: next_where(c, |i| c[i] == ']' && (i == 0 || c[i - 1] != '\\')),
            next_stop: next_where(c, |i| c[i] == ')' || c[i].is_whitespace()),
            next_bad: next_where(c, |i| url_bad_char(c[i])),
            next_head: next_where(c, |i| matches!(c[i], ':' | '/' | '?' | '#')),
            next_quote: if editorial {
                next_where(c, |i| c[i] == '"')
            } else {
                Vec::new()
            },
            next_brace: if editorial {
                next_where(c, |i| c[i] == '}')
            } else {
                Vec::new()
            },
            bytes,
        }
    }
}

/// Ce que partagent les appels de `spans` d'un même texte.
struct Ctx<'a> {
    c: &'a [char],
    t: &'a Tables,
    /// Opérations faites, et au plus.
    ops: usize,
    fuel: usize,
    exhausted: bool,
    /// Mode éditorial : liens sans `rel`, images.
    editorial: bool,
}

impl Ctx<'_> {
    /// Compte `n` opérations ; faux quand le budget est épuisé : plus
    /// aucune marque n'est alors cherchée.
    fn tick(&mut self, n: usize) -> bool {
        self.ops += n;
        if self.ops > self.fuel {
            self.exhausted = true;
        }
        !self.exhausted
    }

    /// `c[s..e]` est-elle une adresse admise ? Le même jugement que
    /// [`safe_url`], en temps constant, sans copie.
    fn url_ok(&self, s: usize, e: usize) -> bool {
        let c = self.c;
        if s >= e || self.t.bytes[e] - self.t.bytes[s] > MAX_URL || self.t.next_bad[s] < e {
            return false;
        }
        let has = |p: &str| e - s >= p.len() && p.chars().enumerate().all(|(i, x)| c[s + i] == x);
        if has("https://") {
            return e - s > 8 && (c[s + 8].is_alphanumeric() || c[s + 8] == '[');
        }
        if has("//") {
            return false;
        }
        let h = self.t.next_head[s];
        !(h < e && c[h] == ':')
    }
}

fn is_punct(c: char) -> bool {
    c.is_ascii_punctuation()
}

/// La longueur de la suite d'accents graves en `k`, bornée à `end`.
fn run_at(ctx: &mut Ctx, k: usize, end: usize) -> usize {
    let run = ctx.c[k..end].iter().take_while(|&&x| x == '`').count();
    ctx.ops += run;
    run
}

/// La fermeture d'une marque d'emphase (`**`, `*`, `__`, `_`) après `from`,
/// avant `end`.
fn closer(ctx: &mut Ctx, memo: &mut Memo, from: usize, end: usize, mark: &str) -> Option<usize> {
    let m: Vec<char> = mark.chars().collect();
    let n = m.len();
    let mut k = from;
    while k + n <= end {
        if !ctx.tick(1) {
            return None;
        }
        let c = ctx.c;
        if c[k] == '\\' {
            k += 2;
            continue;
        }
        if c[k] == '`' {
            // Un code en ligne ne contient pas de marque.
            // Un code sans fermeture n'est cherché qu'une fois par
            // intervalle, pour toutes les recherches (rapport n° 57 : un
            // `\` qui coupe une suite d'accents graves en laissait un seul,
            // sans fermeture, à chaque appel).
            let run = run_at(ctx, k, end);
            let cm = code_mark(run);
            if run <= 3 && !memo.known_bad(cm, k + run) {
                if let Some(close) = code_end(ctx, k + run, end, run) {
                    k = close + run;
                    continue;
                }
                memo.fail(cm, k + run);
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

/// La marque d'un code ouvert par `run` accents graves (au-delà de trois,
/// pas de code).
fn code_mark(run: usize) -> &'static str {
    match run {
        1 => "`",
        2 => "``",
        _ => "```",
    }
}

/// Fin d'un code en ligne ouvert par `run` accents graves.
fn code_end(ctx: &mut Ctx, from: usize, end: usize, run: usize) -> Option<usize> {
    let mut k = from;
    while k < end {
        if !ctx.tick(1) {
            return None;
        }
        if ctx.c[k] == '`' {
            let r = run_at(ctx, k, end);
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
    // Le dernier `]` dont le lien a été refusé : `k` croît, donc le `]`
    // suivant aussi ; un `[` qui le partage est refusé sans rien relire.
    let mut bad_close = usize::MAX;
    let mut k = from;
    let mut text = String::new();
    let flush = |text: &mut String, out: &mut String| {
        escape(text, out);
        text.clear();
    };
    while k < end {
        ctx.ops += 1;
        let ch = c[k];
        if ch == '\\' && k + 1 < end && is_punct(c[k + 1]) {
            text.push(c[k + 1]);
            k += 2;
            continue;
        }
        if ch == '`' {
            let run = run_at(ctx, k, end);
            let mark = code_mark(run);
            if run <= 3 && !memo.known_bad(mark, k + run) {
                if let Some(close) = code_end(ctx, k + run, end, run) {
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
                if let Some(close) = closer(ctx, memo, k + n, end, mark) {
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
        if ch == '!' && ctx.editorial && !in_link && c.get(k + 1) == Some(&'[') && k + 1 < end && !ctx.exhausted {
            ctx.ops += 1;
            if let Some(img) = image_at(ctx, k, end) {
                flush(&mut text, out);
                img.write(out);
                k = img.end;
                continue;
            }
        }
        if ch == '[' && !in_link && depth < MAX_DEPTH && !ctx.exhausted {
            let j = ctx.t.next_close[k + 1];
            if j != bad_close && j < end && j > k + 1 {
                let url_end = if c.get(j + 1) == Some(&'(') {
                    let e = ctx.t.next_stop[j + 2];
                    (e < end && c[e] == ')').then_some(e)
                } else {
                    None
                };
                match url_end {
                    Some(e) if ctx.url_ok(j + 2, e) => {
                        flush(&mut text, out);
                        out.push_str("<a href=\"");
                        let url: String = c[j + 2..e].iter().collect();
                        escape(&url, out);
                        out.push_str(if ctx.editorial {
                            "\">"
                        } else {
                            "\" rel=\"nofollow ugc\">"
                        });
                        spans(ctx, k + 1, j, depth + 1, true, out);
                        out.push_str("</a>");
                        k = e + 1;
                        continue;
                    }
                    // Refusé pour ce `]` : refusé pour tous les `[` avant.
                    _ => bad_close = j,
                }
            }
        }
        text.push(ch);
        k += 1;
    }
    flush(&mut text, out);
}

/// Une image éditoriale : `![alt](/chemin "titre"){width=N height=M}`.
struct Image {
    alt: String,
    url: String,
    title: Option<String>,
    size: Option<(u32, u32)>,
    /// Position qui suit l'image.
    end: usize,
}

impl Image {
    fn write(&self, out: &mut String) {
        out.push_str("<img src=\"");
        escape(&self.url, out);
        out.push_str("\" alt=\"");
        escape(&self.alt, out);
        out.push('"');
        if let Some((w, h)) = self.size {
            out.push_str(&format!(" width=\"{w}\" height=\"{h}\""));
        }
        out.push_str(" loading=\"lazy\" decoding=\"async\">");
    }
}

/// L'image qui commence en `c[k]` (`!`), avant `end`, jugée en temps
/// constant par les tables du texte (le `]`, la fin de l'adresse, le `"`
/// et le `}` suivants) : l'adresse est un chemin de même origine (`/...`,
/// jamais `//`), admis comme celle d'un lien ; le titre tient en
/// `MAX_TITLE` caractères, la taille en 40.
fn image_at(ctx: &Ctx, k: usize, end: usize) -> Option<Image> {
    let c = ctx.c;
    let t = ctx.t;
    let j = t.next_close[k + 2];
    if j >= end || j + 1 >= end || c[j + 1] != '(' {
        return None;
    }
    let s = j + 2;
    let e = t.next_stop[s];
    if e >= end || !ctx.url_ok(s, e) || c[s] != '/' || c.get(s + 1) == Some(&'/') {
        return None;
    }
    let mut title = None;
    let mut p = e;
    if c[p] == ' ' && p + 1 < end && c[p + 1] == '"' {
        let q = t.next_quote[p + 2];
        if q >= end || q - (p + 2) > MAX_TITLE {
            return None;
        }
        title = Some(c[p + 2..q].iter().collect::<String>());
        p = q + 1;
    }
    if p >= end || c[p] != ')' {
        return None;
    }
    p += 1;
    let mut size = None;
    if p < end && c[p] == '{' {
        let q = t.next_brace[p];
        if q < end && q - p <= 40 {
            let inner: String = c[p + 1..q].iter().collect();
            size = image_size(&inner);
            if size.is_some() {
                p = q + 1;
            }
        }
    }
    Some(Image {
        alt: c[k + 2..j].iter().filter(|&&x| x != '\\').collect(),
        url: c[s..e].iter().collect(),
        title,
        size,
        end: p,
    })
}

/// `width=800 height=450` : deux entiers de 1 à 10 000.
fn image_size(s: &str) -> Option<(u32, u32)> {
    let mut w = None;
    let mut h = None;
    for part in s.split_whitespace() {
        let (k, v) = part.split_once('=')?;
        let n: u32 = v.parse().ok().filter(|n| (1..=10_000).contains(n))?;
        match k {
            "width" => w = Some(n),
            "height" => h = Some(n),
            _ => return None,
        }
    }
    Some((w?, h?))
}

/// Le paragraphe n'est qu'une image.
fn lone_image(text: &str) -> Option<Image> {
    let t = text.trim();
    if !t.starts_with("![") {
        return None;
    }
    let c: Vec<char> = t.chars().collect();
    let tables = Tables::new(&c, true);
    let ctx = Ctx {
        c: &c,
        t: &tables,
        ops: 0,
        fuel: 0,
        exhausted: false,
        editorial: true,
    };
    image_at(&ctx, 0, c.len()).filter(|img| img.end == c.len())
}

/// `|---|:---:|` : la ligne qui sépare l'en-tête d'un tableau.
fn table_rule(t: &str) -> bool {
    t.starts_with('|') && t.contains('-') && t.chars().all(|x| matches!(x, '|' | '-' | ':' | ' '))
}

/// Les cellules d'une ligne de tableau (`\|` reste dans la cellule).
fn cells(row: &str) -> Vec<&str> {
    let inner = row.trim().strip_prefix('|').unwrap_or(row);
    let inner = inner.strip_suffix('|').filter(|r| !r.ends_with('\\')).unwrap_or(inner);
    let mut out = Vec::new();
    let mut start = 0;
    let b = inner.as_bytes();
    for (i, &x) in b.iter().enumerate() {
        if x == b'|' && (i == 0 || b[i - 1] != b'\\') {
            out.push(inner[start..i].trim());
            start = i + 1;
        }
    }
    out.push(inner[start..].trim());
    out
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

    fn ed(s: &str) -> String {
        let mut out = String::new();
        render_editorial(s, &mut out);
        out
    }

    /// Mode éditorial (30 décembre 2026, site zockerfux) : liens sans `rel`,
    /// images de même origine, figure et légende, tableaux simples.
    #[test]
    fn editorial_text_has_followed_links_images_and_tables() {
        assert_eq!(
            ed("[Guide](/spiele/zelda/)"),
            "<p><a href=\"/spiele/zelda/\">Guide</a></p>\n"
        );
        assert_eq!(
            md("[Guide](/spiele/zelda/)"),
            "<p><a href=\"/spiele/zelda/\" rel=\"nofollow ugc\">Guide</a></p>\n"
        );
        assert_eq!(
            ed("![Karte \"Hyrule\"](/img/karte.webp \"Die Karte\"){width=800 height=450}"),
            "<figure><img src=\"/img/karte.webp\" alt=\"Karte &quot;Hyrule&quot;\" width=\"800\" height=\"450\" loading=\"lazy\" decoding=\"async\"><figcaption>Die Karte</figcaption></figure>\n"
        );
        assert_eq!(
            ed("Vorher ![a](/i.png) nachher"),
            "<p>Vorher <img src=\"/i.png\" alt=\"a\" loading=\"lazy\" decoding=\"async\"> nachher</p>\n"
        );
        // Une image d'une autre origine, ou une adresse refusée : pas d'image.
        for bad in [
            "![a](https://evil.example/x.png)",
            "![a](//evil.example/x.png)",
            "![a](javascript:alert(1))",
            "![a](x.png)",
            "![a](/x\u{202e}.png)",
        ] {
            let h = ed(bad);
            assert!(!h.contains("<img"), "{bad}: {h}");
        }
        // Le visiteur n'a jamais d'image.
        assert!(!md("![a](/i.png)").contains("<img"));
        // Taille fausse : ignorée, le texte reste.
        assert!(ed("![a](/i.png){width=0 height=9}").contains("{width=0 height=9}"));
        assert_eq!(
            ed("| Boss | Ort |\n|---|:---:|\n| Margit | Burg <b> |\n| **Godrick** | Sturm\\|vale |\n\nDanach."),
            "<table><thead><tr><th>Boss</th><th>Ort</th></tr></thead><tbody><tr><td>Margit</td><td>Burg &lt;b&gt;</td></tr><tr><td><strong>Godrick</strong></td><td>Sturm|vale</td></tr></tbody></table>\n<p>Danach.</p>\n"
        );
        assert!(!md("| a |\n|---|\n| b |").contains("<table"));
    }

    /// Le mode éditorial reste linéaire sur les charges pathologiques, et
    /// sur des images qui ne se ferment pas.
    #[test]
    fn editorial_rendering_stays_linear() {
        let n = 64 * 1024;
        let mut loads = pathological(n);
        let rep = |u: &str| u.repeat(n / u.chars().count() + 1).chars().take(n).collect::<String>();
        loads.push(("images open", rep("![a](/b")));
        loads.push(("images title", rep("![a](/b \"")));
        loads.push(("images size", rep("![a](/b){width=1")));
        loads.push(("tables", rep("| a |\n|---|\n")));
        for (name, s) in loads {
            let mut out = String::new();
            let st = render_counted(&s, &mut out, FUEL_PER_CHAR, true);
            assert!(!st.exhausted, "{name}");
            assert!(
                st.ops <= OPS_PER_CHAR * s.chars().count() + FUEL_BASE,
                "{name}: {} ops",
                st.ops
            );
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

    fn counted(s: &str) -> (String, Stats) {
        let mut out = String::new();
        let st = render_counted(s, &mut out, FUEL_PER_CHAR, false);
        (out, st)
    }

    /// Opérations par caractère au plus, sans que le budget serve : la
    /// borne que vérifient les tests ci-dessous.
    const OPS_PER_CHAR: usize = 24;

    /// Les charges du rapport n° 57 (G1) et d'autres motifs pathologiques,
    /// à la taille `n` en caractères.
    fn pathological(n: usize) -> Vec<(&'static str, String)> {
        let rep = |u: &str| u.repeat(n / u.chars().count() + 1).chars().take(n).collect::<String>();
        vec![
            (
                "G1 [ ]( a )",
                format!("{}]({})", "[".repeat(n / 2), "a".repeat(n / 2 - 3)) + ")",
            ),
            (
                "G1 [ ](a: 2000)",
                format!("{}](a:{})", "[".repeat(n - 2010), "a".repeat(2000)),
            ),
            ("overlapping urls x:", rep("[y](x:") + ")"),
            ("overlapping urls", rep("[y](x")),
            (
                "long url refused",
                format!("[{}](/{})", "[".repeat(n / 4), "b".repeat(3 * n / 4)),
            ),
            ("bidi in urls", rep("[a](/x\u{202e}")),
            (
                "nested strong emph",
                format!("{}b{}", "*a **a ".repeat(n / 16), " a** a*".repeat(n / 16)),
            ),
            ("emph openers", rep("_a ")),
            ("emph closers", rep("a_ ")),
            ("mixed openers", rep("*a_ ")),
            ("emph + code", rep("*a`")),
            ("star code", rep("*`")),
            ("code runs", rep("`a``b```c")),
            ("nested emph code", rep("*a **b `c ")),
            ("nested links", rep("[a [b [c [d") + "](/x)"),
            (
                "nested brackets",
                format!("{}a{}", "[".repeat(n / 2), "]".repeat(n / 2)),
            ),
            ("many ]( one (", rep("[a](b](")),
            ("link emph", rep("[*a*](")),
            ("link openers emph closers", rep("[ a_")),
            ("stars", format!("{}a{}", "*".repeat(n / 2), "*".repeat(n / 2))),
            ("interleave", rep("**[`_")),
            ("escapes", rep("\\[\\*\\`")),
            ("quotes", rep("> ")),
            ("lines", rep("- a\n")),
            ("fences", rep("```\n")),
        ]
    }

    /// Rapport n° 57, G1 : temps linéaire. Le coût en opérations de 64 Kio
    /// est au plus 4,5 fois celui de 16 Kio, sous `OPS_PER_CHAR` par
    /// caractère, sans que le budget serve ; et le temps mesuré (le
    /// meilleur de trois) de 256 Kio au plus 64 fois celui de 16 Kio
    /// (linéaire : 16, quadratique : 256).
    ///
    /// Le temps se comparait de 16 à 64 Kio sous un seuil de 8 (13 décembre
    /// 2026). Le temps par octet double selon que les données tiennent ou
    /// non dans le cache du processeur : un rendu linéaire donnait de 4 à
    /// 8, et l'essai échouait une fois sur deux. Sur un écart de 16, ce
    /// doublement laisse une marge de 2 de chaque côté du seuil.
    #[test]
    fn rendering_time_is_linear_from_16_to_64_kib() {
        let best = |s: &str| {
            (0..3)
                .map(|_| {
                    let t = std::time::Instant::now();
                    std::hint::black_box(md(s));
                    t.elapsed().as_secs_f64()
                })
                .fold(f64::MAX, f64::min)
        };
        let small = pathological(16 * 1024);
        let large = pathological(64 * 1024);
        let larger = pathological(256 * 1024);
        for (((name, a), (_, b)), (_, c)) in small.iter().zip(&large).zip(&larger) {
            let (_, sa) = counted(a);
            let (_, sb) = counted(b);
            assert!(!sa.exhausted && !sb.exhausted, "{name}: budget reached");
            assert!(
                sb.ops <= OPS_PER_CHAR * b.len(),
                "{name}: {} ops for {} chars",
                sb.ops,
                b.len()
            );
            let ops = sb.ops as f64 / sa.ops as f64;
            assert!(ops < 4.5, "{name}: ops x{ops:.1}");
            let (ta, tc) = (best(a), best(c));
            // En dessous d'une milliseconde, le bruit domine.
            assert!(tc < 0.001 || tc / ta < 64.0, "{name}: {ta:.4}s -> {tc:.4}s");
        }
    }

    /// Un fuzz rapide : des motifs courts tirés d'un alphabet hostile,
    /// répétés jusqu'à 2 Kio puis 8 Kio. Le nombre d'opérations, pas le
    /// temps, est borné : au plus `OPS_PER_CHAR` par caractère, quatre fois
    /// plus de texte au plus 4,5 fois plus d'opérations, budget jamais
    /// atteint, et la sortie reste dans la liste fermée.
    #[test]
    fn fuzzed_repetitions_cost_a_bounded_number_of_operations() {
        let alphabet: Vec<char> = "*_`[]()\\ \n>-1.:/#?ax\u{202e}h".chars().collect();
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for _ in 0..600 {
            let len = 1 + (next() % 8) as usize;
            let unit: String = (0..len)
                .map(|_| alphabet[(next() % alphabet.len() as u64) as usize])
                .collect();
            let prefix: String = (0..(next() % 4))
                .map(|_| alphabet[(next() % alphabet.len() as u64) as usize])
                .collect();
            let make = |n: usize| format!("{prefix}{}", unit.repeat(n / unit.chars().count()));
            let (a, b) = (make(2048), make(8192));
            let (ha, sa) = counted(&a);
            let (_, sb) = counted(&b);
            assert!(!sa.exhausted && !sb.exhausted, "{unit:?}: budget reached");
            assert!(
                sb.ops <= OPS_PER_CHAR * (b.chars().count() + 1),
                "{unit:?}: {} ops",
                sb.ops
            );
            assert!(
                (sb.ops as f64) < 4.5 * sa.ops as f64 + 64.0,
                "{unit:?}: {} -> {}",
                sa.ops,
                sb.ops
            );
            check_closed(&ha, &a);
        }
    }

    /// Le même fuzz, plus long (motifs jusqu'à 16 caractères, deux motifs
    /// alternés) : `cargo test -p lingot-ui deep_fuzz -- --ignored`.
    #[test]
    #[ignore]
    fn deep_fuzz_of_operations() {
        let alphabet: Vec<char> = "*_`[]()\\ \n>-1.:/#?ax\u{202e}h!".chars().collect();
        let mut x: u64 = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(7, |d| d.as_nanos() as u64)
            | 1;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let mut worst = (0.0f64, String::new());
        for _ in 0..30_000 {
            let (l1, l2) = (1 + (next() % 16) as usize, (next() % 5) as usize);
            let mut pick = |len: usize| -> String {
                (0..len)
                    .map(|_| alphabet[(next() % alphabet.len() as u64) as usize])
                    .collect()
            };
            let u1 = pick(l1);
            let u2 = pick(l2);
            let make = |n: usize| {
                let mut s = String::new();
                while s.len() < n {
                    s.push_str(&u1);
                    s.push_str(&u2);
                }
                s
            };
            let (a, b) = (make(1024), make(8192));
            let (_, sa) = counted(&a);
            let (_, sb) = counted(&b);
            assert!(!sb.exhausted, "{u1:?} {u2:?}");
            let per = sb.ops as f64 / b.chars().count() as f64;
            let growth = sb.ops as f64 / (sa.ops as f64 * b.chars().count() as f64 / a.chars().count() as f64);
            assert!(growth < 1.6, "{u1:?} {u2:?}: growth {growth:.2}");
            if per > worst.0 {
                worst = (per, format!("{u1:?} {u2:?}"));
            }
        }
        eprintln!("worst ops per char: {:.1} for {}", worst.0, worst.1);
        assert!(worst.0 <= OPS_PER_CHAR as f64);
    }

    /// Le budget borne tout texte : épuisé, le reste s'écrit en texte
    /// échappé, dans la liste fermée.
    #[test]
    fn an_exhausted_budget_leaves_escaped_text() {
        let s = "**a** [x](/y) `c` <b> ".repeat(2000);
        let mut out = String::new();
        let st = render_counted(&s, &mut out, 0, false);
        assert!(st.exhausted);
        assert!(st.ops <= FUEL_BASE + (MAX_DEPTH + 2) * s.len());
        check_closed(&out, &s);
        assert!(out.contains("&lt;b&gt;"));
        assert!(out.contains("**a**"), "no mark is looked for once the budget is spent");
    }

    /// L'imbrication reste bornée : au-delà de `MAX_DEPTH`, les marques
    /// sont du texte.
    #[test]
    fn nesting_is_bounded() {
        let html = md("*a **b *c **d *e **f** e* d** c* b** a*");
        assert!(html.matches("<em>").count() + html.matches("<strong>").count() <= MAX_DEPTH);
        check_closed(&html, "nesting");
    }

    /// Le jugement en temps constant d'une adresse est celui de
    /// `safe_url`.
    #[test]
    fn links_are_judged_as_safe_url_does() {
        let alphabet: Vec<char> = "ahts:/?#.[]-\\\"'`<>%é\u{200b}\u{202e}\u{feff}\u{0}x1"
            .chars()
            .collect();
        let mut x: u64 = 0x1234_5678_9abc_def1;
        for i in 0..20_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let len = (x % 14) as usize;
            let mut u: String = if i % 3 == 0 { "https://".into() } else { String::new() };
            let mut y = x;
            for _ in 0..len {
                y = y.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                u.push(alphabet[((y >> 33) % alphabet.len() as u64) as usize]);
            }
            let html = md(&format!("[t]({u})"));
            let linked = html.contains("<a href=");
            assert_eq!(linked, safe_url(&u), "{u:?} -> {html}");
        }
        let long = format!("/{}", "é".repeat(1024));
        assert!(!safe_url(&long));
        assert!(!md(&format!("[t]({long})")).contains("<a"));
        let fits = format!("/{}", "é".repeat(1023));
        assert!(md(&format!("[t]({fits})")).contains("<a"));
    }

    /// Rapport n° 57, m7 : aucun caractère invisible ou de direction dans
    /// une adresse ; les forçages de direction retirés du texte.
    #[test]
    fn invisible_and_direction_characters() {
        for u in [
            "/x\u{202e}",
            "\u{200b}//evil.example",
            "/a\u{feff}",
            "\u{2066}/a",
            "/\u{00ad}a",
            "/a\u{200e}",
        ] {
            assert!(!safe_url(u), "{u:?}");
            assert!(!md(&format!("[t]({u})")).contains("<a"), "{u:?}");
        }
        assert_eq!(
            md("[\u{202e}gpj.exe](/x)"),
            "<p><a href=\"/x\" rel=\"nofollow ugc\">gpj.exe</a></p>\n"
        );
        assert_eq!(md("a\u{2066}b\u{2069}c"), "<p>abc</p>\n");
        // Liant sans largeur (émoji) et marques de direction : gardés.
        assert_eq!(
            md("\u{1f469}\u{200d}\u{1f4bb} \u{200f}"),
            "<p>\u{1f469}\u{200d}\u{1f4bb} \u{200f}</p>\n"
        );
    }
}

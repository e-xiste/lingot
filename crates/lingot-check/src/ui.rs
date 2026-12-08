//! Composants d'interface (8 décembre 2026) : classes des gabarits,
//! feuille de style de l'application, budgets et règles de référencement.
//!
//! Une application qui déclare `[ui]` dans `lingot.toml` reçoit une feuille
//! produite par Lingot, liée à chaque page avant `</head>`. Ses classes sont
//! celles des composants (`ui="..."`) et d'un sous-ensemble fermé de
//! Tailwind 4 (E0519) ; la feuille respecte un budget (E0521) ; chaque page
//! a un titre, un `<h1>`, une langue et des images décrites (E0520). Sans
//! `[ui]`, rien ne change, sauf qu'un attribut `ui` est refusé (E0517).

use crate::ir::{Script, Stylesheet, UiConfig};
use lingot_syntax::ast::PageDecl;
use lingot_syntax::template::{TNode, Template};
use lingot_syntax::{Diagnostic, Span};
use lingot_ui::sheet::{self, Usage};
use lingot_ui::theme::Mode;
use std::collections::{BTreeSet, HashMap};

/// Préfixe des feuilles servies.
pub const SHEET_PREFIX: &str = "/_lingot/ui/";

/// Classes, feuille, budgets. `templates` reçoit le lien de la feuille.
pub fn stylesheet(
    cfg: Option<&UiConfig>,
    templates: &mut HashMap<String, (Template, u32)>,
    files: &[String],
    toml_file: u32,
    errs: &mut Vec<Diagnostic>,
) -> Option<Stylesheet> {
    let file_of = |f: u32| files.get(f as usize).cloned().unwrap_or_default();
    let mut names: Vec<&String> = templates.keys().collect();
    names.sort();
    let Some(cfg) = cfg else {
        for name in names {
            let (t, f) = &templates[name];
            if let Some(u) = t.ui.first() {
                errs.push(Diagnostic::new(
                    "E0517",
                    &file_of(*f),
                    u.span,
                    "`ui` components need the `[ui]` section of `lingot.toml`",
                    "add `[ui]` to `lingot.toml` (theme `aura`, primary color `emerald`, dark mode `auto` by default): Lingot then builds the stylesheet of the components and of the Tailwind classes the templates use",
                ));
            }
        }
        return None;
    };
    let mode = Mode::parse(&cfg.dark).unwrap_or(Mode::Auto);
    let mut usage = Usage::default();
    let mut controls = false;
    let before = errs.len();
    for name in &names {
        let (t, f) = &templates[*name];
        let file = file_of(*f);
        for u in &t.ui {
            usage.components.insert(u.component.to_string());
            usage.classes.extend(u.classes.iter().map(|c| c.to_string()));
            if lingot_ui::components::component(u.component).is_some_and(|c| c.control) {
                controls = true;
            }
        }
        for sp in &t.dynamic_classes {
            errs.push(Diagnostic::new(
                "E0519",
                &file,
                *sp,
                "the `class` attribute holds an interpolation",
                "write the classes literally: Lingot builds the stylesheet from the classes it reads; to vary the look with the data, write two elements in `{{#if}}` and `{{else}}`, each with its literal classes",
            ));
        }
        for (class, sp) in &t.classes {
            if let Some(rest) = class.strip_prefix(lingot_ui::CLASS_PREFIX) {
                errs.push(Diagnostic::new(
                    "E0519",
                    &file,
                    *sp,
                    format!("class `{}` is reserved for components", lingot_ui::shown(class)),
                    format!(
                        "write the component with its options, `ui=\"{}\"`, and keep `class` for Tailwind utilities",
                        lingot_ui::shown(rest.split('-').next().unwrap_or(rest))
                    ),
                ));
                continue;
            }
            match lingot_ui::utilities::check(class, mode == Mode::Auto) {
                Ok(()) => {
                    usage.utilities.insert(class.clone());
                }
                Err((msg, fix)) => errs.push(Diagnostic::new("E0519", &file, *sp, msg, fix)),
            }
        }
    }
    if controls {
        usage.classes.insert("ui-invalid".into());
    }
    // Un module crée ses propres éléments : la feuille garde leurs règles.
    let mut scripts = Vec::new();
    for m in lingot_ui::scripts::MODULES {
        if usage.classes.contains(m.class) {
            usage.classes.extend(m.classes.iter().map(|c| c.to_string()));
            usage.components.insert("input".into());
            let js = m.js.as_bytes().to_vec();
            let hash = format!("{:016x}", sheet::fnv1a(&js));
            scripts.push(Script {
                name: m.name.to_string(),
                class: m.class.to_string(),
                path: format!("{SHEET_PREFIX}{}.{hash}.js", m.name),
                gzip: lingot_ui::gzip::gzip(&js),
                js,
                etag: format!("\"{hash}\""),
            });
        }
    }
    if errs.len() > before {
        return None;
    }
    let conf = sheet::Config {
        theme: cfg.theme.clone(),
        primary: cfg.primary.clone(),
        mode,
    };
    let at = Span::new(toml_file, cfg.line, 1);
    let built = match sheet::build(&conf, &usage) {
        Ok(s) => s,
        Err(e) => {
            errs.push(Diagnostic::new(
                "E0130",
                "lingot.toml",
                at,
                format!("the theme `{}` does not resolve: {e}", cfg.theme),
                "this is a defect of Lingot's theme data: report it; meanwhile choose another `primary`",
            ));
            return None;
        }
    };
    let css = built.css.into_bytes();
    let gzip = lingot_ui::gzip::gzip(&css);
    if css.len() > cfg.max_css_bytes || gzip.len() > cfg.max_css_gzip_bytes {
        let (what, size, max, key) = if css.len() > cfg.max_css_bytes {
            ("", css.len(), cfg.max_css_bytes, "max_css_bytes")
        } else {
            (" compressed", gzip.len(), cfg.max_css_gzip_bytes, "max_css_gzip_bytes")
        };
        errs.push(Diagnostic::new(
            "E0521",
            "lingot.toml",
            at,
            format!("the stylesheet weighs {size} bytes{what}, over the budget of {max} bytes"),
            format!(
                "use fewer distinct utility classes (one spacing scale, a few colors) or fewer components; raise `[ui] {key}` only if the pages need it ({} now)",
                counted(usage.components.len(), "component", "components") + ", "
                    + &counted(usage.utilities.len(), "utility class", "utility classes")
            ),
        ));
        return None;
    }
    let path = format!("{SHEET_PREFIX}{}.css", built.hash);
    let link = format!("<link rel=\"stylesheet\" href=\"{path}\">");
    for (t, _) in templates.values_mut() {
        if t.seo.head_end {
            link_before_head_end(&mut t.nodes, &link);
        }
    }
    Some(Stylesheet {
        etag: format!("\"{}\"", built.hash),
        path,
        css,
        gzip,
        scripts,
        heaviest_page_js: None,
    })
}

/// « 1 component », « 2 components ».
fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Insère `link` avant le premier vrai `</head>` : hors commentaire, et
/// hors du texte d'un `<title>`, d'un `<textarea>` ou d'un `<style>`
/// (rapport n° 46, B3), même quand ce texte s'étend sur plusieurs nœuds.
fn link_before_head_end(nodes: &mut [TNode], link: &str) -> bool {
    insert_link(nodes, link, &mut Scan::default())
}

fn insert_link(nodes: &mut [TNode], link: &str, st: &mut Scan) -> bool {
    for n in nodes {
        match n {
            TNode::Text(t) => {
                if let Some(at) = head_end_from(t, st) {
                    t.insert_str(at, link);
                    return true;
                }
            }
            TNode::If { then, els, .. } => {
                if insert_link(then, link, st) || insert_link(els, link, st) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// Où en est la lecture du HTML : dans un commentaire, ou dans le texte
/// brut d'un élément (`title`, `textarea`, `style`).
#[derive(Default)]
struct Scan {
    comment: bool,
    raw: Option<&'static str>,
}

const RAW_TEXT: [&str; 3] = ["title", "textarea", "style"];

#[cfg(test)]
fn head_end(t: &str) -> Option<usize> {
    head_end_from(t, &mut Scan::default())
}

fn head_end_from(t: &str, st: &mut Scan) -> Option<usize> {
    let lower = t.to_ascii_lowercase();
    let mut i = 0;
    while i < lower.len() {
        if st.comment {
            let e = lower[i..].find("-->")?;
            i += e + 3;
            st.comment = false;
            continue;
        }
        if let Some(r) = st.raw {
            let e = lower[i..].find(&format!("</{r}"))?;
            i += e + 2 + r.len();
            st.raw = None;
            continue;
        }
        i += lower[i..].find('<')?;
        let rest = &lower[i..];
        if rest.starts_with("<!--") {
            st.comment = true;
            i += 4;
            continue;
        }
        if rest.starts_with("</head") {
            return Some(i);
        }
        st.raw = RAW_TEXT.into_iter().find(|r| {
            rest[1..].starts_with(r)
                && !rest[1 + r.len()..]
                    .bytes()
                    .next()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'-')
        });
        i += 1;
    }
    None
}

/// Les gabarits qu'affiche une page : le sien, sa mise en page, et leurs
/// inclusions (`{{> nom}}`), sans `content`.
fn page_templates<'t>(page: &PageDecl, templates: &'t HashMap<String, (Template, u32)>) -> Vec<&'t (Template, u32)> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut todo: Vec<String> = vec![page.render.0.clone()];
    if let Some((l, _)) = &page.layout {
        todo.push(l.clone());
    }
    let mut out = Vec::new();
    while let Some(name) = todo.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let Some(t) = templates.get(&name) else { continue };
        includes(&t.0.nodes, &mut todo);
        out.push(t);
    }
    out
}

fn includes(nodes: &[TNode], out: &mut Vec<String>) {
    for n in nodes {
        match n {
            TNode::Include { name, .. } if name != "content" => out.push(format!("_{name}.html")),
            TNode::If { then, els, .. } => {
                includes(then, out);
                includes(els, out);
            }
            TNode::Each { body, els, .. } => {
                includes(body, out);
                includes(els, out);
            }
            _ => {}
        }
    }
}

/// JavaScript de chaque page d'une application `[ui]` (tranche 2) : les
/// modules des composants que ses gabarits emploient, et `lingot-live` si
/// l'un d'eux porte une zone. Au-delà de `max_js_bytes` ou de
/// `max_js_gzip_bytes` : E0521. Retient la page la plus lourde.
pub fn page_scripts(
    pages: &[&PageDecl],
    templates: &HashMap<String, (Template, u32)>,
    files: &[String],
    cfg: &UiConfig,
    sheet: &mut Stylesheet,
    errs: &mut Vec<Diagnostic>,
) {
    let live = lingot_ui::scripts::LIVE.as_bytes();
    let live_gz = lingot_ui::gzip::gzip(live).len();
    let mut heaviest: Option<(String, usize, usize)> = None;
    for page in pages {
        let ts = page_templates(page, templates);
        let mut raw = 0;
        let mut gz = 0;
        let mut names: Vec<&str> = Vec::new();
        if ts.iter().any(|(t, _)| t.live.is_some()) {
            raw += live.len();
            gz += live_gz;
            names.push("lingot-live");
        }
        for s in &sheet.scripts {
            let used = ts
                .iter()
                .any(|(t, _)| t.ui.iter().any(|u| u.classes.contains(&s.class.as_str())));
            if used {
                raw += s.js.len();
                gz += s.gzip.len();
                names.push(&s.name);
            }
        }
        if raw > cfg.max_js_bytes || gz > cfg.max_js_gzip_bytes {
            let (what, size, max, key) = if raw > cfg.max_js_bytes {
                ("", raw, cfg.max_js_bytes, "max_js_bytes")
            } else {
                (" compressed", gz, cfg.max_js_gzip_bytes, "max_js_gzip_bytes")
            };
            errs.push(Diagnostic::new(
                "E0521",
                &files.get(page.span.file as usize).cloned().unwrap_or_default(),
                page.span,
                format!(
                    "page \"{}\" loads {size} bytes{what} of JavaScript ({}), over the budget of {max} bytes",
                    page.path,
                    names.join(", ")
                ),
                format!(
                    "use fewer components that need a module on this page, or raise `[ui] {key}` if the page needs them"
                ),
            ));
        }
        if raw > 0 && heaviest.as_ref().is_none_or(|h| raw > h.1) {
            heaviest = Some((page.path.clone(), raw, gz));
        }
    }
    sheet.heaviest_page_js = heaviest;
}

/// Règles de référencement d'une application `[ui]` (E0520) : par page,
/// `<html lang>`, `<title>`, `<h1>` et `</head>` ; par gabarit, chaque
/// image a `alt`, `width` et `height`.
pub fn seo(
    pages: &[&PageDecl],
    templates: &HashMap<String, (Template, u32)>,
    files: &[String],
    errs: &mut Vec<Diagnostic>,
) {
    let file_of = |f: u32| files.get(f as usize).cloned().unwrap_or_default();
    for page in pages {
        let ts = page_templates(page, templates);
        // Un gabarit introuvable a déjà son erreur (E0506).
        if ts.is_empty() || ts.iter().any(|(t, _)| t.broken) {
            continue;
        }
        let file = file_of(page.span.file);
        let mut fault = |what: &str, fix: &str| {
            errs.push(Diagnostic::new(
                "E0520",
                &file,
                page.span,
                format!("page \"{}\" {what}", page.path),
                fix,
            ));
        };
        let html: Vec<&(bool, Span)> = ts.iter().flat_map(|(t, _)| t.seo.html.iter()).collect();
        if html.is_empty() || html.iter().any(|h| !h.0) {
            fault(
                "has no `<html lang=\"...\">`",
                "start the layout with `<!doctype html><html lang=\"en\">`, a language that is not empty (`lang=\"{{request.lang}}\"` in an application with several languages): search engines and screen readers read the language there",
            );
        }
        if !ts.iter().any(|(t, _)| t.seo.head_end) {
            fault(
                "has no `<head>`",
                "write `<head><meta charset=\"utf-8\"><title>...</title></head>` in the layout: Lingot links the stylesheet before `</head>`",
            );
        }
        if !ts.iter().any(|(t, _)| t.seo.title) {
            fault(
                "has no `<title>`",
                "write `<title>...</title>` in the `<head>` of the layout, outside `{{#if}}` (or `<title>{{t 'app.name'}}</title>`): it is the name of the page in search results and tabs",
            );
        }
        if !ts.iter().any(|(t, _)| t.seo.h1) {
            fault(
                "has no `<h1>`",
                "give the page one `<h1>` with its main title, in its template, outside `{{#if}}` and `{{#each}}` and without `hidden` (`<h1 class=\"sr-only\">` if it must not show): search engines and screen readers start there",
            );
        }
    }
    let mut names: Vec<&String> = templates.keys().collect();
    names.sort();
    for name in names {
        let (t, f) = &templates[name];
        for (missing, sp) in &t.seo.images {
            let list: Vec<String> = missing.iter().map(|m| format!("`{m}`")).collect();
            errs.push(Diagnostic::new(
                "E0520",
                &file_of(*f),
                *sp,
                format!("`<img>` has no {}", list.join(", ")),
                "give every image `alt` (its text for people who do not see it, `alt=\"\"` if it is decorative), `width` and `height` (whole numbers above 0: its size in pixels, or its aspect ratio, so the page does not jump when it loads); an `<input type=\"image\">` needs `alt` too",
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_end_is_not_read_in_raw_text() {
        assert_eq!(head_end("<head><title>M</head></title></head>"), Some(29));
        assert_eq!(head_end("<textarea></head></textarea></head>"), Some(28));
        assert_eq!(head_end("<style>/* </head> */</style></head>"), Some(28));
        assert_eq!(head_end("<titles></head>"), Some(8));
        // Le texte d'un titre continue dans le nœud suivant.
        let mut nodes = vec![
            TNode::Text("<head><title>".into()),
            TNode::Out {
                path: vec!["x".into()],
                ctx: lingot_syntax::template::EscCtx::Field,
                span: Span::default(),
            },
            TNode::Text("</head></title></head>".into()),
        ];
        assert!(link_before_head_end(&mut nodes, "<link>"));
        assert_eq!(nodes[2], TNode::Text("</head></title><link></head>".into()));
    }

    #[test]
    fn the_head_end_is_found_outside_comments() {
        assert_eq!(head_end("<head><!-- </head> --></HEAD>"), Some(22));
        assert_eq!(head_end("<!-- </head>"), None);
        assert_eq!(head_end("</head>"), Some(0));
    }
}

//! Composants d'interface (8 décembre 2026) : classes des gabarits,
//! feuille de style de l'application, budgets et règles de référencement.
//!
//! Une application qui déclare `[ui]` dans `lingot.toml` reçoit une feuille
//! produite par Lingot, liée à chaque page avant `</head>`. Ses classes sont
//! celles des composants (`ui="..."`) et d'un sous-ensemble fermé de
//! Tailwind 4 (E0519) ; la feuille respecte un budget (E0521) ; chaque page
//! a un titre, un `<h1>`, une langue et des images décrites (E0520). Sans
//! `[ui]`, rien ne change, sauf qu'un attribut `ui` est refusé (E0517).

use crate::ir::{AppCss, ClientAssets, Config, PageJs, Script, Stylesheet, ThemeSheet, UiConfig};
use lingot_syntax::ast::PageDecl;
use lingot_syntax::template::{TNode, Template};
use lingot_syntax::{Diagnostic, Span};
use lingot_ui::sheet::{self, Usage};
use lingot_ui::theme::Mode;
use std::collections::{BTreeSet, HashMap};

/// Préfixe des feuilles servies.
pub const SHEET_PREFIX: &str = "/_lingot/ui/";

/// Le jugement d'une classe de `class` (E0519) : `Err((message, fix))` si
/// elle est refusée. `dark` : `[ui] dark = "auto"`. Partagé avec l'outil
/// MCP `ui_class`, qui répond donc exactement comme `lingot check`.
pub fn class_verdict(class: &str, dark: bool) -> Result<(), (String, String)> {
    if class.starts_with(lingot_ui::CLASS_PREFIX) {
        // Rapport n° 47, B8 : le composant qui pose cette classe, pas un nom
        // qui n'existe pas (`ui-combobox` → `select filter`).
        let fix = match lingot_ui::components::ui_for_class(class) {
            Some(ui) => format!(
                "write the component with its options, `ui=\"{}\"`, and keep `class` for Tailwind utilities",
                lingot_ui::shown(&ui)
            ),
            None => format!(
                "write a component with `ui=\"...\"` ({}), and keep `class` for Tailwind utilities",
                lingot_ui::components::COMPONENTS
                    .iter()
                    .map(|c| format!("`{}`", c.name))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        return Err((
            format!("class `{}` is reserved for components", lingot_ui::shown(class)),
            fix,
        ));
    }
    lingot_ui::utilities::check(class, dark)
}

/// Classes de l'application (11 décembre 2026, banc n° 2) : celles que
/// déclare un sélecteur d'une feuille `static/*.css`. Une classe d'un
/// gabarit qui n'est pas un utilitaire est admise si elle est ici ; une
/// faute de frappe reste refusée (E0519), la classe voisine proposée.
///
/// Seuls les sélecteurs sont lus (le texte qui précède `{`), hors chaînes
/// et commentaires : `url(a.png)` ou `1.5rem` dans une déclaration ne
/// déclarent rien. Un nom commence par une lettre, `_` ou `-`.
pub fn app_classes(statics: &[(String, Vec<u8>)]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (name, body) in statics {
        if name.ends_with(".css") {
            out.extend(sheet_classes(body));
        }
    }
    out
}

/// Les classes qu'une feuille déclare : celles des sélecteurs d'une règle
/// qui porte au moins une déclaration (`propriété: valeur`), et des règles
/// qui l'enferment. Rapport n° 62, m5 : une règle vide (`.ghost {}`), une
/// déclaration mal formée et une classe seulement citée (`:not(.ghost)`,
/// `:has(.ghost)`, `[href$=.ghost]`, `@supports selector(.ghost)`) ne
/// déclarent rien.
pub fn sheet_classes(body: &[u8]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Ok(text) = std::str::from_utf8(body) else {
        return out;
    };
    let css = lingot_ui::css::strip_comments(text);
    // Une règle ouverte : les classes de son sélecteur, et si l'une de ses
    // déclarations (ou de celles d'une règle qu'elle enferme) est lue.
    let mut open: Vec<(Vec<String>, bool)> = Vec::new();
    let mut prelude = String::new();
    let mut quote: Option<char> = None;
    let mut prev = ' ';
    // `nom: valeur`, les deux non vides, le nom fait de lettres, de
    // chiffres, de `-` et de `_`.
    let declares = |text: &str| {
        text.split_once(':').is_some_and(|(name, value)| {
            let name = name.trim();
            !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                && !value.trim().is_empty()
        })
    };
    for c in css.chars() {
        if let Some(q) = quote {
            if c == q && prev != '\\' {
                quote = None;
            }
            prelude.push(c);
        } else {
            match c {
                '"' | '\'' => {
                    quote = Some(c);
                    prelude.push(c);
                }
                '{' => {
                    let mut classes = Vec::new();
                    selector_classes(&prelude, &mut classes);
                    open.push((classes, false));
                    prelude.clear();
                }
                ';' | '}' => {
                    if declares(&prelude)
                        && let Some(rule) = open.last_mut()
                    {
                        rule.1 = true;
                    }
                    prelude.clear();
                    if c == '}'
                        && let Some((classes, true)) = open.pop()
                    {
                        out.extend(classes);
                        // La règle qui l'enferme pose sa condition :
                        // `.card { .title { ... } }` vaut `.card .title`.
                        if let Some(outer) = open.last_mut() {
                            outer.1 = true;
                        }
                    }
                }
                _ => prelude.push(c),
            }
        }
        prev = if prev == '\\' && c == '\\' { ' ' } else { c };
    }
    out
}

/// Les classes d'un sélecteur : `.nom`, où `nom` est `[A-Za-z_-][A-Za-z0-9_-]*`.
/// Rien pour le prélude d'une règle `@` (`@media`, `@supports selector(.x)`),
/// ni dans un sélecteur d'attribut `[...]`, une chaîne, `:not(...)` ou
/// `:has(...)` : la classe y est citée, aucune règle ne s'y applique.
fn selector_classes(selector: &str, out: &mut Vec<String>) {
    if selector.trim_start().starts_with('@') {
        return;
    }
    let b = selector.as_bytes();
    let mut i = 0;
    // Profondeur de parenthèses, et celle où s'ouvre un `:not(` ou `:has(`.
    let mut depth = 0usize;
    let mut cited: Option<usize> = None;
    let mut bracket = 0usize;
    let mut quote: Option<u8> = None;
    while i < b.len() {
        let c = b[i];
        if let Some(q) = quote {
            if c == b'\\' {
                i += 1;
            } else if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            b'"' | b'\'' => quote = Some(c),
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            b'(' => {
                depth += 1;
                let before = selector[..i].to_ascii_lowercase();
                if cited.is_none() && (before.ends_with(":not") || before.ends_with(":has")) {
                    cited = Some(depth);
                }
            }
            b')' => {
                if cited == Some(depth) {
                    cited = None;
                }
                depth = depth.saturating_sub(1);
            }
            b'.' if b
                .get(i + 1)
                .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'_' | b'-')) =>
            {
                let start = i + 1;
                i = start;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'_' | b'-')) {
                    i += 1;
                }
                // `.a\:b` : un nom échappé n'est pas un nom simple.
                if b.get(i) != Some(&b'\\') && cited.is_none() && bracket == 0 {
                    out.push(selector[start..i].to_string());
                }
                continue;
            }
            _ => {}
        }
        i += 1;
    }
}

/// Rapport n° 62, m5 à m7 : les feuilles de l'application (`static/*.css`)
/// face aux pages.
///
/// - Une classe de l'application écrite dans un gabarit d'une page doit être
///   déclarée par une feuille que cette page lie (E0519) : la feuille qui
///   n'est liée par aucun gabarit de la page ne s'y applique pas.
/// - Le poids des feuilles liées s'ajoute à celui de la feuille de Lingot,
///   face à `max_css_bytes` et `max_css_gzip_bytes` (E0521).
/// - Une feuille qui redéfinit une classe de Lingot (utilitaire, `ui-*`) :
///   une note, pas un refus (la surcharge peut être voulue).
pub fn app_sheets(
    pages: &[&PageDecl],
    templates: &HashMap<String, (Template, u32)>,
    files: &[String],
    cfg: Option<&UiConfig>,
    statics: &[(String, Vec<u8>)],
    sheet: Option<&Stylesheet>,
    errs: &mut Vec<Diagnostic>,
) -> AppCss {
    struct Sheet<'a> {
        name: &'a str,
        bytes: usize,
        gzip: usize,
        classes: BTreeSet<String>,
    }
    let sheets: Vec<Sheet> = statics
        .iter()
        .filter(|(name, _)| name.ends_with(".css"))
        .map(|(name, body)| Sheet {
            name,
            bytes: body.len(),
            gzip: lingot_ui::gzip::gzip(body).len(),
            classes: sheet_classes(body),
        })
        .collect();
    let mut out = AppCss::default();
    if sheets.is_empty() {
        return out;
    }
    let dark = cfg.is_none_or(|c| c.dark_variant());
    // m7 : classes de Lingot redéfinies. Sans `[ui]`, Lingot ne produit
    // aucune feuille : rien n'est redéfini.
    let few = |names: &[String]| match names.len() {
        0..=4 => names.join(", "),
        n => format!("{} and {} more", names[..4].join(", "), n - 4),
    };
    // Un sélecteur nomme une classe sans variante : elle est un utilitaire
    // si le sous-ensemble porte ce nom.
    let generated: std::collections::HashSet<&str> = lingot_ui::utilities::names().collect();
    for s in sheets.iter().filter(|_| cfg.is_some()) {
        let (mut utilities, mut components) = (Vec::new(), Vec::new());
        for class in &s.classes {
            if class.starts_with(lingot_ui::CLASS_PREFIX) {
                components.push(format!("`.{class}`"));
            } else if generated.contains(class.as_str()) {
                utilities.push(format!("`.{class}`"));
            }
        }
        let mut parts = Vec::new();
        if !utilities.is_empty() {
            parts.push(format!(
                "{} ({} Lingot also generates)",
                few(&utilities),
                if utilities.len() == 1 { "a utility" } else { "utilities" }
            ));
        }
        if !components.is_empty() {
            parts.push(format!(
                "{} ({} of the components)",
                few(&components),
                if components.len() == 1 { "a class" } else { "classes" }
            ));
        }
        if !parts.is_empty() {
            out.notes.push(format!(
                "`static/{}` redefines {}: its rules and Lingot's both apply to the same elements; rename a class of your own, keep an override that is meant",
                s.name,
                parts.join(" and ")
            ));
        }
    }
    let lingot = sheet.map_or((0, 0), |s| (s.css.len(), s.gzip.len()));
    let mut said: BTreeSet<(u32, u32, u32)> = BTreeSet::new();
    let mut weighed: BTreeSet<Vec<&str>> = BTreeSet::new();
    for page in pages {
        let of = page_templates(page, templates);
        let linked: Vec<&Sheet> = sheets
            .iter()
            .filter(|s| of.iter().any(|(t, _)| t.statics.iter().any(|x| x.0 == s.name)))
            .collect();
        // m5 : une classe de l'application, déclarée par une feuille que la
        // page ne lie pas.
        if cfg.is_some() {
            for (t, f) in &of {
                for (class, sp) in &t.classes {
                    if class.starts_with(lingot_ui::CLASS_PREFIX)
                        || lingot_ui::utilities::check(class, dark).is_ok()
                        || linked.iter().any(|s| s.classes.contains(class))
                    {
                        continue;
                    }
                    let Some(home) = sheets.iter().find(|s| s.classes.contains(class)) else {
                        continue;
                    };
                    if !said.insert((*f, sp.line, sp.col)) {
                        continue;
                    }
                    let layout = page.layout.as_ref().map_or(page.render.0.as_str(), |l| l.0.as_str());
                    errs.push(Diagnostic::new(
                        "E0519",
                        files.get(*f as usize).map_or("", |s| s.as_str()),
                        *sp,
                        format!(
                            "class `{class}` is declared by `static/{}`, which page \"{}\" does not link: no rule applies to it there",
                            home.name, page.path
                        ),
                        format!(
                            "link the stylesheet in the `<head>` of `templates/{layout}`: `<link rel=\"stylesheet\" href=\"/static/{}\">`{}",
                            home.name,
                            if linked.is_empty() {
                                String::new()
                            } else {
                                format!(
                                    "; or declare `.{class}` in a stylesheet the page links ({})",
                                    linked
                                        .iter()
                                        .map(|s| format!("`static/{}`", s.name))
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                )
                            }
                        ),
                    ));
                }
            }
        }
        // m6 : le poids des feuilles liées.
        let bytes: usize = linked.iter().map(|s| s.bytes).sum();
        let gzip: usize = linked.iter().map(|s| s.gzip).sum();
        if bytes > 0 && out.heaviest_page.as_ref().is_none_or(|h| bytes > h.1) {
            out.heaviest_page = Some((page.path.clone(), bytes, gzip));
        }
        // Une fois par ensemble de feuilles liées, sur la première page qui
        // le lie ; rien si la feuille de Lingot a déjà son erreur.
        let names: Vec<&str> = linked.iter().map(|s| s.name).collect();
        if let (Some(cfg), Some(_), true) = (cfg, sheet, bytes > 0 && weighed.insert(names)) {
            let over = if lingot.0 + bytes > cfg.max_css_bytes {
                Some(("", lingot.0, bytes, cfg.max_css_bytes, "max_css_bytes"))
            } else if lingot.1 + gzip > cfg.max_css_gzip_bytes {
                Some((
                    " compressed",
                    lingot.1,
                    gzip,
                    cfg.max_css_gzip_bytes,
                    "max_css_gzip_bytes",
                ))
            } else {
                None
            };
            if let Some((what, ours, theirs, max, key)) = over {
                let names: Vec<String> = linked.iter().map(|s| format!("`static/{}`", s.name)).collect();
                errs.push(Diagnostic::new(
                    "E0521",
                    files.get(page.span.file as usize).map_or("", |s| s.as_str()),
                    page.span,
                    format!(
                        "page \"{}\" loads {} bytes{what} of stylesheets ({ours} of Lingot's, {theirs} of {}), over the budget of {max} bytes",
                        page.path,
                        ours + theirs,
                        names.join(", ")
                    ),
                    format!(
                        "trim {}, or raise the budget if the page needs it: `[ui] {key} = {}`",
                        names.join(", "),
                        budget_above(ours + theirs)
                    ),
                ));
            }
        }
    }
    out.sheets = sheets.iter().map(|s| (s.name.to_string(), s.bytes, s.gzip)).collect();
    out
}

/// La correction d'une classe refusée, complétée par la voie des classes
/// de l'application quand le nom en a la forme.
fn own_class_fix(class: &str, fix: String, app: &BTreeSet<String>) -> String {
    let plain = class
        .bytes()
        .enumerate()
        .all(|(i, c)| c.is_ascii_alphabetic() || matches!(c, b'_' | b'-') || i > 0 && c.is_ascii_digit());
    if !plain || class.is_empty() || class.starts_with(lingot_ui::CLASS_PREFIX) {
        return fix;
    }
    // Voisine : deux fautes au plus (une inversion en compte deux), et
    // moins de la moitié des lettres.
    let near = app
        .iter()
        .map(|n| (lingot_ui::components::distance(class, n), n))
        .filter(|(d, n)| *d <= 2 && d * 2 < class.len().max(n.len()))
        .min()
        .map(|(_, n)| n);
    match near {
        Some(n) => format!("{fix}; or, for a class of the application: `static/*.css` declares `.{n}`, write `{n}`"),
        None => format!(
            "{fix}; or, for a class of your own, declare it in a stylesheet of the application: write `.{class} {{ ... }}` in `static/app.css` (linked by `<link rel=\"stylesheet\" href=\"/static/app.css\">`), and `class=\"{class}\"` is accepted"
        ),
    }
}

/// Classes, feuille, budgets. `templates` reçoit le lien de la feuille.
/// `app` : les classes que déclarent les feuilles de `static/`.
pub fn stylesheet(
    cfg: Option<&UiConfig>,
    templates: &mut HashMap<String, (Template, u32)>,
    files: &[String],
    toml_file: u32,
    app: &BTreeSet<String>,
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
    let usage = Usage {
        together: Some(Default::default()),
        ..Usage::default()
    };
    let controls = false;
    let before = errs.len();
    // Un partiel qu'aucun gabarit n'inclut n'est jamais écrit : il est
    // vérifié comme les autres, mais ses composants et ses classes n'entrent
    // pas dans la feuille (rapport n° 69, A-m13).
    let mut reached: BTreeSet<String> = BTreeSet::new();
    let mut todo: Vec<String> = names
        .iter()
        .filter(|n| !n.starts_with('_'))
        .map(|n| n.to_string())
        .collect();
    while let Some(name) = todo.pop() {
        if !reached.insert(name.clone()) {
            continue;
        }
        if let Some(t) = templates.get(&name) {
            includes(&t.0.nodes, &mut todo);
        }
    }
    let (mut idle_usage, mut idle_controls) = (Usage::default(), false);
    let (mut live_usage, mut live_controls) = (usage, controls);
    for name in &names {
        let (t, f) = &templates[*name];
        let file = file_of(*f);
        let (usage, controls) = if reached.contains(*name) {
            (&mut live_usage, &mut live_controls)
        } else {
            (&mut idle_usage, &mut idle_controls)
        };
        for u in &t.ui {
            usage.components.insert(u.component.to_string());
            usage.classes.extend(u.classes.iter().map(|c| c.to_string()));
            if lingot_ui::components::component(u.component).is_some_and(|c| c.control) {
                *controls = true;
            }
            // Les variantes d'un bouton se combinent sur un élément : la
            // feuille ne garde que les combinaisons portées.
            let button: Vec<String> = u
                .classes
                .iter()
                .filter(|c| **c == "ui-button" || c.starts_with("ui-button-"))
                .map(|c| c.to_string())
                .collect();
            if button.len() > 1 {
                usage.together.get_or_insert_default().insert(button);
            }
            // Tranche 6 : un mot de passe et un code sont des champs texte
            // (la feuille d'ExhaustiveUI du champ) ; un agenda est écrit
            // au rendu, avec ses propres classes.
            if u.classes.contains(&"ui-inputtext") {
                usage.components.insert("input".into());
            }
            if u.component == "chart" {
                usage.classes.extend(
                    lingot_ui::components::chart_classes(&u.classes)
                        .into_iter()
                        .map(|c| c.to_string()),
                );
            }
            if u.component == "scheduler" {
                usage
                    .classes
                    .extend(lingot_ui::components::SCHEDULER_CLASSES.iter().map(|c| c.to_string()));
            }
        }
        // `{{markdown x}}` (10 décembre 2026) : le style du texte rendu.
        if !t.markdown.is_empty() {
            usage.classes.insert("markdown".into());
        }
        // Un bloc `{{#code}}` : son style (classes écrites par Lingot).
        if !t.code.is_empty() {
            usage
                .classes
                .extend(["code", "t-c", "t-s", "t-p", "t-k"].map(String::from));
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
            match class_verdict(class, cfg.dark_variant()) {
                Ok(()) => {
                    usage.utilities.insert(class.clone());
                }
                // Une classe de l'application : sa feuille la déclare.
                Err(_) if app.contains(class) && !class.starts_with(lingot_ui::CLASS_PREFIX) => {}
                Err((msg, fix)) => errs.push(Diagnostic::new(
                    "E0519",
                    &file,
                    *sp,
                    msg,
                    own_class_fix(class, fix, app),
                )),
            }
        }
    }
    let (mut usage, controls) = (live_usage, live_controls);
    if controls {
        usage.classes.insert("ui-invalid".into());
    }
    // Un module crée ses propres éléments : la feuille garde leurs règles.
    let mut scripts = Vec::new();
    for m in lingot_ui::scripts::MODULES {
        if usage.classes.contains(m.class) {
            // Ce qu'un module ne dessine qu'avec une option n'entre dans la
            // feuille qu'avec elle (12 décembre 2026) : la jauge d'un mot de
            // passe avec `meter`, les tailles d'un code avec `small`, `large`
            // ou `filled`.
            let needs = |c: &str| match c {
                "ui-password-strength"
                | "ui-password-weak"
                | "ui-password-medium"
                | "ui-password-strong"
                | "ui-password-status" => Some("ui-password-meter"),
                "ui-password-fluid" => Some("ui-inputtext-fluid"),
                "ui-inputotp-sm" => Some("ui-inputtext-sm"),
                "ui-inputotp-lg" => Some("ui-inputtext-lg"),
                "ui-inputotp-filled" => Some("ui-variant-filled"),
                _ => None,
            };
            let own: Vec<String> = m
                .classes
                .iter()
                .filter(|c| needs(c).is_none_or(|n| usage.classes.contains(n)))
                .map(|c| c.to_string())
                .collect();
            usage.classes.extend(own);
            // Un module qui crée un champ (liste filtrée, calendrier) en
            // garde le style ; l'infobulle et la notification n'en créent pas.
            if m.classes.contains(&"ui-inputtext") || m.name == "datepicker" {
                usage.components.insert("input".into());
            }
            // Une bibliothèque embarquée précède le module qui s'appuie
            // sur elle (carte : Leaflet), appelée par la même classe.
            if let Some(lib) = lingot_ui::scripts::library_of(m.name) {
                let js = lib.js.as_bytes().to_vec();
                let hash = format!("{:016x}", sheet::fnv1a(&js));
                scripts.push(Script {
                    name: lib.name.to_string(),
                    class: m.class.to_string(),
                    path: format!("{SHEET_PREFIX}{}.{hash}.js", lib.name),
                    gzip: lingot_ui::gzip::gzip(&js),
                    js,
                    etag: format!("\"{hash}\""),
                });
            }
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
    let at = Span::new(toml_file, cfg.line, 1);
    // Tranche 4 : un thème offert en plus ne répète pas le thème par défaut.
    if let Some(dup) = cfg.themes.iter().find(|t| **t == cfg.theme) {
        errs.push(Diagnostic::new(
            "E0130",
            "lingot.toml",
            at,
            format!("theme `{dup}` is both `theme` and one of `themes`"),
            "`theme` is the default; `themes` lists only the other themes a visitor may choose",
        ));
        return None;
    }
    // #46 : `aura-dark` sous `dark = "dark"` serait la feuille de `aura`.
    let same = |name: &str| lingot_ui::theme::offered(name).map(|(base, m)| (base.to_string(), m.unwrap_or(mode)));
    let all: Vec<&String> = std::iter::once(&cfg.theme).chain(&cfg.themes).collect();
    for (i, t) in all.iter().enumerate() {
        if let Some(first) = all[..i].iter().find(|f| same(f) == same(t)) {
            errs.push(Diagnostic::new(
                "E0130",
                "lingot.toml",
                at,
                format!("themes `{first}` and `{t}` are the same under `dark = \"{}\"`", cfg.dark),
                format!("remove `{t}` from `themes`, or write `dark = \"auto\"`: `{first}` then follows the visitor's system"),
            ));
            return None;
        }
    }
    // Un lien `/_lingot/theme/<nom>` nomme un thème offert.
    let offered: Vec<&str> = std::iter::once(cfg.theme.as_str())
        .chain(cfg.themes.iter().map(|t| t.as_str()))
        .collect();
    for name in &names {
        let (t, f) = &templates[*name];
        for (theme, sp) in &t.themes {
            if !offered.contains(&theme.as_str()) {
                let list: Vec<String> = offered.iter().map(|o| format!("`{o}`")).collect();
                errs.push(Diagnostic::new(
                    "E0517",
                    &file_of(*f),
                    *sp,
                    format!(
                        "theme link names `{}`, which the application does not offer",
                        lingot_ui::shown(theme)
                    ),
                    if lingot_ui::theme::offered(theme).is_some() {
                        format!(
                            "offer it in `lingot.toml`: `[ui] themes = \"{theme}\"` (offered now: {})",
                            list.join(", ")
                        )
                    } else {
                        format!("name an offered theme: {}", list.join(", "))
                    },
                ));
            }
        }
    }
    if errs.len() > before {
        return None;
    }
    // La feuille de chaque thème offert : mêmes composants, mêmes classes,
    // même budget.
    let mut built_all = Vec::with_capacity(offered.len());
    for theme in &offered {
        let (base, fixed) = lingot_ui::theme::offered(theme).unwrap_or((theme, None));
        let conf = sheet::Config {
            theme: base.to_string(),
            primary: cfg.primary.clone(),
            mode: fixed.unwrap_or(mode),
        };
        let built = match sheet::build(&conf, &usage) {
            Ok(s) => s,
            Err(e) => {
                errs.push(Diagnostic::new(
                    "E0130",
                    "lingot.toml",
                    at,
                    format!("the theme `{theme}` does not resolve: {e}"),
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
            let of = if offered.len() > 1 {
                format!(" of theme `{theme}`")
            } else {
                String::new()
            };
            errs.push(Diagnostic::new(
                "E0521",
                "lingot.toml",
                at,
                format!("the stylesheet{of} weighs {size} bytes{what}, over the budget of {max} bytes"),
                format!(
                    "use fewer distinct utility classes (one spacing scale, a few colors) or fewer components; raise `[ui] {key}` only if the pages need it ({} now)",
                    counted(usage.components.len(), "component", "components") + ", "
                        + &counted(usage.utilities.len(), "utility class", "utility classes")
                ),
            ));
            return None;
        }
        built_all.push((theme.to_string(), built.hash, css, gzip));
    }
    let mut built_all = built_all.into_iter();
    let (theme, hash, css, gzip) = built_all.next()?;
    let path = format!("{SHEET_PREFIX}{hash}.css");
    let link = format!("<link rel=\"stylesheet\" href=\"{path}\">");
    for (t, _) in templates.values_mut() {
        if t.seo.head_end {
            link_before_head_end(&mut t.nodes, &link);
        }
    }
    let themes = built_all
        .map(|(name, hash, css, gzip)| ThemeSheet {
            name,
            path: format!("{SHEET_PREFIX}{hash}.css"),
            etag: format!("\"{hash}\""),
            css,
            gzip,
        })
        .collect();
    Some(Stylesheet {
        etag: format!("\"{hash}\""),
        path,
        css,
        gzip,
        scripts,
        heaviest_page_js: None,
        theme,
        themes,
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
            // Rapport n° 52 : chaque branche qui ferme `<head>` (un gabarit
            // par langue est une suite de `{{#if}}`) reçoit le lien.
            TNode::If { then, els, .. } => {
                let mut other = st.clone();
                let a = insert_link(then, link, st);
                let b = insert_link(els, link, &mut other);
                if a || b {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// Rapport n° 60, M5 : la balise que Lingot pose dans `<head>` quand le
/// gabarit n'écrit pas la sienne. Sans elle, un téléphone dessine la page
/// sur 980 px et la réduit.
pub const VIEWPORT: &str = "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">";

/// Place [`TNode::Viewport`] avant `</head>` dans chaque gabarit qui ferme
/// un `<head>` sans écrire de `<meta name="viewport">`. Le nœud ne rend
/// rien pour une page dont le gabarit écrit le sien (`{{#head}}`).
pub fn viewport(templates: &mut HashMap<String, (Template, u32)>) {
    for (t, _) in templates.values_mut() {
        if t.seo.head_end && !t.seo.viewport && !t.broken {
            node_before_head_end(&mut t.nodes, TNode::Viewport);
        }
    }
}

/// Insère le nœud `node` avant le premier vrai `</head>`, comme
/// [`link_before_head_end`] (langue dans le chemin, 9 décembre 2026 : les
/// liens `canonical` et `hreflang` d'une page).
pub fn node_before_head_end(nodes: &mut Vec<TNode>, node: TNode) -> bool {
    insert_node(nodes, &node, &mut Scan::default())
}

fn insert_node(nodes: &mut Vec<TNode>, node: &TNode, st: &mut Scan) -> bool {
    for i in 0..nodes.len() {
        match &mut nodes[i] {
            TNode::Text(t) => {
                if let Some(at) = head_end_from(t, st) {
                    let rest = t.split_off(at);
                    nodes.insert(i + 1, node.clone());
                    nodes.insert(i + 2, TNode::Text(rest));
                    return true;
                }
            }
            TNode::If { then, els, .. } => {
                let mut other = st.clone();
                let a = insert_node(then, node, st);
                let b = insert_node(els, node, &mut other);
                if a || b {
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
#[derive(Clone, Default)]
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

/// Cartes (10 décembre 2026) : un `ui="map"` exige la section `[map]` de
/// `lingot.toml`, sa source de tuiles et son attribution (E0545). Rien
/// n'est appelé par défaut.
pub fn maps(cfg: &Config, templates: &HashMap<String, (Template, u32)>, files: &[String], errs: &mut Vec<Diagnostic>) {
    if cfg.map.is_some() || cfg.ui.is_none() {
        return;
    }
    let mut names: Vec<&String> = templates.keys().collect();
    names.sort();
    for name in names {
        let (t, f) = &templates[name];
        if let Some(u) = t.ui.iter().find(|u| u.component == "map") {
            errs.push(Diagnostic::new(
                "E0545",
                files.get(*f as usize).map_or("", |s| s.as_str()),
                u.span,
                "a `ui=\"map\"` needs the `[map]` section of `lingot.toml`",
                "declare the tile source and its credit: `[map]`, `tiles = \"https://tiles.example.org/{z}/{x}/{y}.png\"`, `attribution = \"© OpenStreetMap contributors\"`; Lingot calls no tile server by default (`tile.openstreetmap.org` does not serve production applications): choose a provider whose terms allow yours; its host is added to `img-src` of the pages that hold a map",
            ));
        }
    }
}

/// Carte `search` (10 décembre 2026) : la page qui la rend déclare les
/// quatre paramètres du rectangle, que le module envoie quand la carte
/// bouge (E0546).
pub fn map_search_params(
    pages: &[&PageDecl],
    templates: &HashMap<String, (Template, u32)>,
    files: &[String],
    errs: &mut Vec<Diagnostic>,
) {
    for page in pages {
        let ts = page_templates(page, templates);
        let search = ts
            .iter()
            .any(|(t, _)| t.ui.iter().any(|u| u.classes.contains(&"ui-map-search")));
        if !search {
            continue;
        }
        let missing: Vec<&str> = ["south", "west", "north", "east"]
            .into_iter()
            .filter(|n| {
                !page
                    .params
                    .iter()
                    .any(|p| p.name.name == *n && p.ty.name.starts_with("decimal") && p.default.is_some())
            })
            .collect();
        if !missing.is_empty() {
            errs.push(Diagnostic::new(
                "E0546",
                &files.get(page.span.file as usize).cloned().unwrap_or_default(),
                page.span,
                format!(
                    "page \"{}\" shows a `ui=\"map search\"` but does not declare {}",
                    page.path,
                    missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ")
                ),
                "declare the rectangle the map sends when it moves, with defaults: `page \"/places\" (south decimal(6) = null, west decimal(6) = null, north decimal(6) = null, east decimal(6) = null) load places = places_on_map(south => :south, west => :west, north => :north, east => :east) ...`, read by a view `where inside(p.lat, p.lon, :south, :west, :north, :east)`; or remove `search` to show a fixed list",
            ));
        }
    }
}

/// JavaScript de chaque page (tranche 2 ; 10 décembre 2026 : bibliothèques
/// embarquées et modules client) : `lingot-live` si un gabarit porte une
/// zone, les modules des composants employés, le chargeur et les modules de
/// l'application. Au-delà de `max_js_bytes` ou de `max_js_gzip_bytes`
/// (`[ui]`, ou `[client]` sans `[ui]`) : E0521. Retient la page la plus
/// lourde, et rend le poids de chaque page qui charge du JavaScript.
pub fn page_scripts(
    pages: &[&PageDecl],
    templates: &HashMap<String, (Template, u32)>,
    files: &[String],
    config: &Config,
    mut sheet: Option<&mut Stylesheet>,
    client: Option<&ClientAssets>,
    errs: &mut Vec<Diagnostic>,
) -> Vec<PageJs> {
    // Un seul budget par page : celui de `[ui]`, ou de `[client]` sans `[ui]`.
    let (section, max_js_bytes, max_js_gzip_bytes) = match (&config.ui, &config.client) {
        (Some(ui), _) => ("ui", ui.max_js_bytes, ui.max_js_gzip_bytes),
        (None, Some(c)) => (
            "client",
            c.max_js_bytes.unwrap_or(crate::ir::UI_MAX_JS_BYTES),
            c.max_js_gzip_bytes.unwrap_or(crate::ir::UI_MAX_JS_GZIP_BYTES),
        ),
        (None, None) => ("client", crate::ir::UI_MAX_JS_BYTES, crate::ir::UI_MAX_JS_GZIP_BYTES),
    };
    struct Budget {
        max_js_bytes: usize,
        max_js_gzip_bytes: usize,
    }
    let cfg = Budget {
        max_js_bytes,
        max_js_gzip_bytes,
    };
    let no_scripts: Vec<Script> = Vec::new();
    let ui_scripts: &[Script] = sheet.as_ref().map_or(&no_scripts, |s| &s.scripts);
    let ui_scripts: Vec<Script> = ui_scripts.to_vec();
    let mut out: Vec<PageJs> = Vec::new();
    let live = lingot_ui::scripts::LIVE.as_bytes();
    let live_gz = lingot_ui::gzip::gzip(live).len();
    let upload_gz = lingot_ui::gzip::gzip(lingot_ui::scripts::UPLOAD.as_bytes()).len();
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
        let mut libraries: Vec<String> = Vec::new();
        for s in &ui_scripts {
            let used = ts
                .iter()
                .any(|(t, _)| t.ui.iter().any(|u| u.classes.contains(&s.class.as_str())));
            if used {
                raw += s.js.len();
                gz += s.gzip.len();
                names.push(&s.name);
                if lingot_ui::scripts::LIBRARIES.iter().any(|l| l.name == s.name) {
                    libraries.push(s.name.clone());
                }
            }
        }
        // Modules client : le chargeur, puis chaque module dont la page
        // porte l'hôte.
        let mut modules: Vec<String> = Vec::new();
        if let Some(client) = client {
            for m in &client.modules {
                if ts.iter().any(|(t, _)| t.modules.iter().any(|u| u.name == m.name)) {
                    if modules.is_empty() {
                        raw += client.loader.js.len();
                        gz += client.loader.gzip.len();
                        names.push("client");
                    }
                    raw += m.js.len();
                    gz += m.gzip.len();
                    names.push(&m.name);
                    modules.push(m.name.clone());
                }
            }
        }
        // Envoi direct au seau (refonte du stockage) : le module `upload`
        // part sur les pages qui portent un formulaire à fichier.
        if config.storage.s3.is_some()
            && ts
                .iter()
                .any(|(t, _)| t.forms.iter().any(|f| f.fields.iter().any(|x| x.file)))
        {
            raw += lingot_ui::scripts::UPLOAD.len();
            gz += upload_gz;
            names.push("lingot-upload");
        }
        if raw > cfg.max_js_bytes || gz > cfg.max_js_gzip_bytes {
            // Rapport n° 60, m3 : les deux budgets jugés ensemble, et les
            // deux lignes à écrire dans la correction (un seul aller-retour).
            let (raw_over, gz_over) = (raw > cfg.max_js_bytes, gz > cfg.max_js_gzip_bytes);
            let mut lines: Vec<String> = Vec::new();
            if raw_over {
                lines.push(format!("`[{section}] max_js_bytes` to {}", budget_above(raw)));
            }
            if gz_over {
                lines.push(format!("`[{section}] max_js_gzip_bytes` to {}", budget_above(gz)));
            }
            let (what, size, max) = if raw_over {
                ("", raw, cfg.max_js_bytes)
            } else {
                (" compressed", gz, cfg.max_js_gzip_bytes)
            };
            let also = if raw_over && gz_over {
                format!(
                    ", and {gz} bytes compressed, over the budget of {} bytes",
                    cfg.max_js_gzip_bytes
                )
            } else {
                String::new()
            };
            errs.push(Diagnostic::new(
                "E0521",
                &files.get(page.span.file as usize).cloned().unwrap_or_default(),
                page.span,
                format!(
                    "page \"{}\" loads {size} bytes{what} of JavaScript ({}), over the budget of {max} bytes{also}",
                    page.path,
                    names.join(", ")
                ),
                format!(
                    "use fewer components that need a module on this page, or raise {} if the page needs them",
                    lines.join(" and ")
                ),
            ));
        }
        if raw > 0 && heaviest.as_ref().is_none_or(|h| raw > h.1) {
            heaviest = Some((page.path.clone(), raw, gz));
        }
        if raw > 0 {
            out.push(PageJs {
                page: page.path.clone(),
                bytes: raw,
                gzip_bytes: gz,
                names: names.iter().map(|n| n.to_string()).collect(),
                modules,
                libraries,
            });
        }
    }
    if let Some(sheet) = sheet.as_mut() {
        sheet.heaviest_page_js = heaviest;
    }
    out
}

/// Un plafond à écrire pour un poids mesuré : un dixième de marge, arrondi
/// au millier au-dessus (155 417 → 171 000).
fn budget_above(size: usize) -> usize {
    (size + size / 10).div_ceil(1000) * 1000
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
                "write `<head><meta charset=\"utf-8\"><title>...</title></head>` in the layout: Lingot links the stylesheet before `</head>`, and writes `<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">` there unless the layout has its own",
            );
        }
        // Rapport n° 53, m2 : le `{{#head}}` d'une page remplace celui de
        // la mise en page, titre compris ; le titre est alors le sien, dans
        // chaque version par langue (`seo.title` d'un gabarit joint est
        // vrai si chaque version en a un).
        let own = templates.get(&page.render.0);
        let replaces_head = own.is_some_and(|(t, _)| t.nodes.iter().any(|n| matches!(n, TNode::Head { .. })));
        if replaces_head && !own.is_some_and(|(t, _)| t.seo.title) {
            fault(
                "has a `{{#head}}` without `<title>`",
                "the `{{#head}}` of a page replaces the one of the layout, its `<title>` included: write `<title>...</title>` in the `{{#head}}` of the page, and in each of its versions per language (`docs.fr.html`, `docs.en.html`): it is the name of the page in search results and tabs",
            );
        } else if !replaces_head && !ts.iter().any(|(t, _)| t.seo.title) {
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

/// Cibles des boutons, jugées sur la page entière (rapport n° 47, M8) :
/// `commandfor` et `popovertarget` nomment un `id` littéral de la page
/// (gabarit, mise en page, inclusions), d'un élément qui accepte la
/// commande : `show-modal`, `close` et `request-close` un `<dialog>`, les
/// commandes `*-popover` et `popovertarget` un `popover` (menu, panneau,
/// élément qui porte `popover`), jamais un dialogue modal. Une
/// notification `sticky` a son bouton `command="close"` (M9). E0501, E0517.
pub fn targets(
    pages: &[&PageDecl],
    templates: &HashMap<String, (Template, u32)>,
    files: &[String],
    errs: &mut Vec<Diagnostic>,
) {
    let file_of = |f: u32| files.get(f as usize).cloned().unwrap_or_default();
    let mut said: BTreeSet<(u32, u32, u32)> = BTreeSet::new();
    for page in pages {
        let ts = page_templates(page, templates);
        if ts.is_empty() || ts.iter().any(|(t, _)| t.broken) {
            continue;
        }
        let ids: Vec<&lingot_syntax::template::IdUse> = ts.iter().flat_map(|(t, _)| t.ids.iter()).collect();
        for (t, f) in &ts {
            for target in &t.targets {
                let what = match target.command {
                    Some(c) => format!("`command=\"{c}\" commandfor=\"{}\"`", lingot_ui::shown(&target.id)),
                    None => format!("`popovertarget=\"{}\"`", lingot_ui::shown(&target.id)),
                };
                let found = ids.iter().find(|i| i.id == target.id);
                let fault = match (found, target.command) {
                    (None, _) => Some((
                        format!("{what} names no element of page \"{}\"", page.path),
                        format!(
                            "give the element it opens this literal `id`, in the page, its layout or a partial they include: `<dialog ui=\"dialog\" id=\"{0}\">` or `<div ui=\"menu\" id=\"{0}\">`",
                            lingot_ui::shown(&target.id)
                        ),
                    )),
                    (Some(i), Some("show-modal")) if i.element != "dialog" || i.component == Some("toast") => Some((
                        format!("{what} targets a `<{}>`, not a modal `<dialog>`", i.element),
                        "`show-modal` opens a `<dialog ui=\"dialog\">` or `ui=\"drawer\"`; a menu or a panel opens with `popovertarget=\"...\"`".to_string(),
                    )),
                    (Some(i), Some("close" | "request-close")) if i.element != "dialog" => Some((
                        format!("{what} targets a `<{}>`, not a `<dialog>`", i.element),
                        "`close` closes a `<dialog>`; a menu or a panel closes with Escape, a click elsewhere, or `command=\"hide-popover\"`".to_string(),
                    )),
                    (Some(i), Some(_) | None)
                        if !matches!(target.command, Some("show-modal" | "close" | "request-close"))
                            && (!i.popover || matches!(i.component, Some("dialog" | "drawer"))) =>
                    {
                        Some((
                            format!("{what} targets a `<{}>` that is not a menu or a popover", i.element),
                            if matches!(i.component, Some("dialog" | "drawer")) {
                                "a dialog opens modal: `<button commandfor=\"...\" command=\"show-modal\">`, and closes with `command=\"close\"`".to_string()
                            } else {
                                "open a `ui=\"menu\"` or `ui=\"popover\"` this way (Lingot makes it a popover); a `<dialog>` opens with `command=\"show-modal\"`".to_string()
                            },
                        ))
                    }
                    _ => None,
                };
                if let Some((msg, fix)) = fault
                    && said.insert((*f, target.span.line, target.span.col))
                {
                    errs.push(Diagnostic::new("E0501", &file_of(*f), target.span, msg, fix));
                }
            }
            for i in t.ids.iter().filter(|i| i.sticky) {
                let closed = ts.iter().any(|(u, _)| {
                    u.targets
                        .iter()
                        .any(|x| x.id == i.id && matches!(x.command, Some("close" | "request-close")))
                });
                if !closed && said.insert((*f, i.span.line, i.span.col)) {
                    errs.push(Diagnostic::new(
                        "E0517",
                        &file_of(*f),
                        i.span,
                        format!("the `sticky` toast `{}` has no close button", lingot_ui::shown(&i.id)),
                        format!(
                            "put a button inside it that closes it: `<button ui=\"button text\" commandfor=\"{}\" command=\"close\">Close</button>`; a toast that stays must let people dismiss it",
                            lingot_ui::shown(&i.id)
                        ),
                    ));
                }
            }
        }
    }
}

/// Styles en ligne dans une application `[ui]` (rapport n° 47, B9) : la
/// politique des pages (`default-src 'self'`) les ignore ; l'agent croirait
/// son style appliqué. E0501.
pub fn inline_styles(templates: &HashMap<String, (Template, u32)>, files: &[String], errs: &mut Vec<Diagnostic>) {
    let mut names: Vec<&String> = templates.keys().collect();
    names.sort();
    for name in names {
        let (t, f) = &templates[name];
        if let Some(sp) = t.styles.first() {
            errs.push(Diagnostic::new(
                "E0501",
                files.get(*f as usize).map_or("", |s| s.as_str()),
                *sp,
                "inline style in a `[ui]` application: the page policy (`default-src 'self'`) ignores it",
                "style with Tailwind classes (`class=\"mt-4 text-red-600\"`) or a component (`ui=\"...\"`); remove `style=\"...\"` and `<style>`",
            ));
        }
    }
}

/// Une liste filtrée, un calendrier ou un `<form ui="form">` qu'une
/// inclusion écrite dans une zone `lingot-live` apporte, à toute profondeur
/// (rapport n° 47, M4 ; rapport n° 54, m2) : refusés comme dans la zone
/// elle-même.
pub fn filters_in_live_zones(
    pages: &[&PageDecl],
    templates: &HashMap<String, (Template, u32)>,
    files: &[String],
    errs: &mut Vec<Diagnostic>,
) {
    let mut said: BTreeSet<(u32, u32, u32)> = BTreeSet::new();
    for page in pages {
        let mut todo: Vec<String> = vec![page.render.0.clone()];
        if let Some((l, _)) = &page.layout {
            todo.push(l.clone());
        }
        let mut seen: BTreeSet<String> = BTreeSet::new();
        while let Some(name) = todo.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            let Some((t, f)) = templates.get(&name) else { continue };
            includes(&t.nodes, &mut todo);
            let mut zoned = Vec::new();
            zone_includes(&t.nodes, &t.live_includes, &mut zoned);
            for (inc, at) in zoned {
                let file = if inc == "content" {
                    page.render.0.clone()
                } else {
                    format!("_{inc}.html")
                };
                let mut inner = vec![file];
                let mut met: BTreeSet<String> = BTreeSet::new();
                while let Some(n) = inner.pop() {
                    if !met.insert(n.clone()) {
                        continue;
                    }
                    let Some((u, _)) = templates.get(&n) else { continue };
                    // Rapport n° 57, m5 : un champ Markdown est nommé comme tel
                    // (il est aussi dans un formulaire).
                    let fault = if !u.markdown_fields.is_empty() {
                        Some((
                            format!("`{n}` holds a Markdown field and is included inside a `lingot-live` zone"),
                            "a live zone is rewritten when its data changes, and the text being written would be lost: include the form outside the zone, or remove `markdown`",
                        ))
                    } else if u.forms.iter().any(|x| x.enhanced && x.typed) {
                        Some((
                            format!(
                                "`{n}` holds a `ui=\"form\"` and is included inside a `lingot-live` zone, with a field to fill"
                            ),
                            "a live zone is rewritten when its data changes, and the text being typed would be lost: include the form outside the zone; the zones of the page are refreshed after each sending anyway. Only a form of hidden fields and buttons (a like, a delete) stays in a zone",
                        ))
                    } else if !u.filters.is_empty() {
                        Some((
                            format!(
                                "`{n}` holds a filtered list or a calendar and is included inside a `lingot-live` zone"
                            ),
                            "a live zone is rewritten when its data changes, and the choice in progress would be lost: include the form outside the zone, or remove `filter` (`calendar`)",
                        ))
                    } else {
                        None
                    };
                    if let Some((msg, fix)) = fault
                        && said.insert((*f, at.line, at.col))
                    {
                        errs.push(Diagnostic::new(
                            "E0517",
                            files.get(*f as usize).map_or("", |s| s.as_str()),
                            at,
                            msg,
                            fix,
                        ));
                    }
                    includes(&u.nodes, &mut inner);
                }
            }
        }
    }
}

/// Rapport n° 57, M2 : un `{{markdown}}` qu'une inclusion apporte là où un
/// bloc ne peut pas aller (`<p>{{> part}}</p>`, ou le `{{> content}}` d'une
/// mise en page écrit dans un `<p>`), à toute profondeur : refusé comme
/// s'il y était écrit (E0120). Sans cela, le navigateur fermerait le `<p>`
/// ou sortirait les blocs d'un `<table>`.
pub fn markdown_in_text_includes(
    pages: &[&PageDecl],
    templates: &HashMap<String, (Template, u32)>,
    files: &[String],
    errs: &mut Vec<Diagnostic>,
) {
    let mut said: BTreeSet<(u32, u32, u32)> = BTreeSet::new();
    for page in pages {
        let mut todo: Vec<String> = vec![page.render.0.clone()];
        if let Some((l, _)) = &page.layout {
            todo.push(l.clone());
        }
        let mut seen: BTreeSet<String> = BTreeSet::new();
        while let Some(name) = todo.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            let Some((t, f)) = templates.get(&name) else { continue };
            includes(&t.nodes, &mut todo);
            let mut placed = Vec::new();
            let spans: Vec<Span> = t.text_includes.iter().map(|x| x.0).collect();
            zone_includes(&t.nodes, &spans, &mut placed);
            for (inc, at) in placed {
                let what = t.text_includes.iter().find(|x| x.0 == at).map_or("", |x| x.1.as_str());
                let file = if inc == "content" {
                    page.render.0.clone()
                } else {
                    format!("_{inc}.html")
                };
                let mut inner = vec![file];
                let mut met: BTreeSet<String> = BTreeSet::new();
                let mut holder = None;
                while let Some(n) = inner.pop() {
                    if !met.insert(n.clone()) {
                        continue;
                    }
                    let Some((u, _)) = templates.get(&n) else { continue };
                    if !u.markdown.is_empty() {
                        holder = Some(n);
                        break;
                    }
                    includes(&u.nodes, &mut inner);
                }
                let Some(holder) = holder else { continue };
                if !said.insert((*f, at.line, at.col)) {
                    continue;
                }
                let fix = if inc == "content" {
                    "the Markdown renders paragraphs, lists and headings: in the layout, write `{{> content}}` where a `<div>` goes, `<main>{{> content}}</main>`".to_string()
                } else {
                    format!(
                        "the Markdown renders paragraphs, lists and headings: write `{{{{> {inc}}}}}` where a `<div>` goes, `<article>{{{{> {inc}}}}}</article>`, or move the `{{{{markdown}}}}` of `{holder}` out of the inclusion"
                    )
                };
                errs.push(Diagnostic::new(
                    "E0120",
                    files.get(*f as usize).map_or("", |s| s.as_str()),
                    at,
                    format!("`{{{{> {inc}}}}}` inside {what} brings the `{{{{markdown}}}}` of `{holder}`"),
                    fix,
                ));
            }
        }
    }
}

/// Inclusions écrites dans une zone (`live_includes`), avec leur position.
fn zone_includes(nodes: &[TNode], zone: &[Span], out: &mut Vec<(String, Span)>) {
    for n in nodes {
        match n {
            TNode::Include { name, span, .. } if zone.contains(span) => out.push((name.clone(), *span)),
            TNode::If { then, els, .. } => {
                zone_includes(then, zone, out);
                zone_includes(els, zone, out);
            }
            TNode::Each { body, els, .. } => {
                zone_includes(body, zone, out);
                zone_includes(els, zone, out);
            }
            _ => {}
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

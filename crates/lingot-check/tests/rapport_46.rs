//! Rapport du testeur n° 46 (8 décembre 2026) : composants d'interface,
//! tranche 1. Un essai par défaut corrigé côté vérificateur.

use lingot_check::{SourceSet, check};
use lingot_syntax::Diagnostic;

const TOML: &str =
    "name = \"notes\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/n.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
table notes (id id primary key, title text not null);
view all_notes() as select n.id, n.title from notes n order by n.id limit 50 scan (notes);
policy all_notes: public;
action add_note(title text) as begin
  check length(:title) between 1 and 80 else 'title_length';
  insert into notes (title) values (:title);
end;
policy add_note: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () load notes = all_notes() render \"home.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Notes</title></head><body>{{> content}}</body></html>";
const LOGIN: &str = "<h1>Sign in</h1><form lingot-action=\"auth_login\"><label ui=\"label\">Email <input ui=\"input\" type=\"email\" name=\"email\"></label><label ui=\"label\">Password <input ui=\"input\" type=\"password\" name=\"password\"></label><button ui=\"button\">Go</button></form>";
const HOME: &str = "<h1>Notes</h1><form lingot-action=\"add_note\"><label ui=\"label\">Title <input ui=\"input\" name=\"title\"></label><small ui=\"error\">1 to 80 characters.</small><button ui=\"button\">Add</button></form>";

fn errors(toml: &str, base: &str, home: &str) -> Vec<Diagnostic> {
    let res = check(&SourceSet {
        toml: Some(toml.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![
            ("base.html".into(), base.into()),
            ("home.html".into(), home.into()),
            ("login.html".into(), LOGIN.into()),
        ],
        ..Default::default()
    });
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "error without fix: {e:?}");
    }
    res.errors
}

fn find<'a>(errs: &'a [Diagnostic], code: &str, says: &str) -> &'a Diagnostic {
    errs.iter()
        .find(|e| e.code == code && e.message.contains(says))
        .unwrap_or_else(|| panic!("no {code} saying {says:?} in {errs:#?}"))
}

/// M1 : une classe inconnue démesurée se juge vite, et le message la coupe.
#[test]
fn m1_a_huge_unknown_class_is_judged_fast_and_clipped() {
    let classes: Vec<String> = (0..40).map(|i| format!("{}{i}", "q".repeat(4000))).collect();
    let paras: Vec<String> = classes.iter().map(|c| format!("<p class=\"{c}\">x</p>\n")).collect();
    let home = format!("<h1>Notes</h1>{}", paras.concat());
    let started = std::time::Instant::now();
    let errs = errors(TOML, BASE, &home);
    let took = started.elapsed();
    assert_eq!(errs.iter().filter(|e| e.code == "E0519").count(), 40);
    assert!(took.as_secs_f64() < 2.0, "{took:?}");
    for e in &errs {
        assert!(e.message.chars().count() < 200, "{}", e.message);
    }
    // Une faute de frappe garde son voisin.
    let errs = errors(TOML, BASE, "<h1 class=\"bg-indgo-500\">Notes</h1>");
    assert!(
        find(&errs, "E0519", "bg-indgo-500")
            .fix
            .starts_with("did you mean `bg-indigo-500`?")
    );
}

/// M4 : un `<h1>` sous condition ne suffit pas ; un `<title>` hors de
/// `<head>` non plus.
#[test]
fn m4_seo_needs_unconditional_title_and_h1() {
    let errs = errors(TOML, BASE, "{{#if request.error}}<h1>Notes</h1>{{/if}}<p>x</p>");
    find(&errs, "E0520", "has no `<h1>`");
    let base = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"></head><body><title>Notes</title>{{> content}}</body></html>";
    let errs = errors(TOML, base, HOME);
    find(&errs, "E0520", "has no `<title>`");
    let base = "<!doctype html><html lang=\"\"><head><title>Notes</title></head><body>{{> content}}</body></html>";
    let errs = errors(TOML, base, HOME);
    find(&errs, "E0520", "has no `<html lang=");
}

/// M7 : la feuille de tous les composants, avec toutes leurs options, tient
/// dans le budget par défaut, avec de la marge pour les utilitaires.
#[test]
fn m7_every_component_fits_the_default_budget() {
    let mut u = lingot_ui::sheet::Usage::default();
    for c in lingot_ui::components::COMPONENTS {
        u.components.insert(c.name.to_string());
        u.classes.extend(c.base.iter().map(|s| s.to_string()));
        for (_, opts) in c.groups {
            u.classes.extend(opts.iter().map(|o| o.1.to_string()));
        }
    }
    for extra in ["ui-invalid", "ui-avatar-letter", "ui-avatar-image", "ui-message-info"] {
        u.classes.insert(extra.into());
    }
    let cfg = lingot_ui::sheet::Config {
        theme: "aura".into(),
        primary: "indigo".into(),
        mode: lingot_ui::theme::Mode::Auto,
    };
    let sheet = lingot_ui::sheet::build(&cfg, &u).unwrap();
    let gz = lingot_ui::gzip::gzip(sheet.css.as_bytes());
    let (raw, zipped) = (sheet.css.len(), gz.len());
    // Un tiers du plafond restait aux utilitaires ; un sixième depuis la
    // tranche 5 (10 décembre 2026, changement délibéré consigné dans
    // `docs/08-decisions.md`) : vingt composants de plus, 2,7 Ko compressés,
    // et aucune page n'emploie tous les composants à la fois.
    assert!(raw * 6 <= lingot_check::ir::UI_MAX_CSS_BYTES * 5, "{raw} B");
    assert!(
        zipped * 6 <= lingot_check::ir::UI_MAX_CSS_GZIP_BYTES * 5,
        "{zipped} B gzip"
    );
}

/// B9 : clés et sections en double refusées, clé voisine proposée.
#[test]
fn b9_duplicate_keys_and_sections_are_refused() {
    let errs = errors(&format!("{TOML}primary = \"red\"\n"), BASE, HOME);
    let e = find(&errs, "E0130", "key `primary` is written twice in `[ui]`");
    assert_eq!(e.line, 8);
    let errs = errors(&format!("{TOML}[ui]\ndark = \"auto\"\n"), BASE, HOME);
    find(&errs, "E0130", "section `[ui]` appears twice");
    let errs = errors(&TOML.replace("primary", "primay"), BASE, HOME);
    let e = find(&errs, "E0130", "unknown key `ui.primay`");
    assert!(e.fix.starts_with("did you mean `primary`?"), "{}", e.fix);
    let errs = errors(&TOML.replace("[data]\npath", "[data]\npth"), BASE, HOME);
    let e = find(&errs, "E0130", "unknown key `data.pth`");
    assert!(e.fix.starts_with("did you mean `path`?"), "{}", e.fix);
}

/// B9 : « 1 component », pas « 1 components ».
#[test]
fn b9_the_budget_message_counts_in_english() {
    let errs = errors(&format!("{TOML}max_css_bytes = 1000\n"), BASE, "<h1>Notes</h1>");
    let e = find(&errs, "E0521", "over the budget");
    assert!(e.fix.contains("components, 0 utility classes now)"), "{}", e.fix);
    let errs = errors(
        &format!("{TOML}max_css_bytes = 1000\n"),
        BASE,
        "<h1 class=\"p-4\">Notes</h1>",
    );
    let e = find(&errs, "E0521", "over the budget");
    assert!(e.fix.contains("1 utility class now"), "{}", e.fix);
}

/// B3 : le lien de la feuille va avant le vrai `</head>`, pas dans le texte
/// du titre.
#[test]
fn b3_the_link_is_not_put_inside_the_title() {
    let base = "<!doctype html><html lang=\"en\"><head><title>M</head></title></head><body>{{> content}}</body></html>";
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![
            ("base.html".into(), base.into()),
            ("home.html".into(), HOME.into()),
            ("login.html".into(), LOGIN.into()),
        ],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    let program = res.program.expect("a program");
    let page = &program.pages[0];
    let text: String = page
        .template
        .iter()
        .filter_map(|op| match op {
            lingot_check::ir::Op::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        text.contains("<title>M</head></title><link rel=\"stylesheet\""),
        "{text}"
    );
}

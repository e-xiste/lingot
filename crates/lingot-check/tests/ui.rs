//! Composants d'interface (8 décembre 2026) : section `[ui]`, attribut
//! `ui="..."`, classes Tailwind, feuille de style, budgets (E0521) et règles
//! de référencement (E0520). Sans `[ui]`, une application ne change pas.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"notes\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/n.redb\"\n";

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

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Notes</title></head><body class=\"bg-surface-50 p-4\">{{> content}}</body></html>";
const LOGIN: &str = "<h1>Sign in</h1><form lingot-action=\"auth_login\"><label ui=\"label\">Email <input ui=\"input\" type=\"email\" name=\"email\"></label><label ui=\"label\">Password <input ui=\"input\" type=\"password\" name=\"password\"></label><button ui=\"button\">Go</button></form>";
const HOME: &str = "<h1 class=\"text-2xl font-bold\">Notes</h1>{{#each notes.rows as n}}<div ui=\"card\">{{n.title}}</div>{{/each}}<form lingot-action=\"add_note\"><label ui=\"label\">Title <input ui=\"input\" name=\"title\"></label><small ui=\"error\">1 to 80 characters.</small><button ui=\"button outlined\">Add</button></form>";

struct App {
    toml: String,
    base: String,
    login: String,
    home: String,
}

impl App {
    fn new() -> App {
        App {
            toml: format!("{TOML}[ui]\nprimary = \"indigo\"\n"),
            base: BASE.into(),
            login: LOGIN.into(),
            home: HOME.into(),
        }
    }

    fn source(&self) -> SourceSet {
        SourceSet {
            toml: Some(self.toml.clone()),
            files: vec![("app.lingot".into(), SOURCE.into())],
            templates: vec![
                ("base.html".into(), self.base.clone()),
                ("home.html".into(), self.home.clone()),
                ("login.html".into(), self.login.clone()),
            ],
            ..Default::default()
        }
    }

    fn errors(&self) -> Vec<lingot_syntax::Diagnostic> {
        let res = check(&self.source());
        for e in &res.errors {
            assert!(!e.fix.is_empty(), "error without fix: {e:?}");
            assert!(e.line > 0 && e.column > 0 && !e.file.is_empty(), "{e:?}");
        }
        res.errors
    }
}

fn has(app: &App, code: &str, says: &str) -> lingot_syntax::Diagnostic {
    let errs = app.errors();
    errs.iter()
        .find(|e| e.code == code && e.message.contains(says))
        .cloned()
        .unwrap_or_else(|| panic!("no {code} saying `{says}` in {errs:#?}"))
}

#[test]
fn an_app_with_ui_gets_its_stylesheet_linked() {
    let res = check(&App::new().source());
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let sheet = p.stylesheet.expect("a stylesheet");
    assert!(sheet.path.starts_with("/_lingot/ui/") && sheet.path.ends_with(".css"));
    let css = String::from_utf8(sheet.css.clone()).unwrap();
    for used in [
        ".ui-button",
        ".ui-inputtext",
        ".ui-card",
        ".ui-invalid",
        ".text-2xl",
        ".bg-surface-50",
        ".p-4",
    ] {
        assert!(css.contains(used), "{used} missing");
    }
    // Seules les classes servies entrent dans la feuille.
    assert!(!css.contains(".ui-tag"));
    assert!(!css.contains(".text-3xl"));
    assert!(sheet.gzip.len() < sheet.css.len());
    assert_eq!(&sheet.gzip[..2], &[0x1f, 0x8b]);
}

#[test]
fn without_ui_nothing_changes_but_components_are_refused() {
    let mut app = App::new();
    app.toml = TOML.into();
    // Classes libres et pages sans `<h1>` : admises hors `[ui]`.
    app.home = "<p class=\"anything {{x}}\">x</p>".into();
    app.login = "<form lingot-action=\"auth_login\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>Go</button></form>".into();
    let res = check(&app.source());
    assert!(
        res.errors.iter().all(|e| e.code != "E0519" && e.code != "E0520"),
        "{:#?}",
        res.errors
    );
    app.home = "<h1>x</h1><button ui=\"button\">x</button>".into();
    has(&app, "E0517", "need the `[ui]` section");
}

#[test]
fn ui_config_values_are_checked() {
    let mut app = App::new();
    app.toml = format!("{TOML}[ui]\nprimary = \"indgo\"\n");
    let e = has(&app, "E0130", "`indgo` is not a known color palette");
    assert!(e.fix.starts_with("did you mean `indigo`?"), "{}", e.fix);
    app.toml = format!("{TOML}[ui]\ndark = \"night\"\n");
    has(&app, "E0130", "`night` is not a known color scheme");
    // Tranche 4 (9 décembre 2026), changement délibéré : `lara` est
    // désormais un thème ; le refus se vérifie sur un nom voisin.
    app.toml = format!("{TOML}[ui]\ntheme = \"lora\"\n");
    let e = has(&app, "E0130", "`lora` is not a known theme");
    assert!(e.fix.starts_with("did you mean `lara`?"), "{}", e.fix);
    for theme in ["aura", "lara", "material", "nora"] {
        app.toml = format!("{TOML}[ui]\ntheme = \"{theme}\"\n");
        assert!(!app.errors().iter().any(|e| e.code == "E0130"), "{theme}");
    }
    app.toml = format!("{TOML}[ui]\nmax_css_bytes = 12\n");
    has(&app, "E0130", "`max_css_bytes` must be a number of bytes");
    app.toml = format!("{TOML}[ui]\ncolor = \"red\"\n");
    assert!(app.errors().iter().any(|e| e.code == "E0130"));
}

#[test]
fn classes_outside_the_subset_are_refused() {
    let mut app = App::new();
    app.home = HOME.replace("text-2xl font-bold", "text-2xl font-blod");
    let e = has(&app, "E0519", "font-blod");
    assert!(e.fix.contains("font-bold"), "{}", e.fix);
    app.home = HOME.replace("text-2xl font-bold", "text-2xl {{x}}");
    has(&app, "E0519", "interpolation");
    app.home = HOME.replace("text-2xl font-bold", "ui-button");
    has(&app, "E0519", "reserved for components");
}

#[test]
fn dark_variants_need_the_auto_mode() {
    let mut app = App::new();
    app.base = BASE.replace("bg-surface-50", "bg-surface-50 dark:bg-surface-950");
    assert!(app.errors().is_empty());
    app.toml = format!("{TOML}[ui]\ndark = \"light\"\n");
    has(&app, "E0519", "dark:");
}

#[test]
fn pages_follow_the_seo_rules() {
    let mut app = App::new();
    app.login = LOGIN.replace("<h1>Sign in</h1>", "");
    has(&app, "E0520", "page \"/login\" has no `<h1>`");
    let mut app = App::new();
    app.base = BASE.replace("<title>Notes</title>", "");
    has(&app, "E0520", "has no `<title>`");
    let mut app = App::new();
    app.base = BASE.replace(" lang=\"en\"", "");
    has(&app, "E0520", "has no `<html lang=");
    let mut app = App::new();
    app.home = format!("{HOME}<img src=\"/a.png\" alt=\"\">");
    let e = has(&app, "E0520", "`<img>` has no `width`, `height`");
    assert_eq!(e.file, "templates/home.html");
}

#[test]
fn the_stylesheet_budget_is_an_error() {
    let mut app = App::new();
    app.toml = format!("{TOML}[ui]\nmax_css_bytes = 1000\n");
    let e = has(&app, "E0521", "over the budget of 1000 bytes");
    assert!(e.fix.contains("max_css_bytes"));
    app.toml = format!("{TOML}[ui]\nmax_css_gzip_bytes = 1000\n");
    has(&app, "E0521", "compressed, over the budget of 1000 bytes");
}

#[test]
fn a_field_must_be_labelled() {
    let mut app = App::new();
    app.home = HOME.replace(
        "<label ui=\"label\">Title <input ui=\"input\" name=\"title\"></label>",
        "<input ui=\"input\" name=\"title\">",
    );
    has(&app, "E0518", "form field has no label");
}

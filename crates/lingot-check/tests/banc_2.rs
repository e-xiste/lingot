//! Banc n° 2 (11 décembre 2026) : les frictions qu'un second agent neuf a
//! relevées en récrivant le réseau social.
//!
//! - Une classe de l'application est admise quand une feuille de
//!   `static/*.css` la déclare ; une faute de frappe reste E0519, la classe
//!   voisine proposée.
//! - Un bouton d'action `ui="form"` (champs cachés et boutons) est admis
//!   dans une zone `lingot-live`, aussi par une inclusion.
//! - `lingot check` rappelle en une note la vue qui lit une table sans le
//!   prédicat des autres.

use lingot_check::{SourceSet, check};

const TOML: &str =
    "name = \"b2\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/b.redb\"\n[ui]\ntheme = \"aura\"\n";

const SOURCE: &str = "
table picks (id id primary key, name text not null, liked bool not null default false);
view picks() as select p.id, p.name, p.liked from picks p order by p.id limit 20 scan (picks);
policy picks: public;
action like(id id) as begin update picks set liked = true where id = :id; end;
policy like: public unscoped (picks);
action rename(id id, name text) as begin update picks set name = :name where id = :id; end;
policy rename: public unscoped (picks);
page \"/login\" () load picks = picks() render \"x.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><title>t</title><link rel=\"stylesheet\" href=\"/static/app.css\"></head><body><h1>t</h1>{{> content}}</body></html>";

fn app(page: &str, parts: &[(&str, &str)], css: &[(&str, &str)]) -> SourceSet {
    let mut templates = vec![
        ("base.html".to_string(), BASE.to_string()),
        ("x.html".to_string(), page.to_string()),
    ];
    templates.extend(parts.iter().map(|(n, t)| (n.to_string(), t.to_string())));
    SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates,
        statics: css
            .iter()
            .map(|(n, t)| (n.to_string(), t.as_bytes().to_vec()))
            .collect(),
        ..Default::default()
    }
}

fn ok(src: &SourceSet) {
    let r = check(src);
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
}

fn refused(src: &SourceSet, code: &str, msg: &str) -> String {
    let r = check(src);
    let e = r
        .errors
        .iter()
        .find(|e| e.code == code && e.message.contains(msg))
        .unwrap_or_else(|| panic!("no {code} `{msg}`: {:#?}", r.errors));
    assert!(!e.fix.is_empty());
    e.fix.clone()
}

const CSS: &str = "/* .ghost { } */
.chart, figure.bar-posts:hover > .axis { fill: currentColor; background: url(\"/static/a.dotted\"); }
@media (min-width: 40.5rem) { .wide_only { width: 1.5rem; } }
.a1::after { content: \".quoted { }\"; }
.ui-mine { color: red; }
";

#[test]
fn a_class_declared_by_a_stylesheet_of_the_application_is_accepted() {
    let css = [("app.css", CSS)];
    ok(&app(
        "<figure class=\"chart mt-4\"><span class=\"bar-posts axis wide_only a1\">x</span></figure>",
        &[],
        &css,
    ));
    // Ce qu'une feuille ne déclare pas : un commentaire, une valeur, une
    // chaîne, un nombre.
    for class in ["ghost", "dotted", "quoted", "5rem"] {
        let page = format!("<p class=\"{class}\">x</p>");
        refused(&app(&page, &[], &css), "E0519", class);
    }
    // Une feuille d'un autre type ne déclare rien.
    refused(
        &app("<p class=\"chart\">x</p>", &[], &[("notes.txt", ".chart { }")]),
        "E0519",
        "chart",
    );
    // `ui-*` reste aux composants, même déclarée.
    refused(
        &app("<p class=\"ui-mine\">x</p>", &[], &css),
        "E0519",
        "class `ui-mine` is reserved for components",
    );
    // Une variante ne s'applique qu'aux utilitaires.
    refused(&app("<p class=\"md:chart\">x</p>", &[], &css), "E0519", "md:chart");
}

#[test]
fn a_misspelt_class_names_its_neighbour_and_an_unknown_one_says_where_to_declare_it() {
    let css = [("app.css", CSS)];
    let fix = refused(&app("<p class=\"chatr\">x</p>", &[], &css), "E0519", "chatr");
    assert!(fix.contains("declares `.chart`, write `chart`"), "{fix}");
    let fix = refused(&app("<p class=\"sparkline\">x</p>", &[], &css), "E0519", "sparkline");
    assert!(
        fix.contains("write `.sparkline { ... }` in `static/app.css`") && fix.contains("class=\"sparkline\""),
        "{fix}"
    );
    // Une feuille sans classe : la même voie.
    let plain = [("app.css", "figure svg { width: 100%; }")];
    let fix = refused(&app("<p class=\"sparkline\">x</p>", &[], &plain), "E0519", "sparkline");
    assert!(fix.contains("static/app.css"), "{fix}");
    // Une valeur arbitraire n'est pas un nom de classe : pas de voie.
    let fix = refused(&app("<p class=\"w-[3px]\">x</p>", &[], &css), "E0519", "w-[3px]");
    assert!(!fix.contains("static/app.css"), "{fix}");
}

const LIKE: &str = "<form ui=\"form\" lingot-action=\"like\"><input type=\"hidden\" name=\"id\" value=\"{{p.id}}\"><button ui=\"button\">Like</button></form>";
const RENAME: &str = "<form ui=\"form\" lingot-action=\"rename\" data-form-offline=\"o\" data-form-failed=\"f\" data-form-expired=\"e\"><input type=\"hidden\" name=\"id\" value=\"{{p.id}}\"><label ui=\"label\">Name <input ui=\"input\" name=\"name\"></label><button ui=\"button\">Rename</button></form>";

#[test]
fn an_included_action_button_is_accepted_in_a_live_zone_a_typed_form_is_not() {
    let page = "<ul lingot-live>{{#each picks.rows as p}}<li>{{p.name}} {{> row}}</li>{{/each}}</ul>";
    let css = [("app.css", CSS)];
    ok(&app(page, &[("_row.html", LIKE)], &css));
    let fix = refused(
        &app(page, &[("_row.html", RENAME)], &css),
        "E0517",
        "`_row.html` holds a `ui=\"form\"` and is included inside a `lingot-live` zone, with a field to fill",
    );
    assert!(fix.contains("hidden fields and buttons"), "{fix}");
    // Le bouton et le formulaire à champ dans le même gabarit inclus.
    let both = format!("{LIKE}{RENAME}");
    refused(
        &app(page, &[("_row.html", &both)], &css),
        "E0517",
        "with a field to fill",
    );
}

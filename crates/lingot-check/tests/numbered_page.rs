//! Issue #4 : `page n numbered k`, sauter à la page N, borné et expliqué.
use lingot_check::{SourceSet, check, report};

const TOML: &str =
    "name = \"pages\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n";

const BASE: &str = "
table places (id id primary key, name text not null, zone int not null);
page \"/login\" () render \"login.html\";
";

fn app(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![("login.html".into(), "<h1>In</h1>".into())],
        ..Default::default()
    }
}

const LIST: &str = "view list(zone int = null) as select p.id, p.name from places p where :zone is null or p.zone = :zone order by p.id";

#[test]
fn a_numbered_page_receives_page_and_explains_what_it_reads() {
    let res = check(&app(&format!(
        "{LIST} page 20 numbered 50 scan (places);\npolicy list: public;"
    )));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let v = p.views.iter().find(|v| v.name == "list").unwrap();
    let nb = v.query.numbered.unwrap();
    assert_eq!(nb.max, 50);
    assert_eq!(v.params[nb.param].name, "page");
    let plan = report::explain_text(&report::explain(&p, "list").unwrap());
    assert!(
        plan.contains("Page number 1 to 50 (`page`)") && plan.contains("at most 980 matching rows; under a filter"),
        "{plan}"
    );
    // Avec `max` : la plus grande taille compte.
    let res = check(&app(&format!(
        "{LIST} page 20 max 100 numbered 10 scan (places);\npolicy list: public;"
    )));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

#[test]
fn a_numbered_page_is_bounded_and_its_place_is_named() {
    // k × taille > 100 000 : refusé, la correction donne la borne.
    // Règle changée le 26 décembre 2026 (suite de #3) : la borne est
    // `max_rows_read` s'il dépasse 100 000, 200 000 par défaut.
    let res = check(&app(&format!(
        "{LIST} page 100 numbered 2001 scan (places);\npolicy list: public;"
    )));
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0402")
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(e.fix.contains("k between 1 and 2000"), "{e:?}");
    let res = check(&app(&format!(
        "{LIST} page 20 numbered 0 scan (places);\npolicy list: public;"
    )));
    assert!(res.errors.iter().any(|e| e.code == "E0402"), "{:#?}", res.errors);
    // `page` est reçu implicitement.
    let res = check(&app(
        "view list(page int = 1) as select p.id from places p order by p.id page 20 numbered 5 scan (places);\npolicy list: public;",
    ));
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0207")
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(e.fix.contains("receives `page`"), "{e:?}");
    // Sans `page n` : la place de `numbered` est dite.
    let res = check(&app(&format!("{LIST} limit 20 numbered 5;\npolicy list: public;")));
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0101")
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(e.fix.contains("`numbered k` follows a page size only"), "{e:?}");
}

fn page_app(extra: &str) -> SourceSet {
    let mut set = app(&format!(
        "{LIST} page 3 numbered 5 scan (places);\npolicy list: public;\nview other(zone int = null) as select p.id, p.name from places p where :zone is null or p.zone = :zone order by p.id page 3 numbered 9 scan (places);\npolicy other: authenticated;\n{extra}"
    ));
    set.templates.push((
        "home.html".into(),
        "<h1>Places</h1><ul>{{#each places.rows as p}}<li>{{p.id}}</li>{{/each}}</ul>".into(),
    ));
    set
}

#[track_caller]
fn refused(set: &SourceSet, code: &str, fix: &str) {
    let res = check(set);
    let e = res
        .errors
        .iter()
        .find(|e| e.code == code)
        .unwrap_or_else(|| panic!("{code}: {:#?}", res.errors));
    assert!(e.fix.contains(fix), "{e:?}");
}

/// Rapport n° 83 : M4, M5, m1, m2, m4, m6.
#[test]
fn the_page_number_comes_from_the_query_and_alike_in_an_or() {
    let fix = "declare `page int = 1` on the page and pass `page => :page`";
    // M4 : littéral, segment de chemin ; m1 : `int = null` ; un autre nom.
    for page in [
        "page \"/\" (cursor text = null) load places = list(page => 2, cursor => :cursor) render \"home.html\";",
        "page \"/p/{page}\" (page int, cursor text = null) load places = list(page => :page, cursor => :cursor) render \"home.html\";",
        "page \"/\" (page int = null, cursor text = null) load places = list(page => :page, cursor => :cursor) render \"home.html\";",
        "page \"/\" (p int = 1, cursor text = null) load places = list(page => :p, cursor => :cursor) render \"home.html\";",
    ] {
        refused(&page_app(page), "E0212", fix);
    }
    // La forme juste compile.
    let res = check(&page_app(
        "page \"/\" (page int = 1, cursor text = null) load places = list(page => :page, cursor => :cursor) render \"home.html\";",
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    // M5 : `page` à une seule vue de l'`or`, ou sous deux bornes.
    refused(
        &page_app(
            "page \"/\" (page int = 1, cursor text = null) load places = other(page => :page, cursor => :cursor) or list(cursor => :cursor) render \"home.html\";",
        ),
        "E0607",
        "the same `numbered k`",
    );
    refused(
        &page_app(
            "page \"/\" (page int = 1, cursor text = null) load places = other(page => :page, cursor => :cursor) or list(page => :page, cursor => :cursor) render \"home.html\";",
        ),
        "E0607",
        "the same `numbered k`",
    );
    // m4 : un export ne prend pas de numéro.
    refused(
        &page_app("download \"/places.csv\" (page int = 1) from list(page => :page) as csv;"),
        "E0212",
        "an export runs from the first row to the last",
    );
}

#[test]
fn numbered_is_placed_and_page_is_read_only_by_a_check() {
    // m2 : la place de `numbered`.
    refused(
        &app(&format!(
            "{LIST} page 3 numbered 5 max 10 scan (places);\npolicy list: public;"
        )),
        "E0101",
        "write `page 20 max 100 numbered 50`",
    );
    for tail in ["sort (name) numbered 5", "scan (places) numbered 5"] {
        refused(
            &app(&format!("{LIST} page 3 {tail};\npolicy list: public;")),
            "E0101",
            "`numbered k` comes right after `page n [max m]`",
        );
    }
    // m6 : `:page` dans la requête.
    refused(
        &app(
            "view list() as select p.id from places p where p.zone >= :page order by p.id page 3 numbered 5 scan (places);\npolicy list: public;",
        ),
        "E0207",
        "read `:page` only in a `check`",
    );
    let res = check(&app(
        "view list() as check :page <= 3 else 'too_far' select p.id from places p order by p.id page 3 numbered 5 scan (places);\npolicy list: public;",
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

#[test]
fn raising_max_rows_read_raises_the_highest_page_number() {
    // Suite de #3 (26 décembre 2026) : la borne suit `[server]
    // max_rows_read` quand il dépasse 100 000 ; c'est un budget relevable.
    let toml = TOML.replace("port = 8080\n", "port = 8080\nmax_rows_read = 12000000\n");
    let mut set = app(&format!(
        "{LIST} page 25 max 100 numbered 100000 scan (places);\npolicy list: public;"
    ));
    set.toml = Some(toml.clone());
    let res = check(&set);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let mut set = app(&format!(
        "{LIST} page 25 max 100 numbered 120001 scan (places);\npolicy list: public;"
    ));
    set.toml = Some(toml);
    let res = check(&set);
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0402")
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(
        e.fix.contains("k between 1 and 120000") && e.fix.contains("max_rows_read"),
        "{e:?}"
    );
}

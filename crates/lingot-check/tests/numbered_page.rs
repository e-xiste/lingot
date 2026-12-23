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
        plan.contains("Page number 1 to 50 (`page`)") && plan.contains("at most 980 rows read and passed"),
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
    let res = check(&app(&format!(
        "{LIST} page 100 numbered 2000 scan (places);\npolicy list: public;"
    )));
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0402")
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(e.fix.contains("k between 1 and 1000"), "{e:?}");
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

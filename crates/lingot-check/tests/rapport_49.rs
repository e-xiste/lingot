//! Rapport n° 49 (9 décembre 2026), M4 : le curseur d'une page vient de son
//! paramètre `cursor text = null`, qui ne sert à rien d'autre dans l'appel
//! (E0212) ; B6 : `limit` va à toutes les vues d'un `or`, ou à aucune
//! (E0607).

use lingot_check::{Checked, SourceSet, check};

const TOML: &str =
    "name = \"chk\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/c.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
table items (id id primary key, title text not null, score int not null, public bool not null, owner id);
view mine() as
  select i.id, i.title, i.score from items i
  where i.owner = session.user_id
  order by i.title, i.id
  page 10 max 50 sort (title, score);
policy mine: authenticated;
view pub() as
  select i.id, i.title, i.score from items i
  where i.public = true
  order by i.title, i.id
  page 10 max 50 sort (title, score)
  scan (items);
policy pub: public;
view found(q text = null) as
  select i.id, i.title, i.score from items i
  where i.public = true and (:q is null or i.title = :q)
  order by i.title, i.id
  page 10 max 50 sort (title, score)
  scan (items);
policy found: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>C</title></head><body>{{> content}}</body></html>";

const TABLE: &str = "<h1>Items</h1>
<table ui=\"datatable\">
  <thead><tr><th ui=\"sort title\">Title</th><th ui=\"sort score\">Score</th></tr></thead>
  <tbody>{{#each rows.rows as r}}<tr><td>{{r.title}}</td><td>{{r.score}}</td></tr>{{/each}}</tbody>
</table>
<nav ui=\"paginator rows\" aria-label=\"Pages\"><a rel=\"first\">First</a><a rel=\"next\">Next</a></nav>";

const LOGIN: &str = "<h1>In</h1><form lingot-action=\"auth_login\"><label ui=\"label\">Email <input ui=\"input\" name=\"email\"></label><label ui=\"label\">Password <input ui=\"input\" type=\"password\" name=\"password\"></label><button ui=\"button\">Go</button></form>";

fn run(page: &str) -> Checked {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), format!("{SOURCE}{page}"))],
        templates: vec![
            ("base.html".into(), BASE.into()),
            ("home.html".into(), TABLE.into()),
            ("login.html".into(), LOGIN.into()),
        ],
        ..Default::default()
    });
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "error without fix: {e:?}");
        assert!(e.line > 0, "error without position: {e:?}");
    }
    res
}

fn first(page: &str) -> (&'static str, String, String) {
    let res = run(page);
    let e = res.errors.first().unwrap_or_else(|| panic!("no error for {page}"));
    (e.code, e.message.clone(), e.fix.clone())
}

#[test]
fn rapport_49_m4_cursor_comes_from_the_page_parameter_cursor_text_null() {
    let ok = "page \"/\" (q text = null, sort text = null, cursor text = null, limit int = null) load rows = found(q => :q, sort => :sort, cursor => :cursor, limit => :limit) render \"home.html\" layout \"base.html\";";
    assert!(run(ok).errors.is_empty(), "{:#?}", run(ok).errors);
    // Le paramètre du tri recevait le curseur : « suivant » écrivait
    // `?sort=<curseur>` et la page rendait 400.
    let (c, m, f) = first(
        "page \"/\" (sort text = null, limit int = null) load rows = pub(sort => :sort, cursor => :sort, limit => :limit) render \"home.html\" layout \"base.html\";",
    );
    assert_eq!(
        (c, m.as_str()),
        (
            "E0212",
            "`cursor` must come from the page parameter named `cursor`, not `sort`"
        )
    );
    assert!(
        f.contains("cursor text = null") && f.contains("cursor => :cursor"),
        "{f}"
    );
    // Un défaut non nul.
    let (c, m, _) = first(
        "page \"/\" (sort text = null, cursor text = 'x') load rows = pub(sort => :sort, cursor => :cursor) render \"home.html\" layout \"base.html\";",
    );
    assert_eq!(
        (c, m.as_str()),
        (
            "E0212",
            "`cursor` must come from a page parameter `cursor text = null`, without another default"
        )
    );
}

#[test]
fn rapport_49_m4_the_cursor_and_the_sort_are_no_filter_of_the_same_call() {
    // Le curseur filtrait aussi la vue : signé avec `q = null`, relu avec
    // `q = <curseur>`, « suivant » rendait toujours 400 `invalid_cursor`.
    let (c, m, f) = first(
        "page \"/\" (sort text = null, cursor text = null) load rows = found(q => :cursor, sort => :sort, cursor => :cursor) render \"home.html\" layout \"base.html\";",
    );
    assert_eq!(
        (c, m.as_str()),
        ("E0212", "`:cursor` is passed to `q` as well as to `cursor`")
    );
    assert!(f.contains("give `q` its own page parameter"), "{f}");
    let (c, m, _) = first(
        "page \"/\" (sort text = null, cursor text = null) load rows = found(q => :sort, sort => :sort, cursor => :cursor) render \"home.html\" layout \"base.html\";",
    );
    assert_eq!(
        (c, m.as_str()),
        ("E0212", "`:sort` is passed to `q` as well as to `sort`")
    );
}

#[test]
fn rapport_49_b6_limit_goes_to_every_view_of_an_or_or_to_none() {
    let ok = "page \"/\" (sort text = null, cursor text = null, limit int = null) load rows = mine(sort => :sort, cursor => :cursor, limit => :limit) or pub(sort => :sort, cursor => :cursor, limit => :limit) render \"home.html\" layout \"base.html\";";
    assert!(run(ok).errors.is_empty(), "{:#?}", run(ok).errors);
    let (c, m, f) = first(
        "page \"/\" (sort text = null, cursor text = null, limit int = null) load rows = mine(sort => :sort, cursor => :cursor, limit => :limit) or pub(sort => :sort, cursor => :cursor) render \"home.html\" layout \"base.html\";",
    );
    assert_eq!(
        (c, m.as_str()),
        ("E0607", "`limit` is passed to `mine` but not to `pub` in this `or`")
    );
    assert!(f.contains("limit => :limit"), "{f}");
}

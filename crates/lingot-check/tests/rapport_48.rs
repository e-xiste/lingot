//! Rapport n° 48 (9 décembre 2026), M4 : le tri d'une page vient de son
//! paramètre `sort text = null` (E0212), et toutes les vues d'un `or` le
//! reçoivent, ou aucune ; de même pour `cursor` (E0607).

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

fn first(page: &str) -> (&'static str, String) {
    let res = run(page);
    let e = res.errors.first().unwrap_or_else(|| panic!("no error for {page}"));
    (e.code, e.message.clone())
}

#[test]
fn m4_sort_comes_from_the_page_parameter_sort_text_null() {
    let ok = "page \"/\" (sort text = null, cursor text = null) load rows = pub(sort => :sort, cursor => :cursor) render \"home.html\" layout \"base.html\";";
    assert!(run(ok).errors.is_empty(), "{:#?}", run(ok).errors);
    // Un autre paramètre (la recherche devenait le tri).
    let (c, m) = first(
        "page \"/\" (q text = null, cursor text = null) load rows = pub(sort => :q, cursor => :cursor) render \"home.html\" layout \"base.html\";",
    );
    assert_eq!(
        (c, m.as_str()),
        (
            "E0212",
            "`sort` must come from the page parameter named `sort`, not `q`"
        )
    );
    // Un défaut non nul : l'en-tête ne revenait plus à l'ordre écrit.
    let (c, m) = first(
        "page \"/\" (sort text = '-score', cursor text = null) load rows = pub(sort => :sort, cursor => :cursor) render \"home.html\" layout \"base.html\";",
    );
    assert_eq!(
        (c, m.as_str()),
        (
            "E0212",
            "`sort` must come from a page parameter `sort text = null`, without another default"
        )
    );
}

#[test]
fn m4_every_view_of_an_or_reads_sort_and_cursor_or_none() {
    let ok = "page \"/\" (sort text = null, cursor text = null) load rows = mine(sort => :sort, cursor => :cursor) or pub(sort => :sort, cursor => :cursor) render \"home.html\" layout \"base.html\";";
    assert!(run(ok).errors.is_empty(), "{:#?}", run(ok).errors);
    let (c, m) = first(
        "page \"/\" (sort text = null, cursor text = null) load rows = mine(sort => :sort, cursor => :cursor) or pub(cursor => :cursor) render \"home.html\" layout \"base.html\";",
    );
    assert_eq!(
        (c, m.as_str()),
        ("E0607", "`sort` is passed to `mine` but not to `pub` in this `or`")
    );
    let (c, m) = first(
        "page \"/\" (sort text = null, cursor text = null) load rows = mine(cursor => :cursor) or pub(sort => :sort, cursor => :cursor) render \"home.html\" layout \"base.html\";",
    );
    assert_eq!(
        (c, m.as_str()),
        ("E0607", "`sort` is passed to `pub` but not to `mine` in this `or`")
    );
    let (c, m) = first(
        "page \"/\" (sort text = null, cursor text = null) load rows = mine(sort => :sort, cursor => :cursor) or pub(sort => :sort) render \"home.html\" layout \"base.html\";",
    );
    assert_eq!(
        (c, m.as_str()),
        ("E0607", "`cursor` is passed to `mine` but not to `pub` in this `or`")
    );
}

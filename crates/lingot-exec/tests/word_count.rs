//! `word_count(text)` (26 décembre 2026, suite cachée de Notes, F8-04) : le
//! nombre de mots, découpés aux blancs comme ceux de `contains_all`. Une
//! recherche « de 1 à 5 mots » s'écrit dans le `check` de la vue.

mod common;
use common::*;
use lingot_check::{SourceSet, check};
use lingot_exec::run_view;
use lingot_store::Store;
use lingot_store::value::Value;

const TOML: &str = "name = \"mots\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/mots.redb\"\n";

const SOURCE: &str = "
table notes (
  id id primary key,
  body text not null
);
action add(body text) as
begin
  check word_count(:body) between 1 and 3 else 'too_many_words';
  insert into notes (body) values (:body);
end;
policy add: authenticated;
view search(q text) as
  check word_count(:q) between 1 and 5 else 'invalid' status 400
  select n.id, word_count(n.body) as words from notes n
  where contains_all(n.body, :q)
  order by n.id
  limit 20 scan (notes);
policy search: public;
";

fn app(name: &str) -> App {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    App { p, store }
}

#[test]
fn word_count_splits_at_blanks_like_contains_all() {
    let app = app("word-count");
    let u = app.user("a@x.io");
    app.act("add", &[text("un\u{a0}deux\ttrois")], Some(u)).unwrap();
    app.act("add", &[text("  seul  ")], Some(u)).unwrap();
    assert_eq!(
        app.act("add", &[text("a b c d")], Some(u)),
        Err(failed("too_many_words"))
    );
    assert_eq!(app.act("add", &[text(" \n ")], Some(u)), Err(failed("too_many_words")));
    let r = app.store.read().unwrap();
    let v = &app.p.views[app.p.view("search").unwrap()];
    let res = run_view(&app.p.schema, &r, v, &[text("deux trois")], None, None, now()).unwrap();
    assert_eq!(res.rows, vec![vec![Value::Id(1), Value::Int(3)]]);
    let res = run_view(&app.p.schema, &r, v, &[text("seul")], None, None, now()).unwrap();
    assert_eq!(res.rows, vec![vec![Value::Id(2), Value::Int(1)]]);
    for q in ["un deux trois quatre cinq six", "", "   "] {
        assert!(
            run_view(&app.p.schema, &r, v, &[text(q)], None, None, now()).is_err(),
            "{q:?}"
        );
    }
    assert!(run_view(&app.p.schema, &r, v, &[text("a b c d e")], None, None, now()).is_ok());
}

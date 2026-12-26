//! Recherche dans une grande liste (issue #41) : `n.notebook_id = :b and
//! contains_all(n.body, :q)` reprend l'index de trigrammes qu'une vue de
//! recherche globale demande déjà, sans en créer. Un mot rare ne lit plus
//! le carnet entier ; un mot fréquent garde le parcours du carnet. Chaque
//! réponse est comparée à un calcul naïf.

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::run_view;
use lingot_store::Store;

const TOML: &str = "name = \"carnets\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/carnets.redb\"\n";

const BASE: &str = "
table books (
  id id primary key,
  name text not null
);
table notes (
  id id primary key,
  book_id id not null references books(id) on delete cascade,
  body text not null
);
action add_book(name text) as
begin
  let b = insert into books (name) values (:name) returning id;
  return :b as id;
end;
policy add_book: authenticated;
action add(book_id id, body text) as
begin
  insert into notes (book_id, body) values (:book_id, :body);
end;
policy add: authenticated;

view in_book(b id, q text) as
  select n.id from notes n
  where n.book_id = :b and contains_all(n.body, :q)
  order by n.id desc
  limit 20;
policy in_book: public;

view one_word(b id, q text) as
  select n.id from notes n
  where n.book_id = :b and contains(n.body, :q)
  order by n.id desc
  limit 20;
policy one_word: public;
";

const GLOBAL: &str = "
view everywhere(q text) as
  select n.id from notes n
  where contains(n.body, :q)
  order by n.id desc
  limit 20 scan (notes);
policy everywhere: public;
";

fn app(name: &str, src: &str) -> App {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), src.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    App { p, store }
}

fn ids(rows: &[Vec<Value>]) -> Vec<u64> {
    rows.iter()
        .map(|r| match r[0] {
            Value::Id(n) => n,
            ref v => panic!("{v:?}"),
        })
        .collect()
}

fn book(app: &App, me: u64, name: &str) -> u64 {
    match app.act("add_book", &[text(name)], Some(me)).unwrap()[0] {
        Value::Id(n) => n,
        ref v => panic!("{v:?}"),
    }
}

#[test]
fn a_rare_search_in_a_big_list_reuses_the_global_trigram_index() {
    let app = app("search-in-list", &format!("{BASE}{GLOBAL}"));
    let me = app.user("a@x.io");
    let big = book(&app, me, "grand");
    let small = book(&app, me, "petit");
    // 6 000 notes dans le grand carnet, 600 dans le petit : « commun »
    // partout, « zèbre » et « quokka » rares, ensemble dans quelques-unes.
    let mut notes: Vec<(u64, u64, String)> = Vec::new();
    for n in 0..6600u64 {
        let b = if n % 11 == 0 { small } else { big };
        let mut body = format!("note commun numéro {n}");
        if n % 997 == 3 {
            body.push_str(" un zèbre");
        }
        if n % 1499 == 3 || n % 997 == 3 && n % 2 == 1 {
            body.push_str(" et un quokka");
        }
        app.act("add", &[id(b), text(&body)], Some(me)).unwrap();
        notes.push((n + 1, b, body));
    }
    for view in ["in_book", "one_word"] {
        let st = &app.p.views[app.p.view(view).unwrap()].query.steps[0];
        assert!(
            matches!(
                st.prefilter.as_ref().map(|p| p.terms.as_slice()),
                Some([PreTerm::Own { all, .. }]) if *all == (view == "in_book")
            ),
            "{view}: {:?}",
            st.prefilter
        );
    }
    let r = app.store.read().unwrap();
    let v = &app.p.views[app.p.view("in_book").unwrap()];
    for b in [big, small] {
        for q in [
            "zèbre",
            "quokka",
            "zèbre quokka",
            "quokka zèbre",
            "commun zèbre",
            "commun",
            "note commun",
            "",
            "absent",
            "zè",
            "un quokka",
            "numéro 4",
        ] {
            let words: Vec<&str> = q.split_whitespace().collect();
            let mut want: Vec<u64> = notes
                .iter()
                .filter(|(_, nb, body)| *nb == b && words.iter().all(|w| body.contains(w)))
                .map(|(i, ..)| *i)
                .collect();
            want.reverse();
            want.truncate(20);
            let res = run_view(&app.p.schema, &r, v, &[id(b), text(q)], None, None, now()).unwrap();
            assert_eq!(ids(&res.rows), want, "book {b} q={q}");
            // Rare : la présélection, jamais le carnet entier.
            if ["zèbre", "quokka", "zèbre quokka", "commun zèbre", "absent"].contains(&q) {
                assert!(res.rows_read < 600, "book {b} q={q}: rows read {}", res.rows_read);
            }
        }
    }
    // Un seul mot, par `contains`.
    let v = &app.p.views[app.p.view("one_word").unwrap()];
    let res = run_view(&app.p.schema, &r, v, &[id(big), text("quokka")], None, None, now()).unwrap();
    let want: Vec<u64> = notes
        .iter()
        .rev()
        .filter(|(_, nb, body)| *nb == big && body.contains("quokka"))
        .map(|(i, ..)| *i)
        .take(20)
        .collect();
    assert_eq!(ids(&res.rows), want);
    assert!(res.rows_read < 600, "rows read {}", res.rows_read);
}

#[test]
fn without_a_global_search_the_list_is_read_and_no_index_is_created() {
    // Aucune vue ne demande l'index de trigrammes : la recherche dans un
    // carnet le lit comme avant, et aucune écriture n'en paie le coût.
    let app = app("search-in-list-plain", BASE);
    assert!(app.p.schema.tables.iter().all(|t| t.searches.is_empty()));
    for view in ["in_book", "one_word"] {
        let st = &app.p.views[app.p.view(view).unwrap()].query.steps[0];
        assert!(st.prefilter.is_none(), "{view}");
    }
}

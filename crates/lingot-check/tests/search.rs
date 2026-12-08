//! Recherche plein texte (8 décembre 2026) : `matches(x.a, x.b, :q)` au
//! premier niveau du `where` d'une vue, sur sa première table, ordonnée par
//! `rank desc, x.id desc` ou `x.id desc`. L'index de recherche est déduit,
//! partitionné par les égalités de la vue. Tout autre usage est E0225, avec
//! une correction.

use lingot_check::ir::{Access, SearchOrder};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"fts\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const BASE: &str = "
table books (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table notes (
  id id primary key,
  book_id id not null references books(id) on delete cascade,
  title text not null,
  body text not null default '',
  stars int not null default 0,
  done bool not null default false
);
table ads (
  id id primary key,
  title text not null,
  body text
);
predicate owns(b id) as exists (select 1 from books x where x.id = :b and x.owner = session.user_id);

page \"/login\" () render \"login.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn app(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    }
}

#[track_caller]
fn ok(extra: &str) -> lingot_check::ir::Program {
    let res = check(&app(extra));
    assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
    res.program.unwrap()
}

/// Les erreurs : (code, message, correction). Chacune a une position, un
/// message et une correction.
#[track_caller]
fn errs(extra: &str) -> Vec<(String, String, String)> {
    let res = check(&app(extra));
    assert!(res.program.is_none(), "{extra} should be refused");
    for e in &res.errors {
        assert!(!e.fix.is_empty() && !e.message.is_empty() && e.line > 0, "{e:?}");
    }
    res.errors
        .iter()
        .map(|e| (e.code.to_string(), e.message.clone(), e.fix.clone()))
        .collect()
}

#[track_caller]
fn refused(extra: &str, code: &str, words: &str) -> (String, String) {
    let all = errs(extra);
    let Some((_, m, f)) = all.iter().find(|e| e.0 == code) else {
        panic!("expected {code} for {extra}, got {all:#?}");
    };
    assert!(m.contains(words) || f.contains(words), "{words:?} not in {m} / {f}");
    (m.clone(), f.clone())
}

const SEARCH: &str = "view find(book_id id, q text) as
  select n.id, n.title from notes n
  where n.book_id = :book_id and matches(n.title, n.body, :q)
  order by rank desc, n.id desc page 20;
policy find: owns(:book_id);";

#[test]
fn a_bounded_search_compiles_and_derives_a_partitioned_index() {
    let p = ok(SEARCH);
    let v = &p.views[p.view("find").unwrap()];
    let st = &v.query.steps[0];
    let Access::Search {
        search,
        eq,
        eq_cols,
        order,
        ..
    } = &st.access
    else {
        panic!("{:?}", st.access)
    };
    assert_eq!(*order, SearchOrder::Rank);
    assert_eq!(eq.len(), 1);
    let t = &p.schema.tables[st.table];
    assert_eq!(t.cols[eq_cols[0]].name, "book_id");
    let def = &t.searches[*search];
    assert_eq!(p.schema.trees[def.tree], "i/notes/book_id+match(title,body)");
    let cols: Vec<&str> = def.cols.iter().map(|&c| t.cols[c].name.as_str()).collect();
    assert_eq!(cols, ["title", "body"]);
    // Pas de tri en mémoire : la recherche donne l'ordre.
    assert!(v.query.sort.is_empty());
    // L'empreinte du schéma nomme l'index : un ajout se voit au démarrage.
    assert!(
        p.schema
            .fingerprint()
            .1
            .contains("i/notes/book_id+match(title,body) search")
    );
}

#[test]
fn newest_first_filters_and_shares_the_index() {
    let p = ok(&format!(
        "{SEARCH}
view recent(book_id id, q text) as
  select n.id from notes n
  where n.book_id = :book_id and n.done = false and n.stars >= 2 and matches(n.title, n.body, :q)
  order by n.id desc limit 10;
policy recent: owns(:book_id);"
    ));
    let v = &p.views[p.view("recent").unwrap()];
    let Access::Search { order, .. } = &v.query.steps[0].access else {
        panic!()
    };
    assert_eq!(*order, SearchOrder::Recent);
    // Une égalité à un littéral et une inégalité restent des filtres.
    assert_eq!(v.query.steps[0].on.len(), 2);
    let t = p.schema.tables.iter().find(|t| t.name == "notes").unwrap();
    assert_eq!(t.searches.len(), 1, "one index for both views");
    // Des colonnes dans un autre ordre font un autre index (le poids suit
    // l'ordre).
    let p = ok(&format!(
        "{SEARCH}
view other(book_id id, q text) as
  select n.id from notes n where n.book_id = :book_id and matches(n.body, n.title, :q)
  order by n.id desc page 5;
policy other: owns(:book_id);"
    ));
    let t = p.schema.tables.iter().find(|t| t.name == "notes").unwrap();
    assert_eq!(t.searches.len(), 2);
}

#[test]
fn a_search_bounded_by_the_session_compiles_under_authenticated() {
    ok("view mine(q text) as
  select b.id, b.name from books b where b.owner = session.user_id and matches(b.name, :q)
  order by rank desc, b.id desc page 20;
policy mine: authenticated;");
}

#[test]
fn an_unbounded_search_is_public_or_operator_only() {
    ok("view ads_found(q text) as
  select a.id, a.title from ads a where matches(a.title, a.body, :q)
  order by rank desc, a.id desc page 20;
policy ads_found: public;");
    ok("view all_notes(q text) as
  select n.id from notes n where matches(n.title, :q)
  order by n.id desc page 20;
policy all_notes: operator;");
    let (m, f) = refused(
        "view leak(q text) as
  select n.id, n.title from notes n where matches(n.title, n.body, :q)
  order by rank desc, n.id desc page 20;
policy leak: authenticated;",
        "E0225",
        "searches all of `notes`",
    );
    assert!(m.contains("`authenticated`"), "{m}");
    assert!(f.contains("n.book_id = :book_id"), "{f}");
    // Une égalité à un littéral ne borne pas.
    refused(
        "view leak2(q text) as
  select n.id from notes n where n.done = false and matches(n.title, :q)
  order by n.id desc page 20;
policy leak2: authenticated;",
        "E0225",
        "searches all of `notes`",
    );
    // Une règle sur un paramètre que la recherche n'utilise pas non plus.
    refused(
        "view leak3(book_id id, q text) as
  select n.id from notes n where matches(n.title, :q)
  order by n.id desc page 20;
policy leak3: owns(:book_id);",
        "E0225",
        "under its policy",
    );
}

#[test]
fn the_fix_of_an_unbounded_search_compiles() {
    refused(
        "view leak(book_id id, q text) as
  select n.id from notes n where matches(n.title, :q)
  order by n.id desc page 20;
policy leak: owns(:book_id);",
        "E0225",
        "n.book_id = :book_id and matches(...)",
    );
    ok("view leak(book_id id, q text) as
  select n.id from notes n where n.book_id = :book_id and matches(n.title, :q)
  order by n.id desc page 20;
policy leak: owns(:book_id);");
}

#[test]
fn only_text_columns_of_the_first_table_are_searched() {
    refused(
        "view f(book_id id, q text) as
  select n.id from notes n where n.book_id = :book_id and matches(n.stars, :q)
  order by n.id desc page 20;
policy f: owns(:book_id);",
        "E0225",
        "is not `text`",
    );
    refused(
        "view f(book_id id, q text) as
  select n.id from notes n join books b on b.id = n.book_id
  where n.book_id = :book_id and matches(b.name, :q)
  order by n.id desc page 20;
policy f: owns(:book_id);",
        "E0225",
        "first table",
    );
    refused(
        "view f(book_id id, q text) as
  select n.id from notes n where n.book_id = :book_id and matches(n.title, n.title, :q)
  order by n.id desc page 20;
policy f: owns(:book_id);",
        "E0225",
        "already searched",
    );
    refused(
        "view f(book_id id, q text) as
  select n.id from notes n where n.book_id = :book_id and matches(:q, n.title)
  order by n.id desc page 20;
policy f: owns(:book_id);",
        "E0225",
        "columns first",
    );
    refused(
        "view f(book_id id, q int) as
  select n.id from notes n where n.book_id = :book_id and matches(n.title, :q)
  order by n.id desc page 20;
policy f: owns(:book_id);",
        "E0205",
        "matches",
    );
    refused(
        "view f(book_id id) as
  select n.id from notes n where n.book_id = :book_id and matches(n.title, n.body)
  order by n.id desc page 20;
policy f: owns(:book_id);",
        "E0225",
        "reads a column",
    );
    refused(
        "view f(book_id id, q text) as
  select n.id from notes n where n.book_id = :book_id and matches(:q)
  order by n.id desc page 20;
policy f: owns(:book_id);",
        "E0204",
        "matches",
    );
    refused(
        "view f(q text) as
  select u.id from auth_user u where matches(u.email, :q)
  order by u.id desc page 20;
policy f: public;",
        "E0225",
        "cannot search `auth_user`",
    );
}

#[test]
fn matches_is_a_top_level_condition_of_a_view_only() {
    let misplaced = "only a condition of its own";
    for extra in [
        // sous `or`, `not`, `case`
        "view f(book_id id, q text) as select n.id from notes n where n.book_id = :book_id and (matches(n.title, :q) or n.done) order by n.id desc page 20; policy f: owns(:book_id);",
        "view f(book_id id, q text) as select n.id from notes n where n.book_id = :book_id and not matches(n.title, :q) order by n.id desc page 20; policy f: owns(:book_id);",
        // projection, sous-requête
        "view f(book_id id, q text) as select n.id, matches(n.title, :q) as hit from notes n where n.book_id = :book_id order by n.id desc page 20; policy f: owns(:book_id);",
        "view f(q text) as select b.id from books b where b.owner = session.user_id and exists (select 1 from notes n where n.book_id = b.id and matches(n.title, :q)) order by b.id limit 5; policy f: authenticated;",
        // action, règle, prédicat
        "action a(book_id id, q text) as begin check exists (select 1 from notes n where n.book_id = :book_id and matches(n.title, :q)) else 'none'; end; policy a: owns(:book_id);",
        "view f(book_id id, q text) as select n.id from notes n where n.book_id = :book_id order by n.id page 20; policy f: owns(:book_id) and matches(:q, :q);",
    ] {
        refused(extra, "E0225", misplaced);
    }
    refused(
        "view f(book_id id, q text) as select n.id from notes n where n.book_id = :book_id and matches(n.title, :q) and matches(n.body, :q) order by n.id desc page 20; policy f: owns(:book_id);",
        "E0225",
        "searches once",
    );
    // Aucun prédicat ne prend le nom.
    let all = errs(
        "predicate matches(x id) as exists (select 1 from books b where b.id = :x and b.owner = session.user_id);",
    );
    assert!(!all.is_empty());
}

#[test]
fn a_search_orders_by_rank_or_newest_first() {
    for order in [
        "order by n.id",
        "order by rank, n.id desc",
        "order by rank desc, n.id",
        "order by n.title, n.id desc",
        "order by rank desc",
    ] {
        refused(
            &format!(
                "view f(book_id id, q text) as select n.id from notes n where n.book_id = :book_id and matches(n.title, :q) {order} page 20; policy f: owns(:book_id);"
            ),
            "E0225",
            "order by rank desc, n.id desc",
        );
    }
    refused(
        "view f(book_id id, q text) as select n.id, n.stars as rank from notes n where n.book_id = :book_id and matches(n.title, :q) order by rank desc, n.id desc page 20; policy f: owns(:book_id);",
        "E0225",
        "`rank`",
    );
    refused(
        "view f(book_id id, q text) as select count(*) as n from notes n where n.book_id = :book_id and matches(n.title, :q) order by n.id desc limit 1; policy f: owns(:book_id);",
        "E0225",
        "aggregate",
    );
    refused(
        "view f(book_id id, q text) as select n.id from notes n where n.book_id = :book_id and matches(n.title, :q) order by rank desc, n.id desc limit 20 scan (notes); policy f: owns(:book_id);",
        "E0406",
        "search index",
    );
}

#[test]
fn contains_and_starts_with_keep_their_meaning() {
    // Toujours des filtres : seuls, ils ne bornent rien.
    refused(
        "view f(q text) as select n.id from notes n where contains(n.title, :q) order by n.id limit 5; policy f: authenticated;",
        "E0401",
        "full scan",
    );
    ok(
        "view f(book_id id, q text) as select n.id from notes n where n.book_id = :book_id and contains(lower(n.title), lower(:q)) order by n.id limit 5; policy f: owns(:book_id);",
    );
    let p = ok(
        "view f(book_id id, q text) as select n.id from notes n where n.book_id = :book_id and starts_with(n.title, :q) order by n.title, n.id page 5; policy f: owns(:book_id);",
    );
    assert!(p.schema.tables.iter().all(|t| t.searches.is_empty()));
}

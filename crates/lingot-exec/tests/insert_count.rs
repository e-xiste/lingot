//! `let n = insert ...;` sans `returning` (11 décembre 2026, banc n° 2) : le
//! nombre de lignes écrites, comme `let n = update` et `let n = delete`.
//! `on conflict do nothing` rend 0 quand la ligne existe ; un
//! `insert ... select` compte ses lignes ; `on conflict ... do update`
//! compte la ligne créée ou mise à jour.

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_store::Store;

const TOML: &str = "name = \"likes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/likes.redb\"\n";

const SOURCE: &str = "
table posts (id id primary key, author id not null references auth_user(id) on delete cascade, likes int not null default 0);
table likes (
  id id primary key,
  post_id id not null references posts(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  weight int not null default 1,
  unique (post_id, user_id)
);
table marks (id id primary key, post_id id not null references posts(id) on delete cascade, user_id id not null references auth_user(id) on delete cascade, unique (post_id, user_id));
action post() as
begin
  let id = insert into posts (author) values (session.user_id) returning id;
  return :id as id;
end;
policy post: authenticated;
action like(post_id id) as
begin
  check exists (select 1 from posts p where p.id = :post_id) else 'not_found' status 404;
  let n = insert into likes (post_id, user_id) values (:post_id, session.user_id) on conflict do nothing;
  update posts set likes = likes + :n where id = :post_id;
  return :n as added;
end;
policy like: authenticated unscoped (posts);
view likes_of(id id) returns one as select p.likes from posts p where p.id = :id;
policy likes_of: authenticated;
action weigh(post_id id, weight int) as
begin
  check exists (select 1 from posts p where p.id = :post_id) else 'not_found' status 404;
  let n = insert into likes (post_id, user_id, weight) values (:post_id, session.user_id, :weight)
          on conflict (post_id, user_id) do update set weight = excluded.weight where likes.weight < excluded.weight;
  return :n as written;
end;
policy weigh: authenticated;
action mark_all() as
begin
  let n = insert into marks (post_id, user_id)
          select l.post_id, l.user_id from likes l where l.user_id = session.user_id order by l.id limit 100
          on conflict do nothing;
  return :n as copied;
end;
policy mark_all: authenticated;
";

fn app(name: &str) -> (App, u64) {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    let app = App { p, store };
    let user = app.user("a@x.io");
    (app, user)
}

#[test]
fn an_insert_that_skips_a_conflict_counts_zero() {
    let (app, user) = app("insert-count");
    let post = app.act("post", &[], Some(user)).unwrap().remove(0);
    assert_eq!(
        app.act("like", std::slice::from_ref(&post), Some(user)).unwrap(),
        [Value::Int(1)]
    );
    // La ligne existe : rien n'est écrit, le compteur ne bouge pas.
    assert_eq!(
        app.act("like", std::slice::from_ref(&post), Some(user)).unwrap(),
        [Value::Int(0)]
    );
    let other = app.user("b@x.io");
    assert_eq!(
        app.act("like", std::slice::from_ref(&post), Some(other)).unwrap(),
        [Value::Int(1)]
    );
    // Le compteur a suivi les deux lignes écrites, pas les trois appels.
    assert_eq!(app.view("likes_of", &[post], user).unwrap(), [[Value::Int(2)]]);
}

#[test]
fn an_upsert_counts_the_row_created_or_updated() {
    let (app, user) = app("insert-count-upsert");
    let post = app.act("post", &[], Some(user)).unwrap().remove(0);
    let weigh = |w: i64| app.act("weigh", &[post.clone(), Value::Int(w)], Some(user)).unwrap();
    assert_eq!(weigh(2), [Value::Int(1)], "created");
    assert_eq!(weigh(5), [Value::Int(1)], "updated");
    assert_eq!(weigh(3), [Value::Int(0)], "the `where` of the update refused it");
}

#[test]
fn an_insert_select_counts_its_rows() {
    let (app, user) = app("insert-count-select");
    for _ in 0..3 {
        let post = app.act("post", &[], Some(user)).unwrap().remove(0);
        app.act("like", &[post], Some(user)).unwrap();
    }
    assert_eq!(app.act("mark_all", &[], Some(user)).unwrap(), [Value::Int(3)]);
    assert_eq!(app.act("mark_all", &[], Some(user)).unwrap(), [Value::Int(0)]);
}

fn errors(source: &str) -> Vec<(String, String, String)> {
    check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), source.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    })
    .errors
    .into_iter()
    .map(|e| (e.code.to_string(), e.message, e.fix))
    .collect()
}

#[test]
fn the_count_is_an_int_and_the_one_row_rule_says_how_to_count() {
    // `returning` avec `on conflict` reste refusé, et dit la voie.
    let bad = SOURCE.replace(
        "let n = insert into likes (post_id, user_id) values (:post_id, session.user_id) on conflict do nothing;",
        "let n = insert into likes (post_id, user_id) values (:post_id, session.user_id) on conflict do nothing returning id;",
    );
    let e = errors(&bad);
    assert!(
        e.iter()
            .any(|e| e.0 == "E0216" && e.2.contains("let n = insert ... on conflict do nothing;")),
        "{e:#?}"
    );
    // Un nom déjà pris.
    let bad = SOURCE.replace(
        "let n = insert into likes (post_id, user_id) values",
        "let post_id = insert into likes (post_id, user_id) values",
    );
    let e = errors(&bad);
    assert!(e.iter().any(|e| e.0 == "E0207"), "{e:#?}");
    // Jamais avec `in batches` : l'instruction s'exécute après l'action.
    let bad = SOURCE.replace(
        "on conflict do nothing;\n  return :n as copied;",
        "on conflict do nothing in batches;\n  return :n as copied;",
    );
    let e = errors(&bad);
    assert!(e.iter().any(|e| e.0 == "E0901"), "{e:#?}");
}

//! Texte calculé dans une action (agent neuf de Notes, 26 décembre 2026) :
//! un `let`, un `check` ou une comparaison sur `trim(:body)` suit la plus
//! grande limite de colonne `text` de l'application, et non plus 64 Kio
//! dès que le calcul n'est pas la valeur écrite. Une vue garde 64 Kio.

mod common;
use common::*;
use lingot_check::{SourceSet, check};
use lingot_store::Store;
use lingot_store::value::Value;

const TOML: &str = "name = \"notes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/notes.redb\"\n";

const SOURCE: &str = "
table notes (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  body text not null max_bytes 4000000
);
action add(body text) as
begin
  let b = trim(:body);
  check length(:b) between 1 and 1000000 else 'too_long';
  let n = insert into notes (owner, body) values (session.user_id, :b) returning id;
  return :n as id;
end;
policy add: authenticated;
action edit(id id, body text) as
begin
  let changed = update notes set body = trim(:body)
    where id = :id and owner = session.user_id and body <> trim(:body);
  return :changed as changed;
end;
policy edit: authenticated;
view shout(id id) returns one as
  select n.body || '!' as b from notes n where n.id = :id and n.owner = session.user_id;
policy shout: authenticated;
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
fn an_action_computes_up_to_the_widest_text_column() {
    let app = app("computed-text-action");
    let u = app.user("ana@example.test");
    // 20 000 caractères de 4 octets : 80 000 octets, plus que 64 Kio.
    let long = format!("  {}  ", "🚲".repeat(20_000));
    let out = app.act("add", &[text(&long)], Some(u)).unwrap();
    let Value::Id(n) = out[0] else { panic!("{out:?}") };
    // La comparaison `body <> trim(:body)` passe : rien ne change.
    assert_eq!(
        app.act("edit", &[id(n), text(&long)], Some(u)).unwrap(),
        vec![Value::Int(0)]
    );
    let other = format!("{}x", "🚲".repeat(30_000));
    assert_eq!(
        app.act("edit", &[id(n), text(&other)], Some(u)).unwrap(),
        vec![Value::Int(1)]
    );
    // Au-delà de la plus grande colonne (4 Mo) : `overflow`, rien d'écrit.
    let before = app.fingerprint();
    let huge = format!(" {}", "x".repeat(4_000_001));
    assert_eq!(app.act("add", &[text(&huge)], Some(u)), Err(failed("overflow")));
    assert!(before == app.fingerprint(), "the overflowing action wrote something");
    // Une vue garde 64 Kio : `body || '!'` sur 120 001 octets déborde.
    assert_eq!(app.view("shout", &[id(n)], u), Err(failed("overflow")));
}

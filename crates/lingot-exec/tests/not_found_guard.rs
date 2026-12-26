//! `<garde> else not_found and <suite>` (issue #40, 26 décembre 2026) : un
//! compte qui n'est pas membre n'apprend rien (404), un membre dont le rôle
//! ne suffit pas est refusé (403), dans une même règle.

mod common;
use common::*;
use lingot_check::{SourceSet, check};
use lingot_exec::{ExecError, run_view};
use lingot_store::Store;
use lingot_store::value::Value;

const TOML: &str = "name = \"carnets\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/carnets.redb\"\n";

const SOURCE: &str = "
enum role ('reader', 'editor', 'owner');
table books (
  id id primary key,
  name text not null
);
table members (
  id id primary key,
  book_id id not null references books(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  role role not null,
  unique (book_id, user_id)
);
predicate is_member(b id) as exists (select 1 from members m where m.book_id = :b and m.user_id = session.user_id);
predicate can_edit(b id) as exists (select 1 from members m where m.book_id = :b and m.user_id = session.user_id and m.role in ('editor', 'owner'));
predicate owns(b id) as exists (select 1 from members m where m.book_id = :b and m.user_id = session.user_id and m.role = 'owner');

action new_book(name text) as
begin
  let b = insert into books (name) values (:name) returning id;
  insert into members (book_id, user_id, role) values (:b, session.user_id, 'owner');
  return :b as id;
end;
policy new_book: authenticated;

action share(book_id id, who id, role role) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  insert into members (book_id, user_id, role) values (:book_id, :who, :role);
end;
policy share: owns(:book_id);

action rename(book_id id, name text) as
begin
  update books set name = :name where id = :book_id;
end;
policy rename: is_member(:book_id) else not_found and can_edit(:book_id);

view settings(book_id id) returns one as
  select b.id, b.name from books b where b.id = :book_id;
policy settings: is_member(:book_id) else not_found and owns(:book_id);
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
fn a_stranger_gets_404_and_a_member_without_the_role_403() {
    let app = app("not-found-guard");
    let (owner, reader, editor, stranger) = (
        app.user("o@x.io"),
        app.user("r@x.io"),
        app.user("e@x.io"),
        app.user("s@x.io"),
    );
    let Value::Id(b) = app.act("new_book", &[text("Carnet")], Some(owner)).unwrap()[0] else {
        panic!()
    };
    let role = |r: u8| Value::Enum(r);
    app.act("share", &[id(b), id(reader), role(0)], Some(owner)).unwrap();
    app.act("share", &[id(b), id(editor), role(1)], Some(owner)).unwrap();
    let rename = |u: u64| app.act("rename", &[id(b), text("Neuf")], Some(u));
    assert!(
        matches!(rename(stranger), Err(ExecError::NotFound)),
        "{:?}",
        rename(stranger)
    );
    assert!(
        matches!(rename(reader), Err(ExecError::Forbidden)),
        "{:?}",
        rename(reader)
    );
    assert!(rename(editor).is_ok());
    assert!(rename(owner).is_ok());
    // Un carnet qui n'existe pas : 404 pour tous.
    assert!(matches!(
        app.act("rename", &[id(b + 99), text("x")], Some(owner)),
        Err(ExecError::NotFound)
    ));
    let r = app.store.read().unwrap();
    let v = &app.p.views[app.p.view("settings").unwrap()];
    let see = |u: u64| run_view(&app.p.schema, &r, v, &[id(b)], Some(u), None, now());
    assert!(matches!(see(stranger), Err(ExecError::NotFound)));
    assert!(matches!(see(editor), Err(ExecError::Forbidden)));
    assert!(matches!(see(reader), Err(ExecError::Forbidden)));
    assert_eq!(see(owner).unwrap().rows.len(), 1);
    // Le texte de la règle garde la forme écrite (`lingot access`).
    let a = &app.p.actions[app.p.action("rename").unwrap()];
    assert_eq!(
        a.policy_text,
        "is_member(:book_id) else not_found and can_edit(:book_id)"
    );
}

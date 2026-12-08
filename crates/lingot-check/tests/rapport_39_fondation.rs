//! Rapport n° 39 (8 décembre 2026) : la ligne créatrice après correction.
//! Une colonne `id` sans `references` empêche la fondation, même quand elle
//! reçoit une ligne créée ; un compte neuf ne fonde un rôle global que dans
//! les droits du défaut de la colonne.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"f39\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn run(src: &str) -> lingot_check::Checked {
    check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![(
            "app.lingot".into(),
            format!("{src}\npage \"/login\" () render \"login.html\";\n"),
        )],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    })
}

const LISTS: &str = "
enum mrole ('reader', 'owner');
table lists (id id primary key, owner id not null references auth_user(id) on delete cascade, name text not null);
table entries (id id primary key, list_id id not null references lists(id) on delete cascade, title text not null);
table members (
  id id primary key,
  list_id id not null,
  user_id id not null references auth_user(id) on delete cascade,
  role mrole not null,
  unique (list_id, user_id)
);
predicate is_member(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id);
predicate owns(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id and m.role = 'owner');
action rename(list_id id, name text) as
begin update lists set name = :name where id = :list_id and owner = session.user_id; end;
policy rename: owns(:list_id);
";

/// Une entrée créée, placée dans `list_id` sans `references` : elle
/// désignerait la liste existante du même numéro.
#[test]
fn a_created_entry_in_a_container_column_without_references_founds_nothing() {
    let res = run(&format!(
        "{LISTS}
action grab(list_id id) as
begin
  let e = insert into entries (list_id, title) values (:list_id, 'x') returning id;
  insert into members (list_id, user_id, role) values (:e, session.user_id, 'owner');
end;
policy grab: is_member(:list_id);"
    ));
    assert!(
        res.program.is_none()
            && res
                .errors
                .iter()
                .any(|e| e.code == "E0305" && e.message.contains("without `references`")),
        "{:#?}",
        res.errors
    );
}

/// La correction proposée (déclarer la référence) compile.
#[test]
fn the_proposed_reference_compiles() {
    let src = format!(
        "{LISTS}
action new_list(name text) as
begin
  let l = insert into lists (owner, name) values (session.user_id, :name) returning id;
  insert into members (list_id, user_id, role) values (:l, session.user_id, 'owner');
end;
policy new_list: authenticated;"
    );
    let bad = run(&src);
    let fix = bad
        .errors
        .iter()
        .find(|e| e.code == "E0305")
        .map(|e| e.fix.clone())
        .unwrap_or_default();
    assert!(
        fix.contains("`list_id id not null references lists(id) on delete cascade`"),
        "{:#?}",
        bad.errors
    );
    let good = run(&src.replace(
        "  list_id id not null,\n",
        "  list_id id not null references lists(id) on delete cascade,\n",
    ));
    assert!(good.errors.is_empty(), "{:#?}", good.errors);
}

const STAFF: &str = "
enum srole ('client', 'staff', 'admin');
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  role srole not null default 'client',
  unique (user_id)
);
table notes (id id primary key, body text not null);
predicate is_client() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'client');
predicate is_staff() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role in ('staff', 'admin'));
predicate is_admin() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');
action client_note(body text) as begin insert into notes (body) values (:body); end;
policy client_note: is_client();
action staff_note(body text) as begin insert into notes (body) values (:body); end;
policy staff_note: is_staff();
";

/// L'inscription ordinaire écrit le défaut (qui a des droits) : admise.
#[test]
fn a_signup_writing_the_default_role_is_admitted() {
    let res = run(&format!(
        "{STAFF}
action register(email text, password text) as
begin
  let u = auth_signup(:email, :password);
  insert into profiles (user_id) values (:u);
end;
policy register: public;"
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

/// Une inscription publique qui écrit `'staff'` : refusée, la correction
/// propose aussi d'écrire le défaut.
#[test]
fn a_public_signup_writing_staff_is_refused() {
    let res = run(&format!(
        "{STAFF}
action join_staff(email text, password text) as
begin
  let u = auth_signup(:email, :password);
  insert into profiles (user_id, role) values (:u, 'staff');
end;
policy join_staff: public;"
    ));
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0305" && e.message.contains("action `join_staff`"));
    assert!(
        res.program.is_none() && e.is_some_and(|e| e.fix.contains("only its default `'client'`")),
        "{:#?}",
        res.errors
    );
}

/// Un administrateur qui crée un compte du personnel : la règle exige un
/// rôle suffisant, admise.
#[test]
fn an_admin_creating_a_staff_account_is_admitted() {
    let res = run(&format!(
        "{STAFF}
action add_staff(email text, password text) as
begin
  let u = auth_signup(:email, :password);
  insert into profiles (user_id, role) values (:u, 'staff');
end;
policy add_staff: is_admin();"
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

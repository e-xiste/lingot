//! La ligne fondatrice jugée par les épreuves (rapport n° 40, 8 décembre
//! 2026) : un `insert` de rôle est admis sans épreuve s'il est fondateur
//! pour chaque épreuve que passe la valeur écrite (`docs/02`, « Colonnes de
//! rôle », condition 2).

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"f40\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n";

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

fn refused(res: &lingot_check::Checked, action: &str) -> bool {
    res.program.is_none()
        && res
            .errors
            .iter()
            .any(|e| e.code == "E0305" && e.message.contains(&format!("action `{action}`")))
}

/// Deux clés : la liste et le dossier. L'épreuve les compare toutes deux.
const TWO_KEYS: &str = "
enum mrole ('reader', 'owner');
table lists (id id primary key, name text not null);
table folders (id id primary key, name text not null);
table members (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  folder_id id not null references folders(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  role mrole not null
);
predicate owns(l id, f id) as exists (select 1 from members m where m.list_id = :l and m.folder_id = :f and m.user_id = session.user_id and m.role = 'owner');
action rename(l id, f id, name text) as
begin update lists set name = :name where id = :l; end;
policy rename: owns(:l, :f);
";

/// Une seule clé créée (le dossier), l'autre existante (la liste) : le
/// n-uplet désigne une liste d'autrui, rien n'est fondé.
#[test]
fn one_created_key_out_of_two_founds_nothing() {
    let res = run(&format!(
        "{TWO_KEYS}
action grab(l id, name text) as
begin
  let f = insert into folders (name) values (:name) returning id;
  insert into members (list_id, folder_id, user_id, role) values (:l, :f, session.user_id, 'owner');
end;
policy grab: authenticated;"
    ));
    assert!(refused(&res, "grab"), "{:#?}", res.errors);
    assert!(
        res.errors.iter().any(|e| e
            .message
            .contains("`members.list_id`, which its role tests compare, does not receive a `lists` row")),
        "{:#?}",
        res.errors
    );
}

/// Les deux clés créées : fondatrice.
#[test]
fn every_key_created_founds_the_role() {
    let res = run(&format!(
        "{TWO_KEYS}
action create(name text) as
begin
  let l = insert into lists (name) values (:name) returning id;
  let f = insert into folders (name) values (:name) returning id;
  insert into members (list_id, folder_id, user_id, role) values (:l, :f, session.user_id, 'owner');
end;
policy create: authenticated;"
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

/// La liste est créée, mais le compte écrit n'est ni l'auteur ni un compte
/// créé : la ligne ne fonde rien.
#[test]
fn a_created_list_for_another_account_founds_nothing() {
    let res = run(&format!(
        "{TWO_KEYS}
action give(who id, name text) as
begin
  let l = insert into lists (name) values (:name) returning id;
  let f = insert into folders (name) values (:name) returning id;
  insert into members (list_id, folder_id, user_id, role) values (:l, :f, :who, 'owner');
end;
policy give: authenticated;"
    ));
    assert!(refused(&res, "give"), "{:#?}", res.errors);
}

const PROFILES: &str = "
enum srole ('client', 'staff');
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  role srole not null default 'client',
  unique (user_id)
);
table notes (id id primary key, body text not null);
predicate is_client() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'client');
predicate is_staff() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'staff');
action client_note(body text) as begin insert into notes (body) values (:body); end;
policy client_note: is_client();
action staff_note(body text) as begin insert into notes (body) values (:body); end;
policy staff_note: is_staff();
";

/// Rôle global : un compte connecté écrit sa ligne au défaut, compte neuf
/// ou non.
#[test]
fn a_signed_in_account_writing_the_default_global_role_is_admitted() {
    let res = run(&format!(
        "{PROFILES}
action enter() as begin insert into profiles (user_id) values (session.user_id); end;
policy enter: authenticated;"
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

/// Au-delà du défaut, refusé, et la correction propose le défaut.
#[test]
fn a_signed_in_account_writing_staff_is_refused() {
    let res = run(&format!(
        "{PROFILES}
action enter() as begin insert into profiles (user_id, role) values (session.user_id, 'staff'); end;
policy enter: authenticated;"
    ));
    assert!(refused(&res, "enter"), "{:#?}", res.errors);
}

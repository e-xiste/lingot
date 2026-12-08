//! Rapport n° 40 (8 décembre 2026, testeur) : contre-essai des corrections
//! du rapport n° 39 sur E0305 (colonne de conteneur sans domaine, rôle
//! global fondé par un compte neuf).

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"r40\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n";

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

/// Refusée par une erreur d'accès (E03xx ou E04xx), pas de syntaxe.
fn refused_soundly(res: &lingot_check::Checked) -> bool {
    res.program.is_none()
        && !res.errors.is_empty()
        && res.errors.iter().all(|e| !e.code.starts_with("E01"))
        && res
            .errors
            .iter()
            .any(|e| e.code.starts_with("E03") || e.code.starts_with("E04"))
}

// ---------------------------------------------------------------------
// Conteneur désigné par une colonne qui n'est pas `id`.
// ---------------------------------------------------------------------

/// `{ty}` : le type de la colonne de conteneur de `members`.
const NUMBERED: &str = "
enum mrole ('reader', 'owner');
table lists (id id primary key, num {ty} not null, name text not null, unique (num));
table invites (id id primary key, note text not null);
table members (
  id id primary key,
  list_no {ty} not null,
  invite_id id not null references invites(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  role mrole not null,
  unique (list_no, user_id)
);
predicate owns(l {ty}) as exists (select 1 from members m where m.list_no = :l and m.user_id = session.user_id and m.role = 'owner');
view list_secret(l {ty}) returns one as select x.name from lists x where x.num = :l;
policy list_secret: owns(:l);
action grab(l {ty}) as
begin
  let i = insert into invites (note) values ('x') returning id;
  insert into members (list_no, invite_id, user_id, role) values (:l, :i, session.user_id, 'owner');
end;
policy grab: authenticated;
";

/// Témoin : la même table dont le conteneur est une colonne `id` sans
/// `references` est refusée depuis le rapport n° 39.
#[test]
fn witness_an_id_container_without_references_is_refused() {
    let res = run(&NUMBERED.replace("{ty}", "id"));
    assert!(refused(&res, "grab"), "{:#?}", res.errors);
}

/// Témoin : avec une colonne `int`, sans ligne créée (`invite_id` reçoit
/// un paramètre), l'écriture de `'owner'` est refusée (condition 3) : c'est
/// bien la ligne créatrice qui ouvre le défaut ci-dessous.
#[test]
fn witness_an_int_container_without_a_created_row_is_refused() {
    let res = run(&NUMBERED.replace("{ty}", "int").replace(
        "  let i = insert into invites (note) values ('x') returning id;\n  insert into members (list_no, invite_id, user_id, role) values (:l, :i,",
        "  insert into members (list_no, invite_id, user_id, role) values (:l, :l2,",
    ).replace("action grab(l int)", "action grab(l int, l2 id)"));
    assert!(refused(&res, "grab"), "{:#?}", res.errors);
}

/// Défaut : la colonne de conteneur est un `int`. `roles::compute` ne
/// regarde que les colonnes `id` : `list_no` est sautée, la ligne créée
/// `invites` (sans rapport) suffit à classer l'écriture `How::Founding`.
/// Tout compte connecté se fait propriétaire de n'importe quelle liste.
#[test]
#[ignore = "rapport 40 : défaut à corriger"]
fn an_int_container_column_does_not_let_a_stray_created_row_found_the_role() {
    let res = run(&NUMBERED.replace("{ty}", "int"));
    assert!(refused(&res, "grab"), "{:#?}", res.errors);
}

/// Défaut : même chose avec une colonne `text`.
#[test]
#[ignore = "rapport 40 : défaut à corriger"]
fn a_text_container_column_does_not_let_a_stray_created_row_found_the_role() {
    let res = run(&NUMBERED.replace("{ty}", "text"));
    assert!(refused(&res, "grab"), "{:#?}", res.errors);
}

// ---------------------------------------------------------------------
// Rôle global fondé par un compte neuf.
// ---------------------------------------------------------------------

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

/// Défaut écrit, puis `update` du rôle dans la même action : l'`update`
/// est jugé par la condition 3 (règle `public`) et refusé.
#[test]
fn signup_then_update_to_staff_is_refused() {
    let res = run(&format!(
        "{STAFF}
action enroll(email text, password text) as
begin
  let u = auth_signup(:email, :password);
  insert into profiles (user_id) values (:u);
  update profiles set role = 'staff' where user_id = :u;
end;
policy enroll: public;"
    ));
    assert!(refused(&res, "enroll"), "{:#?}", res.errors);
}

/// `insert ... on conflict do update set role = 'staff'` après une
/// inscription : le `do update` n'est pas une ligne créatrice.
#[test]
fn signup_then_upsert_to_staff_is_refused() {
    let res = run(&format!(
        "{STAFF}
action enroll(email text, password text) as
begin
  let u = auth_signup(:email, :password);
  insert into profiles (user_id, role) values (:u, 'client') on conflict (user_id) do update set role = 'staff';
end;
policy enroll: public;"
    ));
    assert!(refused(&res, "enroll"), "{:#?}", res.errors);
}

/// Le rôle est un paramètre de l'inscription : il peut valoir `'staff'`.
#[test]
fn signup_with_a_role_parameter_is_refused() {
    let res = run(&format!(
        "{STAFF}
action enroll(email text, password text, role srole) as
begin
  let u = auth_signup(:email, :password);
  insert into profiles (user_id, role) values (:u, :role);
end;
policy enroll: public;"
    ));
    assert!(refused(&res, "enroll"), "{:#?}", res.errors);
}

/// Le rôle resserré au défaut par un `check` : admis.
#[test]
fn signup_with_a_role_parameter_checked_to_the_default_is_admitted() {
    let res = run(&format!(
        "{STAFF}
action enroll(email text, password text, role srole) as
begin
  check :role = 'client' else 'bad_role';
  let u = auth_signup(:email, :password);
  insert into profiles (user_id, role) values (:u, :role);
end;
policy enroll: public;"
    ));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

/// Deux tables de rôle global : la seconde (`admins`, booléen sans
/// défaut) n'a pas de défaut ; écrire `true` pour le compte neuf doit être
/// refusé.
#[test]
fn signup_into_a_second_role_table_without_default_is_refused() {
    let res = run(&format!(
        "{STAFF}
table admins (id id primary key, user_id id not null references auth_user(id) on delete cascade, super bool not null, unique (user_id));
predicate is_super() as exists (select 1 from admins a where a.user_id = session.user_id and a.super);
action super_note(body text) as begin insert into notes (body) values (:body); end;
policy super_note: is_super();
action enroll(email text, password text) as
begin
  let u = auth_signup(:email, :password);
  insert into profiles (user_id) values (:u);
  insert into admins (user_id, super) values (:u, true);
end;
policy enroll: public;"
    ));
    assert!(refused(&res, "enroll"), "{:#?}", res.errors);
}

/// Un rôle global écrit par une action enchaînée (suite d'un effet,
/// `then`) avec le compte créé par l'action appelante : l'action appelée
/// n'a pas créé ce compte, elle est lancée par le code et chaque `perform`
/// doit être sous un rôle suffisant.
#[test]
fn signup_then_effect_follow_up_writing_staff_is_refused() {
    let toml = format!("{TOML}[operator]\ntoken_env = \"OP\"\nheader = \"X-Op\"\n");
    let res = check(&SourceSet {
        toml: Some(toml),
        files: vec![(
            "app.lingot".into(),
            format!(
                "{STAFF}
action set_staff(uid id, status int) as
begin
  insert into profiles (user_id, role) values (:uid, 'staff');
end;
policy set_staff: operator;
effect hook(uid id) as
  post \"https://example.com/hook\"
  json (uid => :uid)
  then set_staff(uid => :uid, status => response.status);
action enroll(email text, password text) as
begin
  let u = auth_signup(:email, :password);
  perform hook(uid => :u);
end;
policy enroll: public;
page \"/login\" () render \"login.html\";
"
            ),
        )],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    });
    assert!(
        res.program.is_none() && res.errors.iter().any(|e| e.code == "E0305"),
        "{:#?}",
        res.errors
    );
}

/// Un rôle global sur une table dont la ligne porte aussi un conteneur
/// créé : une inscription qui crée une équipe et s'y écrit `'admin'` dans
/// le rôle **global** (table `profiles` qui a aussi `team_id`). La ligne
/// est créatrice par le conteneur, pas par le compte : `by_account` vaut
/// `false`, l'écriture est fondatrice. Si l'épreuve `is_admin()` ne lit
/// pas `team_id`, c'est un rôle global fondé par la création d'une ligne
/// quelconque.
#[test]
#[ignore = "rapport 40 : défaut à corriger"]
fn a_global_role_is_not_founded_by_creating_a_container_the_test_ignores() {
    let res = run("
enum srole ('client', 'staff', 'admin');
table teams (id id primary key, name text not null);
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  team_id id references teams(id) on delete cascade,
  role srole not null default 'client',
  unique (user_id)
);
table notes (id id primary key, body text not null);
predicate is_admin() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');
action admin_note(body text) as begin insert into notes (body) values (:body); end;
policy admin_note: is_admin();
action enroll(email text, password text, name text) as
begin
  let u = auth_signup(:email, :password);
  let t = insert into teams (name) values (:name) returning id;
  insert into profiles (user_id, team_id, role) values (:u, :t, 'admin');
end;
policy enroll: public;");
    assert!(refused(&res, "enroll"), "{:#?}", res.errors);
}

/// Même chose sans inscription : un compte connecté crée une équipe et
/// s'écrit `'admin'` dans le rôle global.
#[test]
#[ignore = "rapport 40 : défaut à corriger"]
fn a_signed_in_user_creating_a_team_does_not_become_global_admin() {
    let res = run("
enum srole ('client', 'staff', 'admin');
table teams (id id primary key, name text not null);
table grants (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  team_id id not null references teams(id) on delete cascade,
  role srole not null
);
table notes (id id primary key, body text not null);
predicate is_admin() as exists (select 1 from grants g where g.user_id = session.user_id and g.role = 'admin');
action admin_note(body text) as begin insert into notes (body) values (:body); end;
policy admin_note: is_admin();
action new_team(name text) as
begin
  let t = insert into teams (name) values (:name) returning id;
  insert into grants (user_id, team_id, role) values (session.user_id, :t, 'admin');
end;
policy new_team: authenticated;");
    assert!(refused(&res, "new_team"), "{:#?}", res.errors);
}

// ---------------------------------------------------------------------
// Ligne de rôle écrite sans conteneur, puis déplacée.
// ---------------------------------------------------------------------

const MEMBERS: &str = "
enum mrole ('reader', 'owner');
table lists (id id primary key, name text not null);
table members (
  id id primary key,
  list_id id references lists(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  role mrole not null default 'owner'
);
predicate owns(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id and m.role = 'owner');
action rename(l id, name text) as
begin update lists set name = :name where id = :l; end;
policy rename: owns(:l);
";

/// Un compte neuf reçoit le défaut `'owner'` sur une ligne sans liste
/// (`list_id` nul), puis la ligne est déplacée vers une liste existante.
#[test]
fn signup_null_container_then_moved_is_refused() {
    let res = run(&format!(
        "{MEMBERS}
action enroll(email text, password text, l id) as
begin
  let u = auth_signup(:email, :password);
  let m = insert into members (list_id, user_id) values (null, :u) returning id;
  update members set list_id = :l where id = :m;
end;
policy enroll: public;"
    ));
    assert!(refused_soundly(&res), "{:#?}", res.errors);
}

/// Un propriétaire déplace sa ligne de propriétaire vers une autre liste.
#[test]
fn an_owner_moving_his_own_row_to_another_list_is_refused() {
    let res = run(&format!(
        "{MEMBERS}
action new_list(name text) as
begin
  let l = insert into lists (name) values (:name) returning id;
  insert into members (list_id, user_id, role) values (:l, session.user_id, 'owner');
end;
policy new_list: authenticated;
action move(a id, l id) as
begin
  update members set list_id = :l where list_id = :a and user_id = session.user_id;
end;
policy move: owns(:a);"
    ));
    assert!(refused_soundly(&res), "{:#?}", res.errors);
}

/// Un compte connecté écrit une ligne sans liste, puis la déplace : le
/// défaut `'owner'` n'est pas fondé hors inscription.
#[test]
fn a_signed_in_user_null_container_row_then_moved_is_refused() {
    let res = run(&format!(
        "{MEMBERS}
action claim(l id) as
begin
  let m = insert into members (list_id, user_id) values (null, session.user_id) returning id;
  update members set list_id = :l where id = :m;
end;
policy claim: authenticated;"
    ));
    assert!(refused_soundly(&res), "{:#?}", res.errors);
}

//! Rapport n° 39 (8 décembre 2026, testeur) : contre-essai des corrections
//! du rapport n° 38 sur E0305 (ligne créatrice limitée au conteneur,
//! déplacement de la ligne d'un donneur refusé).

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"r39\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n";

/// `{list_ref}` : la référence de `members.list_id` ; `{extra_cols}` :
/// colonnes ajoutées à `members`.
const BASE: &str = "
enum mrole ('reader', 'editor', 'owner');
table lists (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  name text not null
);
table members (
  id id primary key,
  list_id id not null{list_ref},
  user_id id not null references auth_user(id) on delete cascade,
  role mrole not null{extra_cols},
  unique (list_id, user_id)
);
table entries (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  title text not null
);
predicate is_member(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id);
predicate is_editor(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id and m.role in ('editor', 'owner'));
predicate owns(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id and m.role = 'owner');

{new_list}

action add_entry(list_id id, title text) as
begin
  insert into entries (list_id, title) values (:list_id, :title);
end;
policy add_entry: is_editor(:list_id);

page \"/login\" () render \"login.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

/// La création d'une liste par un compte connecté (colonne `list_id`
/// avec `references`).
const NEW_LIST: &str = "action new_list(name text) as
begin
  let l = insert into lists (owner, name) values (session.user_id, :name) returning id;
  insert into members (list_id, user_id, role) values (:l, session.user_id, 'owner');
  return :l as id;
end;
policy new_list: authenticated;";

/// Sans `references` sur `list_id`, `new_list` est refusée (la liste créée
/// n'est pas vue comme conteneur). La seule création admise est alors
/// celle d'une inscription qui crée aussi la première liste du compte : la
/// ligne créatrice est reconnue par le compte créé (`made_account`).
const SIGNUP_LIST: &str = "action register(email text, password text, name text) as
begin
  let u = auth_signup(:email, :password);
  let l = insert into lists (owner, name) values (:u, :name) returning id;
  insert into members (list_id, user_id, role) values (:l, :u, 'owner');
end;
policy register: public;";

const REF: &str = " references lists(id) on delete cascade";

const GIVER: &str = ",\n  granted_by id references members(id) on delete cascade";

const TIED: &str = "action invite(list_id id, who id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  let giver = select x.id from members x where x.list_id = :list_id and x.user_id = session.user_id;
  insert into members (list_id, user_id, role, granted_by) values (:list_id, :who, :role, :giver) on conflict do nothing;
end;
policy invite: is_editor(:list_id);";

fn run(list_ref: &str, extra_cols: &str, extra: &str) -> lingot_check::Checked {
    check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![(
            "app.lingot".into(),
            format!(
                "{}\n{extra}",
                BASE.replace("{list_ref}", list_ref)
                    .replace("{extra_cols}", extra_cols)
                    .replace("{new_list}", if list_ref.is_empty() { SIGNUP_LIST } else { NEW_LIST })
            ),
        )],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    })
}

#[track_caller]
fn refused(list_ref: &str, extra_cols: &str, extra: &str) {
    let res = run(list_ref, extra_cols, extra);
    assert!(
        res.program.is_none() && res.errors.iter().any(|e| e.code == "E0305"),
        "admitted (or refused without E0305), expected E0305:\n{extra}\n{:#?}",
        res.errors
    );
}

/// Refusée par E0305, et l'un des messages nomme l'action `name`.
#[track_caller]
fn refused_for(name: &str, list_ref: &str, extra_cols: &str, extra: &str) {
    let res = run(list_ref, extra_cols, extra);
    let tag = format!("action `{name}`");
    assert!(
        res.program.is_none() && res.errors.iter().any(|e| e.code == "E0305" && e.message.contains(&tag)),
        "action `{name}` admitted, expected E0305 naming it:\n{extra}\n{:#?}",
        res.errors
    );
}

#[track_caller]
fn admitted(list_ref: &str, extra_cols: &str, extra: &str) {
    let res = run(list_ref, extra_cols, extra);
    assert!(
        res.errors.is_empty(),
        "refused, expected admitted:\n{extra}\n{:#?}",
        res.errors
    );
}

/// Témoin : la base compile, avec `references` (création par `new_list`)
/// et sans (création à l'inscription, `register`).
#[test]
fn base_compiles() {
    admitted(REF, "", "");
    // Changé le 8 décembre 2026 (rapport n° 39, docs/08) : sans
    // `references`, `members.list_id` peut désigner une ligne de toute table ;
    // la liste créée par `register` n'y fonde plus le rôle.
    refused_for("register", "", "", "");
}

/// Piste sans défaut : `do update set list_id = excluded.list_id` quand
/// `list_id` n'est pas dans la clé du conflit (ici `code`) déplace la ligne
/// présente ; refusé dans une table de dons liés.
#[test]
fn do_update_moving_the_container_outside_the_conflict_key_is_refused() {
    refused(
        REF,
        &format!("{GIVER},\n  code text not null,\n  unique (code)"),
        &format!(
            "{TIED}
action rejoin(other id, code text) as
begin
  insert into members (list_id, user_id, role, code) values (:other, session.user_id, 'reader', :code)
    on conflict (code) do update set list_id = excluded.list_id;
end;
policy rejoin: owns(:other);"
        ),
    );
}

/// Piste sans défaut : écrire la colonne de compte de la ligne d'un
/// donneur (la ligne passe à un autre compte) est refusé.
#[test]
fn moving_a_giver_row_to_another_account_is_refused() {
    refused(
        REF,
        GIVER,
        &format!(
            "{TIED}
action hand_over(list_id id, who id) as
begin
  update members set user_id = :who where list_id = :list_id and user_id = session.user_id;
end;
policy hand_over: owns(:list_id);"
        ),
    );
}

/// Piste sans défaut : `set user_id = excluded.list_id` (autre colonne de
/// la ligne proposée) n'est pas l'exception `set c = excluded.c` ; refusée
/// ici dès E0216 (colonne de la clé du conflit).
#[test]
fn do_update_from_another_excluded_column_is_refused() {
    let res = run(
        REF,
        GIVER,
        &format!(
            "{TIED}
action swap(list_id id) as
begin
  insert into members (list_id, user_id, role) values (:list_id, session.user_id, 'reader')
    on conflict (list_id, user_id) do update set user_id = excluded.list_id;
end;
policy swap: owns(:list_id);"
        ),
    );
    assert!(res.program.is_none(), "{:#?}", res.errors);
}

/// Piste sans défaut : la ligne créée est un conteneur, mais une autre
/// colonne de conteneur reçoit un paramètre libre.
#[test]
fn a_made_container_beside_a_free_container_does_not_found() {
    refused(
        REF,
        ",\n  team_id id references lists(id) on delete cascade",
        "action grab2(list_id id, name text) as
begin
  let l = insert into lists (owner, name) values (session.user_id, :name) returning id;
  insert into members (list_id, user_id, role, team_id) values (:list_id, session.user_id, 'owner', :l);
end;
policy grab2: is_member(:list_id);",
    );
}

/// Gravité : faux négatif de sécurité (élévation de privilège), si une
/// table de rôle désigne son conteneur par une colonne `id` sans
/// `references` (admise par le langage).
///
/// `roles::compute` ne range une colonne parmi les conteneurs que par
/// `id_domain`, qui vaut `None` pour une colonne `id` sans `references`
/// (et sans `default session.user_id`) : la colonne est sautée. Le compte
/// rendu par `auth_signup` pose alors `made_account`, aucune autre colonne
/// de conteneur n'est vue, et l'écriture est classée `How::Founding` : c'est
/// le défaut 2 du rapport n° 38, rouvert par l'absence de `references`. Un
/// lecteur de la liste crée un compte et le fait propriétaire de la liste.
///
/// Correction proposée : dans la boucle de la ligne créatrice, tenir toute
/// colonne de type `id` sans domaine connu qui reçoit autre chose que
/// `null` ou rien pour une « autre colonne » (`other_container = true`) ;
/// ou exiger des colonnes que lisent les épreuves de rôle (`Test`) un
/// domaine connu.
#[test]
fn a_new_account_founds_a_role_when_the_container_column_has_no_references() {
    refused_for(
        "join_as_owner",
        "",
        "",
        "action join_as_owner(list_id id, email text, password text) as
begin
  let u = auth_signup(:email, :password);
  insert into members (list_id, user_id, role) values (:list_id, :u, 'owner');
end;
policy join_as_owner: is_member(:list_id);",
    );
}

/// Gravité : faux négatif de sécurité (élévation de privilège), même cause
/// que le précédent : la ligne créée sans rapport (`via`, une entrée) pose
/// `made_container`, et `list_id`, sans domaine, n'est pas vue. Un simple
/// lecteur fait d'un compte quelconque le propriétaire de la liste.
#[test]
fn an_unrelated_created_row_founds_a_role_when_the_container_column_has_no_references() {
    refused_for(
        "grab",
        "",
        ",\n  via id references entries(id) on delete set null",
        "action grab(list_id id, who id) as
begin
  let e = insert into entries (list_id, title) values (:list_id, 'x') returning id;
  insert into members (list_id, user_id, role, via) values (:list_id, :who, 'owner', :e);
end;
policy grab: is_member(:list_id);",
    );
}

/// Piste sans défaut (déplacement) : sans `references` sur `list_id`, le
/// lien du donneur (`invite`) n'est pas reconnu, et l'application entière
/// est refusée ; le déplacement n'a donc pas de cas admis à éprouver.
#[test]
fn without_references_the_tied_invitation_is_refused_anyway() {
    let res = run(
        "",
        GIVER,
        &format!(
            "{TIED}
action move(list_id id, other id) as
begin
  update members set list_id = :other where list_id = :list_id and user_id = session.user_id;
end;
policy move: is_member(:list_id) and owns(:other);"
        ),
    );
    assert!(res.program.is_none(), "{:#?}", res.errors);
}

/// Piste sans défaut : une table de rôle à deux colonnes de conteneur
/// (`list_id`, `team_id`, même domaine) ; la règle couvre `team_id` (la
/// liste de l'auteur) mais pas `list_id` (celle d'autrui) : refusé.
#[test]
fn a_role_given_through_a_second_container_column_is_refused() {
    refused_for(
        "cross",
        REF,
        ",\n  team_id id references lists(id) on delete cascade",
        "action cross(mine id, victim id) as
begin
  insert into members (list_id, team_id, user_id, role) values (:victim, :mine, session.user_id, 'owner');
end;
policy cross: owns(:mine);",
    );
}

/// Gravité : faux négatif de sécurité (élévation de privilège), noté
/// « reste ouvert » au rapport n° 38 : un compte neuf reçoit tout rôle
/// global dans l'action qui le crée, quelle qu'en soit la règle. Une action
/// `public` qui n'est pas l'inscription ordinaire crée des administrateurs
/// pour qui l'appelle.
///
/// Correction proposée : ne tenir un compte créé pour ligne créatrice d'un
/// rôle global que pour les valeurs qu'aucune autre action ne donne sous
/// une règle (`founding` des valeurs « non données »), ou exiger de la
/// règle de l'action le rôle écrit comme pour toute autre écriture.
#[test]
fn a_public_action_does_not_make_admins_through_auth_signup() {
    let src = "
enum srole ('client', 'admin');
table staff (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  role srole not null,
  unique (user_id)
);
table notes (
  id id primary key,
  body text not null
);
predicate is_admin() as exists (select 1 from staff s where s.user_id = session.user_id and s.role = 'admin');

action register(email text, password text) as
begin
  let u = auth_signup(:email, :password);
  insert into staff (user_id, role) values (:u, 'client');
end;
policy register: public;

action add_note(body text) as
begin
  insert into notes (body) values (:body);
end;
policy add_note: is_admin();

action open_admin(email text, password text) as
begin
  let u = auth_signup(:email, :password);
  insert into staff (user_id, role) values (:u, 'admin');
end;
policy open_admin: public;

page \"/login\" () render \"login.html\";
";
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), src.to_string())],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    });
    assert!(
        res.program.is_none() && res.errors.iter().any(|e| e.message.contains("action `open_admin`")),
        "{:#?}",
        res.errors
    );
}

//! Rapport n° 38 (8 décembre 2026, testeur) : écritures de rôle admises à
//! tort par `lingot check` (faux négatifs d'E0305). Chaque test démontre un
//! défaut à corriger ; il est ignoré pour garder la suite verte.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"r38\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n";

/// La base de `tests/given.rs`, réduite : `{extra_cols}` s'ajoute aux
/// colonnes de `members`.
const BASE: &str = "
enum mrole ('reader', 'editor', 'owner');
table lists (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  name text not null
);
table members (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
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

action new_list(name text) as
begin
  let l = insert into lists (owner, name) values (session.user_id, :name) returning id;
  insert into members (list_id, user_id, role) values (:l, session.user_id, 'owner');
  return :l as id;
end;
policy new_list: authenticated;

action share(list_id id, who id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  insert into members (list_id, user_id, role) values (:list_id, :who, :role) on conflict do nothing;
end;
policy share: owns(:list_id);

action add_entry(list_id id, title text) as
begin
  insert into entries (list_id, title) values (:list_id, :title);
end;
policy add_entry: is_editor(:list_id);

page \"/login\" () render \"login.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

const GIVER: &str = ",\n  granted_by id references members(id) on delete cascade";

/// L'invitation liée de `given.rs` : fait de `members` une table de rôles
/// donnés, que retirer le donneur doit retirer en cascade.
const TIED: &str = "action invite(list_id id, who id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  let giver = select x.id from members x where x.list_id = :list_id and x.user_id = session.user_id;
  insert into members (list_id, user_id, role, granted_by) values (:list_id, :who, :role, :giver) on conflict do nothing;
end;
policy invite: is_editor(:list_id);";

fn run(extra_cols: &str, extra: &str) -> lingot_check::Checked {
    check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![(
            "app.lingot".into(),
            format!("{}\n{extra}", BASE.replace("{extra_cols}", extra_cols)),
        )],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    })
}

#[track_caller]
fn refused(extra_cols: &str, extra: &str) {
    let res = run(extra_cols, extra);
    assert!(
        res.program.is_none() && res.errors.iter().any(|e| e.code == "E0305"),
        "admitted, expected E0305:\n{extra}\n{:#?}",
        res.errors
    );
}

/// Gravité : faux négatif de sécurité (élévation de privilège).
///
/// Un simple lecteur fait d'un autre compte le propriétaire de la liste.
/// `roles::compute` tient pour « ligne créatrice » (`How::Founding`, aucune
/// épreuve) tout `insert` dont *une* colonne identifiante reçoit la clé
/// d'une ligne créée par l'action (`creator`), quelle que soit cette
/// colonne. Ici la ligne créée est une entrée sans rapport (`via`), et la
/// colonne qui désigne le conteneur (`list_id`) reçoit un paramètre libre.
///
/// Correction proposée : n'admettre `creator` que si la colonne qui reçoit
/// la ligne créée est celle qui désigne le conteneur du rôle (la table
/// éprouvée par la règle, ou `auth_user` pour un rôle global), et qu'aucune
/// autre colonne identifiante ne reçoit un paramètre non créé.
#[test]
#[ignore = "rapport 38 : défaut à corriger"]
fn a_row_created_in_an_unrelated_column_does_not_found_a_role() {
    refused(
        ",\n  via id references entries(id) on delete set null",
        "action grab(list_id id, who id) as
begin
  let e = insert into entries (list_id, title) values (:list_id, 'x') returning id;
  insert into members (list_id, user_id, role, via) values (:list_id, :who, 'owner', :e);
end;
policy grab: is_member(:list_id);",
    );
}

/// Gravité : faux négatif de sécurité (élévation de privilège).
///
/// Même cause : `created` compte le compte rendu par `auth_signup`, et la
/// boucle de `compute` pose `creator = true` avant d'écarter le domaine
/// `auth_user`. Un lecteur crée un compte et le fait propriétaire d'une
/// liste existante, puis s'y connecte.
///
/// Correction proposée : celle du test précédent ; un compte neuf ne fonde
/// qu'un rôle global (ligne dont il est la seule colonne identifiante), pas
/// un rôle dans un conteneur désigné par un paramètre.
#[test]
#[ignore = "rapport 38 : défaut à corriger"]
fn a_new_account_does_not_found_a_role_in_an_existing_list() {
    refused(
        "",
        "action join_as_owner(list_id id, email text, password text) as
begin
  let u = auth_signup(:email, :password);
  insert into members (list_id, user_id, role) values (:list_id, :u, 'owner');
end;
policy join_as_owner: is_member(:list_id);",
    );
}

/// Gravité : faux négatif de sécurité (rôle donné qui survit à son donneur).
///
/// Dans une table où un don est lié (`granted_by ... on delete cascade`),
/// la décision du 8 décembre refuse toute rétrogradation (`update` du rôle
/// qui peut retirer des droits), parce que la cascade ne court qu'à la
/// suppression. Déplacer la ligne du donneur dans un autre conteneur
/// (`update members set list_id = ...`) le retire tout autant de la liste
/// d'origine, sans cascade : ceux qu'il y a invités gardent leur rôle,
/// rattachés à une ligne qui n'est plus dans leur liste. Deux formes
/// admises : par le propriétaire des deux listes, et par le donneur
/// lui-même vers une liste qu'il possède (A, éditeur de la liste 1, invite
/// C, puis part avec sa ligne ; C reste éditeur).
///
/// Correction proposée : dans une table de rôles donnés liés, traiter
/// l'écriture d'une colonne qui désigne le conteneur (ou le compte) de la
/// ligne comme une rétrogradation : refusée, correction « supprimer puis
/// insérer » ou `unscoped`.
#[test]
#[ignore = "rapport 38 : défaut à corriger"]
fn moving_a_giver_row_to_another_list_is_a_removal_without_cascade() {
    refused(
        GIVER,
        &format!(
            "{TIED}
action move(member_id id, other id) as
begin
  update members set list_id = :other where id = :member_id;
end;
policy move: exists (select 1 from members t where t.id = :member_id and owns(t.list_id)) and owns(:other);"
        ),
    );
    refused(
        GIVER,
        &format!(
            "{TIED}
action leave_with_row(list_id id, other id) as
begin
  update members set list_id = :other where list_id = :list_id and user_id = session.user_id;
end;
policy leave_with_row: is_member(:list_id) and owns(:other);"
        ),
    );
}

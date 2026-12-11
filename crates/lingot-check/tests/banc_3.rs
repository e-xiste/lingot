//! Banc n° 3 (12 décembre 2026) : le rôle global prouvé.
//!
//! Une règle, ou une branche d'un `or`, qui exige un rôle global que
//! personne ne peut se donner (`roles::Globals`) couvre les écritures de
//! l'action sans `unscoped`. Chaque essai « refusé » montre qu'une écriture
//! qu'un compte sans le rôle peut atteindre reste une E0305.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"b3\"\n[data]\npath = \"data/b.redb\"\n";

const SCHEMA: &str = "
enum role ('member', 'staff', 'admin');
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  role role not null default 'member',
  unique (user_id)
);
table items (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table parts (
  id id primary key,
  item_id id not null references items(id) on delete cascade,
  label text not null
);
predicate is_admin() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');
predicate is_staff() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role in ('staff', 'admin'));
predicate is_member() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'member');
predicate owns(item_id id) as
  exists (select 1 from items i where i.id = :item_id and i.owner = session.user_id);
predicate can_manage(item_id id) as owns(:item_id) or is_admin();
view parts_of(item_id id) as select p.id, p.label from parts p where p.item_id = :item_id order by p.id limit 50;
policy parts_of: can_manage(:item_id);
action enroll() as begin
  insert into profiles (user_id) values (session.user_id) on conflict do nothing;
end;
policy enroll: authenticated;
";

fn app(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), format!("{SCHEMA}{extra}"))],
        ..Default::default()
    }
}

fn ok(extra: &str) -> lingot_check::ir::Program {
    let r = check(&app(extra));
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
    r.program.expect("a program")
}

/// L'action nommée est refusée par E0305 ; rend le message et la correction.
fn refused(extra: &str, action: &str) -> (String, String) {
    let r = check(&app(extra));
    let e = r
        .errors
        .iter()
        .find(|e| e.code == "E0305" && e.message.contains(&format!("`{action}`")))
        .unwrap_or_else(|| panic!("no E0305 for `{action}`: {:#?}", r.errors));
    assert!(!e.fix.is_empty());
    (e.message.clone(), e.fix.clone())
}

const RENAME: &str = "
action rename(item_id id, name text) as begin
  update items set name = :name where id = :item_id;
end;
";

// --- Accepté ----------------------------------------------------------------

#[test]
fn a_branch_that_requires_a_proven_global_role_covers_the_write() {
    let p = ok(&format!("{RENAME}policy rename: can_manage(:item_id);"));
    // `lingot access` nomme le rôle et les actions qu'il couvre.
    let text = lingot_check::report::access_text(&p);
    assert!(
        text.contains("global role proven: profiles.role = 'admin'") && text.contains("these actions name: rename"),
        "{text}"
    );
    assert!(!text.contains("actions with `unscoped` writes"), "{text}");
}

#[test]
fn a_rule_that_is_only_the_role_covers_every_write_of_the_action() {
    ok("
action purge(item_id id, owner id) as begin
  delete from parts where item_id = :item_id;
  delete from items where id = :item_id;
  update items set name = '' where owner = :owner;
end;
policy purge: is_admin();");
    // Un rôle plus large, prouvé lui aussi.
    ok(&format!("{RENAME}policy rename: is_staff();"));
    // `and` : un terme suffit.
    ok(&format!("{RENAME}policy rename: is_admin() and :name <> '';"));
}

#[test]
fn the_role_inside_an_exists_covers_through_each_branch_of_its_or() {
    // `can_manage(p.item_id)` : le lien pour le propriétaire, le rôle pour
    // l'administrateur, à l'intérieur de l'`exists`.
    ok("
action relabel(part_id id, label text) as begin
  update parts set label = :label where id = :part_id;
end;
policy relabel: exists (select 1 from parts p where p.id = :part_id and can_manage(p.item_id));
action drop_part(part_id id) as begin
  delete from parts where id = :part_id;
end;
policy drop_part: exists (select 1 from parts p where p.id = :part_id and can_manage(p.item_id));");
}

#[test]
fn a_row_put_into_a_guarded_container_is_covered_too() {
    ok("
action add_part(item_id id, label text) as begin
  insert into parts (item_id, label) values (:item_id, :label);
end;
policy add_part: can_manage(:item_id);");
}

#[test]
fn an_administrator_may_give_the_role_and_it_stays_proven() {
    ok(&format!(
        "{RENAME}policy rename: can_manage(:item_id);
action set_role(profile_id id, role role) as begin
  update profiles set role = :role where id = :profile_id;
end;
policy set_role: is_admin() unscoped (profiles);"
    ));
    // (`unscoped (profiles)` : le rôle donné survit à qui l'a donné, règle
    // du 8 décembre 2026, inchangée. La règle de `set_role` exige le rôle :
    // il reste prouvé.)
}

// --- Refusé -----------------------------------------------------------------

#[test]
fn without_the_role_branch_nothing_changed() {
    let (msg, _) = refused(&format!("{RENAME}policy rename: authenticated;"), "rename");
    assert!(msg.contains("does not control"), "{msg}");
}

#[test]
fn a_role_every_account_gets_proves_nothing() {
    // `member` est le défaut de la colonne : chacun l'a.
    refused(
        &format!("{RENAME}policy rename: owns(:item_id) or is_member();"),
        "rename",
    );
    refused(&format!("{RENAME}policy rename: is_member();"), "rename");
}

#[test]
fn a_role_a_user_can_give_to_themselves_proves_nothing() {
    // Une action sans rôle écrit la colonne de rôle sous `unscoped` : son
    // auteur en répond, mais le rôle n'est plus prouvé.
    let free = "
action promote(profile_id id) as begin
  update profiles set role = 'admin' where id = :profile_id;
end;
policy promote: authenticated unscoped (profiles);";
    refused(&format!("{RENAME}policy rename: can_manage(:item_id);{free}"), "rename");
    refused(&format!("{RENAME}policy rename: is_admin();{free}"), "rename");
    // `is_staff` accepte aussi `admin`, que `promote` donne.
    refused(&format!("{RENAME}policy rename: is_staff();{free}"), "rename");
    // Une valeur choisie par l'appelant.
    let chosen = "
action become(role role) as begin
  update profiles set role = :role where user_id = session.user_id;
end;
policy become: authenticated unscoped (profiles);";
    refused(
        &format!("{RENAME}policy rename: can_manage(:item_id);{chosen}"),
        "rename",
    );
    // Bornée hors du rôle exigé : le rôle reste prouvé.
    let bounded = "
action become(role role) as begin
  check :role in ('member') else 'bad_role';
  update profiles set role = :role where user_id = session.user_id;
end;
policy become: authenticated;";
    ok(&format!("{RENAME}policy rename: can_manage(:item_id);{bounded}"));
}

#[test]
fn a_role_given_by_a_lesser_role_proves_nothing() {
    // `staff` nomme des administrateurs : `is_admin` n'est plus prouvé,
    // `is_staff` (qui accepte les deux) le reste.
    let lesser = "
action name_admin(profile_id id) as begin
  update profiles set role = 'admin' where id = :profile_id;
end;
policy name_admin: is_staff() unscoped (profiles);";
    refused(
        &format!("{RENAME}policy rename: can_manage(:item_id);{lesser}"),
        "rename",
    );
}

#[test]
fn moving_the_account_of_a_role_row_proves_nothing() {
    // Prendre la ligne d'un administrateur : la colonne de compte s'écrit
    // sans le rôle.
    let take = "
action take(profile_id id) as begin
  update profiles set user_id = session.user_id where id = :profile_id;
end;
policy take: authenticated unscoped (profiles);";
    refused(&format!("{RENAME}policy rename: can_manage(:item_id);{take}"), "rename");
}

#[test]
fn a_role_tied_to_a_container_is_not_global() {
    // Propriétaire d'une liste quelconque : chacun le devient en créant la
    // sienne.
    let lists = "
table lists (id id primary key, name text not null);
table members (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  level role not null default 'member',
  unique (list_id, user_id)
);
action create_list(name text) as begin
  let l = insert into lists (name) values (:name) returning id;
  insert into members (list_id, user_id, level) values (:l, session.user_id, 'admin');
end;
policy create_list: authenticated;
";
    refused(
        &format!(
            "{lists}{RENAME}policy rename: owns(:item_id) or exists (select 1 from members m where m.user_id = session.user_id and m.level = 'admin');"
        ),
        "rename",
    );
}

#[test]
fn a_branch_without_the_role_must_still_control_the_row() {
    refused(&format!("{RENAME}policy rename: is_admin() or :name <> '';"), "rename");
    refused(
        &format!("{RENAME}policy rename: is_admin() or not is_member();"),
        "rename",
    );
    refused(&format!("{RENAME}policy rename: not is_admin();"), "rename");
    // Dans l'`exists` : la branche sans rôle ne relie la ligne à personne.
    refused(
        "
action relabel(part_id id, label text) as begin
  update parts set label = :label where id = :part_id;
end;
policy relabel: exists (select 1 from parts p where p.id = :part_id and (p.label = 'open' or is_admin()));",
        "relabel",
    );
}

#[test]
fn two_account_columns_in_the_role_table_prove_nothing() {
    let r = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![(
            "app.lingot".into(),
            format!(
                "{}{RENAME}policy rename: can_manage(:item_id);",
                SCHEMA.replace(
                    "  role role not null default 'member',",
                    "  role role not null default 'member',\n  named_by id references auth_user(id) on delete set null,"
                )
            ),
        )],
        ..Default::default()
    });
    assert!(
        r.errors
            .iter()
            .any(|e| e.code == "E0305" && e.message.contains("`rename`")),
        "{:#?}",
        r.errors
    );
}

#[test]
fn the_password_of_another_account_still_needs_its_exemption() {
    let reset = "
action reset(user_id id, password text) as begin
  auth_set_password(:user_id, :password);
end;
";
    refused(&format!("{reset}policy reset: is_admin();"), "reset");
    ok(&format!("{reset}policy reset: is_admin() unscoped (auth_user);"));
}

#[test]
fn an_exemption_the_role_made_useless_is_a_note_that_says_what_to_write() {
    // Une application d'avant compile sans changement : une note, pas une
    // erreur.
    let p = ok(&format!(
        "{RENAME}policy rename: can_manage(:item_id) unscoped (items);"
    ));
    let notes = lingot_check::report::unneeded_unguarded_notes(&p);
    assert_eq!(notes.len(), 1, "{notes:#?}");
    assert!(
        notes[0].contains("action `rename` declares `unscoped (items)`")
            && notes[0].contains("write `policy rename: can_manage(:item_id);`"),
        "{notes:#?}"
    );
}

#[test]
fn an_exemption_of_precaution_is_still_refused_and_says_what_to_write() {
    // Sans rôle : la dérogation de précaution reste une erreur, et la
    // correction donne la ligne à écrire, celle qui sert conservée.
    let (msg, fix) = refused(
        "
action clear(item_id id) as begin
  delete from parts where item_id = :item_id;
  update items set name = '' where id = :item_id and owner = session.user_id;
end;
policy clear: authenticated unscoped (parts, items);",
        "clear",
    );
    assert!(msg.starts_with("`unscoped` names `items`"), "{msg}");
    assert!(
        fix.starts_with("remove it from `unscoped`: write `policy clear: authenticated unscoped (parts);`"),
        "{fix}"
    );
}

#[test]
fn one_error_per_cause_when_the_role_is_not_proven() {
    // Trois actions comptent sur un rôle que `promote` laisse prendre : une
    // seule E0305, qui nomme la cause et liste les places.
    let r = check(&app(&format!(
        "{RENAME}policy rename: can_manage(:item_id);
action relabel(part_id id, label text) as begin
  update parts set label = :label where id = :part_id;
end;
policy relabel: exists (select 1 from parts p where p.id = :part_id and can_manage(p.item_id));
action wipe(item_id id) as begin
  delete from items where id = :item_id;
end;
policy wipe: is_admin();
action promote(profile_id id) as begin
  update profiles set role = 'admin' where id = :profile_id;
end;
policy promote: authenticated unscoped (profiles);"
    )));
    let e: Vec<_> = r
        .errors
        .iter()
        .filter(|e| e.message.contains("not covered"))
        .collect();
    assert_eq!(e.len(), 1, "{:#?}", r.errors);
    let (m, f) = (&e[0].message, &e[0].fix);
    assert!(
        m.starts_with("3 write(s) are not covered: their policy counts on the global role `profiles.role = 'admin'`, which is not proven: action `promote` may write that role"),
        "{m}"
    );
    for place in ["action `rename` (app.lingot:", "action `relabel` (app.lingot:", "action `wipe` (app.lingot:"] {
        assert!(m.contains(place), "{m}");
    }
    assert!(f.starts_with("make the policy of action `promote` require the role"), "{f}");
    assert!(m.len() + f.len() < 1100, "{} + {}", m.len(), f.len());
}

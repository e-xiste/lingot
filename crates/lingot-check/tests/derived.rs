//! Droits dérivés (7 décembre 2026) : une règle d'accès ne s'appuie pas sur
//! une table remplie grâce à l'autorité d'une autre (une épingle posée sous
//! `is_member`), dont les lignes survivraient au retrait du membre ; sauf si
//! chaque ligne suit, par `references ... on delete cascade`, la ligne de
//! membre dont elle vient. Sinon, toute règle qui s'y appuie est refusée
//! (E0305).

use lingot_check::report::{access_json, access_text};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"derived\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n";

const BASE: &str = "
table lists (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table members (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  unique (list_id, user_id)
);
table entries (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  title text not null
);
predicate is_member(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id);
predicate owns(l id) as exists (select 1 from lists x where x.id = :l and x.owner = session.user_id);

action new_list(name text) as
begin
  let l = insert into lists (name) values (:name) returning id;
  insert into members (list_id, user_id) values (:l, session.user_id);
  return :l as id;
end;
policy new_list: authenticated;

action share(list_id id, who id) as
begin
  insert into members (list_id, user_id) values (:list_id, :who) on conflict do nothing;
end;
policy share: is_member(:list_id);

action unshare(list_id id, who id) as
begin
  delete from members where list_id = :list_id and user_id = :who;
end;
policy unshare: owns(:list_id);

action add_entry(list_id id, title text) as
begin
  insert into entries (list_id, title) values (:list_id, :title);
end;
policy add_entry: is_member(:list_id);

view entries_of(list_id id) as
  select e.id, e.title from entries e where e.list_id = :list_id order by e.id limit 100;
policy entries_of: is_member(:list_id);

page \"/login\" () render \"login.html\";
";

/// Une épingle posée par un membre, sans lien avec sa ligne de membre.
const PINS: &str = "
table pins (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  list_id id not null references lists(id) on delete cascade,
  unique (owner, list_id)
);
action pin(list_id id) as
begin
  insert into pins (list_id) values (:list_id) on conflict do nothing;
end;
policy pin: is_member(:list_id);
";

/// Deux règles qui s'appuient sur l'épingle : une vue, une action.
const BY_PIN: &str = "
predicate pinned(l id) as exists (select 1 from pins p where p.list_id = :l and p.owner = session.user_id);
view pinned_entries(list_id id) as
  select e.id, e.title from entries e where e.list_id = :list_id order by e.id limit 100;
policy pinned_entries: pinned(:list_id);
action retitle(list_id id, id id, title text) as
begin
  update entries set title = :title where id = :id and list_id = :list_id;
end;
policy retitle: pinned(:list_id);
";

/// L'épingle tenue par sa ligne de membre, en cascade.
const PINS_CASCADE: &str = "
table pins (
  id id primary key,
  member_id id not null references members(id) on delete cascade,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  list_id id not null references lists(id) on delete cascade,
  unique (owner, list_id)
);
action pin(list_id id) as
begin
  insert into pins (member_id, list_id)
    select m.id, m.list_id from members m where m.list_id = :list_id and m.user_id = session.user_id
    on conflict do nothing;
end;
policy pin: is_member(:list_id);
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

/// Refusé : chaque erreur est une E0305 sur une règle qui s'appuie sur
/// `pins`, et nomme l'écriture dérivée.
#[track_caller]
fn refused(extra: &str) -> Vec<lingot_syntax::Diagnostic> {
    let res = check(&app(extra));
    assert!(res.program.is_none(), "{extra}");
    assert!(!res.errors.is_empty());
    for e in &res.errors {
        assert_eq!(e.code, "E0305", "{e:?}");
        assert!(!e.fix.is_empty() && e.line > 0, "{e:?}");
        assert!(e.message.contains(" relies on `pins` (through `pins."), "{e:?}");
        assert!(e.message.contains("action `pin` (app.lingot:"), "{e:?}");
    }
    res.errors
}

#[test]
fn a_rule_that_relies_on_a_pin_made_under_membership_is_refused() {
    let errs = refused(&format!("{PINS}{BY_PIN}"));
    // La vue et l'action, chacune une fois.
    assert_eq!(errs.len(), 2, "{errs:#?}");
    let view = errs
        .iter()
        .find(|e| e.message.contains("of view `pinned_entries`"))
        .expect("the view");
    assert!(errs.iter().any(|e| e.message.contains("of action `retitle`")));
    for part in [
        "the policy `pinned(:list_id)` of view `pinned_entries` relies on `pins` (through `pins.list_id`)",
        "writes `:list_id` into `pins.list_id` under its policy `is_member(:list_id)`, which draws that right from `members`",
        "the row of `pins` stays",
    ] {
        assert!(view.message.contains(part), "{part}\n{view:?}");
    }
    for part in [
        "rely on the table that carries the authority instead of `pins`: `policy pinned_entries: is_member(:list_id);`",
        "declare `member_id id not null references members(id) on delete cascade` in `table pins`",
        "`insert into pins (member_id, list_id, owner, ...) select x.id, x.list_id, x.user_id, ... from members x where x.list_id = :list_id and x.user_id = session.user_id`",
    ] {
        assert!(view.fix.contains(part), "{part}\n{view:?}");
    }
}

#[test]
fn the_proposed_fix_compiles_as_it_is() {
    let src = format!("{PINS}{BY_PIN}");
    let errs = refused(&src);
    let mut fixed = src.clone();
    for e in &errs {
        let start = e.fix.find("`policy ").expect("a rule") + 1;
        let end = start + e.fix[start..].find(";`").unwrap() + 1;
        let rule = &e.fix[start..end];
        let name = rule["policy ".len()..].split(':').next().unwrap();
        let old = format!("policy {name}: pinned(:list_id);");
        assert!(fixed.contains(&old), "{old}");
        fixed = fixed.replace(&old, rule);
    }
    ok(&fixed);
}

#[test]
fn a_pin_tied_to_its_member_row_by_cascade_is_kept() {
    let p = ok(&format!("{PINS_CASCADE}{BY_PIN}"));
    let text = access_text(&p);
    assert!(
        text.contains("  derived kept: pins (by `pins.member_id`): action `pin` (app.lingot:"),
        "{text}"
    );
    assert!(text.contains("references `members` on delete cascade"), "{text}");
    let json = access_json(&p);
    assert!(
        json.contains("{\"name\":\"pins.member_id\",\"kind\":\"derived\",\"trusted\":true,"),
        "{json}"
    );
    // La même ligne désignée par un paramètre que la règle lie à la ligne
    // de membre de l'utilisateur.
    ok(&format!(
        "{}{BY_PIN}",
        PINS_CASCADE.replace(
            "action pin(list_id id) as
begin
  insert into pins (member_id, list_id)
    select m.id, m.list_id from members m where m.list_id = :list_id and m.user_id = session.user_id
    on conflict do nothing;
end;
policy pin: is_member(:list_id);",
            "action pin(member_id id, list_id id) as
begin
  insert into pins (member_id, list_id) values (:member_id, :list_id) on conflict do nothing;
end;
policy pin: exists (select 1 from members m where m.id = :member_id and m.list_id = :list_id and m.user_id = session.user_id);"
        )
    ));
}

#[test]
fn a_cascade_that_does_not_follow_the_member_row_is_refused() {
    // La ligne de membre d'une autre liste : son retrait ne retire rien.
    refused(&format!(
        "{}{BY_PIN}",
        PINS_CASCADE.replace(
            "action pin(list_id id) as
begin
  insert into pins (member_id, list_id)
    select m.id, m.list_id from members m where m.list_id = :list_id and m.user_id = session.user_id
    on conflict do nothing;
end;
policy pin: is_member(:list_id);",
            "action pin(member_id id, list_id id) as
begin
  insert into pins (member_id, list_id) values (:member_id, :list_id) on conflict do nothing;
end;
policy pin: is_member(:list_id) and exists (select 1 from members m where m.id = :member_id and m.user_id = session.user_id);"
        )
    ));
    // Sans cascade : le membre ne peut pas être retiré tant qu'elle existe,
    // mais rien ne l'oblige ; refusé.
    refused(&format!(
        "{}{BY_PIN}",
        PINS_CASCADE.replace(
            "references members(id) on delete cascade",
            "references members(id) on delete restrict"
        )
    ));
    // Une action qui réécrit la colonne en cascade.
    refused(&format!(
        "{PINS_CASCADE}{BY_PIN}
action move_pin(id id, member_id id) as
begin
  update pins set member_id = :member_id where id = :id and owner = session.user_id;
end;
policy move_pin: exists (select 1 from members m where m.id = :member_id and m.user_id = session.user_id);"
    ));
}

#[test]
fn a_rule_that_reads_the_primary_table_is_admitted() {
    // L'épingle sous `is_member`, lue derrière `is_member` : rien ne
    // s'appuie sur elle.
    let p = ok(&format!(
        "{PINS}
view my_pins(list_id id) as
  select p.id from pins p where p.list_id = :list_id and p.owner = session.user_id order by p.id limit 100;
policy my_pins: is_member(:list_id);
action unpin(id id) as
begin
  delete from pins where id = :id and owner = session.user_id;
end;
policy unpin: exists (select 1 from pins p where p.id = :id and p.owner = session.user_id);"
    ));
    let text = access_text(&p);
    assert!(!text.contains("derived"), "{text}");
}

#[test]
fn a_pin_made_by_the_owner_of_the_list_is_not_derived() {
    // La propriété du conteneur ne se retire pas : l'épingle qu'elle
    // justifie n'en dérive pas.
    ok(&format!(
        "{}{BY_PIN}",
        PINS.replace("policy pin: is_member(:list_id);", "policy pin: owns(:list_id);")
    ));
}

#[test]
fn a_membership_refilled_from_a_pin_is_refused() {
    // Un membre épingle, est retiré, puis se réinscrit depuis son épingle :
    // `members` n'est plus une table primaire, et toute règle qui s'y
    // appuie est refusée.
    let res = check(&app(&format!(
        "{PINS}
action rejoin(list_id id) as
begin
  insert into members (list_id, user_id)
    select p.list_id, session.user_id from pins p where p.list_id = :list_id and p.owner = session.user_id
    on conflict do nothing;
end;
policy rejoin: authenticated;"
    )));
    assert!(res.program.is_none());
    let e = res
        .errors
        .iter()
        .find(|e| {
            e.message
                .contains("of view `entries_of` relies on `members` (through `members.list_id`)")
        })
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(e.message.contains("action `rejoin` (app.lingot:"), "{e:?}");
    assert!(e.message.contains("which draws that right from `pins`"), "{e:?}");
}

#[test]
fn a_member_who_invites_keeps_the_table_primary() {
    // `share` sous `is_member` : `members` se justifie par elle-même.
    let p = ok("");
    let text = access_text(&p);
    assert!(!text.contains("derived"), "{text}");
}

// Le 8 décembre 2026 : la recherche des tables de preuve lit toute la
// règle, `exists` à toute profondeur (sous `or`, `case`, `not`, dans une
// autre requête, `left join`, sous-requête de valeur), égalités sous `or`
// comprises, corrélations suivies.

/// Une vue sur les entrées, sous la règle `rule`.
fn view_with(rule: &str) -> String {
    format!(
        "{PINS}
predicate pinned(l id) as exists (select 1 from pins p where p.list_id = :l and p.owner = session.user_id);
view pinned_entries(list_id id) as
  select e.id from entries e where e.list_id = :list_id order by e.id limit 100;
policy pinned_entries: {rule};"
    )
}

/// La même erreur que pour la règle simple : la table, l'écriture dérivée,
/// la table d'autorité ; et la correction qui lit `members`.
#[track_caller]
fn refused_like_plain(src: &str, unit: &str) -> lingot_syntax::Diagnostic {
    let res = check(&app(src));
    assert!(res.program.is_none(), "{src}");
    let errs = res.errors;
    for e in &errs {
        assert_eq!(e.code, "E0305", "{e:?}");
        assert!(!e.fix.is_empty() && e.line > 0, "{e:?}");
    }
    let e = errs
        .iter()
        .find(|e| {
            e.message.contains(&format!("of {unit} relies on "))
                && e.message.contains("`pins` (through `pins.list_id`)")
        })
        .unwrap_or_else(|| panic!("{errs:#?}"));
    for part in [
        "`pins` (through `pins.list_id`), whose rows are derived from the authority of another table and outlive it",
        "action `pin` (app.lingot:",
        "writes `:list_id` into `pins.list_id` under its policy `is_member(:list_id)`, which draws that right from `members`",
        "the row of `pins` stays",
    ] {
        assert!(e.message.contains(part), "{part}\n{e:?}");
    }
    let name = unit.split('`').nth(1).unwrap();
    assert!(
        e.fix.contains(&format!(
            "rely on the table that carries the authority instead of `pins`: `policy {name}: is_member(:list_id);`"
        )),
        "{e:?}"
    );
    e.clone()
}

#[test]
fn every_variant_of_a_rule_on_a_pin_is_refused() {
    // La règle simple, par prédicat, une action, sous `or` de la règle.
    let plain = refused_like_plain(
        &view_with("exists (select 1 from pins p where p.list_id = :list_id and p.owner = session.user_id)"),
        "view `pinned_entries`",
    );
    assert!(
        plain
            .message
            .ends_with("this policy would still grant access through it")
    );
    refused_like_plain(&view_with("pinned(:list_id)"), "view `pinned_entries`");
    refused_like_plain(&format!("{PINS}{BY_PIN}"), "action `retitle`");
    refused_like_plain(
        &view_with(
            "owns(:list_id) or exists (select 1 from pins p where p.list_id = :list_id and p.owner = session.user_id)",
        ),
        "view `pinned_entries`",
    );
}

/// La règle du défaut constaté : l'épingle sous un `or` à l'intérieur de la
/// requête, corrélée à la liste désignée par `:list_id`.
const OR_INSIDE: &str = "exists (select 1 from lists x where x.id = :list_id and (x.owner = session.user_id or exists (select 1 from pins p where p.list_id = x.id and p.owner = session.user_id)))";

#[test]
fn a_pin_under_an_or_inside_the_query_is_refused() {
    let src = view_with(OR_INSIDE);
    let e = refused_like_plain(&src, "view `pinned_entries`");
    assert!(
        e.message.ends_with("this policy would still grant access through it"),
        "{e:?}"
    );
    // La correction, appliquée telle quelle, compile.
    ok(&src.replace(
        &format!("policy pinned_entries: {OR_INSIDE};"),
        "policy pinned_entries: is_member(:list_id);",
    ));
}

#[test]
fn an_action_under_an_or_inside_the_query_gets_the_derived_error_too() {
    let src = format!(
        "{PINS}
action edit_entry(list_id id, id id, title text) as
begin
  update entries set title = :title where id = :id and list_id = :list_id;
end;
policy edit_entry: {OR_INSIDE};"
    );
    let res = check(&app(&src));
    assert!(res.program.is_none());
    // L'erreur générale des écritures (`or` ne couvre pas une écriture), et
    // celle des droits dérivés.
    assert!(
        res.errors
            .iter()
            .any(|e| e.message.contains("action `edit_entry` updates rows of `entries`")),
        "{:#?}",
        res.errors
    );
    let d = res
        .errors
        .iter()
        .find(|e| {
            e.message
                .contains("of action `edit_entry` relies on `pins` (through `pins.list_id`)")
        })
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(d.message.contains("which draws that right from `members`"), "{d:?}");
    assert!(d.fix.contains("`policy edit_entry: is_member(:list_id);`"), "{d:?}");
    ok(&src.replace(
        &format!("policy edit_entry: {OR_INSIDE};"),
        "policy edit_entry: is_member(:list_id);",
    ));
}

#[test]
fn a_pin_at_any_depth_of_the_rule_is_refused() {
    for rule in [
        // Sous `case`.
        "is_member(:list_id) or exists (select 1 from lists x where x.id = :list_id and case when x.name = 'a' then exists (select 1 from pins p where p.list_id = x.id and p.owner = session.user_id) else false end)",
        // Deux requêtes plus bas, corrélée à une ligne intermédiaire (une
        // entrée, elle-même lue comme preuve : elle est écrite sous
        // `is_member`).
        "exists (select 1 from lists x where x.id = :list_id and (x.owner = session.user_id or exists (select 1 from entries e where e.list_id = x.id and (e.title = 'a' or exists (select 1 from pins p where p.list_id = e.list_id and p.owner = session.user_id)))))",
        "exists (select 1 from lists x where x.id = :list_id and (x.owner = session.user_id or exists (select 1 from members m where m.list_id = x.id and (m.user_id = session.user_id or exists (select 1 from pins p where p.list_id = m.list_id and p.owner = session.user_id)))))",
        // Égalité sous un `or` de la requête.
        "exists (select 1 from pins p where p.owner = session.user_id and (p.list_id = :list_id or p.list_id = :list_id))",
        // `left join` dont la ligne décide.
        "exists (select 1 from lists x left join pins p on p.list_id = x.id and p.owner = session.user_id where x.id = :list_id and (x.owner = session.user_id or p.id is not null))",
        // Prédicat sous `or` dans une requête.
        "exists (select 1 from lists x where x.id = :list_id and (x.owner = session.user_id or pinned(x.id)))",
        // Double négation.
        "not (not exists (select 1 from pins p where p.list_id = :list_id and p.owner = session.user_id))",
    ] {
        refused_like_plain(&view_with(rule), "view `pinned_entries`");
    }
}

#[test]
fn a_pin_read_under_not_is_refused_too() {
    // Au plus strict : une ligne restée après le retrait décide encore de
    // l'accès, même si elle ne l'accorde pas.
    let e = refused_like_plain(
        &view_with(
            "is_member(:list_id) and not exists (select 1 from pins p where p.list_id = :list_id and p.owner = session.user_id)",
        ),
        "view `pinned_entries`",
    );
    assert!(
        e.message
            .ends_with("this policy would still decide access by it (it reads that table under `not`)"),
        "{e:?}"
    );
}

#[test]
fn ownership_and_membership_read_deep_are_admitted() {
    // Rien d'une table dérivée : la propriété et l'appartenance, sous `or`
    // dans la requête, restent admises.
    ok(&view_with(
        "exists (select 1 from lists x where x.id = :list_id and (x.owner = session.user_id or exists (select 1 from members m where m.list_id = x.id and m.user_id = session.user_id)))",
    ));
    // Une entrée atteinte par la clé de la liste de l'utilisateur n'affirme
    // rien.
    ok(&view_with(
        "exists (select 1 from lists x join entries e on e.list_id = x.id where x.id = :list_id and (x.owner = session.user_id or exists (select 1 from members m where m.list_id = x.id and m.user_id = session.user_id)) and e.title = 'a')",
    ));
}

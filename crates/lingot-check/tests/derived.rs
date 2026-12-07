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

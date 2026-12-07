//! Rapport n° 37 du testeur (7 décembre 2026) : ligne déposée dans un
//! conteneur gardé.
//!
//! Un `insert` qui met une valeur non sûre pour `D` dans une colonne
//! identifiante `M.c` est refusé (E0305) quand une lecture (vue, règle
//! d'accès, `select` d'une action) range les lignes de `M` par `c` derrière
//! une règle. Vaut pour `D` autre qu'`auth_user`, et pour une colonne de
//! compte `default session.user_id`. Seule échappatoire : `unscoped (D)`.

use lingot_check::report::access_text;
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"r37\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n";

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
  role mrole not null,
  unique (list_id, user_id)
);
table entries (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  ref text,
  title text not null,
  unique (list_id, ref)
);
table notes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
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
  insert into members (list_id, user_id, role) values (:list_id, :who, :role) on conflict do nothing;
end;
policy share: owns(:list_id);

action add_entry(list_id id, title text) as
begin
  insert into entries (list_id, title) values (:list_id, :title);
end;
policy add_entry: is_editor(:list_id);

action edit_entry(id id, title text) as
begin
  update entries set title = :title where id = :id;
end;
policy edit_entry: exists (select 1 from entries e join members m on m.list_id = e.list_id where e.id = :id and m.user_id = session.user_id and m.role in ('editor', 'owner'));

view entries_of(list_id id) as
  select e.id, e.title from entries e where e.list_id = :list_id order by e.id limit 100;
policy entries_of: is_member(:list_id);

page \"/login\" () render \"login.html\";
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

/// Refusé par E0305 sur l'action `action`, et sur elle seule.
#[track_caller]
fn refused(extra: &str, action: &str) -> lingot_syntax::Diagnostic {
    let res = check(&app(extra));
    assert!(res.program.is_none(), "{extra}");
    for e in &res.errors {
        assert!(!e.fix.is_empty() && e.line > 0, "{e:?}");
    }
    assert_eq!(res.errors.len(), 1, "{extra}\n{:#?}", res.errors);
    let e = res.errors[0].clone();
    assert_eq!(e.code, "E0305", "{e:?}");
    assert!(
        e.message.starts_with(&format!("action `{action}` (app.lingot:")),
        "{e:?}"
    );
    e
}

const ADD_ANY: &str = "action add_any(l id, t text) as
begin
  insert into entries (list_id, title) values (:l, :t);
end;
policy add_any: authenticated;";

#[test]
fn the_base_compiles_and_the_owner_still_invites() {
    // `share` met `:who` dans `members.user_id` (ancré par `:list_id`, que
    // `owns` contrôle) : admis, alors que la règle de `entries_of` range
    // `members` par `list_id`.
    ok("");
}

#[test]
fn a_free_value_into_a_guarded_container_is_refused() {
    let e = refused(ADD_ANY, "add_any");
    for part in [
        "writes `:l` into `entries.list_id`, a value its policy `authenticated` does not control for `lists`",
        "view `entries_of` keeps the rows of `entries` of a row of `lists` behind its policy `is_member(:list_id)` (by `entries.list_id`)",
        "the row would land in a row of `lists` of another user",
    ] {
        assert!(e.message.contains(part), "{part}\n{e:?}");
    }
    for part in [
        "control `:l` for `lists` as view `entries_of` does: `policy add_any: is_member(:l);`",
        "`policy add_any: authenticated unscoped (lists);`",
        "`review first`",
    ] {
        assert!(e.fix.contains(part), "{part}\n{e:?}");
    }
}

#[test]
fn the_proposed_fix_compiles_as_written() {
    let e = refused(ADD_ANY, "add_any");
    let rule = e
        .fix
        .split('`')
        .find(|s| s.starts_with("policy add_any: is_member"))
        .unwrap();
    ok(&ADD_ANY.replace("policy add_any: authenticated;", rule));
    // Une règle déjà écrite : la condition s'y ajoute.
    let src = ADD_ANY.replace(
        "policy add_any: authenticated;",
        "policy add_any: exists (select 1 from notes n where n.owner = session.user_id);",
    );
    let e = refused(&src, "add_any");
    let rule = e.fix.split('`').find(|s| s.starts_with("policy add_any:")).unwrap();
    assert!(rule.ends_with("and is_member(:l);"), "{rule}\n{e:?}");
    ok(&src.replace(
        "policy add_any: exists (select 1 from notes n where n.owner = session.user_id);",
        rule,
    ));
}

#[test]
fn every_form_of_insert_is_judged() {
    // Valeur transitée par une colonne sans `references` (fid_entries).
    refused(
        "table bookmarks (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, target id not null);
action mark(t id) as begin insert into bookmarks (target) values (:t); end;
policy mark: authenticated;
action j() as begin insert into entries (list_id, title) select b.target, 'x' from bookmarks b where b.owner = session.user_id; end;
policy j: authenticated;",
        "j",
    );
    // `json_each` : une ligne par élément.
    refused(
        "action spam(l id, doc json) as begin
  insert into entries (list_id, title) select :l, coalesce(json_text(e.value, '/t'), '') from json_each(:doc, '') e;
end;
policy spam: authenticated;",
        "spam",
    );
    // La partie insertion d'une mise à jour sur conflit : la clé `(list_id,
    // ref)` est réservée dans la liste d'un autre.
    let e = check(&app("action squat(l id, r text) as begin
  insert into entries (list_id, ref, title) values (:l, :r, 'x') on conflict (list_id, ref) do update set title = excluded.title;
end;
policy squat: authenticated unscoped (entries);"));
    assert!(
        e.errors
            .iter()
            .any(|d| d.code == "E0305" && d.message.contains("writes `:l` into `entries.list_id`")),
        "{:#?}",
        e.errors
    );
    // `insert ... select` d'un paramètre.
    refused(
        "action copy(l id) as begin insert into entries (list_id, title) select :l, x.name from lists x where x.owner = session.user_id; end;
policy copy: authenticated;",
        "copy",
    );
    // Une action `public`.
    refused(
        "action drop_in(l id, t text) as begin insert into entries (list_id, title) values (:l, :t); end;
policy drop_in: public;",
        "drop_in",
    );
}

#[test]
fn an_account_column_filled_by_default_is_a_container_too() {
    let src = "action gift_note(who id, t text) as begin insert into notes (owner, title) values (:who, :t); end;
policy gift_note: authenticated;
view my_notes() as select n.id, n.title from notes n where n.owner = session.user_id order by n.id limit 100;
policy my_notes: authenticated;";
    let e = refused(src, "gift_note");
    assert!(
        e.message
            .contains("view `my_notes` keeps the rows of `notes` of an account for that account alone"),
        "{e:?}"
    );
    assert!(e.fix.contains("`policy gift_note: :who = session.user_id;`"), "{e:?}");
    assert!(
        e.fix
            .contains("`policy gift_note: authenticated unscoped (auth_user);`"),
        "{e:?}"
    );
    ok(&src.replace(
        "policy gift_note: authenticated;",
        "policy gift_note: :who = session.user_id;",
    ));
    ok(&src.replace(
        "policy gift_note: authenticated;",
        "policy gift_note: authenticated unscoped (auth_user);",
    ));
}

#[test]
fn unscoped_on_the_container_declares_the_open_deposit() {
    let p = ok(&ADD_ANY.replace(
        "policy add_any: authenticated;",
        "policy add_any: authenticated unscoped (lists);",
    ));
    let text = access_text(&p);
    let review = text.split("\nview ").next().unwrap();
    assert!(review.contains("add_any"), "{review}");
    // Pas de dérogation de précaution : `add_entry` contrôle déjà sa valeur.
    let mut src = app("");
    src.files[0].1 = src.files[0].1.replace(
        "policy add_entry: is_editor(:list_id);",
        "policy add_entry: is_editor(:list_id) unscoped (lists);",
    );
    let res = check(&src);
    assert!(
        res.errors
            .iter()
            .any(|e| e.code == "E0305" && e.message.starts_with("`unscoped` names `lists`")),
        "{:#?}",
        res.errors
    );
}

#[test]
fn a_column_no_rule_relies_on_stays_free() {
    // Un catalogue, un message public : aucune lecture ne range `pins` par
    // `list_id` derrière une règle (une vue `public`, une vue
    // `authenticated` qui ne contrôle pas le paramètre).
    ok("table pins (id id primary key, list_id id not null references lists(id) on delete cascade, note text not null);
action pin(l id, n text) as begin insert into pins (list_id, note) values (:l, :n); end;
policy pin: authenticated;
view pins_of(l id) as select p.id, p.note from pins p where p.list_id = :l order by p.id limit 100;
policy pins_of: authenticated;
view pins_pub(l id) as select p.id, p.note from pins p where p.list_id = :l order by p.id limit 100;
policy pins_pub: public;");
    // Une colonne de compte sans défaut adresse un compte (un message).
    ok("table msgs (id id primary key, sender id not null default session.user_id references auth_user(id) on delete cascade, recipient id not null references auth_user(id) on delete cascade, body text not null);
action send(to id, b text) as begin insert into msgs (recipient, body) values (:to, :b); end;
policy send: authenticated;
view inbox() as select m.id, m.body from msgs m where m.recipient = session.user_id order by m.id limit 100;
policy inbox: authenticated;");
}

#[test]
fn a_container_reached_through_the_user_rows_is_guarded() {
    // La vue atteint `entries` depuis les lignes de membre de l'utilisateur.
    refused(
        "view my_entries() as select e.id, e.title from members m join entries e on e.list_id = m.list_id where m.user_id = session.user_id order by e.id limit 100;
policy my_entries: authenticated;
action add_any(l id, t text) as begin insert into entries (list_id, title) values (:l, :t); end;
policy add_any: authenticated;",
        "add_any",
    );
    // Une demande d'adhésion lue par le propriétaire : le prix de la règle.
    let e = refused(
        "table requests (id id primary key, list_id id not null references lists(id) on delete cascade, user_id id not null default session.user_id references auth_user(id) on delete cascade);
action ask(l id) as begin insert into requests (list_id) values (:l); end;
policy ask: authenticated;
view requests_of(list_id id) as select r.id, r.user_id from requests r where r.list_id = :list_id order by r.id limit 100;
policy requests_of: owns(:list_id);",
        "ask",
    );
    assert!(e.fix.contains("`policy ask: authenticated unscoped (lists);`"), "{e:?}");
}

#[test]
fn only_the_first_cause_is_named() {
    // Mallory s'inscrit dans toute liste : la cause (une ligne de membre est
    // à l'utilisateur par son compte : `members` n'est pas un conteneur
    // gardé, c'est une table d'autorité). L'invitation `share` n'est jamais
    // nommée ; `add_entry`, conséquence, l'est avec la cause, et chaque
    // correction vise `join_any`.
    let res = check(&app("action join_any(l id) as begin insert into members (list_id, user_id, role) values (:l, session.user_id, 'editor'); end;
policy join_any: authenticated;"));
    assert!(res.program.is_none());
    assert!(!res.errors.is_empty());
    for e in &res.errors {
        assert!(!e.message.starts_with("action `share`"), "{e:?}");
        assert!(e.fix.contains("in action `join_any`"), "{e:?}");
        assert!(!e.fix.contains("policy add_entry: is_member"), "{e:?}");
    }
}

#[test]
fn a_consequence_of_a_refused_deposit_is_not_named() {
    // `pin` dépose librement dans `pins`, que `pins_of` garde : refusée.
    // `add_via_pin` n'est non sûre que par conséquence : seule la cause est
    // nommée.
    let res = check(&app("table pins (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, list_id id not null references lists(id) on delete cascade);
action pin(l id) as begin insert into pins (list_id) values (:l); end;
policy pin: authenticated;
view pins_of(list_id id) as select p.id from pins p where p.list_id = :list_id order by p.id limit 100;
policy pins_of: is_member(:list_id);
action add_via_pin(l id, t text) as begin insert into entries (list_id, title) values (:l, :t); end;
policy add_via_pin: exists (select 1 from pins p where p.list_id = :l and p.owner = session.user_id);"));
    assert!(res.program.is_none());
    assert_eq!(res.errors.len(), 1, "{:#?}", res.errors);
    assert!(res.errors[0].message.starts_with("action `pin`"), "{:#?}", res.errors);
}

//! Règles lues à toute profondeur (8 décembre 2026). Les contrôles qui
//! **détectent** ce qu'une règle lit (tables de preuve des droits dérivés,
//! épreuves de rôle, conteneurs gardés) lisaient seulement les `exists` de
//! premier niveau et leurs termes en conjonction : un `exists` sous un `or`
//! à l'intérieur d'une requête, sous `case`, un terme de rôle sous `or`,
//! échappaient au contrôle. Ils lisent désormais toute la règle (et toute
//! requête d'une lecture). Les droits dérivés ont leurs tests dans
//! `derived.rs` ; ici, colonnes de rôle et conteneurs gardés.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"deep\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n";

const BASE: &str = "
enum glevel ('basic', 'admin');
table lists (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table members (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  level glevel not null default 'basic',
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
policy share: owns(:list_id);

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
fn ok(extra: &str) {
    let res = check(&app(extra));
    assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
}

#[track_caller]
fn refused(extra: &str, part: &str) -> lingot_syntax::Diagnostic {
    let res = check(&app(extra));
    assert!(res.program.is_none(), "{extra}");
    for e in &res.errors {
        assert_eq!(e.code, "E0305", "{e:?}");
        assert!(!e.fix.is_empty() && e.line > 0, "{e:?}");
    }
    res.errors
        .iter()
        .find(|e| e.message.contains(part))
        .unwrap_or_else(|| panic!("{part}\n{:#?}", res.errors))
        .clone()
}

/// Un membre s'écrit le niveau qu'il veut ; une vue éprouve ce niveau.
const SELF_LEVEL: &str = "
action set_level(list_id id, level glevel) as
begin
  update members set level = :level where list_id = :list_id and user_id = session.user_id;
end;
policy set_level: is_member(:list_id);
view secret_entries(list_id id) as
  select e.id from entries e where e.list_id = :list_id order by e.id limit 100;
";

#[test]
fn a_role_tested_anywhere_in_the_rule_is_a_role_column() {
    for (rule, test) in [
        // Premier niveau : déjà vu.
        (
            "exists (select 1 from members m where m.list_id = :list_id and m.user_id = session.user_id and m.level = 'admin')",
            "`members.level = 'admin'`",
        ),
        // Sous un `or` à l'intérieur de la requête.
        (
            "exists (select 1 from lists x where x.id = :list_id and (x.owner = session.user_id or exists (select 1 from members m where m.list_id = x.id and m.user_id = session.user_id and m.level = 'admin')))",
            "`members.level = 'admin'`",
        ),
        // Terme de rôle sous un `or` de la requête.
        (
            "exists (select 1 from members m where m.list_id = :list_id and m.user_id = session.user_id and (m.level = 'admin' or m.level in ('admin')))",
            "`members.level = 'admin'`",
        ),
        // Condition d'un `case` : polarité inconnue, le terme et son
        // complément.
        (
            "exists (select 1 from members m where m.list_id = :list_id and m.user_id = session.user_id and case when m.level = 'admin' then true else false end)",
            "`members.level = 'admin'`, `members.level <> 'admin'`",
        ),
        // `not exists` : le complément.
        (
            "is_member(:list_id) and not exists (select 1 from members m where m.list_id = :list_id and m.user_id = session.user_id and m.level = 'basic')",
            "`members.level <> 'basic'`",
        ),
    ] {
        let e = refused(
            &format!("{SELF_LEVEL}policy secret_entries: {rule};"),
            "of view `secret_entries` tests the role in `members.level`",
        );
        assert!(e.message.contains(test), "{test}\n{e:?}");
        assert!(e.message.contains("action `set_level` (app.lingot:"), "{e:?}");
    }
}

#[test]
fn a_role_column_written_under_a_sufficient_role_stays_admitted() {
    // Le niveau n'est écrit que par le propriétaire de la liste : la règle
    // qui l'éprouve sous `or` reste admise.
    ok("
action set_level(list_id id, who id, level glevel) as
begin
  update members set level = :level where list_id = :list_id and user_id = :who;
end;
policy set_level: owns(:list_id);
view secret_entries(list_id id) as
  select e.id from entries e where e.list_id = :list_id order by e.id limit 100;
policy secret_entries: exists (select 1 from lists x where x.id = :list_id and (x.owner = session.user_id or exists (select 1 from members m where m.list_id = x.id and m.user_id = session.user_id and m.level = 'admin')));");
}

/// N'importe qui dépose une ligne dans `flags` de n'importe quelle liste.
const FLAGS: &str = "
table flags (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  title text not null
);
action flag_any(l id, title text) as
begin
  insert into flags (list_id, title) values (:l, :title);
end;
policy flag_any: authenticated;
";

#[test]
fn a_container_read_deep_in_a_view_is_guarded() {
    for view in [
        // Premier niveau : déjà vu.
        "view urgent(list_id id) as select f.id, f.title from flags f where f.list_id = :list_id order by f.id limit 100;
policy urgent: is_member(:list_id);",
        // Sous un `or` de la requête de la vue.
        "view urgent(list_id id) as select x.id, x.name from lists x where x.id = :list_id and (x.name = 'a' or exists (select 1 from flags f where f.list_id = x.id and f.title = 'urgent')) order by x.id limit 100;
policy urgent: is_member(:list_id);",
        // Sous un `or` d'une requête de la règle.
        "view urgent(list_id id) as select e.id from entries e where e.list_id = :list_id order by e.id limit 100;
policy urgent: is_member(:list_id) and exists (select 1 from lists x where x.id = :list_id and (x.name = 'a' or exists (select 1 from flags f where f.list_id = x.id and f.title = 'urgent')));",
    ] {
        let e = refused(
            &format!("{FLAGS}{view}"),
            "action `flag_any` (app.lingot:",
        );
        assert!(e.message.contains("keeps the rows of `flags` of a row of `lists`"), "{e:?}");
        // La correction proposée compile.
        ok(&format!("{FLAGS}{view}").replace("policy flag_any: authenticated;", "policy flag_any: is_member(:l);"));
    }
}

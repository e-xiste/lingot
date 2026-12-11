//! Rôle donné par un membre (8 décembre 2026) : un rôle qu'un membre donne
//! sous un rôle que les membres se donnent (un éditeur qui invite, un
//! propriétaire par rôle qui nomme un autre propriétaire) doit suivre la
//! ligne de son donneur. L'écriture met la clé de la ligne de l'auteur dans
//! une colonne `references <table>(id) on delete cascade` ; retirer le
//! donneur retire ce qu'il a donné. Rétrograder une ligne (un `update` qui
//! peut retirer des droits) ne lance pas la cascade : refusé dans une telle
//! table. Sinon, `unscoped (<table>)` dit que le rôle survit. Le reste est
//! refusé (E0305), sur chaque règle qui éprouve le rôle.

use lingot_check::report::access_text;
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"given\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n";

/// `{giver}` : la colonne du donneur (ou rien) ; `{unique}` : la contrainte
/// d'unicité de la ligne de membre.
const BASE: &str = "
enum mrole ('reader', 'editor', 'owner');
enum prole ('client', 'admin');
table lists (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  name text not null
);
table members (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  role mrole not null{giver}{unique}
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

action unshare(list_id id, who id) as
begin
  delete from members where list_id = :list_id and user_id = :who;
end;
policy unshare: owns(:list_id);

action add_entry(list_id id, title text) as
begin
  insert into entries (list_id, title) values (:list_id, :title);
end;
policy add_entry: is_editor(:list_id);

view entries_of(list_id id) as
  select e.id, e.title from entries e where e.list_id = :list_id order by e.id limit 100;
policy entries_of: is_member(:list_id);

page \"/login\" () render \"login.html\";
";

const GIVER: &str = ",\n  granted_by id references members(id) on delete cascade";
const UNIQUE: &str = ",\n  unique (list_id, user_id)";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn base(giver: &str, unique: &str) -> String {
    BASE.replace("{giver}", giver).replace("{unique}", unique)
}

fn run(base: &str, extra: &str) -> lingot_check::Checked {
    check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{base}\n{extra}"))],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    })
}

#[track_caller]
fn ok_in(base: &str, extra: &str) -> lingot_check::ir::Program {
    let res = run(base, extra);
    assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
    res.program.unwrap()
}

#[track_caller]
fn ok(extra: &str) -> lingot_check::ir::Program {
    ok_in(&base(GIVER, UNIQUE), extra)
}

/// Refusé : chaque erreur est une E0305 sur une règle qui éprouve le rôle,
/// qui nomme l'action fautive et dit qu'un rôle donné survivrait.
#[track_caller]
fn refused_in(base: &str, extra: &str, culprit: &str) -> Vec<lingot_syntax::Diagnostic> {
    let res = run(base, extra);
    assert!(res.program.is_none(), "{extra}");
    assert!(!res.errors.is_empty());
    for e in &res.errors {
        assert_eq!(e.code, "E0305", "{e:?}");
        assert!(!e.fix.is_empty() && e.line > 0, "{e:?}");
        assert!(
            e.message
                .contains("which a member may give to another without tying the role given to the giver's own row, so the role given would outlive the giver's removal or demotion"),
            "{e:?}"
        );
        assert!(e.message.contains(&format!("action `{culprit}` (app.lingot:")), "{e:?}");
    }
    res.errors
}

#[track_caller]
fn refused(extra: &str, culprit: &str) -> Vec<lingot_syntax::Diagnostic> {
    refused_in(&base(GIVER, UNIQUE), extra, culprit)
}

/// Le texte entre accents graves qui commence par `start`.
fn quoted(text: &str, start: &str) -> String {
    text.split('`')
        .find(|s| s.starts_with(start))
        .unwrap_or_else(|| panic!("{start}\n{text}"))
        .to_string()
}

/// L'invitation par un éditeur, bornée à ce qu'il a : sûre au sens des
/// colonnes de rôle, mais le rôle donné survivait au retrait de l'éditeur.
const INVITE: &str = "action invite(list_id id, who id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  insert into members (list_id, user_id, role) values (:list_id, :who, :role) on conflict do nothing;
end;
policy invite: is_editor(:list_id);";

#[test]
fn the_base_needs_no_giver_column() {
    // Seul le propriétaire donne, et `'owner'` n'est donné que par la ligne
    // créatrice : rien à lier, avec ou sans colonne du donneur.
    let p = ok_in(&base("", UNIQUE), "");
    assert!(access_text(&p).contains("  roles trusted: members.role\n"));
    ok("");
    // Le propriétaire par la colonne de compte de la liste donne tout rôle,
    // `'owner'` compris : la propriété ne se retire pas.
    ok_in(
        &base("", UNIQUE),
        "action grant(list_id id, who id, role mrole) as
begin
  insert into members (list_id, user_id, role) values (:list_id, :who, :role) on conflict (list_id, user_id) do update set role = excluded.role;
end;
policy grant: exists (select 1 from lists x where x.id = :list_id and x.owner = session.user_id);",
    );
}

#[test]
fn a_role_given_by_an_editor_is_refused_and_both_fixes_compile() {
    let plain = base("", UNIQUE);
    let errs = refused_in(&plain, INVITE, "invite");
    // `share`, `unshare`, `add_entry`, `invite` éprouvent le rôle : une
    // seule erreur pour cette cause, qui les nomme (banc n° 3, 12 décembre
    // 2026 ; il y en avait quatre, une par règle).
    assert_eq!(errs.len(), 1, "{errs:#?}");
    let e = &errs[0];
    for unit in ["`share`", "`unshare`", "`add_entry`", "`invite`"] {
        assert!(e.message.contains(unit), "{unit}\n{e:?}");
    }
    for part in [
        "tests the role in `members.role` (",
        "One cause, one correction: it also refuses the policy of action `",
        "writes `:role` (any of `'reader'` or `'editor'`) into `members.role` under its policy `is_editor(:list_id)`, whose required role ('editor', 'owner') is itself given by members",
        "a column `references members(id) on delete cascade` filled with that row",
        "when the giver is removed or demoted, the role given stays",
    ] {
        assert!(e.message.contains(part), "{part}\n{e:?}");
    }
    for part in [
        "declare `granted_by id references members(id) on delete cascade` in `table members`",
        "`let giver = select x.id from members x where x.list_id = :list_id and x.user_id = session.user_id;`",
        "write `:giver` into `granted_by` in that `insert`",
        "`policy invite: is_editor(:list_id) unscoped (members);`",
    ] {
        assert!(e.fix.contains(part), "{part}\n{e:?}");
    }
    // Première correction : dire que le rôle survit. `lingot access` le dit.
    let p = ok_in(
        &plain,
        &INVITE.replace(
            "policy invite: is_editor(:list_id);",
            &quoted(&e.fix, "policy invite: "),
        ),
    );
    let text = access_text(&p);
    assert!(
        text.contains("  role under `unscoped`: members.role: action `invite` (app.lingot:")
            && text.contains("it is written under `unscoped`, so its author answers for it"),
        "{text}"
    );
    // Seconde : la colonne déclarée, la ligne lue, telles que la correction
    // les écrit.
    let tied = INVITE
        .replace(
            "  insert into members",
            &format!("  {}\n  insert into members", quoted(&e.fix, "let giver = ")),
        )
        .replace(
            "(list_id, user_id, role) values (:list_id, :who, :role)",
            "(list_id, user_id, role, granted_by) values (:list_id, :who, :role, :giver)",
        );
    ok_in(&base(GIVER, UNIQUE), &tied);
}

#[test]
fn every_tied_form_is_admitted() {
    // `let` puis `values`.
    ok("action invite(list_id id, who id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  let giver = select x.id from members x where x.list_id = :list_id and x.user_id = session.user_id;
  insert into members (list_id, user_id, role, granted_by) values (:list_id, :who, :role, :giver) on conflict do nothing;
end;
policy invite: is_editor(:list_id);");
    // `insert ... select` depuis la ligne de l'auteur.
    ok("action invite(list_id id, who id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  insert into members (list_id, user_id, role, granted_by)
    select :list_id, :who, :role, x.id from members x where x.list_id = :list_id and x.user_id = session.user_id
    on conflict do nothing;
end;
policy invite: is_editor(:list_id);");
    // Un paramètre que la règle désigne comme la ligne de l'auteur.
    ok("action invite(list_id id, who id, role mrole, giver id) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  insert into members (list_id, user_id, role, granted_by) values (:list_id, :who, :role, :giver) on conflict do nothing;
end;
policy invite: is_editor(:list_id) and exists (select 1 from members y where y.id = :giver and y.list_id = :list_id and y.user_id = session.user_id);");
    // Un propriétaire par rôle qui nomme un autre propriétaire : `'owner'`
    // devient un rôle que les membres se donnent. Lié, `co_own` passe, mais
    // `share` (sous `owns`, sans lien) devient à son tour un don par un
    // membre : refusé tant qu'il ne suit pas son donneur.
    let co_own = "action co_own(list_id id, who id) as
begin
  let giver = select x.id from members x where x.list_id = :list_id and x.user_id = session.user_id;
  insert into members (list_id, user_id, role, granted_by) values (:list_id, :who, 'owner', :giver) on conflict do nothing;
end;
policy co_own: owns(:list_id);";
    let errs = refused(co_own, "share");
    assert!(
        errs[0]
            .message
            .contains("under its policy `owns(:list_id)`, whose required role ('owner') is itself given by members"),
        "{errs:#?}"
    );
    let tied_share = base(GIVER, UNIQUE).replace(
        "  insert into members (list_id, user_id, role) values (:list_id, :who, :role) on conflict do nothing;\nend;\npolicy share",
        "  let giver = select x.id from members x where x.list_id = :list_id and x.user_id = session.user_id;\n  insert into members (list_id, user_id, role, granted_by) values (:list_id, :who, :role, :giver) on conflict do nothing;\nend;\npolicy share",
    );
    ok_in(&tied_share, co_own);
    // Une promotion par `update`, depuis un rôle plus bas, liée à l'auteur.
    ok("action promote(member_id id) as
begin
  let giver = select x.id from members x join members t on t.list_id = x.list_id where t.id = :member_id and x.user_id = session.user_id;
  update members set role = 'editor', granted_by = :giver where id = :member_id and role = 'reader';
end;
policy promote: exists (select 1 from members t where t.id = :member_id and is_editor(t.list_id));
action invite(list_id id, who id) as
begin
  let giver = select x.id from members x where x.list_id = :list_id and x.user_id = session.user_id;
  insert into members (list_id, user_id, role, granted_by) values (:list_id, :who, 'reader', :giver) on conflict do nothing;
end;
policy invite: is_editor(:list_id);");
}

#[test]
fn a_giver_row_that_is_not_the_authors_own_is_refused() {
    let with = |giver_line: &str, write: &str| {
        format!(
            "action invite(list_id id, other id, who id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  {giver_line}
  insert into members (list_id, user_id, role, granted_by) values (:list_id, :who, :role, {write}) on conflict do nothing;
end;
policy invite: is_editor(:list_id) and is_member(:other);"
        )
    };
    // La ligne de l'auteur dans une autre liste.
    refused(
        &with(
            "let giver = select x.id from members x where x.list_id = :other and x.user_id = session.user_id;",
            ":giver",
        ),
        "invite",
    );
    // La ligne d'un autre compte.
    refused(
        &with(
            "let giver = select x.id from members x where x.list_id = :list_id and x.user_id = :who;",
            ":giver",
        ),
        "invite",
    );
    // Une valeur libre.
    refused(&with("", ":other"), "invite");
    // Sans `unique (list_id, user_id)`, l'auteur pourrait avoir deux lignes
    // dans la liste, et le don suivre celle qui ne porte pas le rôle (`let`
    // le refuse déjà, E0216 ; `insert ... select` et la règle, ici).
    refused_in(
        &base(GIVER, ""),
        "action invite(list_id id, who id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  insert into members (list_id, user_id, role, granted_by)
    select :list_id, :who, :role, x.id from members x where x.list_id = :list_id and x.user_id = session.user_id;
end;
policy invite: is_editor(:list_id);",
        "invite",
    );
    refused_in(
        &base(GIVER, ""),
        "action invite(list_id id, who id, role mrole, giver id) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  insert into members (list_id, user_id, role, granted_by) values (:list_id, :who, :role, :giver);
end;
policy invite: is_editor(:list_id) and exists (select 1 from members y where y.id = :giver and y.list_id = :list_id and y.user_id = session.user_id);",
        "invite",
    );
    // Tenir sa propre ligne de membre ne donne aucun rôle : la colonne du
    // donneur (une référence à la table elle-même) ne désigne pas un
    // conteneur. Avant ce jour, `:g` y comptait comme la ligne d'un
    // conteneur possédé par l'utilisateur, et un simple membre se donnait
    // `'owner'`.
    let res = run(
        &base(GIVER, UNIQUE),
        "action grab(list_id id, g id) as
begin
  update members set role = 'owner', granted_by = :g where list_id = :list_id and user_id = session.user_id;
end;
policy grab: is_member(:list_id) and exists (select 1 from members y where y.id = :g and y.list_id = :list_id and y.user_id = session.user_id);
action grab2(list_id id, g id, who id) as
begin
  insert into members (list_id, user_id, role, granted_by) values (:list_id, :who, 'owner', :g);
end;
policy grab2: is_member(:list_id) and exists (select 1 from members y where y.id = :g and y.list_id = :list_id and y.user_id = session.user_id);",
    );
    assert!(res.program.is_none());
    assert!(
        res.errors
            .iter()
            .any(|e| e.message.contains("action `grab2` (app.lingot:")
                && e.message
                    .contains("requires of its user no role in `members.role` for the row it writes")),
        "{:#?}",
        res.errors
    );
    // `on delete set null` : le rôle donné survivrait.
    let errs = refused_in(
        &base(",\n  granted_by id references members(id) on delete set null", UNIQUE),
        &with(
            "let giver = select x.id from members x where x.list_id = :list_id and x.user_id = session.user_id;",
            ":giver",
        ),
        "invite",
    );
    assert!(
        errs[0]
            .fix
            .contains("declare `granted_by id references members(id) on delete cascade`")
    );
}

/// L'invitation liée, qui fait de `members` une table de rôles donnés.
const TIED: &str = "action invite(list_id id, who id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  let giver = select x.id from members x where x.list_id = :list_id and x.user_id = session.user_id;
  insert into members (list_id, user_id, role, granted_by) values (:list_id, :who, :role, :giver) on conflict do nothing;
end;
policy invite: is_editor(:list_id);";

#[test]
fn a_demotion_in_a_table_of_given_roles_is_refused() {
    // Le propriétaire rétrograde un membre : la cascade ne court pas, ce
    // que le membre a donné resterait.
    let demote = format!(
        "{TIED}
action demote(member_id id) as
begin
  update members set role = 'reader' where id = :member_id;
end;
policy demote: exists (select 1 from members t where t.id = :member_id and owns(t.list_id));"
    );
    let errs = refused(&demote, "demote");
    let e = &errs[0];
    assert!(
        e.message.contains("action `demote` (app.lingot:")
            && e.message
                .contains("writes `'reader'` into `members.role` of a row whose role may grant more")
            && e.message
                .contains("(`members.granted_by`): the cascade runs only when that row is deleted"),
        "{e:?}"
    );
    assert!(e.fix.contains("in action `demote`, delete the row instead"), "{e:?}");
    // La dérogation proposée compile telle quelle.
    ok(&demote.replace(
        "policy demote: exists (select 1 from members t where t.id = :member_id and owns(t.list_id));",
        &format!("{};", quoted(&e.fix, "policy demote: ").trim_end_matches(';')),
    ));
    // Se rétrograder soi-même aussi.
    refused(
        &format!(
            "{TIED}
action step_down(list_id id) as
begin
  update members set role = 'reader' where list_id = :list_id and user_id = session.user_id;
end;
policy step_down: is_member(:list_id);"
        ),
        "step_down",
    );
    // Retirer puis réinviter : admis, la cascade retire ce qu'il a donné.
    ok(&format!(
        "{TIED}
action demote(member_id id) as
begin
  delete from members where id = :member_id;
end;
policy demote: exists (select 1 from members t where t.id = :member_id and owns(t.list_id));"
    ));
    // Monter un lecteur ne retire rien.
    ok(&format!(
        "{TIED}
action promote(member_id id) as
begin
  update members set role = 'editor' where id = :member_id and role = 'reader';
end;
policy promote: exists (select 1 from members t where t.id = :member_id and owns(t.list_id));"
    ));
    // Le bornage proposé : changer seulement un rôle qui ne donne pas plus.
    let lower = format!(
        "{TIED}
action set_role(member_id id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  update members set role = :role where id = :member_id;
end;
policy set_role: exists (select 1 from members t where t.id = :member_id and owns(t.list_id));"
    );
    let errs = refused(&lower, "set_role");
    assert!(
        errs[0]
            .fix
            .contains("in action `set_role`, change only a role that grants no more than the new one: add `and role in ('reader')`"),
        "{errs:#?}"
    );
    ok(&lower.replace(
        "where id = :member_id;",
        "where id = :member_id and role in ('reader');",
    ));
    // Sans rôle donné lié, rien de cela : la base rétrograde librement.
    ok_in(
        &base(GIVER, UNIQUE),
        "action demote(member_id id) as
begin
  update members set role = 'reader' where id = :member_id;
end;
policy demote: exists (select 1 from members t where t.id = :member_id and owns(t.list_id));",
    );
}

#[test]
fn the_giver_column_receives_only_the_authors_row() {
    // Détacher un rôle donné de son donneur.
    let errs = refused(
        &format!(
            "{TIED}
action detach(member_id id) as
begin
  update members set granted_by = null where id = :member_id;
end;
policy detach: exists (select 1 from members t where t.id = :member_id and owns(t.list_id));"
        ),
        "detach",
    );
    assert!(
        errs[0].message.contains("action `detach` (app.lingot:")
            && errs[0]
                .message
                .contains("writes into `members.granted_by`, which ties a role given by a member to the giver's row"),
        "{errs:#?}"
    );
    // Le rattacher à un autre (le propriétaire, sans rôle donné).
    refused(
        &format!(
            "{TIED}
action attach(list_id id, who id, other id) as
begin
  insert into members (list_id, user_id, role, granted_by) values (:list_id, :who, 'reader', :other) on conflict do nothing;
end;
policy attach: owns(:list_id);"
        ),
        "attach",
    );
    // Une mise à jour sur conflit qui ne reprend pas le donneur proposé.
    refused(
        "action invite(list_id id, who id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  let giver = select x.id from members x where x.list_id = :list_id and x.user_id = session.user_id;
  insert into members (list_id, user_id, role, granted_by) values (:list_id, :who, :role, :giver)
    on conflict (list_id, user_id) do update set role = excluded.role;
end;
policy invite: is_editor(:list_id);",
        "invite",
    );
}

#[test]
fn a_global_role_given_by_an_admin_is_declared() {
    // Un administrateur qui en nomme un autre écrit la ligne d'un autre
    // compte : `unscoped (profiles)` y est déjà exigé (tables d'autorité),
    // et dit aussi que le rôle donné survit à son donneur ; `lingot access`
    // le montre.
    let profiles = format!(
        "{}
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  role prole not null default 'client',
  unique (user_id)
);
predicate is_admin() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');
view admin_lists() as select l.id from lists l order by l.id limit 10 scan (lists);
policy admin_lists: is_admin();
action register_profile() as
begin
  insert into profiles (user_id) values (session.user_id) on conflict do nothing;
end;
policy register_profile: authenticated;",
        base("", UNIQUE)
    );
    let p = ok_in(
        &profiles,
        "action name_admin(uid id) as
begin
  update profiles set role = 'admin' where user_id = :uid and role = 'client';
end;
policy name_admin: is_admin() unscoped (profiles);",
    );
    let text = access_text(&p);
    assert!(
        text.contains("  role under `unscoped`: profiles.role: action `name_admin` (app.lingot:")
            && text.contains("whose required role ('admin') is itself given by members"),
        "{text}"
    );
}

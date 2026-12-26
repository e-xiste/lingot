//! Colonnes de rôle (7 décembre 2026) : une colonne qu'une règle d'accès
//! compare à une valeur sur la ligne de l'utilisateur (`m.role = 'owner'`)
//! ne vaut que si chacun ne peut pas s'y écrire le rôle qu'il veut. Chaque
//! écriture de la colonne vient d'une action dont la règle exige un rôle qui
//! a au moins les droits de la valeur écrite, ou écrit une valeur sans droit,
//! ou est la ligne créatrice, ou est déclarée `unscoped`. Sinon, toute règle
//! qui éprouve la colonne est refusée (E0305).

use lingot_check::report::{access_json, access_text};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"roles\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n";

const BASE: &str = "
enum mrole ('reader', 'editor', 'owner');
enum prole ('client', 'staff', 'admin');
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
  title text not null
);
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  role prole not null default 'client',
  unique (user_id)
);
predicate is_member(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id);
predicate is_editor(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id and m.role in ('editor', 'owner'));
predicate owns(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id and m.role = 'owner');
predicate is_admin() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');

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

view members_of(list_id id) as
  select m.user_id, m.role from members m where m.list_id = :list_id order by m.id limit 100;
policy members_of: owns(:list_id);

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

/// Refusé : chaque erreur est une E0305 sur une règle qui éprouve
/// `members.role` (ou `profiles.role`), et nomme l'action fautive.
#[track_caller]
fn refused(extra: &str, culprit: &str) -> Vec<lingot_syntax::Diagnostic> {
    let res = check(&app(extra));
    assert!(res.program.is_none(), "{extra}");
    assert!(!res.errors.is_empty());
    for e in &res.errors {
        assert_eq!(e.code, "E0305", "{e:?}");
        assert!(!e.fix.is_empty() && e.line > 0, "{e:?}");
        assert!(e.message.contains(" tests the role in `"), "{e:?}");
        assert!(e.message.contains(&format!("action `{culprit}` (app.lingot:")), "{e:?}");
    }
    res.errors
}

/// La règle proposée par la correction : `policy <action>: ...;`.
fn proposed(fix: &str, action: &str) -> String {
    let start = fix.find(&format!("`policy {action}: ")).expect(fix) + 1;
    let end = start + fix[start..].find(";`").expect(fix) + 1;
    fix[start..end].to_string()
}

const SET_MY_ROLE: &str = "action set_my_role(list_id id, role mrole) as
begin
  update members set role = :role where list_id = :list_id and user_id = session.user_id;
end;
policy set_my_role: is_member(:list_id);";

#[test]
fn the_base_compiles_and_lists_its_role_columns() {
    // La ligne créatrice (`new_list`, `'owner'` à côté de la clé créée) et
    // l'invitation par le propriétaire (`share` sous `owns`) sont sûres.
    let p = ok("");
    let text = access_text(&p);
    assert!(text.contains("  roles trusted: members.role\n"), "{text}");
    let json = access_json(&p);
    assert!(
        json.contains("{\"name\":\"members.role\",\"kind\":\"role\",\"trusted\":true}"),
        "{json}"
    );
    // `profiles.role` est éprouvée par `is_admin`, mais aucune règle ne
    // l'appelle ici : ce n'est pas une colonne de rôle.
    assert!(!text.contains("profiles.role"), "{text}");
}

#[test]
fn a_member_who_promotes_herself_is_refused_and_the_fix_compiles() {
    let errs = refused(SET_MY_ROLE, "set_my_role");
    // Chaque règle qui éprouve le rôle : `share`, `unshare`, `add_entry`,
    // `members_of`. Une seule erreur pour cette cause, qui les nomme (banc
    // n° 3, 12 décembre 2026 ; il y en avait quatre, une par règle).
    assert_eq!(errs.len(), 1, "{errs:#?}");
    let e = errs.iter().find(|e| e.message.contains("view `members_of`")).unwrap();
    for unit in ["action `share`", "action `unshare`", "action `add_entry`"] {
        assert!(e.message.contains(unit), "{unit}\n{e:?}");
    }
    for part in [
        "the policy `owns(:list_id)` of view `members_of` tests the role in `members.role` (`members.role = 'owner'`), which a user may write without holding a role that grants as much, so the test proves nothing",
        "action `set_my_role` (app.lingot:",
        "writes `:role` (any of `'reader'`, `'editor'` or `'owner'`) into `members.role`, a role that passes `members.role = 'owner'` and `members.role in ('editor', 'owner')`",
        "its policy `is_member(:list_id)` requires of its user no role in `members.role` for the row it writes",
    ] {
        assert!(e.message.contains(part), "{part}\n{e:?}");
    }
    for part in [
        "`policy set_my_role: is_member(:list_id) and owns(:list_id);`",
        "`check :role in ('reader') else 'invalid_role';`",
    ] {
        assert!(e.fix.contains(part), "{part}\n{e:?}");
    }
    // La correction appliquée telle quelle compile.
    let fixed = SET_MY_ROLE.replace(
        "policy set_my_role: is_member(:list_id);",
        &proposed(&e.fix, "set_my_role"),
    );
    ok(&fixed);
    // L'autre correction aussi : ne s'écrire qu'un rôle sans droit.
    ok(&SET_MY_ROLE.replace("begin\n", "begin\n  check :role in ('reader') else 'invalid_role';\n"));
    // Avec `else not_found` (agent neuf de Notes, 26 décembre 2026) : la
    // condition proposée va avant `else not_found`, et la correction compile.
    let nf = SET_MY_ROLE.replace(
        "policy set_my_role: is_member(:list_id);",
        "policy set_my_role: is_member(:list_id) else not_found;",
    );
    let errs = refused(&nf, "set_my_role");
    let e = errs.iter().find(|e| e.message.contains("view `members_of`")).unwrap();
    assert!(
        e.fix
            .contains("`policy set_my_role: is_member(:list_id) and owns(:list_id) else not_found;`"),
        "{e:?}"
    );
    ok(&nf.replace(
        "policy set_my_role: is_member(:list_id) else not_found;",
        &proposed(&e.fix, "set_my_role"),
    ));
}

#[test]
fn an_editor_may_not_promote_herself_but_may_step_down() {
    // Sous `is_editor`, un éditeur qui s'écrit `owner` grimpe.
    let up = SET_MY_ROLE.replace("is_member(:list_id);", "is_editor(:list_id);");
    let errs = refused(&up, "set_my_role");
    assert!(
        errs[0].message.contains(
            "its policy `is_editor(:list_id)` also admits a user whose own role is only `'editor'`, which does not pass them all"
        ),
        "{errs:#?}"
    );
    let fixed = up.replace(
        "policy set_my_role: is_editor(:list_id);",
        &proposed(&errs[0].fix, "set_my_role"),
    );
    ok(&fixed);
    // Borné à ce qu'un éditeur a déjà : il ne fait que descendre.
    ok(&up.replace(
        "begin\n",
        "begin\n  check :role in ('reader', 'editor') else 'invalid_role';\n",
    ));
    // Un membre qui se rétrograde : une constante sans droit.
    ok("action step_down(list_id id) as
begin
  update members set role = 'reader' where list_id = :list_id and user_id = session.user_id;
end;
policy step_down: is_member(:list_id);");
    // Se retirer : rien n'écrit le rôle.
    ok("action leave(list_id id) as
begin
  delete from members where list_id = :list_id and user_id = session.user_id;
end;
policy leave: is_member(:list_id);");
}

#[test]
fn the_owner_promotes_and_invites_with_a_role() {
    // Le propriétaire de la liste (par son rôle) promeut un membre. Depuis
    // le 8 décembre 2026 (« Rôle donné par un membre »), donner `'owner'`
    // fait de `'owner'` un rôle que les membres se donnent : chaque
    // promotion sous `owns` doit alors suivre la ligne de son donneur ; on
    // borne donc la promotion aux rôles que seul le propriétaire donne.
    let promote = "action promote(list_id id, who id, role mrole) as
begin
  update members set role = :role where list_id = :list_id and user_id = :who;
end;
policy promote: owns(:list_id);";
    let errs = refused(promote, "promote");
    assert!(
        errs[0]
            .message
            .contains("whose required role ('owner') is itself given by members"),
        "{errs:#?}"
    );
    let bounded = "begin\n  check :role in ('reader', 'editor') else 'invalid_role';\n";
    ok(&promote.replace("begin\n", bounded));
    // Par la clé de la ligne de membre, `owns` appelé sur sa liste.
    ok(&"action promote_row(member_id id, role mrole) as
begin
  update members set role = :role where id = :member_id;
end;
policy promote_row: exists (select 1 from members x where x.id = :member_id and owns(x.list_id));"
        .replace("begin\n", bounded));
    // Le propriétaire par la colonne de compte du conteneur.
    ok("action grant(list_id id, who id, role mrole) as
begin
  insert into members (list_id, user_id, role) values (:list_id, :who, :role) on conflict (list_id, user_id) do update set role = excluded.role;
end;
policy grant: exists (select 1 from lists x where x.id = :list_id and x.owner = session.user_id);");
}

#[test]
fn an_invitation_by_an_editor_is_bounded_by_its_role() {
    let invite = "action invite(list_id id, who id, role mrole) as
begin
  insert into members (list_id, user_id, role) values (:list_id, :who, :role) on conflict do nothing;
end;
policy invite: is_editor(:list_id);";
    let errs = refused(invite, "invite");
    assert!(
        errs[0].message.contains("action `invite` (app.lingot:") && errs[0].message.contains("`'editor'`"),
        "{errs:#?}"
    );
    // Bornée à ce qu'un éditeur a, l'invitation reste un rôle donné par un
    // membre (8 décembre 2026) : sans colonne qui la lie à la ligne de
    // l'éditeur, refusée ; `unscoped (members)` dit que le rôle survit.
    // La forme liée est éprouvée dans `given.rs`.
    let bounded = invite.replace(
        "begin\n",
        "begin\n  check :role in ('reader', 'editor') else 'invalid_role';\n",
    );
    let errs = refused(&bounded, "invite");
    assert!(
        errs.iter().all(|e| e
            .message
            .contains("which a member may give to another without tying the role given to the giver's own row")),
        "{errs:#?}"
    );
    ok(&bounded.replace(
        "policy invite: is_editor(:list_id);",
        "policy invite: is_editor(:list_id) unscoped (members);",
    ));
}

#[test]
fn the_role_of_another_list_grants_nothing_here() {
    // Propriétaire de `:mine`, membre de `:other` : son rôle dans sa liste
    // ne lui donne rien dans l'autre.
    let errs = refused(
        "action cross(mine id, other id, role mrole) as
begin
  update members set role = :role where list_id = :other and user_id = session.user_id;
end;
policy cross: owns(:mine) and is_member(:other);",
        "cross",
    );
    assert!(
        errs[0]
            .fix
            .contains("`policy cross: owns(:mine) and is_member(:other) and owns(:other);`"),
        "{errs:#?}"
    );
}

#[test]
fn only_the_creating_action_writes_the_first_owner() {
    // La même insertion sans clé créée : n'importe qui se fait propriétaire
    // de n'importe quelle liste (la référence l'est aussi : E0305).
    let res = check(&app("action claim(l id) as
begin
  insert into members (list_id, user_id, role) values (:l, session.user_id, 'owner');
end;
policy claim: authenticated;"));
    assert!(res.program.is_none());
    assert!(
        res.errors
            .iter()
            .any(|e| e.message.contains(" tests the role in `members.role`") && e.message.contains("action `claim`")),
        "{:#?}",
        res.errors
    );
}

#[test]
fn a_global_role_is_written_only_by_a_holder_of_it_or_under_unscoped() {
    let rule = "view admin_lists() as select l.id from lists l order by l.id limit 10 scan (lists);
policy admin_lists: is_admin();
action register_profile() as
begin
  insert into profiles (user_id) values (session.user_id) on conflict do nothing;
end;
policy register_profile: authenticated;";
    // Le profil créé prend `'client'`, que nulle règle n'éprouve : sûr.
    let p = ok(rule);
    assert!(access_text(&p).contains("  roles trusted: members.role, profiles.role\n"));
    // Se faire administrateur soi-même.
    let promote_me = format!(
        "{rule}
action become(role prole) as
begin
  update profiles set role = :role where user_id = session.user_id;
end;
policy become: authenticated;"
    );
    let errs = refused(&promote_me, "become");
    let e = errs.iter().find(|e| e.message.contains("view `admin_lists`")).unwrap();
    assert!(e.fix.contains("`policy become: is_admin();`"), "{e:?}");
    ok(&promote_me.replace("policy become: authenticated;", &proposed(&e.fix, "become")));
    // Un administrateur qui nomme un autre compte : `unscoped` déclaré,
    // listé par `lingot access`.
    let p = ok(&format!(
        "{rule}
action set_role(uid id, role prole) as
begin
  update profiles set role = :role where user_id = :uid;
end;
policy set_role: authenticated unscoped (profiles);"
    ));
    let text = access_text(&p);
    assert!(
        text.contains("  role under `unscoped`: profiles.role: action `set_role` (app.lingot:"),
        "{text}"
    );
    assert!(text.contains("actions with `unscoped` writes: set_role"), "{text}");
}

#[test]
fn an_action_launched_by_the_code_writes_a_role_only_for_a_value_its_perform_controls() {
    let toml = format!("{TOML}[operator]\ntoken_env = \"OP\"\nheader = \"X-Op\"\n");
    let run = |extra: &str| {
        check(&SourceSet {
            toml: Some(toml.clone()),
            files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
            templates: vec![("login.html".to_string(), LOGIN.to_string())],
            ..Default::default()
        })
    };
    let chain = |rule: &str| {
        format!(
            "effect notify(list_id id, uid id) as post \"http://127.0.0.1:8097/j\" json (list_id => :list_id) then joined(list_id => :list_id, uid => :uid);
action ask(list_id id) as begin perform notify(list_id => :list_id, uid => session.user_id); end;
policy ask: {rule};
action joined(list_id id, uid id) as begin update members set role = 'owner' where list_id = :list_id and user_id = :uid; end;
policy joined: operator;"
        )
    };
    // Lancée par un propriétaire : sûre pour un rôle que seul le
    // propriétaire donne (`'editor'`).
    let res = run(&chain("owns(:list_id)").replace("set role = 'owner'", "set role = 'editor'"));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    // Donner `'owner'` par une suite fait de `'owner'` un rôle que les
    // membres se donnent, et la ligne du donneur ne traverse pas un effet
    // (8 décembre 2026) : refusée.
    let res = run(&chain("owns(:list_id)"));
    assert!(res.program.is_none());
    assert!(
        res.errors.iter().any(|e| e.code == "E0305"
            && e.message.contains("action `joined` (app.lingot:")
            && e.message.contains("cannot be carried through an effect")),
        "{:#?}",
        res.errors
    );
    // Lancée par n'importe quel membre : il se fait propriétaire.
    let res = run(&chain("is_member(:list_id)"));
    assert!(res.program.is_none());
    assert!(
        res.errors.iter().all(|e| e.code == "E0305"
            && e.message.contains("action `joined` (app.lingot:")
            && e.message.contains(
                "is launched by the code, without the operator token and without a user, so it vouches for no role"
            )),
        "{:#?}",
        res.errors
    );
}

#[test]
fn a_long_chain_of_suites_is_followed_once() {
    // Sept effets en chaîne, trois `perform` par action : le suivi du rôle
    // jusqu'au `perform` d'origine est mémoïsé (sans lui : 3^7 chemins, par
    // écriture).
    let toml = format!("{TOML}[operator]\ntoken_env = \"OP\"\nheader = \"X-Op\"\n");
    let mut src = String::from("action start(list_id id) as begin");
    for _ in 0..3 {
        src.push_str(" perform e1(list_id => :list_id);");
    }
    src.push_str(" end;\npolicy start: owns(:list_id);\n");
    for k in 1..=7 {
        src.push_str(&format!(
            "effect e{k}(list_id id) as post \"http://127.0.0.1:8097/s{k}\" json (list_id => :list_id) then a{k}(list_id => :list_id);\naction a{k}(list_id id) as begin"
        ));
        let body = if k < 7 {
            format!(" perform e{}(list_id => :list_id);", k + 1).repeat(3)
        } else {
            " update members set role = 'editor' where list_id = :list_id and role = 'reader';".to_string()
        };
        src.push_str(&format!("{body} end;\npolicy a{k}: operator;\n"));
    }
    let started = std::time::Instant::now();
    let res = check(&SourceSet {
        toml: Some(toml),
        files: vec![("app.lingot".into(), format!("{BASE}\n{src}"))],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
}

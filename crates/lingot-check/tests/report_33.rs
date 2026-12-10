//! Rapport n° 33 (contre-essai de l'upsert et d'E0409).
//!
//! - H1 : un `exists` sur une « table d'appartenance » ne lie plus rien,
//!   ni pour E0409 ni pour le cas (E) de la mise à jour sur conflit. Une
//!   table que l'utilisateur remplit lui-même (la chaîne `parent`, des
//!   favoris, la table écrite) suffisait. Une table partagée : `operator`,
//!   ou la dérogation déclarée `unscoped (t)`.
//! - M1 : E0205 « clé d'une autre table » s'applique au `set` d'un upsert.
//! - B2 : le domaine d'un `let` survit à `max`, `min`, `coalesce`, `case`.
//! - B3 : la correction d'E0409 pour `auth_user` est `u.id = session.user_id`.
//! - B7 : `excluded.id` donne E0216 avant le type ou le domaine.

use lingot_check::report::access_text;
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"r33\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/r.redb\"\n[operator]\ntoken_env = \"OP_TOKEN\"\nheader = \"X-Op-Token\"\n";

const TABLES: &str = "
enum mrole ('reader', 'editor');
table lists (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  name text not null,
  parent id references lists(id) on delete set null
);
table items (id id primary key, list_id id not null references lists(id) on delete cascade, title text not null);
table entries (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  list_id id not null references lists(id) on delete cascade,
  ref text not null,
  val text,
  unique (list_id, ref)
);
table boards (id id primary key, name text not null);
table pins (
  id id primary key,
  board_id id not null references boards(id) on delete cascade,
  user_id id not null default session.user_id references auth_user(id) on delete cascade,
  unique (board_id, user_id)
);
table board_members (
  id id primary key,
  board_id id not null references boards(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  role mrole not null
);
table cards (
  id id primary key,
  board_id id not null references boards(id) on delete cascade,
  ref text not null,
  title text not null,
  unique (board_id, ref)
);
table books (id id primary key, owner id references auth_user(id) on delete set null, name text not null);
table notes (id id primary key, book_id id not null references books(id) on delete cascade, title text not null);
table e2 (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  list_id id references lists(id) on delete cascade,
  book_id id references books(id) on delete cascade,
  ref text not null,
  seen int not null default 0,
  unique (owner, ref)
);
table msgs (
  id id primary key,
  recipient id not null references auth_user(id) on delete cascade,
  ref text not null,
  body text
);
page \"/login\" () render \"login.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn app(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{TABLES}\n{extra}"))],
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

#[track_caller]
fn errors(extra: &str) -> Vec<lingot_syntax::Diagnostic> {
    let res = check(&app(extra));
    assert!(res.program.is_none(), "{extra}");
    for e in &res.errors {
        assert!(!e.fix.is_empty() && e.line > 0, "{e:?}");
    }
    res.errors
}

#[track_caller]
fn has(errs: &[lingot_syntax::Diagnostic], code: &str, part: &str) -> lingot_syntax::Diagnostic {
    errs.iter()
        .find(|e| e.code == code && e.message.contains(part))
        .unwrap_or_else(|| panic!("no {code} with {part:?}: {errs:#?}"))
        .clone()
}

fn action(policy: &str, stmt: &str) -> String {
    format!("action a(doc json = null) as\nbegin\n  {stmt}\nend;\npolicy a: {policy};")
}

/// Écritures libres (tables d'autorité, 7 décembre 2026) : chacun choisit le
/// parent de sa liste, la liste d'une entrée, le tableau d'une épingle. Sans
/// elles, aucune action n'écrirait ces colonnes, qui seraient de confiance.
const FREE: &str = "
action new_list(parent id = null) as
begin
  insert into lists (owner, name, parent) values (session.user_id, 'n', :parent);
end;
policy new_list: authenticated;
action put_entry(list_id id) as
begin
  insert into entries (list_id, ref) values (:list_id, 'r');
end;
policy put_entry: authenticated;
action pin(board_id id) as
begin
  insert into pins (board_id) values (:board_id);
end;
policy pin: authenticated;
";

fn free(policy: &str, stmt: &str) -> String {
    format!("{}\n{FREE}", action(policy, stmt))
}

#[test]
fn an_exists_on_a_table_the_user_fills_ties_nothing() {
    // Forme 1 (`s5.py`) : la chaîne `parent` du rapport n° 32, dans un
    // `exists` ; en ingestion et en mise à jour sur conflit.
    let parent = "where exists (select 1 from lists mine where mine.parent = x.id and mine.owner = session.user_id)";
    let ing = format!(
        "insert into items (list_id, title) select x.id, 't' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') {parent};"
    );
    has(&errors(&free("authenticated", &ing)), "E0409", "rows of `lists`");
    let ups = format!(
        "insert into entries (list_id, ref, val) select x.id, coalesce(json_text(e.value, '/r'), ''), json_text(e.value, '/v') from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') {parent} on conflict (list_id, ref) do update set val = excluded.val;"
    );
    let errs = errors(&free("authenticated", &ups));
    has(&errs, "E0409", "rows of `lists`");
    let e = has(&errs, "E0305", "updates on conflict rows of `entries`");
    // Tables d'autorité (changement délibéré, 7 décembre 2026) : la
    // correction nomme l'écriture libre de `lists.parent` (`new_list`) et
    // propose d'en contrôler la valeur par le propriétaire de la liste ;
    // jamais d'`exists` sur la chaîne `parent` ni sur une table de membres.
    assert!(
        e.message.contains("`lists.parent`") && e.message.contains("`new_list`"),
        "{e:?}"
    );
    assert!(!e.fix.contains("mine.parent") && !e.fix.contains("members"), "{e:?}");
    assert!(
        e.fix
            .contains("exists (select 1 from lists x where x.id = :parent and x.owner = session.user_id)"),
        "{e:?}"
    );

    // Forme 3 : la table écrite elle-même (une entrée qu'on a insérée dans
    // la liste d'un autre).
    let selfm = "insert into entries (list_id, ref, val) select x.id, coalesce(json_text(e.value, '/r'), ''), json_text(e.value, '/v') from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') where exists (select 1 from entries z where z.list_id = x.id and z.owner = session.user_id) on conflict (list_id, ref) do update set val = excluded.val;";
    let errs = errors(&free("authenticated", selfm));
    has(&errs, "E0409", "rows of `lists`");
    has(&errs, "E0305", "`entries`");

    // La forme juste : la liste porte elle-même son propriétaire.
    ok(&action(
        "authenticated",
        &ups.replace(parent, "where x.owner = session.user_id"),
    ));
}

#[test]
fn a_table_without_an_account_is_operator_or_declared_unscoped() {
    // Forme 2 (`s1.py`) : un tableau sans propriétaire, des épingles
    // posées par tout compte, des membres à rôle. Ni la correction d'E0409
    // ni celle d'E0223 ne proposent d'`exists` (avant : sur `pins`).
    let bare = "insert into cards (board_id, ref, title) select x.id, coalesce(json_text(e.value, '/ref'), ''), 't' from json_each(:doc, '') e join boards x on x.id = json_id(e.value, '/b');";
    let e = has(&errors(&action("authenticated", bare)), "E0409", "rows of `boards`");
    for bad in ["exists (", "pins", "board_members", "<"] {
        assert!(!e.fix.contains(bad), "{bad}: {e:?}");
    }
    assert!(e.fix.contains("`policy a: operator;`"), "{e:?}");
    assert!(e.fix.contains("`policy a: authenticated unscoped (boards);`"), "{e:?}");
    assert!(e.fix.contains("answer yourself"), "{e:?}");
    let bad223 =
        "insert into cards (board_id, ref, title) select json_id(e.value, '/b'), 'r', 't' from json_each(:doc, '') e;";
    let e = has(&errors(&action("authenticated", bad223)), "E0223", "`json_id`");
    assert!(!e.fix.contains("exists (") && !e.fix.contains("pins"), "{e:?}");
    // La correction d'avant, appliquée telle quelle : refusée.
    let pinned = bare.replace(
        ");",
        ") where exists (select 1 from pins p where p.board_id = x.id and p.user_id = session.user_id);",
    );
    has(&errors(&free("authenticated", &pinned)), "E0409", "rows of `boards`");
    let ups = pinned.replace(
        ";",
        " on conflict (board_id, ref) do update set title = excluded.title;",
    );
    let errs = errors(&free("authenticated", &ups));
    has(&errs, "E0409", "rows of `boards`");
    has(&errs, "E0305", "`cards`");

    // Les deux voies : `operator`, ou la table déclarée partagée. La
    // dérogation couvre aussi la mise à jour sur conflit.
    ok(&action("operator", bare));
    let p = ok(&action("authenticated unscoped (boards)", bare));
    let text = access_text(&p);
    assert!(text.starts_with("review first\n"), "{text}");
    assert!(text.contains("unscoped: boards"), "{text}");
    let ups = bare.replace(
        ";",
        " on conflict (board_id, ref) do update set title = excluded.title;",
    );
    has(&errors(&action("authenticated", &ups)), "E0305", "`cards`");
    ok(&action("authenticated unscoped (boards, cards)", &ups));
    // Un filtre de rôle reste permis, sous la responsabilité de l'auteur,
    // quand chacun s'inscrit lui-même dans `board_members`.
    let by_role = bare.replace(");", ") where exists (select 1 from board_members m where m.board_id = x.id and m.user_id = session.user_id and m.role in ('editor'));");
    let join = "action join_board(board_id id) as\nbegin\n  insert into board_members (board_id, user_id, role) values (:board_id, session.user_id, 'editor');\nend;\npolicy join_board: authenticated;";
    ok(&format!(
        "{}\n{join}",
        action("authenticated unscoped (boards)", &by_role)
    ));
    // Tables d'autorité (changement de règle délibéré, 7 décembre 2026) :
    // aucune action n'écrit `board_members` librement, la table est de
    // confiance et l'`exists` lie ; la dérogation devient inutile.
    ok(&action("authenticated", &by_role));
    has(
        &errors(&action("authenticated unscoped (boards)", &by_role)),
        "E0305",
        "`unscoped` names `boards`",
    );
}

#[test]
fn unscoped_for_a_feed_is_refused_where_it_is_useless_or_wrong() {
    let own = "insert into items (list_id, title) select x.id, 't' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') where x.owner = session.user_id;";
    // Inutile : la table est déjà liée.
    let e = has(
        &errors(&action("authenticated unscoped (lists)", own)),
        "E0305",
        "`unscoped` names `lists`",
    );
    assert!(e.fix.contains("remove it"), "{e:?}");
    // Sans dérogation, E0409 dit de comparer la colonne de compte, ou de
    // déclarer la lecture.
    let open = "insert into items (list_id, title) select x.id, 't' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l');";
    let errs = errors(&action("authenticated", open));
    let e = has(&errs, "E0409", "rows of `lists`");
    assert!(e.fix.contains("x.owner = session.user_id"), "{e:?}");
    // Banc n° 1 (10 décembre 2026), changement délibéré de règle : une table qui a
    // une colonne de compte se déclare (`unscoped`), pour nommer les lignes
    // d'autres comptes ; E0409 n'est plus rendue. Avant, la dérogation ne
    // valait que pour une table sans colonne de compte.
    let errs = check(&app(&action("authenticated unscoped (lists)", open))).errors;
    assert!(errs.iter().all(|e| e.code != "E0409"), "{errs:#?}");
    // Une action `public` n'a pas d'utilisateur : la dérogation ne la
    // couvre pas.
    let bare = "insert into cards (board_id, ref, title) select x.id, 'r', 't' from json_each(:doc, '') e join boards x on x.id = json_id(e.value, '/b');";
    let errs = errors(&action("public unscoped (boards)", bare));
    assert_eq!(errs.len(), 1, "{errs:#?}");
    has(&errs, "E0409", "is `public`");
}

#[test]
fn the_fix_for_auth_user_is_the_users_own_id() {
    // B3 : avant, un `exists` sur `lists` dont la même colonne servait de
    // lien et de compte.
    let stmt = "insert into msgs (recipient, ref, body) select u.id, coalesce(json_text(e.value, '/r'), ''), 'b' from json_each(:doc, '') e join auth_user u on u.email = json_text(e.value, '/email');";
    let e = has(&errors(&action("authenticated", stmt)), "E0409", "rows of `auth_user`");
    assert!(e.fix.contains("add `where u.id = session.user_id`"), "{e:?}");
    assert!(!e.fix.contains("exists ("), "{e:?}");
    ok(&action(
        "authenticated",
        &stmt.replace(");", ") where u.id = session.user_id;"),
    ));
    // `unscoped (auth_user)` ne couvre pas une ingestion : `auth_user` a
    // sa clé, la correction est de la comparer.
    has(
        &errors(&action("authenticated unscoped (auth_user)", stmt)),
        "E0409",
        "rows of `auth_user`",
    );
}

#[test]
fn the_set_of_an_upsert_keeps_the_domain_of_a_key() {
    // M1 : `excluded.c`, `<table>.c`, `session.user_id`, sous `json_each`.
    let base = "insert into e2 (list_id, ref) values (null, 'r') on conflict (owner, ref) do update set ";
    for (set, got) in [
        ("book_id = excluded.list_id", "`lists`"),
        ("book_id = e2.list_id", "`lists`"),
        ("book_id = e2.owner", "`auth_user`"),
        ("list_id = session.user_id", "`auth_user`"),
        ("list_id = e2.id", "`e2`"),
        ("book_id = coalesce(excluded.list_id, e2.book_id)", "`lists`"),
    ] {
        let errs = errors(&action("authenticated", &format!("{base}{set};")));
        let e = has(&errs, "E0205", "is the key of a row of");
        assert!(e.message.contains(got), "{set}: {e:?}");
    }
    let feed = "insert into e2 (list_id, ref) select x.id, coalesce(json_text(e.value, '/r'), '') from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') where x.owner = session.user_id on conflict (owner, ref) do update set book_id = excluded.list_id;";
    has(&errors(&action("authenticated", feed)), "E0205", "`e2.book_id`");
    // Les formes justes.
    ok(&action(
        "authenticated",
        &format!("{base}list_id = excluded.list_id, book_id = e2.book_id, seen = e2.seen + 1;"),
    ));
    // B7 : `excluded.id` dit sa vraie cause, quel que soit le type.
    for set in ["seen = excluded.id", "list_id = excluded.id"] {
        let errs = errors(&action("authenticated", &format!("{base}{set};")));
        assert_eq!(errs.len(), 1, "{set}: {errs:#?}");
        has(&errs, "E0216", "`excluded.id` does not exist");
    }
}

#[test]
fn a_let_keeps_the_domain_under_an_aggregate_or_a_computation() {
    // B2 : `max`, `min`, `coalesce`, `case` dans un `let`, en `insert`
    // comme en `update`.
    for (let_, write) in [
        (
            "let v = select max(l.id) from lists l where l.owner = session.user_id;",
            "insert into notes (book_id, title) values (coalesce(:v, :b), 'x');",
        ),
        (
            "let v = select min(l.id) from lists l where l.owner = session.user_id;",
            "insert into notes (book_id, title) values (coalesce(:v, :b), 'x');",
        ),
        (
            "let v = select coalesce(x.id, x.id) from lists x where x.id = :l and x.owner = session.user_id;",
            "insert into notes (book_id, title) values (coalesce(:v, :b), 'x');",
        ),
        (
            "let v = select case when x.name = '' then x.id else x.id end from lists x where x.id = :l and x.owner = session.user_id;",
            "insert into notes (book_id, title) values (coalesce(:v, :b), 'x');",
        ),
        (
            "let v = select coalesce(x.id, x.id) from lists x where x.id = :l and x.owner = session.user_id;",
            "update notes set book_id = coalesce(:v, :b) where id = :b;",
        ),
    ] {
        let src = format!(
            "action a(b id, l id) as\nbegin\n  {let_}\n  {write}\nend;\npolicy a: authenticated unscoped (notes);"
        );
        let src = if write.starts_with("insert") {
            src.replace(" unscoped (notes)", "")
        } else {
            src
        };
        let errs = errors(&src);
        has(&errs, "E0205", "is the key of a row of `lists`");
    }
    // `select coalesce(max(y.id), :b)` d'un `insert ... select`.
    let src = "action a(b id) as\nbegin\n  insert into notes (book_id, title) select coalesce(max(y.id), :b), '' from lists y where y.owner = session.user_id;\nend;\npolicy a: authenticated;";
    has(&errors(src), "E0205", "is the key of a row of `lists`");
    // La forme juste : un carnet.
    ok(
        "action a(b id) as\nbegin\n  let v = select max(k.id) from books k where k.owner = session.user_id;\n  insert into notes (book_id, title) values (coalesce(:v, :b), 'x');\nend;\npolicy a: authenticated;",
    );
}

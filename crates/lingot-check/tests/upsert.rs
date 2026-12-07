//! `insert ... on conflict (k) do update set ...` à la compilation (7
//! décembre 2026) : la cible nomme exactement une contrainte `unique`, `set`
//! ne touche ni `id`, ni la clé, ni un `file`, et ne lit que la ligne
//! présente, `excluded`, les paramètres et les variables. La mise à jour est
//! une écriture d'une ligne existante : hors `operator`, elle tient la
//! promesse d'E0305 (la clé désigne une ligne de l'utilisateur), sauf
//! dérogation `unscoped`.

use lingot_check::ir::{CStmt, Program};
use lingot_check::report::{access_json, access_text, explain_action, explain_text};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"offers\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/o.redb\"\n[operator]\ntoken_env = \"OP_TOKEN\"\nheader = \"X-Op-Token\"\n";

const TABLES: &str = "
table offers (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  ref text not null,
  title text,
  price decimal(2),
  seen int not null default 0,
  photo file,
  unique (owner, ref)
);
table catalog (
  id id primary key,
  code text not null,
  label text not null,
  unique (code)
);
table lists (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  name text not null
);
table items (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  ref text not null,
  title text not null,
  unique (list_id, ref)
);
table notes (
  id id primary key,
  body text not null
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
fn ok(extra: &str) -> Program {
    let res = check(&app(extra));
    assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
    res.program.unwrap()
}

#[track_caller]
fn refused(extra: &str, code: &str, part: &str) -> lingot_syntax::Diagnostic {
    let res = check(&app(extra));
    assert_eq!(res.errors.len(), 1, "{extra}\n{:#?}", res.errors);
    assert!(res.program.is_none());
    let e = res.errors[0].clone();
    assert_eq!(e.code, code, "{extra}\n{e:#?}");
    assert!(e.message.contains(part), "{part:?} not in {e:#?}");
    assert!(!e.fix.is_empty() && e.line > 0 && e.column > 0, "{e:?}");
    e
}

/// Action `put` de paramètres `params` et de règle `policy` qui exécute `stmt`.
fn action(params: &str, policy: &str, stmt: &str) -> String {
    format!("action put({params}) as\nbegin\n  {stmt}\nend;\npolicy put: {policy};")
}

const PUT: &str = "insert into offers (owner, ref, price) values (session.user_id, :ref, :price)
    on conflict (owner, ref) do update set price = excluded.price, seen = offers.seen + 1;";

const FEED: &str = "insert into offers (ref, title, price)
    select coalesce(json_text(e.value, '/ref'), ''), json_text(e.value, '/title'), json_decimal(e.value, '/price', 2)
    from json_each(:doc, '/offers') e
    where json_text(e.value, '/ref') is not null
    on conflict (owner, ref) do update set title = excluded.title, price = coalesce(excluded.price, offers.price);";

#[test]
fn admitted_forms() {
    // `values`, clé tenue par `session.user_id`.
    let p = ok(&action("ref text, price decimal(2) = null", "authenticated", PUT));
    let a = &p.actions[p.action("put").unwrap()];
    let CStmt::InsertValues {
        upsert: Some(u),
        on_conflict_nothing,
        ..
    } = &a.stmts[0]
    else {
        panic!("{:?}", a.stmts[0]);
    };
    assert!(!on_conflict_nothing);
    assert_eq!(u.sets.len(), 2);
    assert!(u.cur < a.nslots && u.excluded < a.nslots && u.cur != u.excluded);
    // Cible dans un autre ordre, compte rempli par défaut, `where` sur la
    // mise à jour.
    ok(&action(
        "ref text, price decimal(2) = null",
        "authenticated",
        "insert into offers (ref, price) values (:ref, :price)
           on conflict (ref, owner) do update set price = excluded.price where offers.price is null or excluded.price < offers.price;",
    ));
    // Flux : la clé reçoit le compte par défaut.
    let p = ok(&action("doc json = null", "authenticated", FEED));
    let a = &p.actions[p.action("put").unwrap()];
    assert!(matches!(&a.stmts[0], CStmt::InsertSelect { upsert: Some(_), .. }));
    // Flux vers les lignes des listes de l'utilisateur, nommées par `json_id`.
    ok(&action(
        "doc json = null",
        "authenticated",
        "insert into items (list_id, ref, title)
           select x.id, coalesce(json_text(e.value, '/ref'), ''), coalesce(json_text(e.value, '/title'), '')
           from json_each(:doc, '/items') e
           join lists x on x.id = json_id(e.value, '/list_id')
           where x.owner = session.user_id
           on conflict (list_id, ref) do update set title = excluded.title;",
    ));
    // (C) : la règle contrôle la liste.
    ok(&action(
        "list_id id, ref text, title text",
        "exists (select 1 from lists l where l.id = :list_id and l.owner = session.user_id)",
        "insert into items (list_id, ref, title) values (:list_id, :ref, :title)
           on conflict (list_id, ref) do update set title = excluded.title;",
    ));
    // (D) : la liste vient d'être créée.
    ok(&action(
        "ref text",
        "authenticated",
        "let l = insert into lists (owner, name) values (session.user_id, 'new') returning id;
           insert into items (list_id, ref, title) values (:l, :ref, 'x')
           on conflict (list_id, ref) do update set title = excluded.title || '!';",
    ));
    // Une ligne partagée, dite telle ; une action `operator`.
    ok(&action(
        "code text, label text",
        "authenticated unscoped (catalog)",
        "insert into catalog (code, label) values (:code, :label) on conflict (code) do update set label = excluded.label;",
    ));
    ok(&action(
        "code text, label text",
        "operator",
        "insert into catalog (code, label) values (:code, :label) on conflict (code) do update set label = excluded.label;",
    ));
}

#[test]
fn access_and_explain_show_the_update_on_conflict() {
    let p = ok(&action("doc json = null", "authenticated", FEED));
    let text = access_text(&p);
    assert!(
        text.contains(
            "upserts: offers on conflict (owner, ref) do update set title, price (a row with the same key is updated instead of inserted)"
        ),
        "{text}"
    );
    let json = access_json(&p);
    assert!(
        json.contains("\"upserts\":[\"offers on conflict (owner, ref) do update set title, price\"]"),
        "{json}"
    );
    let plan = explain_text(&explain_action(&p, "put").unwrap());
    assert!(plan.contains("Upsert offers on conflict (owner, ref)"), "{plan}");
    // 10 000 éléments, plus la ligne de la clé de chacun.
    assert!(plan.contains("rows read at most: 20000"), "{plan}");
    // Sans mise à jour sur conflit, aucune ligne `upserts`.
    let p = ok(&action(
        "ref text",
        "authenticated",
        "insert into offers (ref) values (:ref) on conflict do nothing;",
    ));
    assert!(!access_text(&p).contains("upserts"));
    assert!(!access_json(&p).contains("upserts"));
}

/// Applique une correction proposée et vérifie que la source compile.
#[track_caller]
fn fixed(extra: &str, from: &str, to: &str) {
    assert!(extra.contains(from), "{from:?} not in {extra}");
    ok(&extra.replacen(from, to, 1));
}

#[test]
fn the_target_names_one_unique_constraint() {
    let src = action(
        "ref text",
        "authenticated",
        "insert into offers (ref) values (:ref) on conflict (ref) do update set seen = offers.seen + 1;",
    );
    let e = refused(&src, "E0216", "does not name a `unique` constraint of `offers`");
    assert!(e.fix.contains("`(owner, ref)`"), "{e:?}");
    fixed(&src, "on conflict (ref)", "on conflict (owner, ref)");
    let e = refused(
        &action(
            "ref text",
            "authenticated",
            "insert into notes (body) values (:ref) on conflict (body) do update set body = excluded.body;",
        ),
        "E0216",
        "does not name a `unique` constraint of `notes`",
    );
    assert!(e.fix.contains("has no `unique` constraint"), "{e:?}");
    refused(
        &action(
            "ref text",
            "authenticated",
            "insert into offers (ref) values (:ref) on conflict (id) do update set seen = 1;",
        ),
        "E0216",
        "`id` is assigned by Lingot",
    );
    refused(
        &action(
            "ref text",
            "authenticated",
            "insert into offers (ref) values (:ref) on conflict (owner, nope) do update set seen = 1;",
        ),
        "E0202",
        "no column `nope`",
    );
    refused(
        &action(
            "ref text",
            "authenticated",
            "insert into offers (ref) values (:ref) on conflict (owner, ref, owner) do update set seen = 1;",
        ),
        "E0207",
        "listed twice",
    );
    // Sans cible, ou avec `do nothing` : hors du sous-ensemble.
    refused(
        &action(
            "ref text",
            "authenticated",
            "insert into offers (ref) values (:ref) on conflict do update set seen = 1;",
        ),
        "E0110",
        "without a conflict target",
    );
    let src = action(
        "ref text",
        "authenticated",
        "insert into offers (ref) values (:ref) on conflict (owner, ref) do nothing;",
    );
    refused(&src, "E0110", "conflict target with `do nothing`");
    fixed(&src, "on conflict (owner, ref) do nothing", "on conflict do nothing");
}

#[test]
fn set_changes_neither_the_key_nor_id_and_reads_no_other_row() {
    let put = |set: &str| {
        action(
            "ref text, price decimal(2) = null",
            "authenticated",
            &format!(
                "insert into offers (ref, price) values (:ref, :price) on conflict (owner, ref) do update set {set};"
            ),
        )
    };
    let src = put("ref = excluded.ref, price = excluded.price");
    refused(&src, "E0216", "part of the conflict target");
    fixed(&src, "ref = excluded.ref, ", "");
    refused(&put("id = offers.id"), "E0216", "`id` cannot be changed");
    refused(
        &put("seen = 1 where excluded.id is not null"),
        "E0216",
        "`excluded.id` does not exist",
    );
    refused(&put("photo = excluded.photo"), "E0219", "cannot set the `file` column");
    refused(
        &put("price = excluded.price, price = offers.price"),
        "E0207",
        "set twice",
    );
    refused(&put("nope = 1"), "E0202", "no column `nope`");
    let src = put("seen = case when exists (select 1 from catalog c where c.code = excluded.ref) then 1 else 0 end");
    refused(&src, "E0216", "reads no other row");
    // Une colonne sans qualificatif est ambiguë : la ligne présente ou la
    // proposée.
    let res = check(&app(&put("price = price")));
    assert!(!res.errors.is_empty() && res.program.is_none());
    refused(&put("price = excluded.title"), "E0205", "");
    // `let` ne lit pas une mise à jour sur conflit ; `in batches` non plus.
    refused(
        &action(
            "ref text",
            "authenticated",
            "let x = insert into offers (ref) values (:ref) on conflict (owner, ref) do update set seen = 1 returning id;",
        ),
        "E0216",
        "always creates exactly one row",
    );
    refused(
        &action(
            "doc json = null",
            "authenticated",
            "insert into catalog (code, label) select n.name, 'x' from lists n where n.owner = session.user_id on conflict (code) do update set label = excluded.label in batches;",
        ),
        "E0902",
        "cannot run `in batches`",
    );
}

#[test]
fn a_user_cannot_overwrite_another_users_row() {
    // Une ligne partagée : sans dérogation, n'importe quel compte écraserait
    // le libellé.
    let src = action(
        "code text, label text",
        "authenticated",
        "insert into catalog (code, label) values (:code, :label) on conflict (code) do update set label = excluded.label;",
    );
    let e = refused(&src, "E0305", "updates on conflict rows of `catalog` found by `(code)`");
    assert!(e.fix.contains("policy put: authenticated unscoped (catalog);"), "{e:?}");
    fixed(
        &src,
        "policy put: authenticated;",
        "policy put: authenticated unscoped (catalog);",
    );
    // Le compte de la clé vient d'un paramètre : la ligne d'un autre.
    let src = action(
        "who id, ref text",
        "authenticated",
        "insert into offers (owner, ref) values (:who, :ref) on conflict (owner, ref) do update set seen = offers.seen + 1;",
    );
    let e = refused(&src, "E0305", "rows of `offers` found by `(owner, ref)`");
    assert!(e.fix.contains("insert `session.user_id` into `offers.owner`"), "{e:?}");
    fixed(&src, "values (:who, :ref)", "values (session.user_id, :ref)");
    // La liste vient d'un paramètre que la règle ne contrôle pas.
    let src = action(
        "list_id id, ref text, title text",
        "authenticated",
        "insert into items (list_id, ref, title) values (:list_id, :ref, :title) on conflict (list_id, ref) do update set title = excluded.title;",
    );
    let e = refused(&src, "E0305", "rows of `items` found by `(list_id, ref)`");
    assert!(e.fix.contains("unscoped (items)"), "{e:?}");
    fixed(
        &src,
        "policy put: authenticated;",
        "policy put: exists (select 1 from lists l where l.id = :list_id and l.owner = session.user_id);",
    );
    // Un flux qui nomme la liste par `json_id` sans la lier à l'utilisateur :
    // E0409 d'abord ; une valeur lue de l'élément ne désigne rien.
    let src = action(
        "doc json = null",
        "authenticated",
        "insert into items (list_id, ref, title)
           select l.id, coalesce(json_text(e.value, '/ref'), ''), 'x'
           from json_each(:doc, '/items') e
           join lists l on l.id = json_id(e.value, '/list_id')
           on conflict (list_id, ref) do update set title = excluded.title;",
    );
    let res = check(&app(&src));
    let codes: Vec<&str> = res.errors.iter().map(|e| e.code).collect();
    assert!(codes.contains(&"E0305") && codes.contains(&"E0409"), "{codes:?}");
    // Le flux d'un catalogue partagé, sans dérogation.
    let src = action(
        "doc json = null",
        "authenticated",
        "insert into catalog (code, label)
           select coalesce(json_text(e.value, '/code'), ''), coalesce(json_text(e.value, '/label'), '')
           from json_each(:doc, '/c') e
           on conflict (code) do update set label = excluded.label;",
    );
    refused(&src, "E0305", "`catalog`");
    fixed(
        &src,
        "policy put: authenticated;",
        "policy put: authenticated unscoped (catalog);",
    );
    // `public` : aucun compte ne tient la clé.
    refused(
        &action(
            "code text, label text",
            "public",
            "insert into catalog (code, label) values (:code, :label) on conflict (code) do update set label = excluded.label;",
        ),
        "E0305",
        "`catalog`",
    );
    // Une dérogation inutile reste refusée : la clé est déjà celle de
    // l'utilisateur.
    let src = action(
        "ref text, price decimal(2) = null",
        "authenticated unscoped (offers)",
        PUT,
    );
    refused(&src, "E0305", "`unscoped` names `offers`");
    fixed(&src, "authenticated unscoped (offers)", "authenticated");
}

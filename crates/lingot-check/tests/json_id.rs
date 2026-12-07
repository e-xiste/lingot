//! `json_id(j, '/p')` à la compilation (rapport n° 30, M1) : sa seule place
//! est `x.id = json_id(e.value, '/p')`, condition `on` d'une table jointe
//! sous `json_each` ; la ligne désignée est liée à l'utilisateur (E0409),
//! sauf dans une action `operator`. Partout ailleurs : E0223. La correction
//! proposée d'E0408 montre `json_id` et compile.

use lingot_check::ir::{Access, CExpr, CStmt, JsonKind};
use lingot_check::report::{access_text, explain_action, explain_text};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"lists\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/l.redb\"\n[operator]\ntoken_env = \"OP_TOKEN\"\nheader = \"X-Op-Token\"\n";

const TABLES: &str = "
table lists (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  name text not null
);
table members (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  unique (list_id, user_id)
);
table tags (
  id id primary key,
  name text not null
);
table items (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  title text not null,
  pos int not null default 0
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
fn refused(extra: &str, code: &str, part: &str) -> lingot_syntax::Diagnostic {
    let res = check(&app(extra));
    assert_eq!(res.errors.len(), 1, "{extra}\n{:#?}", res.errors);
    assert!(res.program.is_none());
    let e = res.errors[0].clone();
    assert_eq!(e.code, code, "{extra}\n{e:#?}");
    assert!(e.message.contains(part), "{e:#?}");
    assert!(!e.fix.is_empty() && e.line > 0 && e.column > 0, "{e:?}");
    e
}

/// Action `ingest(doc json)` de règle `policy` qui exécute `stmt`.
fn action(policy: &str, stmt: &str) -> String {
    format!("action ingest(doc json = null) as\nbegin\n  {stmt}\nend;\npolicy ingest: {policy};")
}

const ATTACH: &str = "insert into items (list_id, title, pos)
    select x.id, coalesce(json_text(e.value, '/title'), ''), e.index
    from json_each(:doc, '/items') e
    join lists x on x.id = json_id(e.value, '/list_id')
    where x.owner = session.user_id;";

#[test]
fn json_id_names_a_row_of_the_user_by_a_join() {
    let p = ok(&action("authenticated", ATTACH));
    let a = &p.actions[p.action("ingest").unwrap()];
    let CStmt::InsertSelect { query, .. } = &a.stmts[0] else {
        panic!("{:?}", a.stmts[0]);
    };
    // La table jointe est lue par clé, la clé lue de l'élément.
    let st = &query.steps[0];
    let Access::Point { id } = &st.access else {
        panic!("{:?}", st.access);
    };
    assert!(
        matches!(id, CExpr::Json(r, _) if r.kind == JsonKind::Id && r.pointer == "/list_id"),
        "{id:?}"
    );
    let plan = explain_text(&explain_action(&p, "ingest").unwrap());
    assert!(plan.contains("json_id(json_each.value, '/list_id')"), "{plan}");
    // B4 : la borne d'une ingestion simple, au lieu de « data dependent ».
    assert!(plan.contains("rows read at most: 20000"), "{plan}");
    let text = access_text(&p);
    assert!(
        text.contains("json_each over :doc at '/items', at most 10000 rows, into items, each element naming a row of lists by json_id"),
        "{text}"
    );
    // Dans l'autre sens, et avec d'autres conditions dans le `on`.
    ok(&action(
        "authenticated",
        "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on json_id(e.value, '/l') = x.id and x.name <> '' where x.owner = session.user_id;",
    ));
    // Liée par un `exists` corrélé (membre de la liste).
    ok(&action(
        "authenticated",
        "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') where exists (select 1 from members m where m.list_id = x.id and m.user_id = session.user_id);",
    ));
    // Deux tables désignées par l'élément, chacune liée.
    let p = ok(&action(
        "authenticated",
        "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') join members m on m.id = json_id(e.value, '/m') and m.list_id = x.id where x.owner = session.user_id;",
    ));
    let text = access_text(&p);
    assert!(text.contains("naming a row of lists, members by json_id"), "{text}");
    // Liée par une jointure vers une ligne de l'utilisateur.
    ok(&action(
        "authenticated",
        "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join members m on m.id = json_id(e.value, '/m') join lists x on x.id = m.list_id where x.owner = session.user_id;",
    ));
}

#[test]
fn json_id_is_free_in_an_operator_action() {
    let p = ok(&action(
        "operator",
        "insert into items (list_id, title) select x.id, coalesce(json_text(e.value, '/t'), '') from json_each(:doc, '/items') e join lists x on x.id = json_id(e.value, '/list_id');",
    ));
    let text = access_text(&p);
    assert!(text.contains("naming a row of lists by json_id"), "{text}");
}

#[test]
fn json_id_names_only_rows_tied_to_the_user() {
    // Aucun lien avec l'utilisateur.
    let e = refused(
        &action(
            "authenticated",
            "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l');",
        ),
        "E0409",
        "names rows of `lists` by `json_id` that are not tied to the user",
    );
    assert!(e.fix.contains("where x.owner = session.user_id"), "{e:?}");
    assert!(e.fix.contains("operator"), "{e:?}");
    // `or` ne lie pas.
    refused(
        &action(
            "authenticated",
            "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') where x.owner = session.user_id or x.name = 'shared';",
        ),
        "E0409",
        "not tied to the user",
    );
    // Une table sans propriétaire : la correction passe par un `exists`.
    let e = refused(
        &format!(
            "table notes (id id primary key, tag id references tags(id) on delete set null, body text not null);\n{}",
            action(
                "authenticated",
                "insert into notes (tag, body) select x.id, 'a' from json_each(:doc, '') e join tags x on x.id = json_id(e.value, '/t');",
            )
        ),
        "E0409",
        "rows of `tags`",
    );
    assert!(e.fix.contains("exists"), "{e:?}");
    // Une action `public` n'a pas d'utilisateur.
    let e = refused(&action("public", ATTACH), "E0409", "is `public`");
    assert!(e.fix.contains("authenticated"), "{e:?}");
    // Une dérogation `unscoped` ne vise que les écritures : elle ne couvre
    // pas une ligne désignée.
    let res = check(&app(&action(
        "authenticated unscoped (lists)",
        "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l');",
    )));
    assert!(res.errors.iter().any(|e| e.code == "E0409"), "{:#?}", res.errors);
}

#[test]
fn json_id_is_refused_anywhere_else() {
    let cases = [
        // Valeur insérée.
        action(
            "authenticated",
            "insert into items (list_id, title) select json_id(e.value, '/l'), 'a' from json_each(:doc, '') e;",
        ),
        // Dans le `where`.
        action(
            "authenticated",
            "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') where x.id = json_id(e.value, '/k') and x.owner = session.user_id;",
        ),
        // Comparé à une autre colonne que la clé de la table jointe.
        action(
            "authenticated",
            "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join members x on x.list_id = json_id(e.value, '/l') and x.user_id = session.user_id;",
        ),
        // La clé d'une autre table que celle jointe.
        action(
            "authenticated",
            "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') join members m on x.id = json_id(e.value, '/m') and m.list_id = x.id and m.user_id = session.user_id where x.owner = session.user_id;",
        ),
        // Un autre document que l'élément.
        action(
            "authenticated",
            "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(:doc, '/l') where x.owner = session.user_id;",
        ),
        // Sous `or`.
        action(
            "authenticated",
            "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') or x.id = json_id(e.value, '/k') where x.owner = session.user_id;",
        ),
        // Une table jointe sans `json_each`.
        action(
            "authenticated",
            "insert into items (list_id, title) select x.id, 'a' from lists l join lists x on x.id = json_id(:doc, '/l') where l.id = x.id and l.owner = session.user_id;",
        ),
        // Dans un `let`, une valeur ou un `check`.
        action("authenticated", "let k = json_id(:doc, '/l');"),
        action("authenticated", "check json_id(:doc, '/l') is not null else 'bad';"),
        action(
            "authenticated",
            "insert into items (list_id, title) values (json_id(:doc, '/l'), 'a');",
        ),
        // Dans une vue.
        "view v(doc json) as select x.name from lists x where x.id = json_id(:doc, '/l') and x.owner = session.user_id limit 1;\npolicy v: authenticated;".to_string(),
    ];
    for src in &cases {
        let res = check(&app(src));
        assert!(res.program.is_none(), "{src}");
        let e = res
            .errors
            .iter()
            .find(|e| e.code == "E0223")
            .unwrap_or_else(|| panic!("{src}\n{:#?}", res.errors));
        assert!(e.message.contains("`json_id` is only allowed"), "{e:?}");
        assert!(
            e.fix
                .contains("join parents x on x.id = json_id(e.value, '/parent_id')"),
            "{e:?}"
        );
    }
    // Même pointeur que les autres lectures.
    refused(
        &action(
            "operator",
            "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, 'l');",
        ),
        "E0223",
        "is not a JSON Pointer",
    );
    refused(
        &action(
            "operator",
            "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value);",
        ),
        "E0204",
        "takes 2 argument(s)",
    );
}

#[test]
fn the_fix_of_e0408_names_json_id_and_compiles() {
    // Une jointure qui peut rendre plusieurs lignes par élément.
    let bad = "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '/items') e join lists x on x.name = json_text(e.value, '/name');";
    let e = refused(
        &action("authenticated", bad),
        "E0408",
        "may give several rows per element",
    );
    // La correction proposée, appliquée telle quelle.
    let at = e.fix.find("`join lists x").expect("a join in the fix") + 1;
    let join = &e.fix[at..at + e.fix[at..].find('`').unwrap()];
    assert_eq!(
        join,
        "join lists x on x.id = json_id(e.value, '/lists_id') where x.owner = session.user_id"
    );
    let fixed = bad.replace("join lists x on x.name = json_text(e.value, '/name')", join);
    ok(&action("authenticated", &fixed));
    // Sans propriétaire : la jointure seule, sous `operator`.
    let bad = "insert into items (list_id, title) select 1, x.name from json_each(:doc, '/items') e join tags x on x.name = json_text(e.value, '/name');";
    let e = refused(&action("operator", bad), "E0408", "may give several rows per element");
    let at = e.fix.find("`join tags x").expect("a join in the fix") + 1;
    let join = &e.fix[at..at + e.fix[at..].find('`').unwrap()];
    let notes = "table notes (id id primary key, tag id references tags(id) on delete set null, body text not null);";
    let fixed = format!(
        "{notes}\n{}",
        action(
            "operator",
            &format!("insert into notes (tag, body) select x.id, x.name from json_each(:doc, '/items') e {join};"),
        )
    );
    ok(&fixed);
    // La correction de E0223 pour `json_id` compile aussi (tables à part).
    let src = "table parents (id id primary key, owner id not null references auth_user(id) on delete cascade);
table children (id id primary key, parent_id id not null references parents(id) on delete cascade, title text);";
    let e = refused(
        &format!(
            "{src}\n{}",
            action(
                "authenticated",
                "insert into children (parent_id, title) select json_id(e.value, '/parent_id'), 'a' from json_each(:doc, '/items') e;"
            )
        ),
        "E0223",
        "`json_id` is only allowed",
    );
    let at = e.fix.find("`insert into items").unwrap() + 1;
    let stmt = &e.fix[at..at + e.fix[at..].find('`').unwrap()];
    let stmt = stmt.replace(
        "insert into items (parent_id, title)",
        "insert into children (parent_id, title)",
    );
    ok(&format!("{src}\n{}", action("authenticated", &stmt)));
}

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
    // Rapport n° 33, H1, puis tables d'autorité (changements de règle
    // délibérés, 7 décembre 2026) : un `exists` sur une table d'appartenance
    // ne lie que si ses colonnes sont de confiance. Ici chacun s'inscrit
    // lui-même dans `members` (`join_list`) : refusé.
    let by_member = action(
        "authenticated",
        "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') where exists (select 1 from members m where m.list_id = x.id and m.user_id = session.user_id);",
    );
    let free = "action join_list(list_id id) as\nbegin\n  insert into members (list_id, user_id) values (:list_id, session.user_id);\nend;\npolicy join_list: authenticated;";
    refused(&format!("{by_member}\n{free}"), "E0409", "rows of `lists`");
    // Le propriétaire seul y ajoute un membre : `members` est une table
    // d'autorité, l'`exists` lie.
    let owner = "action invite(list_id id, who id) as\nbegin\n  insert into members (list_id, user_id) values (:list_id, :who);\nend;\npolicy invite: exists (select 1 from lists l where l.id = :list_id and l.owner = session.user_id);";
    let p = ok(&format!("{by_member}\n{owner}"));
    let text = access_text(&p);
    assert!(
        text.contains("trusted: lists.owner, members.list_id, members.user_id"),
        "{text}"
    );
    // Deux tables désignées par l'élément, chacune liée par elle-même
    // (rapport n° 32, M2 : `members` porte son propre `user_id`).
    let p = ok(&action(
        "authenticated",
        "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') join members m on m.id = json_id(e.value, '/m') and m.list_id = x.id and m.user_id = session.user_id where x.owner = session.user_id;",
    ));
    let text = access_text(&p);
    assert!(
        text.contains("naming a row of lists by json_id, members by json_id"),
        "{text}"
    );
    // Rapport n° 32, M2 : une chaîne de jointures vers une ligne de
    // l'utilisateur ne lie plus (changement de règle consigné).
    refused(
        &action(
            "authenticated",
            "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join members m on m.id = json_id(e.value, '/m') join lists x on x.id = m.list_id where x.owner = session.user_id;",
        ),
        "E0409",
        "rows of `members`",
    );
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
    // Une table sans propriétaire : la correction propose `operator` ou la
    // dérogation déclarée, jamais un `exists` (rapport n° 33, H1, changement
    // de règle délibéré du 7 décembre 2026 ; avant : un `exists`).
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
    assert!(!e.fix.contains("exists ("), "{e:?}");
    assert!(
        e.fix.contains("`policy ingest: authenticated unscoped (tags);`"),
        "{e:?}"
    );
    assert!(e.fix.contains("`policy ingest: operator;`"), "{e:?}");
    // Une action `public` n'a pas d'utilisateur.
    let e = refused(&action("public", ATTACH), "E0409", "is `public`");
    assert!(e.fix.contains("authenticated"), "{e:?}");
    // Banc n° 1 (10 décembre 2026), changement délibéré de règle : la dérogation
    // `unscoped` couvre une table qui a une colonne de compte (nommer les
    // lignes d'autres comptes, déclaré et listé par `lingot access`). Le
    // rapport n° 33 ne l'admettait que pour une table partagée, et la
    // documentation la promettait déjà ici.
    let res = check(&app(&action(
        "authenticated unscoped (lists)",
        "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l');",
    )));
    assert!(res.errors.iter().all(|e| e.code != "E0409"), "{:#?}", res.errors);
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
            e.fix.contains("join lists x on x.id = json_id(e.value, '/list_id')"),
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
    // Rapport n° 32, B1 : elle cite la table écrite et sa clé étrangère.
    let at = e.fix.find("`insert into children").unwrap() + 1;
    let stmt = &e.fix[at..at + e.fix[at..].find('`').unwrap()];
    assert!(
        stmt.contains("join parents x on x.id = json_id(e.value, '/parent_id')"),
        "{stmt}"
    );
    ok(&format!("{src}\n{}", action("authenticated", stmt)));
}

// ---------------------------------------------------------------------------
// Rapport n° 32 : hors `operator`, une ingestion `json_each` ne rattache rien
// à une ligne d'autrui et ne lit rien d'une ligne d'autrui.

const MORE: &str = "
enum share_role ('reader', 'editor');
table folders (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  parent id references folders(id) on delete set null,
  slug text not null,
  name text not null,
  unique (slug)
);
table boards (id id primary key, name text not null);
table board_members (
  id id primary key,
  board_id id not null references boards(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  role share_role not null,
  unique (board_id, user_id)
);
table cards (id id primary key, board_id id not null references boards(id) on delete cascade, title text not null);
table files (
  id id primary key,
  folder_id id not null references folders(id) on delete cascade,
  ref text not null,
  title text not null,
  unique (folder_id, ref)
);
table books (id id primary key, owner id references auth_user(id) on delete set null, name text not null);
table pages (id id primary key, book_id id not null references books(id) on delete cascade, title text not null);
table copies (id id primary key, owner id not null references auth_user(id) on delete cascade, src text, found id);
table loose (id id primary key, tag id references tags(id) on delete set null);
";

/// `stmt` sous la règle `policy`, avec les tables de ce rapport.
fn more(policy: &str, stmt: &str) -> String {
    format!("{MORE}\n{}", action(policy, stmt))
}

#[track_caller]
fn codes(src: &str) -> Vec<lingot_syntax::Diagnostic> {
    let res = check(&app(src));
    assert!(res.program.is_none(), "{src}");
    res.errors
}

/// Applique la correction d'E0409 telle quelle : le code qui suit « add ` »,
/// ajouté à la fin du `select` (avant `on conflict`).
fn apply(stmt: &str, fix: &str) -> String {
    let at = fix.find("add `").expect("an `add` in the fix") + 5;
    let snippet = &fix[at..at + fix[at..].find('`').unwrap()];
    let body = stmt.trim_end().trim_end_matches(';');
    match body.find(" on conflict") {
        Some(i) => format!("{} {snippet}{};", &body[..i], &body[i..]),
        None => format!("{body} {snippet};"),
    }
}

#[test]
fn every_table_under_json_each_is_the_users_own() {
    // H1 : une jointure par colonne `unique`, sans lien.
    let slug = "insert into files (folder_id, ref, title) select x.id, 'r', 't' from json_each(:doc, '') e join folders x on x.slug = json_text(e.value, '/slug');";
    let e = refused(
        &more("authenticated", slug),
        "E0409",
        "names rows of `folders` by `slug`",
    );
    assert!(e.message.contains("alias `x`"), "{e:?}");
    assert!(e.fix.contains("add `where x.owner = session.user_id`"), "{e:?}");
    let p = ok(&more("authenticated", &apply(slug, &e.fix)));
    let text = access_text(&p);
    assert!(text.contains("each element naming a row of folders by slug"), "{text}");
    // H1 : la même jointure, pour lire la ligne d'autrui.
    let exfil = "insert into copies (owner, src, found) select session.user_id, x.name, x.id from json_each(:doc, '') e join folders x on x.slug = json_text(e.value, '/slug');";
    refused(&more("authenticated", exfil), "E0409", "rows of `folders`");
    // Une table jointe par une autre table n'est pas à l'abri.
    let joined = "insert into copies (owner, src) select session.user_id, y.name from json_each(:doc, '') e join folders x on x.id = json_id(e.value, '/f') join folders y on y.id = x.parent where x.owner = session.user_id;";
    let e = refused(&more("authenticated", joined), "E0409", "joins rows of `folders`");
    // B2 : l'alias fautif est nommé, et le `where` existant reçoit `and`.
    assert!(e.message.contains("alias `y`"), "{e:?}");
    assert!(
        e.fix.contains("add `and y.owner = session.user_id` to the `where`"),
        "{e:?}"
    );
    ok(&more("authenticated", &apply(joined, &e.fix)));
    // Une sous-requête qui lit la ligne d'autrui : un oracle d'existence.
    let sub = "insert into copies (owner, src) select session.user_id, 'seen' from json_each(:doc, '') e where exists (select 1 from folders f where f.slug = json_text(e.value, '/s'));";
    refused(
        &more("authenticated", sub),
        "E0409",
        "reads rows of `folders` in a subquery",
    );
    // `public` : aucune table ne peut être à l'utilisateur.
    let own = "insert into files (folder_id, ref, title) select x.id, 'r', 't' from json_each(:doc, '') e join folders x on x.slug = json_text(e.value, '/slug') where x.owner = session.user_id;";
    ok(&more("authenticated", own));
    refused(&more("public", own), "E0409", "is `public`");
    // `operator` reste dispensé.
    ok(&more("operator", slug));
}

#[test]
fn a_chain_of_joins_no_longer_ties_a_row() {
    // M2 : `mine.parent` est une clé que l'utilisateur a choisie.
    let chain = "insert into files (folder_id, ref, title) select x.id, 'r', 't' from json_each(:doc, '') e join folders x on x.id = json_id(e.value, '/f') join folders mine on mine.id = json_id(e.value, '/via') where mine.owner = session.user_id and mine.parent = x.id;";
    let e = refused(
        &more("authenticated", chain),
        "E0409",
        "names rows of `folders` by `json_id`",
    );
    assert!(e.message.contains("alias `x`"), "{e:?}");
    assert!(e.fix.contains("not a chain of joins"), "{e:?}");
    ok(&more("authenticated", &apply(chain, &e.fix)));
    // Une clé commune, ou la clé d'un enfant : pas de lien non plus.
    for src in [
        "insert into files (folder_id, ref, title) select x.id, 'r', 't' from json_each(:doc, '') e join folders x on x.id = json_id(e.value, '/f') join folders mine on mine.id = json_id(e.value, '/via') where mine.owner = session.user_id and mine.parent = x.parent;",
        "insert into files (folder_id, ref, title) select x.id, 'r', 't' from json_each(:doc, '') e join files k on k.id = json_id(e.value, '/k') join folders x on x.id = k.folder_id where exists (select 1 from folders o where o.id = k.folder_id and o.owner = session.user_id);",
    ] {
        assert!(
            codes(&more("authenticated", src)).iter().any(|e| e.code == "E0409"),
            "{src}"
        );
    }
    // Un `exists` corrélé par une autre colonne que la clé ne lie pas.
    let other_col = "insert into copies (owner, src) select session.user_id, k.title from json_each(:doc, '') e join files k on k.id = json_id(e.value, '/k') where exists (select 1 from folders o where o.id = k.folder_id and o.owner = session.user_id);";
    refused(&more("authenticated", other_col), "E0409", "rows of `files`");
    // B3 : un paramètre que la règle contrôle ne lie pas (plus strict qu'E0305).
    let me = format!(
        "{MORE}\naction ingest(me id, doc json = null) as\nbegin\n  insert into copies (owner, src) select session.user_id, x.name from json_each(:doc, '') e join folders x on x.id = json_id(e.value, '/f') where x.owner = :me;\nend;\npolicy ingest: :me = session.user_id;"
    );
    refused(&me, "E0409", "rows of `folders`");
}

#[test]
fn a_chain_of_joins_no_longer_covers_an_update_on_conflict() {
    // La voie M2 sous `on conflict ... do update` : E0409, et le cas (E)
    // d'E0305 ne la couvre plus.
    let chain = "insert into files (folder_id, ref, title) select x.id, coalesce(json_text(e.value, '/ref'), ''), 't' from json_each(:doc, '') e join folders x on x.id = json_id(e.value, '/f') join folders mine on mine.id = json_id(e.value, '/via') where mine.owner = session.user_id and mine.parent = x.id on conflict (folder_id, ref) do update set title = excluded.title;";
    let errs = codes(&more("authenticated", chain));
    let names: Vec<&str> = errs.iter().map(|e| e.code).collect();
    assert!(names.contains(&"E0409") && names.contains(&"E0305"), "{errs:#?}");
    let e = errs.iter().find(|e| e.code == "E0409").unwrap();
    ok(&more("authenticated", &apply(chain, &e.fix)));
    // Sans flux : une chaîne de jointures ne couvre pas la mise à jour.
    let src = format!(
        "{MORE}\naction put(via id, r text) as\nbegin\n  insert into files (folder_id, ref, title) select x.id, :r, 't' from folders mine join folders x on x.id = mine.parent where mine.id = :via and mine.owner = session.user_id on conflict (folder_id, ref) do update set title = excluded.title;\nend;\npolicy put: authenticated;"
    );
    refused(&src, "E0305", "`files`");
    ok(&src.replace(
        "where mine.id = :via",
        "where x.owner = session.user_id and mine.id = :via",
    ));
}

#[test]
fn the_fixes_of_e0409_compile_as_they_are() {
    // M3 : une table sans propriétaire, avec une table de membres à rôle.
    // Rapport n° 33, H1 (changement de règle délibéré, 7 décembre 2026) : la
    // correction ne propose plus l'`exists` sur `board_members` (une lectrice
    // y passait, et toute table remplie par l'utilisateur « liait ») ; elle
    // propose `operator` ou la dérogation déclarée `unscoped (boards)`.
    let stmt = "insert into cards (board_id, title) select x.id, 't' from json_each(:doc, '') e join boards x on x.id = json_id(e.value, '/b');";
    let e = refused(&more("authenticated", stmt), "E0409", "rows of `boards`");
    assert!(!e.fix.contains("exists ("), "{e:?}");
    assert!(!e.fix.contains('<'), "{e:?}");
    assert!(
        e.fix.contains("`policy ingest: authenticated unscoped (boards);`"),
        "{e:?}"
    );
    let shared = format!("{MORE}\n{}", action("authenticated unscoped (boards)", stmt));
    let p = ok(&shared);
    assert!(access_text(&p).starts_with("review first\n"), "{}", access_text(&p));
    // L'`exists` d'appartenance, écrit à la main, ne lie pas non plus quand
    // chacun s'inscrit lui-même dans `board_members` (tables d'autorité,
    // changement de règle délibéré du 7 décembre 2026 : sans écriture libre,
    // la table serait de confiance et l'`exists` lierait).
    let member = "insert into cards (board_id, title) select x.id, 't' from json_each(:doc, '') e join boards x on x.id = json_id(e.value, '/b') where exists (select 1 from board_members b where b.board_id = x.id and b.user_id = session.user_id and b.role in ('editor'));";
    let free = "action join_board(board_id id) as\nbegin\n  insert into board_members (board_id, user_id, role) values (:board_id, session.user_id, 'editor');\nend;\npolicy join_board: authenticated;";
    refused(
        &format!("{}\n{free}", more("authenticated", member)),
        "E0409",
        "rows of `boards`",
    );
    // La jointure de la table de membres ne remplace pas l'`exists`.
    let joined = "insert into cards (board_id, title) select x.id, 't' from json_each(:doc, '') e join boards x on x.id = json_id(e.value, '/b') join board_members m on m.board_id = x.id and m.user_id = session.user_id;";
    refused(&more("authenticated", joined), "E0409", "rows of `boards`");
    // Ni propriétaire ni membres : aucun emplacement, et la voie `operator`.
    let stmt =
        "insert into loose (tag) select x.id from json_each(:doc, '') e join tags x on x.id = json_id(e.value, '/t');";
    let e = refused(&more("authenticated", stmt), "E0409", "rows of `tags`");
    assert!(!e.fix.contains('<'), "{e:?}");
    assert!(e.fix.contains("`policy ingest: operator;`"), "{e:?}");
    ok(&more("operator", stmt));
    // Une action `public` : la correction rend la règle, puis le lien.
    let stmt = "insert into files (folder_id, ref, title) select x.id, 'r', 't' from json_each(:doc, '') e join folders x on x.id = json_id(e.value, '/f');";
    let e = refused(&more("public", stmt), "E0409", "is `public`");
    assert!(e.fix.contains("`policy ingest: authenticated;`"), "{e:?}");
    ok(&more("authenticated", &apply(stmt, &e.fix)));
    // B1 : la correction d'E0223 cite la table écrite et compile.
    let bad = "insert into cards (board_id, title) select json_id(e.value, '/b'), 't' from json_each(:doc, '') e;";
    let e = codes(&more("authenticated", bad))
        .into_iter()
        .find(|e| e.code == "E0223")
        .unwrap();
    let at = e.fix.find("`insert into cards").expect("the written table") + 1;
    let stmt = &e.fix[at..at + e.fix[at..].find('`').unwrap()];
    // Rapport n° 33 : sans `exists` d'appartenance ; `boards` n'a pas de
    // colonne de compte, la correction dit `operator` ou `unscoped (boards)`.
    assert!(
        stmt.ends_with("join boards x on x.id = json_id(e.value, '/board_id');"),
        "{stmt}"
    );
    assert!(e.fix.contains("`unscoped (boards)`"), "{e:?}");
    ok(&more("authenticated unscoped (boards)", stmt));
    ok(&more("operator", stmt));
}

#[test]
fn a_key_of_one_table_is_not_written_into_a_reference_to_another() {
    // M1 : la clé d'un dossier dans `pages.book_id references books`.
    let cross = "insert into pages (book_id, title) select x.id, 'c' from json_each(:doc, '') e join folders x on x.id = json_id(e.value, '') where x.owner = session.user_id;";
    let e = refused(
        &more("authenticated", cross),
        "E0205",
        "value for `pages.book_id` is the key of a row of `folders`, but the column references `books`",
    );
    assert!(e.fix.contains("join books y on y.id"), "{e:?}");
    ok(&more(
        "authenticated",
        "insert into pages (book_id, title) select x.id, 'c' from json_each(:doc, '') e join books x on x.id = json_id(e.value, '') where x.owner = session.user_id;",
    ));
    // Hors flux : une variable dont la ligne est connue, `session.user_id`,
    // et un `update`.
    let created = "let f = insert into folders (owner, slug, name) values (session.user_id, 's', 'n') returning id;\n  insert into pages (book_id, title) values (:f, 't');";
    refused(
        &more("authenticated", created),
        "E0205",
        "the key of a row of `folders`",
    );
    refused(
        &more(
            "authenticated",
            "insert into pages (book_id, title) values (session.user_id, 't');",
        ),
        "E0205",
        "the key of a row of `auth_user`",
    );
    let upd = "let f = insert into folders (owner, slug, name) values (session.user_id, 's', 'n') returning id;\n  let b = insert into books (owner, name) values (session.user_id, 'b') returning id;\n  update folders set parent = :b where id = :f;";
    refused(&more("authenticated", upd), "E0205", "the key of a row of `books`");
    ok(&more(
        "authenticated",
        "let f = insert into folders (owner, slug, name) values (session.user_id, 's', 'n') returning id;\n  update folders set parent = :f where id = :f;",
    ));
    // Par `coalesce` aussi.
    let co = "insert into pages (book_id, title) select coalesce(x.parent, x.id), 'c' from json_each(:doc, '') e join folders x on x.id = json_id(e.value, '') where x.owner = session.user_id;";
    refused(&more("authenticated", co), "E0205", "the key of a row of `folders`");
}

#[test]
fn a_left_join_under_json_each_makes_its_own_table_nullable() {
    // M4 : la table du côté droit devient nullable, pas la précédente.
    let right = "insert into items (list_id, title) select m.list_id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') left join members m on m.list_id = x.id and m.user_id = x.owner;";
    refused(
        &action("operator", right),
        "E0205",
        "value for `items.list_id` may be null",
    );
    ok(&action(
        "operator",
        "insert into items (list_id, title) select x.id, 'a' from json_each(:doc, '') e join lists x on x.id = json_id(e.value, '/l') left join members m on m.list_id = x.id and m.user_id = x.owner;",
    ));
}

#[test]
fn explain_and_access_tell_two_aliases_of_one_table_apart() {
    // B4.
    let chain = "insert into files (folder_id, ref, title) select x.id, 'r', 't' from json_each(:doc, '') e join folders x on x.id = json_id(e.value, '/f') join folders mine on mine.id = json_id(e.value, '/via') where mine.owner = session.user_id and mine.parent = x.id;";
    let p = ok(&more("operator", chain));
    let plan = explain_text(&explain_action(&p, "ingest").unwrap());
    assert!(plan.contains("mine.parent = x.id"), "{plan}");
    assert!(plan.contains("folders mine"), "{plan}");
    let text = access_text(&p);
    assert!(
        text.contains("folders (x) by json_id, folders (mine) by json_id"),
        "{text}"
    );
}

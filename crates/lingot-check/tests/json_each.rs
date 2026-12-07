//! La source de lignes `json_each(j, '/p') e` à la compilation : forme admise
//! (tête du `select` d'un `insert ... select` d'une action), colonnes
//! `e.value` et `e.index`, filtres, jointure par clé unique, plan lisible,
//! puis chaque refus et son code.

use lingot_check::ir::{CExpr, CStmt, JSON_EACH_MAX_ROWS};
use lingot_check::report::{access_text, explain_action};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"ads\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/ads.redb\"\n[operator]\ntoken_env = \"OP_TOKEN\"\nheader = \"X-Op-Token\"\n";

const TABLES: &str = "
table categories (
  id id primary key,
  code text not null,
  unique (code)
);
table offers (
  id id primary key,
  ref text not null,
  title text,
  price decimal(2),
  rank int not null default 0,
  category id references categories(id) on delete set null,
  raw json,
  unique (ref)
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

/// Refusé par `code`, une seule erreur, avec `part` dans le message.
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

/// Une action `operator` qui ingère `doc` par l'instruction `stmt`.
fn ingest(stmt: &str) -> String {
    format!("action ingest(doc json = null) as\nbegin\n  {stmt}\nend;\npolicy ingest: operator;")
}

const INGEST: &str = "insert into offers (ref, title, price, rank, raw)
    select coalesce(json_text(e.value, '/ref'), ''), json_text(e.value, '/title'), json_decimal(e.value, '/price', 2), e.index, e.value
    from json_each(:doc, '/offers') e
    where json_text(e.value, '/ref') is not null
    on conflict do nothing;";

#[test]
fn json_each_leads_an_insert_select() {
    let p = ok(&ingest(INGEST));
    let a = &p.actions[p.action("ingest").unwrap()];
    let CStmt::InsertSelect {
        query,
        on_conflict_nothing,
        batch,
        ..
    } = &a.stmts[0]
    else {
        panic!("{:?}", a.stmts[0]);
    };
    assert!(*on_conflict_nothing && batch.is_none());
    let g = query.series.as_ref().expect("source");
    let each = g.each.as_ref().expect("json_each");
    assert_eq!(each.doc, CExpr::Param(0));
    assert_eq!(
        (each.pointer.as_str(), each.tokens.as_slice()),
        ("/offers", &["offers".to_string()][..])
    );
    // Le `where` ne lit que l'élément : il filtre la source, élément par élément.
    assert_eq!(g.filter.len(), 1);
    assert!(query.pre.is_empty() && query.steps.is_empty() && query.sort.is_empty());
    assert_eq!(query.project[3], CExpr::EachIndex(g.slot));
    assert_eq!(query.project[4], CExpr::EachValue(g.slot));
    assert!(g.slot < a.nslots);

    let e = explain_action(&p, "ingest").unwrap();
    let plan = e.plan.join("\n");
    assert!(
        plan.contains(&format!(
            "JsonEach over :doc at '/offers', at most {JSON_EACH_MAX_ROWS} rows"
        )),
        "{plan}"
    );
    assert!(
        plan.contains("Filter json_text(json_each.value, '/ref') is not null"),
        "{plan}"
    );
    assert!(!e.full_scan && !e.declared_scan, "{plan}");
    let text = access_text(&p);
    assert!(
        text.contains("action ingest") && text.contains("writes: offers"),
        "{text}"
    );
    assert!(
        text.contains("json_each over :doc at '/offers', at most 10000 rows"),
        "{text}"
    );
}

#[test]
fn json_each_reads_a_whole_array_document_and_an_expression() {
    // Pointeur vide : le document est lui-même le tableau.
    ok(&ingest(
        "insert into offers (ref) select coalesce(json_text(e.value, ''), '') from json_each(:doc, '') e where json_text(e.value, '') is not null on conflict do nothing;",
    ));
    // Le document peut être une expression `json` constante pour l'instruction.
    ok(&ingest(
        "insert into offers (ref) select coalesce(json_text(e.value, '/ref'), '') from json_each(json_get(:doc, '/data'), '/items') e where json_text(e.value, '/ref') is not null on conflict do nothing;",
    ));
    // Une variable lue plus haut aussi, et un tri par le rang suit l'ordre
    // de la source.
    let p = ok(&ingest(
        "let d = select o.raw from offers o where o.ref = 'feed';\n  insert into offers (ref) select coalesce(json_text(e.value, '/ref'), '') from json_each(:d, '/items') e where json_text(e.value, '/ref') is not null order by e.index limit 5 on conflict do nothing;",
    ));
    let a = &p.actions[p.action("ingest").unwrap()];
    let CStmt::InsertSelect { query, .. } = &a.stmts[1] else {
        panic!("{:?}", a.stmts[1]);
    };
    assert!(query.sort.is_empty() && query.limit == Some(5));
}

#[test]
fn json_each_joins_a_table_by_a_unique_key() {
    let p = ok(&ingest(
        "insert into offers (ref, category) select coalesce(json_text(e.value, '/ref'), ''), c.id from json_each(:doc, '/offers') e join categories c on c.code = json_text(e.value, '/category') where json_text(e.value, '/ref') is not null on conflict do nothing;",
    ));
    let plan = explain_action(&p, "ingest").unwrap().plan.join("\n");
    assert!(plan.contains("JsonEach over :doc at '/offers'"), "{plan}");
    assert!(plan.contains("Lookup"), "{plan}");
    // `exists (...)` dans le `where` lit d'autres lignes, comme sous une suite.
    ok(&ingest(
        "insert into offers (ref) select coalesce(json_text(e.value, '/ref'), '') from json_each(:doc, '/offers') e where json_text(e.value, '/ref') is not null and not exists (select 1 from offers o where o.ref = json_text(e.value, '/ref')) on conflict do nothing;",
    ));
}

#[test]
fn json_each_is_refused_outside_an_insert_select() {
    // Dans une vue.
    let e = refused(
        "view v(doc json) as select json_text(e.value, '/ref') as r from json_each(:doc, '/offers') e limit 10;\npolicy v: public;",
        "E0408",
        "only allowed as the source of an `insert ... select`",
    );
    assert!(e.fix.contains("insert into"), "{e:?}");
    // Dans un `let`.
    refused(
        &ingest("let n = select count(*) from json_each(:doc, '/offers') e;"),
        "E0408",
        "only allowed",
    );
    // Dans une sous-requête.
    refused(
        &ingest(
            "insert into offers (ref) select o.ref from offers o where o.ref = 'x' and exists (select 1 from json_each(:doc, '/a') e) on conflict do nothing;",
        ),
        "E0408",
        "only allowed",
    );
    // Ailleurs qu'en première source.
    refused(
        &ingest(
            "insert into offers (ref) select o.ref from offers o join json_each(:doc, '/a') e on e.index = o.rank where o.ref = 'x' on conflict do nothing;",
        ),
        "E0408",
        "only the first source",
    );
}

#[test]
fn json_each_refuses_its_wrong_forms() {
    refused(
        &ingest("insert into offers (ref) select 'x' from json_each(:doc) e on conflict do nothing;"),
        "E0408",
        "takes 2 arguments, found 1",
    );
    // Pointeur non littéral ou invalide : même règle que `json_text`.
    refused(
        &ingest("insert into offers (ref) select 'x' from json_each(:doc, :doc) e on conflict do nothing;"),
        "E0223",
        "must be a literal",
    );
    refused(
        &ingest("insert into offers (ref) select 'x' from json_each(:doc, 'offers') e on conflict do nothing;"),
        "E0223",
        "is not a JSON Pointer",
    );
    // Le document est lu une fois : il ne lit aucune ligne.
    refused(
        &ingest(
            "insert into offers (ref) select 'x' from json_each(case when exists (select 1 from offers o where o.ref = 'feed') then :doc end, '/a') e on conflict do nothing;",
        ),
        "E0408",
        "the document of `json_each` reads a row",
    );
    // Le document est un `json`.
    refused(
        "action ingest(doc text) as begin insert into offers (ref) select 'x' from json_each(:doc, '/a') e on conflict do nothing; end; policy ingest: operator;",
        "E0205",
        "json_each",
    );
    // Alias sans `as`, comme pour une table.
    let e = refused(
        &ingest("insert into offers (ref) select 'x' from json_each(:doc, '/a') as e on conflict do nothing;"),
        "E0101",
        "",
    );
    assert!(e.fix.contains("json_each(:doc, '/items') e"), "{e:?}");
    // Deux colonnes seulement.
    let e = refused(
        &ingest("insert into offers (ref) select e.key from json_each(:doc, '/a') e on conflict do nothing;"),
        "E0202",
        "`json_each` has no column `key`",
    );
    assert!(e.fix.contains("e.value") && e.fix.contains("e.index"), "{e:?}");
    // Un `json` dans un `where` ne se lit que par une fonction `json_*`.
    refused(
        &ingest(
            "insert into offers (ref) select 'x' from json_each(:doc, '/a') e where e.value is not null on conflict do nothing;",
        ),
        "E0223",
        "",
    );
}

#[test]
fn json_each_refuses_a_join_that_multiplies_rows() {
    let e = refused(
        &ingest(
            "insert into offers (ref) select o.ref from json_each(:doc, '/a') e join offers o on o.rank = e.index on conflict do nothing;",
        ),
        "E0408",
        "may give several rows per element",
    );
    assert!(e.fix.contains("unique"), "{e:?}");
}

#[test]
fn json_each_does_not_run_in_batches() {
    let e = refused(
        &ingest(
            "insert into offers (ref) select coalesce(json_text(e.value, '/ref'), '') from json_each(:doc, '/a') e where json_text(e.value, '/ref') is not null on conflict do nothing in batches;",
        ),
        "E0902",
        "json_each",
    );
    assert!(e.fix.contains("remove `in batches`"), "{e:?}");
}

#[test]
fn json_each_is_not_a_table_name() {
    refused("table json_each (id id primary key);", "E0209", "json_each");
}

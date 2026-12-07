//! Le type `json` à la compilation : colonnes, paramètres, lectures typées
//! `json_*` et leur type, puis chaque refus et son code.

use lingot_check::ir::{CExpr, ColType, EffectArg, JsonKind, Ty};
use lingot_check::{SourceSet, check};
use lingot_store::schema::DefaultKind;
use lingot_store::value::Value;

const TOML: &str = "name = \"ads\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/ads.redb\"\n[operator]\ntoken_env = \"OP_TOKEN\"\nheader = \"X-Op-Token\"\n";

const TABLES: &str = "
table ads (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  title text not null,
  data json,
  meta json not null default '{\"tags\": [], \"v\": 1}'
);
page \"/login\" () render \"login.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn app_with(extra: &str, templates: Vec<(String, String)>) -> SourceSet {
    let mut t = vec![("login.html".to_string(), LOGIN.to_string())];
    t.extend(templates);
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{TABLES}\n{extra}"))],
        templates: t,
        ..Default::default()
    }
}

fn app(extra: &str) -> SourceSet {
    app_with(extra, Vec::new())
}

/// Une vue qui projette `expr` sous le nom `x`.
fn view(expr: &str) -> String {
    format!(
        "view v(j json) as select a.id, {expr} as x from ads a where a.owner = session.user_id order by a.id limit 10;\npolicy v: authenticated;"
    )
}

/// Une vue dont `cond` est une condition de plus.
fn filter(cond: &str) -> String {
    format!(
        "view v(j json) as select a.id from ads a where a.owner = session.user_id and {cond} order by a.id limit 10;\npolicy v: authenticated;"
    )
}

fn ok(extra: &str) -> lingot_check::ir::Program {
    let res = check(&app(extra));
    assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
    res.program.unwrap()
}

/// L'unique erreur d'une source fautive : code, position, message, correction.
#[track_caller]
fn one_error(extra: &str) -> lingot_syntax::Diagnostic {
    one_error_in(app(extra), extra)
}

#[track_caller]
fn one_error_in(set: SourceSet, what: &str) -> lingot_syntax::Diagnostic {
    let res = check(&set);
    assert_eq!(res.errors.len(), 1, "{what}\n{:#?}", res.errors);
    assert!(res.program.is_none());
    let e = res.errors[0].clone();
    assert!(
        !e.fix.is_empty() && !e.message.is_empty() && e.line > 0 && e.column > 0,
        "{e:?}"
    );
    e
}

/// Refusé par `code`, avec `part` dans le message.
#[track_caller]
fn refused(extra: &str, code: &str, part: &str) -> lingot_syntax::Diagnostic {
    let e = one_error(extra);
    assert_eq!(e.code, code, "{extra}\n{e:?}");
    assert!(e.message.contains(part), "{extra}\n{e:?}");
    e
}

fn out_type(p: &lingot_check::ir::Program, field: &str) -> Ty {
    let v = p.views.iter().find(|v| v.name == "v").unwrap();
    v.out.iter().find(|f| f.name == field).unwrap().ty.clone()
}

#[test]
fn columns_and_parameters_of_type_json() {
    let p = ok(&view("a.data"));
    let t = &p.schema.tables[p.schema.table("ads").unwrap()];
    let data = &t.cols[t.col("data").unwrap()];
    assert_eq!((data.ty, data.not_null), (ColType::Json, false));
    // Un défaut littéral est vérifié et rangé compact dès la compilation.
    let meta = &t.cols[t.col("meta").unwrap()];
    assert_eq!(meta.default, DefaultKind::Const(Value::text(r#"{"tags":[],"v":1}"#)));
    assert_eq!(out_type(&p, "x"), Ty::Scalar(ColType::Json));
    let v = p.views.iter().find(|v| v.name == "v").unwrap();
    assert_eq!(v.params[0].ty, ColType::Json);
    // Le paramètre lui-même, `coalesce` et `case` gardent le type.
    for e in [
        ":j",
        "coalesce(a.data, '[]')",
        "case when a.id > 3 then a.data else a.meta end",
        "a.data is null",
    ] {
        ok(&view(e));
    }
}

#[test]
fn typed_reads_give_their_type_and_may_be_null() {
    for (expr, ty, kind) in [
        ("json_text(a.data, '/a/0/b')", ColType::Text, JsonKind::Text),
        ("json_int(a.data, '/n')", ColType::Int, JsonKind::Int),
        (
            "json_decimal(a.data, '/price', 2)",
            ColType::Decimal(2),
            JsonKind::Decimal(2),
        ),
        ("json_bool(a.data, '/ok')", ColType::Bool, JsonKind::Bool),
        ("json_get(a.data, '/items')", ColType::Json, JsonKind::Get),
        ("json_text(:j, '')", ColType::Text, JsonKind::Text),
        (
            "json_text(json_get(a.meta, '/x'), '/a~1b/m~0n')",
            ColType::Text,
            JsonKind::Text,
        ),
    ] {
        let p = ok(&view(expr));
        assert_eq!(out_type(&p, "x"), Ty::Scalar(ty), "{expr}");
        let v = p.views.iter().find(|v| v.name == "v").unwrap();
        let x = v.out.iter().position(|f| f.name == "x").unwrap();
        let e = &v.query.project[x];
        match e {
            CExpr::Json(r, _) => assert_eq!(r.kind, kind, "{expr}"),
            other => panic!("{expr}: {other:?}"),
        }
    }
    // `~1` et `~0` sont décodés à la compilation.
    let p = ok(&view("json_text(a.data, '/a~1b/m~0n')"));
    let v = p.views.iter().find(|v| v.name == "v").unwrap();
    let x = v.out.iter().position(|f| f.name == "x").unwrap();
    let CExpr::Json(r, _) = &v.query.project[x] else {
        panic!()
    };
    assert_eq!(r.tokens, ["a/b", "m~n"]);
    assert_eq!(r.pointer, "/a~1b/m~0n");
}

#[test]
fn read_values_compare_sort_and_filter_like_any_other() {
    ok(&filter("json_text(a.data, '/status') = 'ok'"));
    ok(&filter("json_int(a.data, '/n') between 1 and 9"));
    ok(&filter("json_decimal(a.data, '/p', 2) > 9.99"));
    ok(&filter("json_bool(a.data, '/ok')"));
    ok(&filter("json_get(a.data, '/items') is not null"));
    ok(&filter("json_text(:j, '/k') = a.title"));
    ok(
        "view v() as select a.id, json_int(a.data, '/n') as n from ads a where a.owner = session.user_id order by json_int(a.data, '/n') desc, a.id limit 10;\npolicy v: authenticated;",
    );
    ok(
        "view v() as select json_text(a.data, '/city') as city, count(*) as n from ads a where a.owner = session.user_id group by json_text(a.data, '/city') limit 10;\npolicy v: authenticated;",
    );
    // Le plan affiche la lecture comme elle s'écrit.
    let p = ok(&filter("json_decimal(a.data, '/it''s', 2) > 1"));
    let plan = lingot_check::report::explain(&p, "v").unwrap().plan.join("\n");
    assert!(plan.contains("json_decimal(ads.data, '/it''s', 2)"), "{plan}");
}

#[test]
fn actions_store_and_rewrite_json() {
    let p = ok("action put(title text, data json, tags json = null) as begin
  let id = insert into ads (owner, title, data, meta) values (session.user_id, :title, :data, coalesce(:tags, '{}')) returning id;
  update ads set data = json_get(:data, '/inner') where id = :id and owner = session.user_id;
  check json_int(:data, '/n') is not null else 'n_required';
  return :id as id, :data as echo;
end;
policy put: authenticated;");
    let a = p.actions.iter().find(|a| a.name == "put").unwrap();
    assert_eq!(a.params[1].ty, ColType::Json);
    assert!(a.params[2].nullable);
}

#[test]
fn a_page_receives_a_json_parameter() {
    let set = app_with(
        "view v(j json = null) returns one as select json_text(:j, '/q') as q from ads a where a.owner = session.user_id and a.id = 1;\npolicy v: authenticated;\npage \"/search\" (f json = null) load r = v(j => :f) render \"s.html\";",
        vec![("s.html".into(), "<p>{{ r.q }}</p>".into())],
    );
    let res = check(&set);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

#[test]
fn comparisons_arithmetic_and_concatenation_are_refused() {
    for (extra, part) in [
        (filter("a.data = :j"), "comparison"),
        (filter("a.data = '{\"a\": 1}'"), "comparison"),
        (filter("'[]' = a.data"), "comparison"),
        (filter("a.data <> a.meta"), "comparison"),
        (filter("json_get(a.data, '/a') = json_get(a.meta, '/a')"), "comparison"),
        (filter("a.data in ('[]', '{}')"), "in (...)"),
        (filter("a.data between '1' and '2'"), "comparison"),
        (view("a.data || 'x'"), "`||`"),
        (view("'x' || a.data"), "`||`"),
        (view("a.data + 1"), "`+`"),
        (view("-a.data"), "unary `-`"),
        (view("lpad(a.data, 3, ' ')"), "`lpad`"),
    ] {
        let e = refused(&extra, "E0223", part);
        assert!(e.fix.contains("json_text"), "{e:?}");
    }
    // Une fonction de texte ne lit pas un `json` : type incompatible.
    let e = refused(&view("lower(a.data)"), "E0205", "expected `text`, found `json`");
    assert!(e.fix.contains("json_text"), "{e:?}");
    // Un texte ne devient jamais un `json`.
    let e = refused(
        "action put(t text) as begin insert into ads (owner, title, data) values (session.user_id, 'x', :t); end;\npolicy put: authenticated;",
        "E0205",
        "found `text`",
    );
    assert!(e.fix.contains("json"), "{e:?}");
}

#[test]
fn sorting_grouping_and_aggregates_are_refused() {
    refused(
        "view v() as select a.id from ads a where a.owner = session.user_id order by a.data, a.id limit 10;\npolicy v: authenticated;",
        "E0223",
        "`order by`",
    );
    refused(
        "view v() as select a.id, a.data as d from ads a where a.owner = session.user_id order by d, a.id limit 10;\npolicy v: authenticated;",
        "E0223",
        "`order by`",
    );
    refused(
        "view v() as select count(*) as n from ads a where a.owner = session.user_id group by a.data limit 10;\npolicy v: authenticated;",
        "E0223",
        "`group by`",
    );
    for f in ["min", "max"] {
        refused(
            &format!(
                "view v() returns one as select {f}(a.data) as m from ads a where a.owner = session.user_id;\npolicy v: authenticated;"
            ),
            "E0223",
            &format!("`{f}`"),
        );
    }
    // Compter les documents présents reste permis.
    ok(
        "view v() returns one as select count(a.data) as n from ads a where a.owner = session.user_id;\npolicy v: authenticated;",
    );
}

#[test]
fn a_json_value_enters_a_where_only_through_a_read() {
    for cond in [
        "a.data is null",
        "a.data is not null",
        "coalesce(a.data, a.meta) is null",
        ":j is null",
    ] {
        refused(&filter(cond), "E0223", "`where`");
    }
    // Hors d'un `where`, tester la présence est permis.
    ok(&view("a.data is not null"));
    // Une condition de jointure compte comme un `where`.
    refused(
        "view v() as select a.id from ads a join ads b on b.id = a.id and b.data is null where a.owner = session.user_id order by a.id limit 10;\npolicy v: authenticated;",
        "E0223",
        "join condition",
    );
}

#[test]
fn keys_unique_and_foreign_keys_are_refused() {
    let e = one_error_in(
        SourceSet {
            toml: Some(TOML.to_string()),
            files: vec![(
                "app.lingot".into(),
                "table t (id id primary key, doc json, unique (doc));\npage \"/login\" () render \"login.html\";"
                    .into(),
            )],
            templates: vec![("login.html".into(), LOGIN.into())],
            ..Default::default()
        },
        "unique",
    );
    assert_eq!(e.code, "E0223");
    assert!(e.message.contains("`unique`"), "{e:?}");
    let e = one_error_in(
        SourceSet {
            toml: Some(TOML.to_string()),
            files: vec![(
                "app.lingot".into(),
                "table t (id id primary key, doc json references auth_user(id) on delete cascade);\npage \"/login\" () render \"login.html\";".into(),
            )],
            templates: vec![("login.html".into(), LOGIN.into())],
            ..Default::default()
        },
        "references",
    );
    // Rapport n° 29, B6 : le code de la liste de la spécification (E0205
    // avant).
    assert_eq!(e.code, "E0223");
    assert!(e.message.contains("foreign key"), "{e:?}");
    assert!(e.fix.contains("doc_id id references auth_user(id)"), "{e:?}");
}

/// Rapport n° 29, B5 : une clé de groupe `json` donne une seule erreur, sans
/// E0214 pour la colonne qui la répète.
#[test]
fn a_json_group_key_gives_one_error() {
    refused(
        "view v() as select a.data as d, count(*) as n from ads a where a.owner = session.user_id group by a.data limit 10;\npolicy v: authenticated;",
        "E0223",
        "`group by`",
    );
}

/// Rapport n° 29, M1 : un `json` n'est ni un en-tête, ni un segment de
/// chemin, ni une valeur de `query` d'un effet ; seul le corps le reçoit.
#[test]
fn an_effect_writes_a_json_only_in_its_body() {
    for (effect, part) in [
        (
            "effect e(j json) as post \"https://partner.example/h\" header \"X-A\" = 'pre-' || :j;",
            "a header value",
        ),
        (
            "effect e(j json) as post \"https://partner.example/h\" header \"X-A\" = :j;",
            "a header value",
        ),
        (
            "effect e(j json) as get \"https://partner.example/x/{j}\";",
            "a path segment",
        ),
        (
            "effect e(j json) as get \"https://partner.example/q\" query (q => :j);",
            "a `query` value",
        ),
    ] {
        let e = refused(effect, "E0223", part);
        assert!(e.message.contains("`:j` is a `json`"), "{e:?}");
        assert!(e.fix.contains("json_text("), "{e:?}");
    }
    ok(
        "effect e(j json, r text) as post \"https://partner.example/b/{r}\" query (r => :r) header \"X-R\" = :r json (doc => :j);",
    );
}

/// Rapport n° 29, M3 : le littéral `'null'` d'un `json` serait la valeur
/// nulle ; il s'écrit `null`.
#[test]
fn the_null_document_is_written_null() {
    let e = refused(
        "action put() as begin insert into ads (owner, title, data) values (session.user_id, 'x', 'null'); end;\npolicy put: authenticated;",
        "E0205",
        "JSON document `null`",
    );
    assert!(e.fix.contains("write `null` without quotes"), "{e:?}");
    ok(
        "action put() as begin insert into ads (owner, title, data) values (session.user_id, 'x', '[null]'); end;\npolicy put: authenticated;",
    );
}

#[test]
fn paths_are_literal_json_pointers() {
    let e = refused(&view("json_text(a.data, :p)"), "E0223", "must be a literal");
    assert!(e.fix.contains("'/items/0/name'"), "{e:?}");
    refused(&view("json_text(a.data, a.title)"), "E0223", "must be a literal");
    for bad in ["a/b", "/~2", "/a~", "#/a"] {
        let e = refused(
            &view(&format!("json_text(a.data, '{bad}')")),
            "E0223",
            "is not a JSON Pointer",
        );
        assert!(e.fix.contains("~1"), "{e:?}");
    }
    refused(&view("json_text(a.data)"), "E0204", "takes 2 argument(s)");
    refused(&view("json_decimal(a.data, '/p')"), "E0204", "takes 3 argument(s)");
    refused(&view("json_get(a.data, '/p', 2)"), "E0204", "takes 2 argument(s)");
    for s in ["0", "10", "a.id", ":j"] {
        refused(
            &view(&format!("json_decimal(a.data, '/p', {s})")),
            "E0205",
            "between 1 and 9",
        );
    }
    refused(
        &view("json_text(a.title, '/a')"),
        "E0205",
        "expected `json`, found `text`",
    );
    refused(&view("json_int(null, '/a')"), "E0205", "expected `json`");
}

#[test]
fn literals_must_be_valid_documents() {
    for bad in ["{", "{\"a\": 1, \"a\": 2}", "abc", ""] {
        let src = format!(
            "action put() as begin insert into ads (owner, title, data) values (session.user_id, 'x', '{bad}'); end;\npolicy put: authenticated;"
        );
        refused(&src, "E0205", "is not a valid `json` value");
    }
    ok(
        "action put() as begin insert into ads (owner, title, data) values (session.user_id, 'x', '\"plain\"'); end;\npolicy put: authenticated;",
    );
}

#[test]
fn names_are_reserved() {
    for f in ["json_text", "json_int", "json_decimal", "json_bool", "json_get"] {
        refused(
            &format!("function {f}(x int) as :x + 1;"),
            "E0207",
            "is already a function",
        );
    }
    let e = one_error_in(
        SourceSet {
            toml: Some(TOML.to_string()),
            files: vec![("app.lingot".into(), format!("enum json ('a', 'b');\n{TABLES}"))],
            templates: vec![("login.html".into(), LOGIN.into())],
            ..Default::default()
        },
        "enum json",
    );
    assert_eq!(e.code, "E0207");
    let e = refused(&view("a.id").replace("j json", "j jsonb"), "E0208", "`jsonb`");
    assert!(e.fix.contains("`json`"), "{e:?}");
}

#[test]
fn templates_do_not_compare_json() {
    for cond in ["r.data == r.meta", "r.data == 'x'"] {
        let set = app_with(
            "view one() returns one as select a.data, a.meta from ads a where a.owner = session.user_id and a.id = 1;\npolicy one: authenticated;\npage \"/x\" () load r = one() render \"x.html\";",
            vec![(
                "x.html".into(),
                format!("{{{{#if {cond}}}}}yes{{{{/if}}}}<p>{{{{ r.data }}}}</p>"),
            )],
        );
        let e = one_error_in(set, cond);
        assert_eq!(e.code, "E0505", "{e:?}");
        assert!(e.message.contains("is a `json` value"), "{e:?}");
    }
    // Rendre le document et tester sa présence : permis.
    let set = app_with(
        "view one() returns one as select a.data from ads a where a.owner = session.user_id and a.id = 1;\npolicy one: authenticated;\npage \"/x\" () load r = one() render \"x.html\";",
        vec![("x.html".into(), "{{#if r.data}}<p>{{ r.data }}</p>{{/if}}".into())],
    );
    let res = check(&set);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

#[test]
fn effects_pass_response_json_to_a_json_parameter_only() {
    let base = "
table offers (id id primary key, ref text, price decimal(2), raw text);
action got(ref text, doc json = null, raw text = '') as begin
  insert into offers (ref, price, raw) values (json_text(:doc, '/ref'), json_decimal(:doc, '/price', 2), :raw);
end;
policy got: operator;
action got_strict(doc json) as begin
  insert into offers (ref) values (json_text(:doc, '/ref'));
end;
policy got_strict: operator;
action got_text(doc text = null) as begin
  insert into offers (ref) values (:doc);
end;
policy got_text: operator;
";
    let effect = |then: &str| {
        format!(
            "{base}\neffect quote(ref text, payload json) as post \"https://partner.example/quote\" json (ref => :ref, data => :payload) then {then};"
        )
    };
    let p = ok(&effect("got(ref => :ref, doc => response.json, raw => response.body)"));
    let e = p.effects.iter().find(|e| e.name == "quote").unwrap();
    assert_eq!(e.params[1].ty, ColType::Json);
    assert_eq!(
        e.then.as_ref().unwrap().args,
        [EffectArg::Param(0), EffectArg::Json, EffectArg::Body]
    );
    // Vers un `text` : refusé ; vers un `json` qui ne peut pas être nul :
    // refusé aussi, `response.json` l'est quand le corps n'est pas un document.
    refused(
        &effect("got_text(doc => response.json)"),
        "E0801",
        "expected `text`, found `json`",
    );
    refused(&effect("got_strict(doc => response.json)"), "E0801", "may be null");
    let e = refused(
        &effect("got(ref => :ref, doc => response.jsn)"),
        "E0801",
        "`response.jsn` does not exist",
    );
    assert!(e.fix.contains("response.json"), "{e:?}");
}

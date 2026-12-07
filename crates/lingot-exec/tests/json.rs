//! Le type `json` à l'exécution : lectures `json_*` (présent, absent, autre
//! type, `null` JSON, bornes), entrées (texte, JSON), sorties (JSON) et
//! valeurs gardées dans un travail.

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::bind::{json_value, param_from_json, param_from_text};
use lingot_exec::jobs::{Stored, stored};
use lingot_store::Store;
use lingot_syntax::json;

const TOML: &str = "name = \"ads\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/ads.redb\"\n";

const SOURCE: &str = "
table ads (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  data json,
  meta json not null default '{\"v\": 1}'
);
action put(data json = null) as
begin
  let id = insert into ads (owner, data) values (session.user_id, :data) returning id;
  return :id as id;
end;
policy put: authenticated;
action inner(id id) as
begin
  update ads set data = json_get(data, '/inner') where id = :id and owner = session.user_id;
end;
policy inner: authenticated;
view whole(id id) returns one as
  select a.data, a.meta from ads a where a.id = :id and a.owner = session.user_id;
policy whole: authenticated;
view read(id id) returns one as
  select json_text(a.data, '/t') as t,
         json_int(a.data, '/i') as i,
         json_decimal(a.data, '/d', 2) as d,
         json_bool(a.data, '/b') as b,
         json_get(a.data, '/g') as g
  from ads a where a.id = :id and a.owner = session.user_id;
policy read: authenticated;
view at(id id) returns one as
  select json_text(a.data, '/a~1b/0/m~0n') as slash, json_int(a.data, '/list/1') as second,
         json_get(a.data, '') as root, json_text(a.data, '/') as empty_key
  from ads a where a.id = :id and a.owner = session.user_id;
policy at: authenticated;
view by_status(s text) as
  select a.id from ads a
  where a.owner = session.user_id and json_text(a.data, '/status') = :s
  order by a.id limit 100;
policy by_status: authenticated;
page \"/login\" () render \"login.html\";
";

fn app(name: &str) -> (App, u64) {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    let app = App { p, store };
    let user = app.user("a@x.io");
    (app, user)
}

/// Une valeur `json` telle que le moteur la porte : sa forme compacte.
fn doc(text: &str) -> Value {
    Value::text(&json::canonical(text).unwrap_or_else(|| panic!("not a document: {text}")))
}

fn put(app: &App, user: u64, data: Value) -> u64 {
    match app.act("put", &[data], Some(user)).unwrap().as_slice() {
        [Value::Id(n)] => *n,
        other => panic!("{other:?}"),
    }
}

fn read(app: &App, user: u64, data: &str) -> Vec<Value> {
    let id = put(app, user, doc(data));
    app.view("read", &[Value::Id(id)], user).unwrap().remove(0)
}

const NULLS: [Value; 5] = [Value::Null, Value::Null, Value::Null, Value::Null, Value::Null];

#[test]
fn a_document_is_stored_compact_and_read_back_identical() {
    let (app, user) = app("stored");
    let nested = r#"{"title": "Vélo", "price": {"amount": 12.50, "cur": "EUR"}, "tags": ["a", "b"], "n": null, "big": 123456789012345678901234567890}"#;
    let id = put(&app, user, doc(nested));
    let row = app.view("whole", &[Value::Id(id)], user).unwrap().remove(0);
    assert_eq!(
        row,
        [
            Value::text(
                r#"{"title":"Vélo","price":{"amount":12.50,"cur":"EUR"},"tags":["a","b"],"n":null,"big":123456789012345678901234567890}"#
            ),
            // Le défaut de la colonne.
            Value::text(r#"{"v":1}"#)
        ]
    );
    // Rendu en JSON tel quel, pas en chaîne.
    let mut out = String::new();
    json_value(&row[0], &Ty::Scalar(ColType::Json), &[], &mut out);
    assert_eq!(out, json::canonical(nested).unwrap());
    // Une colonne `json` peut être nulle.
    let empty = put(&app, user, Value::Null);
    let row = app.view("whole", &[Value::Id(empty)], user).unwrap().remove(0);
    assert_eq!(row[0], Value::Null);
    // `json_get` réécrit la colonne avec un sous-document.
    let id = put(&app, user, doc(r#"{"inner": {"k": [1, 2]}}"#));
    app.act("inner", &[Value::Id(id)], Some(user)).unwrap();
    let row = app.view("whole", &[Value::Id(id)], user).unwrap().remove(0);
    assert_eq!(row[0], Value::text(r#"{"k":[1,2]}"#));
}

#[test]
fn each_read_gives_its_value_when_present() {
    let (app, user) = app("present");
    let row = read(
        &app,
        user,
        r#"{"t": "hé \"x\"", "i": -42, "d": 12.5, "b": true, "g": {"z": [1, {"y": null}]}}"#,
    );
    assert_eq!(
        row,
        [
            Value::text("hé \"x\""),
            Value::Int(-42),
            Value::Int(1250),
            Value::Bool(true),
            Value::text(r#"{"z":[1,{"y":null}]}"#)
        ]
    );
    // `json_get` d'un scalaire : le document scalaire.
    let row = read(&app, user, r#"{"g": "s"}"#);
    assert_eq!(row[4], Value::text("\"s\""));
    let row = read(&app, user, r#"{"g": 12.50, "d": "12.5", "b": false}"#);
    assert_eq!(
        (&row[2], &row[3], &row[4]),
        (&Value::Null, &Value::Bool(false), &Value::text("12.50"))
    );
}

#[test]
fn absent_null_or_another_type_reads_as_null() {
    let (app, user) = app("null");
    // Absent.
    assert_eq!(read(&app, user, "{}"), NULLS);
    // `null` JSON, y compris pour `json_get`.
    assert_eq!(
        read(&app, user, r#"{"t": null, "i": null, "d": null, "b": null, "g": null}"#),
        NULLS
    );
    // Autre type, pour chaque lecture.
    assert_eq!(
        read(&app, user, r#"{"t": 1, "i": "1", "d": "1.5", "b": "true", "i2": 1}"#),
        NULLS
    );
    assert_eq!(
        read(&app, user, r#"{"t": ["a"], "i": true, "d": {"v": 1}, "b": 1}"#),
        NULLS
    );
    // Une racine qui n'est pas un objet : aucun chemin `/t`.
    assert_eq!(read(&app, user, r#""t""#), NULLS);
    assert_eq!(read(&app, user, "[1, 2]"), NULLS);
    // Une ligne sans document.
    let id = put(&app, user, Value::Null);
    assert_eq!(app.view("read", &[Value::Id(id)], user).unwrap().remove(0), NULLS);
}

#[test]
fn numbers_out_of_bounds_or_too_fine_read_as_null() {
    let (app, user) = app("bounds");
    let int_of = |n: &str| read(&app, user, &format!(r#"{{"i": {n}}}"#))[1].clone();
    assert_eq!(int_of("9223372036854775807"), Value::Int(i64::MAX));
    assert_eq!(int_of("-9223372036854775808"), Value::Int(i64::MIN));
    assert_eq!(int_of("-0"), Value::Int(0));
    for n in [
        "9223372036854775808",
        "-9223372036854775809",
        "1.0",
        "1e2",
        "1E2",
        "1.5",
        "100000000000000000000000",
    ] {
        assert_eq!(int_of(n), Value::Null, "{n}");
    }
    let dec_of = |n: &str| read(&app, user, &format!(r#"{{"d": {n}}}"#))[2].clone();
    assert_eq!(dec_of("12.34"), Value::Int(1234));
    assert_eq!(dec_of("12"), Value::Int(1200));
    assert_eq!(dec_of("-0.5"), Value::Int(-50));
    assert_eq!(dec_of("92233720368547758.07"), Value::Int(i64::MAX));
    // Trop de décimales (même des zéros), exposant, hors des 64 bits : null,
    // jamais arrondi.
    for n in [
        "12.345",
        "12.340",
        "1e2",
        "1.5E1",
        "92233720368547758.08",
        "-92233720368547758.09",
    ] {
        assert_eq!(dec_of(n), Value::Null, "{n}");
    }
}

#[test]
fn pointers_decode_escapes_and_array_indexes() {
    let (app, user) = app("pointers");
    let id = put(
        &app,
        user,
        doc(r#"{"a/b": [{"m~n": "ok"}], "list": [10, 20, 30], "": "empty"}"#),
    );
    let row = app.view("at", &[Value::Id(id)], user).unwrap().remove(0);
    assert_eq!(
        row,
        [
            Value::text("ok"),
            Value::Int(20),
            Value::text(r#"{"a/b":[{"m~n":"ok"}],"list":[10,20,30],"":"empty"}"#),
            Value::text("empty")
        ]
    );
    // Un indice hors du tableau ne désigne rien.
    let id = put(&app, user, doc(r#"{"list": [10]}"#));
    let row = app.view("at", &[Value::Id(id)], user).unwrap().remove(0);
    assert_eq!(row[1], Value::Null);
}

#[test]
fn a_read_filters_rows() {
    let (app, user) = app("filter");
    let a = put(&app, user, doc(r#"{"status": "ok"}"#));
    put(&app, user, doc(r#"{"status": "ko"}"#));
    put(&app, user, doc(r#"{"status": 1}"#));
    put(&app, user, Value::Null);
    let b = put(&app, user, doc(r#"{"status": "ok", "x": [1]}"#));
    let rows = app.view("by_status", &[Value::text("ok")], user).unwrap();
    assert_eq!(rows, [[Value::Id(a)], [Value::Id(b)]]);
}

fn def(required: bool) -> ParamDef {
    ParamDef {
        name: "data".into(),
        ty: ColType::Json,
        required,
        nullable: !required,
        default: Value::Null,
    }
}

#[test]
fn text_inputs_are_parsed_and_stored_compact() {
    let d = def(true);
    assert_eq!(
        param_from_text(&d, Some(" { \"a\" : [ 1 , 2.50 ] } "), &[], true),
        Ok(Value::text(r#"{"a":[1,2.50]}"#))
    );
    assert_eq!(param_from_text(&d, Some("\"s\""), &[], true), Ok(Value::text("\"s\"")));
    // Rapport n° 29, M3 : le document `null` est la valeur nulle, comme
    // `{"data": null}` par l'API (il donnait le document `null`) : refusé
    // s'il est requis, le défaut sinon.
    assert!(param_from_text(&d, Some("null"), &[], true).is_err());
    assert!(param_from_json(&d, Some(&json::Json::Null), &[]).is_err());
    let optional = ParamDef {
        default: Value::text("{}"),
        ..def(false)
    };
    for raw in ["null", " null "] {
        assert_eq!(param_from_text(&def(false), Some(raw), &[], true), Ok(Value::Null));
        assert_eq!(param_from_text(&optional, Some(raw), &[], false), Ok(Value::text("{}")));
    }
    assert_eq!(
        param_from_json(&optional, Some(&json::Json::Null), &[]),
        Ok(Value::text("{}"))
    );
    assert_eq!(
        param_from_text(&d, Some("[null]"), &[], true),
        Ok(Value::text("[null]"))
    );
    assert_eq!(
        param_from_text(&d, Some("\"null\""), &[], true),
        Ok(Value::text("\"null\""))
    );
    let too_long = format!("\"{}\"", "a".repeat(json::DOC_MAX_BYTES - 1));
    for bad in [
        "",
        "{",
        "{a:1}",
        "s",
        "[1,]",
        "{\"a\":1,\"a\":2}",
        "{\"o\":{\"k\":1,\"k\":1}}",
        &too_long,
    ] {
        let e = param_from_text(&d, Some(bad), &[], true).unwrap_err();
        assert_eq!(e.param, "data");
        assert!(
            e.expected.starts_with("json: one JSON document (RFC 8259)"),
            "{}",
            e.expected
        );
        assert!(e.expected.contains("65536 bytes"), "{}", e.expected);
    }
    // La borne tient pile.
    let fits = format!("\"{}\"", "a".repeat(json::DOC_MAX_BYTES - 2));
    assert!(param_from_text(&d, Some(&fits), &[], true).is_ok());
    // Facultatif : champ vide ou absent, le défaut.
    assert_eq!(param_from_text(&def(false), Some(""), &[], true), Ok(Value::Null));
    assert_eq!(param_from_text(&def(false), None, &[], true), Ok(Value::Null));
}

#[test]
fn json_inputs_take_the_value_as_is() {
    let d = def(true);
    let read = |body: &str| {
        let j = json::parse(body.as_bytes()).unwrap_or_else(|| panic!("not JSON: {body}"));
        param_from_json(&d, j.get("data"), &[])
    };
    for (body, want) in [
        (
            r#"{"data": {"a": {"b": [1, "x", true, null]}}}"#,
            r#"{"a":{"b":[1,"x",true,null]}}"#,
        ),
        (r#"{"data": [1, 2]}"#, "[1,2]"),
        (r#"{"data": 12.50}"#, "12.50"),
        (r#"{"data": false}"#, "false"),
        // Une chaîne reste une chaîne JSON : elle n'est pas relue comme un
        // document.
        (r#"{"data": "{\"a\":1}"}"#, r#""{\"a\":1}""#),
    ] {
        assert_eq!(read(body), Ok(Value::text(want)), "{body}");
    }
    for body in [
        r#"{"data": null}"#,
        r#"{"other": 1}"#,
        r#"{"data": {"k": 1, "k": 2}}"#,
        r#"{"data": [{"k": 1, "k": 2}]}"#,
    ] {
        let e = read(body).unwrap_err();
        assert!(
            e.expected.starts_with("any JSON value: json: "),
            "{body}: {}",
            e.expected
        );
    }
    let long = format!("{{\"data\": \"{}\"}}", "a".repeat(json::DOC_MAX_BYTES - 1));
    assert!(read(&long).is_err());
    // Facultatif : `null` vaut le défaut.
    let j = json::parse(br#"{"data": null}"#).unwrap();
    assert_eq!(param_from_json(&def(false), j.get("data"), &[]), Ok(Value::Null));
}

#[test]
fn outputs_are_json_not_strings() {
    let mut out = String::new();
    json_value(&Value::text(r#"{"a":[1]}"#), &Ty::Scalar(ColType::Json), &[], &mut out);
    assert_eq!(out, r#"{"a":[1]}"#);
    let mut out = String::new();
    json_value(&Value::text("\"s\""), &Ty::Scalar(ColType::Json), &[], &mut out);
    assert_eq!(out, "\"s\"");
    let mut out = String::new();
    json_value(&Value::Null, &Ty::Scalar(ColType::Json), &[], &mut out);
    assert_eq!(out, "null");
    // Le même texte, typé `text`, sort en chaîne.
    let mut out = String::new();
    json_value(&Value::text(r#"{"a":[1]}"#), &Ty::Scalar(ColType::Text), &[], &mut out);
    assert_eq!(out, r#""{\"a\":[1]}""#);
}

#[test]
fn a_job_keeps_a_json_value_apart_from_a_text() {
    let v = Value::text(r#"{"a":1}"#);
    assert_eq!(stored(&v, ColType::Json, &[]), Some(Stored::Json(r#"{"a":1}"#.into())));
    assert_eq!(stored(&v, ColType::Text, &[]), Some(Stored::Text(r#"{"a":1}"#.into())));
}

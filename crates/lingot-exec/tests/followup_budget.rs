//! La suite `then` d'un effet reçoit un document venu d'un tiers : le budget
//! d'octets JSON (64 Mio) vaut pour elle même quand l'action est `operator`
//! (rapport n° 33, M2). L'exemption de l'opérateur ne vaut que pour les
//! requêtes du jeton opérateur, dont l'appelant est l'auteur du document.
//! Avant : 10 000 éléments corrélés sur 20 documents de 64 Kio tenaient le
//! fil d'écriture 17,5 s pour une réponse de 30 Ko.

mod common;
use common::*;
use lingot_check::{SourceSet, check};
use lingot_store::Store;
use lingot_store::value::Value;
use lingot_syntax::json;
use std::time::{Duration, Instant};

const TOML: &str = "name = \"fb\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/fb.redb\"\n[operator]\ntoken_env = \"FB_TOKEN\"\nheader = \"X-Op-Token\"\n";

/// La forme de la recette `flux` : une ingestion `operator`, avec un
/// contrôle de doublon corrélé sur des documents rangés.
const SOURCE: &str = "
table docs (id id primary key, shape int not null, raw json);
table sink (id id primary key, k int, v int);

action put(shape int, raw json) as
begin
  insert into docs (shape, raw) values (:shape, :raw);
end;
policy put: operator;

action ing_op(doc json = null) as
begin
  check :doc is not null else 'not_json';
  insert into sink (k, v)
  select e.index, 1
  from json_each(:doc, '') e
  where not exists (select 1 from docs d where d.shape = json_int(e.value, '') and json_int(d.raw, '/n') = 2);
end;
policy ing_op: operator;

page \"/login\" () render \"login.html\";
";

fn app(name: &str) -> App {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 256 << 20).unwrap();
    let app = App { p, store };
    // Vingt documents de 65 000 octets, `n` au bout.
    let text = format!("{{\"pad\":\"{}\",\"n\":1}}", "a".repeat(65_000 - 16));
    let raw = Value::text(&json::canonical(&text).unwrap());
    let put = &app.p.actions[app.p.action("put").unwrap()];
    for _ in 0..20 {
        app.store
            .write(true, |w| {
                lingot_exec::run_action_operator(&app.p.schema, w, put, vec![Value::Int(12), raw.clone()], now(), now())
            })
            .unwrap();
    }
    app
}

fn feed(n: usize) -> Value {
    Value::text(&json::canonical(&format!("[{}]", vec!["12"; n].join(","))).unwrap())
}

fn bound() -> Duration {
    if cfg!(debug_assertions) {
        Duration::from_secs(3)
    } else {
        Duration::from_millis(500)
    }
}

#[test]
fn a_followup_of_an_effect_has_the_json_budget_even_as_operator() {
    let app = app("followup");
    let a = &app.p.actions[app.p.action("ing_op").unwrap()];
    let before = app.fingerprint();
    // La réponse d'un partenaire : 10 000 éléments, 30 Ko.
    let t = Instant::now();
    let r = app.store.write(true, |w| {
        lingot_exec::run_followup(&app.p.schema, w, a, vec![feed(10_000)], Some(1), now(), now())
    });
    let took = t.elapsed();
    eprintln!("followup: too_costly in {} ms", took.as_millis());
    assert_eq!(r.err(), Some(failed("too_costly")));
    assert!(took < bound(), "{took:?}");
    assert!(app.fingerprint() == before, "a refused followup wrote rows");

    // Le jeton opérateur, auteur de sa requête, garde l'exemption : 100
    // éléments (130 Mo parcourus) passent.
    let r = app.store.write(true, |w| {
        lingot_exec::run_action_operator(&app.p.schema, w, a, vec![feed(100)], now(), now())
    });
    assert_eq!(r, Ok(vec![]));
    // Une suite ordinaire passe : 40 éléments, 52 Mo.
    let r = app.store.write(true, |w| {
        lingot_exec::run_followup(&app.p.schema, w, a, vec![feed(40)], Some(1), now(), now())
    });
    assert!(r.is_ok(), "{r:?}");
}

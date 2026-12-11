//! Fonctions d'extension, livraison du 10 décembre 2026 : les bornes d'un
//! module fautif, l'appel fait avant la transaction (`ext::prepare`) et le
//! carburant compté par action. Le module est celui des essais,
//! `crates/lingot-ext/fixtures/bornes.wasm` (source à côté, dans `bornes/`).

mod common;
use common::*;
use lingot_check::SourceSet;
use lingot_check::ir::*;
use lingot_exec::ext::{ACTION_FUEL, Prepared, prepare};
use lingot_exec::{AuthInput, ExecError, run_action_with};
use lingot_store::Store;

const TOML: &str = "name = \"bornes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/b.redb\"\n";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

const SOURCE: &str = "
table notes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  n int not null
);
extern function spin(rounds int) returns int from \"bornes.wasm\";
extern function fill(bytes int) returns text from \"bornes.wasm\";
extern function fault(kind int) returns int from \"bornes.wasm\";
extern function echo(doc text) returns json from \"bornes.wasm\";
view my_notes() as
  select n.id, n.n from notes n where n.owner = session.user_id order by n.id limit 100;
action keep(n int) as
begin
  let note = insert into notes (n) values (:n) returning id;
  return :note as id;
end;
action early(rounds int) as
begin
  insert into notes (n) values (0);
  let r = spin(:rounds);
  return :r as r;
end;
action early_twice(rounds int) as
begin
  let a = spin(:rounds);
  let b = spin(:rounds + 1);
  return :a + :b as r;
end;
action late(note id) as
begin
  let k = select n.n from notes n where n.id = :note and n.owner = session.user_id;
  let r = spin(coalesce(:k, 0));
  insert into notes (n) values (1);
  return :r as r;
end;
action late_twice(note id) as
begin
  let k = select n.n from notes n where n.id = :note and n.owner = session.user_id;
  let a = spin(coalesce(:k, 0));
  let b = spin(coalesce(:k, 0) + 1);
  return :a + :b as r;
end;
action both(rounds int, note id) as
begin
  let k = select n.n from notes n where n.id = :note and n.owner = session.user_id;
  let a = spin(coalesce(:k, 0));
  let b = spin(:rounds);
  return :a + :b as r;
end;
action guarded(rounds int) as
begin
  check :rounds < 10 else 'too_many';
  let r = spin(:rounds);
  return :r as r;
end;
action faulty(kind int) as
begin
  insert into notes (n) values (2);
  let r = fault(:kind);
  return :r as r;
end;
action big(bytes int) as
begin
  insert into notes (n) values (3);
  let t = fill(:bytes);
  return length(:t) as len;
end;
action doc(raw text) as
begin
  insert into notes (n) values (4);
  let d = echo(:raw);
  return :d as d;
end;
policy my_notes: authenticated;
policy keep: authenticated;
policy early: authenticated;
policy early_twice: authenticated;
policy late: authenticated;
policy late_twice: authenticated;
policy both: authenticated;
policy guarded: authenticated;
policy faulty: authenticated;
policy big: authenticated;
policy doc: authenticated;
page \"/login\" () render \"login.html\";
";

fn app(name: &str) -> (App, u64) {
    let module = std::fs::read(root().join("crates/lingot-ext/fixtures/bornes.wasm")).unwrap();
    let res = lingot_check::check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), LOGIN.into())],
        exts: vec![("bornes.wasm".into(), module)],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    let app = App { p, store };
    let user = app.user("a@example.com");
    (app, user)
}

fn action<'a>(app: &'a App, name: &str) -> &'a Action {
    &app.p.actions[app.p.action(name).unwrap()]
}

/// L'action comme le serveur la lance : les appels `early` faits d'abord,
/// hors de la transaction, puis la transaction.
fn served(app: &App, name: &str, params: &[Value], user: u64) -> Result<Vec<Value>, ExecError> {
    let a = action(app, name);
    let ext = prepare(&app.p.schema, a, params, Some(user), false);
    with(app, name, params, user, ext)
}

fn with(app: &App, name: &str, params: &[Value], user: u64, ext: Prepared) -> Result<Vec<Value>, ExecError> {
    let a = action(app, name);
    let auth = AuthInput {
        ext,
        ..Default::default()
    };
    app.store
        .write(true, |w| {
            run_action_with(
                &app.p.schema,
                w,
                a,
                params.to_vec(),
                Some(user),
                false,
                now(),
                now(),
                &auth,
            )
        })
        .map(|d| d.values)
}

/// Nombre de tours de `spin` qui consomment `share` pour mille du carburant
/// d'une action.
fn rounds_for(app: &App, share: u64) -> i64 {
    let spin = app.p.externs.iter().find(|f| f.name == "spin").unwrap();
    let (_, base) = lingot_exec::ext::call(spin, &[Value::Int(0)], ACTION_FUEL).unwrap();
    let (_, used) = lingot_exec::ext::call(spin, &[Value::Int(100_000)], ACTION_FUEL).unwrap();
    let per_round = (used - base) as f64 / 100_000.0;
    (ACTION_FUEL as f64 * share as f64 / 1000.0 / per_round) as i64
}

/// Chaque façon de mal finir rend un code, défait l'action (la ligne
/// qu'elle venait d'écrire n'existe pas, la base est octet pour octet celle
/// d'avant) et laisse le module utilisable. Préparé ou non, même issue.
#[test]
fn every_way_to_fail_is_refused_and_undone() {
    let (app, user) = app("bounds-fail");
    app.act("keep", &[Value::Int(7)], Some(user)).unwrap();
    let before = app.fingerprint();
    let cases: [(&str, Value, &str); 9] = [
        // Boucle sans fin : carburant.
        ("faulty", Value::Int(1), "too_costly"),
        // Mémoire qui gonfle : 32 Mio.
        ("faulty", Value::Int(2), "too_costly"),
        // Panique : piège `unreachable`.
        ("faulty", Value::Int(3), "extension_failed"),
        // Lecture hors de la mémoire.
        ("faulty", Value::Int(4), "extension_failed"),
        // Division par zéro.
        ("faulty", Value::Int(5), "extension_failed"),
        // Récursion sans fin : pile ou carburant, une borne dans les deux cas.
        ("faulty", Value::Int(6), "too_costly"),
        // Résultat d'un octet de trop.
        ("big", Value::Int((1 << 20) + 1), "too_costly"),
        // Résultat `json` qui n'en est pas un.
        ("doc", text("{\"a\":1,}"), "extension_failed"),
        // Résultat `json` de plus de 65 536 octets : une borne relevable
        // (`json_bytes`), donc `too_costly` (rapport n° 63, m4 ; avant :
        // `extension_failed`).
        ("doc", text(&format!("\"{}\"", "x".repeat(70_000))), "too_costly"),
    ];
    for (name, arg, code) in cases {
        for prepared in [true, false] {
            let got = if prepared {
                served(&app, name, std::slice::from_ref(&arg), user)
            } else {
                app.act(name, std::slice::from_ref(&arg), Some(user))
            };
            assert_eq!(got, Err(failed(code)), "{name} {arg:?} prepared={prepared}");
            assert_eq!(app.fingerprint(), before, "{name} {arg:?} prepared={prepared}");
        }
    }
    // Les mêmes fonctions, dans les bornes, aboutissent.
    assert_eq!(served(&app, "faulty", &[Value::Int(0)], user), Ok(vec![Value::Int(0)]));
    assert_eq!(
        served(&app, "big", &[Value::Int(1 << 20)], user),
        Ok(vec![Value::Int(1 << 20)])
    );
    assert_eq!(
        served(&app, "doc", &[text("{ \"a\" : 1 }")], user),
        Ok(vec![text("{\"a\":1}")])
    );
    assert_eq!(app.view("my_notes", &[], user).unwrap().len(), 4);
}

/// Un appel `early` préparé ne s'exécute pas dans la transaction : celle-ci
/// ne dure qu'une fraction du temps de l'appel, et rend la même valeur.
#[test]
fn a_prepared_call_does_not_run_in_the_transaction() {
    let (app, user) = app("bounds-prepared");
    let rounds = rounds_for(&app, 800);
    let params = [Value::Int(rounds)];
    let a = action(&app, "early");
    assert!(lingot_exec::ext::has_early(a));

    let t = std::time::Instant::now();
    let ext = prepare(&app.p.schema, a, &params, Some(user), false);
    let outside = t.elapsed();
    assert!(!ext.is_empty());

    let auth = AuthInput {
        ext,
        ..Default::default()
    };
    // Sans `fsync` : seul le temps passé dans la transaction est compté.
    let t = std::time::Instant::now();
    let prepared = app
        .store
        .write(false, |w| {
            run_action_with(
                &app.p.schema,
                w,
                a,
                params.to_vec(),
                Some(user),
                false,
                now(),
                now(),
                &auth,
            )
        })
        .unwrap()
        .values;
    let inside = t.elapsed();
    assert!(
        inside * 4 < outside,
        "the transaction took {inside:?}, the call {outside:?}"
    );
    // Même valeur que l'appel sur place.
    let inline = app.act("early", &params, Some(user)).unwrap();
    assert_eq!(prepared, inline);
}

/// Un résultat préparé ne sert que pour les arguments qui l'ont produit.
#[test]
fn a_prepared_result_is_used_for_its_arguments_only() {
    let (app, user) = app("bounds-args");
    let a = action(&app, "early");
    let stale = prepare(&app.p.schema, a, &[Value::Int(10)], Some(user), false);
    let got = with(&app, "early", &[Value::Int(11)], user, stale).unwrap();
    assert_eq!(got, app.act("early", &[Value::Int(11)], Some(user)).unwrap());
    assert_ne!(got, app.act("early", &[Value::Int(10)], Some(user)).unwrap());
}

/// Rien n'est préparé pour un appelant que la règle refuse d'avance, ni
/// au-delà d'un `check` de l'entrée qui échoue, ni pour un appel dont un
/// argument vient d'une lecture.
#[test]
fn nothing_is_prepared_for_a_refused_or_late_call() {
    let (app, user) = app("bounds-refused");
    let schema = &app.p.schema;
    // Sans compte, action `authenticated`.
    assert!(prepare(schema, action(&app, "early"), &[Value::Int(5)], None, false).is_empty());
    assert!(!prepare(schema, action(&app, "early"), &[Value::Int(5)], Some(user), false).is_empty());
    // `check :rounds < 10` échoue : l'appel qui suit n'est pas fait.
    assert!(prepare(schema, action(&app, "guarded"), &[Value::Int(50)], Some(user), false).is_empty());
    assert!(!prepare(schema, action(&app, "guarded"), &[Value::Int(5)], Some(user), false).is_empty());
    assert_eq!(
        served(&app, "guarded", &[Value::Int(50)], user),
        Err(failed("too_many"))
    );
    // Argument lu dans une table : dans la transaction.
    assert!(!lingot_exec::ext::has_early(action(&app, "late")));
    assert!(prepare(schema, action(&app, "late"), &[id(1)], Some(user), false).is_empty());
    // Un argument nul : pas d'appel, `null`, préparé comme tel.
    assert_eq!(served(&app, "early", &[Value::Null], user), Ok(vec![Value::Null]));
}

/// Le carburant se compte par action : les appels faits avant la transaction
/// se partagent un budget, ceux faits dedans un autre. Deux appels à 60 %
/// d'un budget du même côté sont refusés ; un de chaque côté passe. L'issue
/// est la même que l'action ait été préparée ou non.
#[test]
fn fuel_is_counted_per_action_on_each_side_of_the_transaction() {
    let (app, user) = app("bounds-fuel");
    let rounds = rounds_for(&app, 600);
    let note = app.act("keep", &[Value::Int(rounds)], Some(user)).unwrap()[0].clone();

    for prepared in [true, false] {
        // `both` réussit et laisse sa ligne au journal : l'état d'avant se
        // relève à chaque tour.
        let before = app.fingerprint();
        let run = |name: &str, params: &[Value]| {
            if prepared {
                served(&app, name, params, user)
            } else {
                app.act(name, params, Some(user))
            }
        };
        assert_eq!(
            run("early_twice", &[Value::Int(rounds)]),
            Err(failed("too_costly")),
            "prepared={prepared}"
        );
        assert_eq!(
            run("late_twice", std::slice::from_ref(&note)),
            Err(failed("too_costly")),
            "prepared={prepared}"
        );
        assert_eq!(app.fingerprint(), before);
        assert!(
            run("both", &[Value::Int(rounds), note.clone()]).is_ok(),
            "prepared={prepared}"
        );
    }
    // Un seul appel à 60 % passe, de chaque côté.
    assert!(served(&app, "early", &[Value::Int(rounds)], user).is_ok());
    assert!(served(&app, "late", std::slice::from_ref(&note), user).is_ok());
}

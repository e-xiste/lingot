//! Fonctions d'extension à l'exécution, sur l'application d'exemple
//! `examples/extension/app` : l'appel dans la transaction, les bornes, le
//! piège qui défait l'action.

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_store::Store;

fn app(name: &str) -> (App, u64) {
    let res = lingot_check::check_dir(&root().join("examples/extension/app")).unwrap();
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    let app = App { p, store };
    let user = app.user("a@example.com");
    (app, user)
}

const FEED: &str = "reference,title,price,season
P-1,\"Mas, \"\"Le Clos\"\"\",100.00,high
P-2,Studio,abc,mid
P-3,Gîte,80,LOW
";

fn listings(app: &App, user: u64) -> Vec<Vec<Value>> {
    app.view("my_listings", &[], user).unwrap()
}

#[test]
fn a_feed_becomes_rows_and_a_quote_is_computed_in_the_transaction() {
    let (app, user) = app("ext-feed");
    app.act("import_feed", &[text(FEED)], Some(user)).unwrap();
    let rows = listings(&app, user);
    // La ligne au prix illisible est écartée par le module, pas le flux.
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0][1..],
        [text("P-1"), text("Mas, \"Le Clos\""), Value::Int(10_000), text("high")]
    );
    assert_eq!(
        rows[1][1..],
        [text("P-3"), text("Gîte"), Value::Int(8_000), text("low")]
    );
    let Value::Id(first) = rows[0][0] else { panic!() };

    // 7 nuits, 4 personnes, haute saison : le barème du module.
    let out = app
        .act("quote_stay", &[id(first), Value::Int(7), Value::Int(4)], Some(user))
        .unwrap();
    assert_eq!(out[1], Value::Int(109_360));
    let quotes = app.view("my_quotes", &[], user).unwrap();
    assert_eq!(quotes.len(), 1);
    assert_eq!(quotes[0][4], Value::Int(109_360));

    // Le même flux rejoué met à jour au lieu de doubler.
    app.act("import_feed", &[text(&FEED.replace("100.00", "120.00"))], Some(user))
        .unwrap();
    let rows = listings(&app, user);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0][3], Value::Int(12_000));
}

#[test]
fn the_module_result_goes_through_the_checks_of_the_action() {
    let (app, user) = app("ext-checks");
    app.act("import_feed", &[text(FEED)], Some(user)).unwrap();
    let Value::Id(first) = listings(&app, user)[0][0] else {
        panic!()
    };
    // Hors barème : le module rend -1, le `check` de l'action refuse.
    let err = app
        .act("quote_stay", &[id(first), Value::Int(0), Value::Int(2)], Some(user))
        .unwrap_err();
    assert_eq!(err, failed("out_of_range"));
    // Flux illisible : le module rend `null`.
    let before = app.fingerprint();
    let err = app.act("import_feed", &[text("a,b\n1,2\n")], Some(user)).unwrap_err();
    assert_eq!(err, failed("bad_feed"));
    assert_eq!(app.fingerprint(), before);
    // Le logement d'un autre compte : la lecture ne le trouve pas, le module
    // n'est pas appelé.
    let other = app.user("b@example.com");
    let err = app
        .act("quote_stay", &[id(first), Value::Int(2), Value::Int(2)], Some(other))
        .unwrap_err();
    assert_eq!(err, failed("unknown_listing"));
}

#[test]
fn a_null_argument_gives_null_without_a_call() {
    let (app, user) = app("ext-null");
    let a = &app.p.actions[app.p.action("try_stress").unwrap()];
    // `kind` nul : pas d'appel, donc pas de boucle sans fin ; l'action va
    // au bout et sa ligne est écrite.
    let out = app
        .store
        .write(true, |w| {
            lingot_exec::run_action(&app.p.schema, w, a, vec![Value::Null], Some(user), now())
        })
        .unwrap();
    assert_eq!(out, vec![Value::Null]);
    assert_eq!(listings(&app, user).len(), 1);
}

/// Les trois façons de mal finir défont l'action : la ligne qu'elle venait
/// d'écrire n'existe pas, et la base est octet pour octet celle d'avant.
#[test]
fn fuel_memory_and_a_panic_each_undo_the_action() {
    let (app, user) = app("ext-stress");
    app.act("import_feed", &[text(FEED)], Some(user)).unwrap();
    let before = app.fingerprint();
    for (kind, code) in [(1, "too_costly"), (2, "too_costly"), (3, "extension_failed")] {
        let err = app.act("try_stress", &[Value::Int(kind)], Some(user)).unwrap_err();
        assert_eq!(err, failed(code), "kind {kind}");
        assert_eq!(app.fingerprint(), before, "kind {kind}");
    }
    // Le serveur continue : l'appel suivant du même module aboutit.
    let out = app.act("try_stress", &[Value::Int(0)], Some(user)).unwrap();
    assert_eq!(out, vec![Value::Int(0)]);
    assert_eq!(listings(&app, user).len(), 3);
}

/// Une action défaite dans une transaction partagée laisse intactes les
/// écritures des autres actions du même lot.
#[test]
fn a_trapped_action_leaves_the_rest_of_the_batch() {
    let (app, user) = app("ext-batch");
    let import = &app.p.actions[app.p.action("import_feed").unwrap()];
    let stress = &app.p.actions[app.p.action("try_stress").unwrap()];
    app.store
        .write(true, |w| {
            lingot_exec::run_action(&app.p.schema, w, import, vec![text(FEED)], Some(user), now())?;
            let err = lingot_exec::run_action(&app.p.schema, w, stress, vec![Value::Int(3)], Some(user), now());
            assert_eq!(err, Err(failed("extension_failed")));
            Ok::<_, lingot_exec::ExecError>(())
        })
        .unwrap();
    assert_eq!(listings(&app, user).len(), 2);
}

/// Mesure, hors suite : `cargo test -p lingot-exec --release --test extension -- --ignored --nocapture`.
#[test]
#[ignore]
fn measure_actions() {
    let (app, user) = app("ext-measure");
    app.act("import_feed", &[text(FEED)], Some(user)).unwrap();
    let Value::Id(first) = listings(&app, user)[0][0] else {
        panic!()
    };
    let quote = &app.p.actions[app.p.action("quote_stay").unwrap()];
    let n = 20_000u32;
    let t = std::time::Instant::now();
    // Une seule validation non durable : le coût de l'action, sans `fsync`.
    app.store
        .write(false, |w| {
            for i in 0..n {
                let params = vec![id(first), Value::Int(1 + i64::from(i % 20)), Value::Int(2)];
                lingot_exec::run_action(&app.p.schema, w, quote, params, Some(user), now())?;
            }
            Ok::<_, lingot_exec::ExecError>(())
        })
        .unwrap();
    let d = t.elapsed();
    println!(
        "quote_stay (2 reads, 1 extension call, 1 insert, journal): {:?} per action, {:.0} actions/s",
        d / n,
        f64::from(n) / d.as_secs_f64()
    );
    let mut csv = String::from("reference,title,price,season\n");
    for i in 0..500 {
        csv.push_str(&format!("P-{i},\"Logement, numéro {i}\",{}.90,mid\n", 50 + i));
    }
    let t = std::time::Instant::now();
    app.act("import_feed", &[text(&csv)], Some(user)).unwrap();
    println!(
        "import_feed, 500 lines ({} bytes), durable: {:?}",
        csv.len(),
        t.elapsed()
    );
}

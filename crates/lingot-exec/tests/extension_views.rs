//! Appel d'une fonction d'extension par ligne, dans la projection d'une vue
//! (13 décembre 2026). Le module est celui des essais,
//! `crates/lingot-ext/fixtures/lignes.wasm` (source à côté, dans `lignes/`).
//!
//! Ce qui est prouvé ici : le coût suit les lignes rendues et non les
//! lignes parcourues ; rien ne passe d'une ligne à la suivante ni d'un
//! appelant à l'autre ; une faute sur une ligne arrête la lecture entière ;
//! les trois bornes (lecture, requête, appelant) rendent une erreur nommée.

mod common;
use common::*;
use lingot_check::SourceSet;
use lingot_check::ir::*;
use lingot_exec::ext::{Metered, metered};
use lingot_exec::{ExecError, ViewResult, run_action, run_view, run_view_export};
use lingot_store::Store;

const TOML: &str = "name = \"lignes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/l.redb\"\n";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

const SOURCE: &str = "
table items (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  n int not null,
  cents int not null,
  label text not null,
  note text
);
extern function twice(n int) returns int from \"lignes.wasm\";
extern function nth(n int) returns int from \"lignes.wasm\";
extern function previous(t text) returns text from \"lignes.wasm\";
extern function amount(cents int, currency text) returns text from \"lignes.wasm\";
extern function score(body text) returns int from \"lignes.wasm\";
extern function boom(n int) returns int from \"lignes.wasm\";
view paged() as
  select i.id, i.n, twice(i.n) as double from items i
  where i.owner = session.user_id order by i.id page 20;
view priced(currency text) as
  select i.id, amount(i.cents, :currency) as price, nth(i.n) as nth, previous(i.label) as before
  from items i where i.owner = session.user_id order by i.id limit 50;
view sorted() as
  select i.id, i.n, twice(i.n) as double from items i
  where i.owner = session.user_id order by i.n * -1, i.id limit 5;
view totals() as
  select i.label, twice(sum(i.n)) as double from items i
  where i.owner = session.user_id group by i.label order by i.label limit 3;
view one(id id) returns one as
  select i.id, score(i.label) as s from items i where i.id = :id and i.owner = session.user_id;
view noted() as
  select i.id, previous(i.note) as p, twice(i.n) as double from items i
  where i.owner = session.user_id order by i.id limit 50;
view fragile() as
  select i.id, boom(i.n) as b from items i where i.owner = session.user_id order by i.id limit 100;
view exported() as
  select i.id, twice(i.n) as double from items i where i.owner = session.user_id order by i.id page 50;
view bare() as
  select i.id, i.n, i.cents from items i where i.owner = session.user_id order by i.id page 20 max 1000;
view doubled() as
  select i.id, i.n, twice(i.n) as double from items i
  where i.owner = session.user_id order by i.id page 20 max 1000;
view amounts() as
  select i.id, i.n, amount(i.cents, 'EUR') as price from items i
  where i.owner = session.user_id order by i.id page 20 max 1000;
view scored() as
  select i.id, i.n, score(i.note) as s from items i
  where i.owner = session.user_id order by i.id page 20 max 1000;
action add(n int, cents int, label text, note text) as
begin
  insert into items (n, cents, label, note) values (:n, :cents, :label, :note);
end;
policy paged: authenticated;
policy priced: authenticated;
policy sorted: authenticated;
policy totals: authenticated;
policy one: authenticated;
policy noted: authenticated;
policy fragile: authenticated;
policy exported: authenticated;
policy bare: authenticated;
policy doubled: authenticated;
policy amounts: authenticated;
policy scored: authenticated;
policy add: authenticated;
page \"/login\" () render \"login.html\";
";

fn app_with(name: &str, toml: &str) -> (App, u64) {
    let module = std::fs::read(root().join("crates/lingot-ext/fixtures/lignes.wasm")).unwrap();
    let res = lingot_check::check(&SourceSet {
        toml: Some(toml.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), LOGIN.into())],
        exts: vec![("lignes.wasm".into(), module)],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 256 << 20).unwrap();
    let app = App { p, store };
    let user = app.user("a@example.com");
    (app, user)
}

fn app(name: &str) -> (App, u64) {
    app_with(name, TOML)
}

/// `rows` lignes pour `user` : `n` de 1 à `rows`, en une transaction.
fn fill(app: &App, user: u64, rows: i64) {
    let a = &app.p.actions[app.p.action("add").unwrap()];
    app.store
        .write(false, |w| {
            for n in 1..=rows {
                let params = vec![
                    Value::Int(n),
                    Value::Int(n * 1_234_567),
                    text(if n % 2 == 0 { "pair" } else { "impair" }),
                    Value::Null,
                ];
                run_action(&app.p.schema, w, a, params, Some(user), now())?;
            }
            Ok::<(), ExecError>(())
        })
        .unwrap();
}

fn read(app: &App, view: &str, params: &[Value], user: Option<u64>, cursor: Option<&str>) -> Read {
    let v = &app.p.views[app.p.view(view).unwrap()];
    let r = app.store.read().unwrap();
    metered(u64::MAX, None, || {
        run_view(&app.p.schema, &r, v, params, user, cursor, now())
    })
}

type Read = (Result<ViewResult, ExecError>, Metered);

/// La demande : une vue paginée sur 100 000 lignes, 20 rendues, 20 appels.
#[test]
fn a_page_of_twenty_rows_out_of_100_000_makes_twenty_calls() {
    let (app, user) = app("extv-page");
    fill(&app, user, 100_000);
    let (res, cost) = read(&app, "paged", &[], Some(user), None);
    let res = res.unwrap();
    assert_eq!(res.rows.len(), 20);
    assert_eq!(cost.calls, 20, "one call per rendered row");
    for (i, row) in res.rows.iter().enumerate() {
        let n = i as i64 + 1;
        assert_eq!(row[1..], [Value::Int(n), Value::Int(2 * n)]);
    }
    // La lecture ne parcourt pas la table non plus : une page et une ligne.
    assert!(res.rows_read <= 21, "{} rows read", res.rows_read);
    // La page suivante : vingt appels encore, pas quarante.
    let (next, cost2) = read(&app, "paged", &[], Some(user), res.next_cursor.as_deref());
    let next = next.unwrap();
    assert_eq!(cost2.calls, 20);
    assert_eq!(next.rows[0][1..], [Value::Int(21), Value::Int(42)]);
    // Le carburant est le même d'une lecture à l'autre : il ne dépend ni de
    // la machine ni de ce qui a tourné avant.
    let (_, again) = read(&app, "paged", &[], Some(user), None);
    assert_eq!(again, cost);
    assert!(
        cost.fuel > 0 && cost.fuel < 20 * 20_000,
        "{} fuel for 20 calls",
        cost.fuel
    );
}

/// Un tri en mémoire lit toutes les lignes de l'appelant ; les appels ne se
/// font que sur celles que `limit` garde. De même pour une vue groupée.
#[test]
fn a_sort_in_memory_and_a_group_call_only_for_the_rows_kept() {
    let (app, user) = app("extv-sort");
    fill(&app, user, 3_000);
    let (res, cost) = read(&app, "sorted", &[], Some(user), None);
    let res = res.unwrap();
    assert!(res.rows_read >= 3_000, "the sort reads every row");
    assert_eq!(cost.calls, 5, "five rows kept, five calls");
    let got: Vec<&Value> = res.rows.iter().map(|r| &r[2]).collect();
    assert_eq!(
        got,
        [
            &Value::Int(6_000),
            &Value::Int(5_998),
            &Value::Int(5_996),
            &Value::Int(5_994),
            &Value::Int(5_992)
        ]
    );
    // Deux groupes : deux appels, sur la somme de chaque groupe.
    let (res, cost) = read(&app, "totals", &[], Some(user), None);
    let res = res.unwrap();
    assert_eq!(cost.calls, 2);
    let odd: i64 = (1..=3_000).filter(|n| n % 2 == 1).sum();
    let even: i64 = (1..=3_000).filter(|n| n % 2 == 0).sum();
    assert_eq!(
        res.rows,
        [
            vec![text("impair"), Value::Int(2 * odd)],
            vec![text("pair"), Value::Int(2 * even)]
        ]
    );
}

/// `nth` compte les appels de son instance, `previous` rend l'argument de
/// l'appel d'avant : chaque ligne a son instance neuve, rien ne passe d'une
/// ligne à la suivante, ni d'un compte à l'autre.
#[test]
fn nothing_goes_from_a_row_to_the_next_nor_from_a_caller_to_another() {
    let (app, user) = app("extv-state");
    fill(&app, user, 30);
    let other = app.user("b@example.com");
    fill(&app, other, 3);
    for who in [user, other, user] {
        let (res, cost) = read(&app, "priced", &[text("EUR")], Some(who), None);
        let res = res.unwrap();
        assert_eq!(cost.calls, res.rows.len() as u64 * 3);
        for (i, row) in res.rows.iter().enumerate() {
            let n = i as i64 + 1;
            assert_eq!(row[2], Value::Int(n), "`nth` saw an earlier call");
            assert_eq!(row[3], text(""), "`previous` saw the text of an earlier row");
        }
    }
    let (res, _) = read(&app, "priced", &[text("EUR")], Some(user), None);
    let rows = res.unwrap().rows;
    assert_eq!(rows[0][1], text("12 345,67 EUR"));
    assert_eq!(rows[29][1], text("370 370,10 EUR"));
    // Une vue `returns one` : un appel.
    let Value::Id(first) = rows[0][0] else { panic!() };
    let (res, cost) = read(&app, "one", &[id(first)], Some(user), None);
    assert_eq!(cost.calls, 1);
    assert!(matches!(res.unwrap().rows[0][1], Value::Int(s) if (0..=100).contains(&s)));
    // La ligne d'un autre : la vue ne la rend pas, le module n'est pas appelé.
    let (res, cost) = read(&app, "one", &[id(first)], Some(other), None);
    assert_eq!(res.unwrap_err(), ExecError::NotFound);
    assert_eq!(cost.calls, 0);
}

/// La règle d'accès se juge avant tout appel ; un argument `null` donne
/// `null` sans appel.
#[test]
fn the_policy_is_judged_first_and_a_null_argument_makes_no_call() {
    let (app, user) = app("extv-null");
    fill(&app, user, 4);
    let (res, cost) = read(&app, "paged", &[], None, None);
    assert_eq!(res.unwrap_err(), ExecError::Unauthenticated);
    assert_eq!(cost, Metered::default());
    // `note` est nul partout : `previous` n'est pas appelé, `twice` l'est.
    let (res, cost) = read(&app, "noted", &[], Some(user), None);
    let res = res.unwrap();
    assert_eq!(cost.calls, 4);
    for row in &res.rows {
        assert_eq!(row[1], Value::Null);
    }
    assert_eq!(res.rows[3][2], Value::Int(8));
}

/// Une faute du module sur une ligne arrête la lecture entière, avec un
/// code : jamais une page dont une cellule serait vide sans le dire.
#[test]
fn a_trap_or_a_loop_on_one_row_fails_the_whole_read_with_a_named_error() {
    let (app, user) = app("extv-boom");
    fill(&app, user, 12);
    let (res, cost) = read(&app, "fragile", &[], Some(user), None);
    assert_eq!(res.unwrap().rows.len(), 12);
    assert_eq!(cost.calls, 12);
    // La treizième ligne fait paniquer le module.
    fill_one(&app, user, 13);
    let (res, cost) = read(&app, "fragile", &[], Some(user), None);
    assert_eq!(res.unwrap_err(), failed("extension_failed"));
    // L'échec coûte la borne entière de la lecture à l'appelant.
    assert_eq!(cost.fuel, lingot_ext::VIEW_FUEL);
    // La quatorzième boucle sans fin : le carburant de la lecture l'arrête.
    let (app, user) = app_with("extv-loop", TOML);
    fill(&app, user, 3);
    fill_one(&app, user, 14);
    let started = std::time::Instant::now();
    let (res, cost) = read(&app, "fragile", &[], Some(user), None);
    let err = res.unwrap_err();
    assert_eq!(err, failed("too_costly"));
    let ExecError::Bound(_, why) = &err else {
        panic!("{err:?}")
    };
    assert!(
        why.contains("`[extensions] view_fuel` (20000000 units)") && why.contains("raise `view_fuel`"),
        "{why}"
    );
    assert!(why.contains("boom") && why.contains("lignes.wasm"), "{why}");
    assert_eq!(cost.fuel, lingot_ext::VIEW_FUEL);
    assert!(started.elapsed().as_secs() < 5);
    // Le serveur lit toujours : une autre vue répond.
    let (res, _) = read(&app, "paged", &[], Some(user), None);
    assert_eq!(res.unwrap().rows.len(), 4);
}

fn fill_one(app: &App, user: u64, n: i64) {
    app.act(
        "add",
        &[Value::Int(n), Value::Int(1), text("x"), Value::Null],
        Some(user),
    )
    .unwrap();
}

/// `[extensions] view_fuel` borne la somme des appels d'une lecture, et se
/// relève par déclaration.
#[test]
fn the_fuel_of_a_read_is_declared_and_bounds_the_sum_of_its_calls() {
    // 100 000 unités : la borne basse. Une ligne passe (trois appels), 50 non.
    let low = format!("{TOML}[extensions]\nview_fuel = 100000\n");
    let (app, user) = app_with("extv-low", &low);
    fill(&app, user, 1);
    let (res, cost) = read(&app, "priced", &[text("EUR")], Some(user), None);
    assert_eq!(res.unwrap().rows.len(), 1);
    assert!(cost.fuel < 100_000);
    // Chaque appel compte au moins le forfait de son instance.
    let module = &app.p.externs[0].module;
    assert!(cost.fuel > 3 * module.instance_fuel(), "{cost:?}");
    fill(&app, user, 49);
    let (res, cost) = read(&app, "priced", &[text("EUR")], Some(user), None);
    let err = res.unwrap_err();
    assert_eq!(err, failed("too_costly"));
    let ExecError::Bound(_, why) = &err else {
        panic!("{err:?}")
    };
    assert!(why.contains("`[extensions] view_fuel` (100000 units)"), "{why}");
    assert_eq!(cost.fuel, 100_000);
    // La même vue, la même base, la borne par défaut : elle répond.
    let (app, user) = app_with("extv-default", TOML);
    fill(&app, user, 50);
    let (res, cost) = read(&app, "priced", &[text("EUR")], Some(user), None);
    assert_eq!(res.unwrap().rows.len(), 50);
    assert_eq!(cost.calls, 150);
}

/// Le débit de l'appelant : une lecture ne dépense pas plus que ce qu'il
/// lui reste pour la minute, et à zéro aucun appel ne se fait.
#[test]
fn a_read_spends_the_share_of_its_caller_and_stops_with_it() {
    let (app, user) = app("extv-share");
    fill(&app, user, 40);
    let v = &app.p.views[app.p.view("paged").unwrap()];
    let r = app.store.read().unwrap();
    let run = |left: u64| {
        metered(left, None, || {
            run_view(&app.p.schema, &r, v, &[], Some(user), None, now())
        })
    };
    let (res, full) = run(u64::MAX);
    assert_eq!(res.unwrap().rows.len(), 20);
    // Plus rien pour la minute : refus avant le premier appel.
    let (res, cost) = run(0);
    assert_eq!(res.unwrap_err(), failed("extension_rate_limited"));
    assert_eq!(cost, Metered::default());
    // De quoi faire la moitié des lignes : la lecture entière est refusée,
    // et le compte n'est pas débité de plus que ce qu'il restait.
    let (res, cost) = run(full.fuel / 2);
    assert_eq!(res.unwrap_err(), failed("extension_rate_limited"));
    assert!(cost.fuel <= full.fuel / 2, "{cost:?}");
    assert!(cost.calls < 20);
    // Juste assez : elle passe.
    let (res, cost) = run(full.fuel);
    assert_eq!(res.unwrap().rows.len(), 20);
    assert_eq!(cost, full);
}

/// Un export lit la vue par paquets : tous partagent le carburant de la
/// requête, et non `view_fuel` chacun.
#[test]
fn the_packets_of_an_export_share_the_fuel_of_the_request() {
    let (app, user) = app("extv-export");
    fill(&app, user, 250);
    let v = &app.p.views[app.p.view("exported").unwrap()];
    let r = app.store.read().unwrap();
    let export = |budget: u64| {
        let (mut left, mut cursor, mut rows, mut calls) = (budget, None::<String>, 0, 0);
        loop {
            let (res, cost) = metered(u64::MAX, Some((left, budget)), || {
                run_view_export(&app.p.schema, &r, v, &[], Some(user), cursor.as_deref(), 100, now())
            });
            left = left.saturating_sub(cost.fuel);
            calls += cost.calls;
            let res = res?;
            rows += res.rows.len();
            cursor = res.next_cursor;
            if cursor.is_none() {
                return Ok((rows, calls, budget - left));
            }
        }
    };
    let (rows, calls, spent) = export(100_000_000).unwrap();
    assert_eq!((rows, calls), (250, 250));
    // Le même export sous la moitié de ce qu'il coûte : il s'arrête au
    // deuxième paquet, avec la borne de la requête et sa clé.
    let err: ExecError = export(spent / 2).unwrap_err();
    assert_eq!(err, failed("too_costly"));
    let ExecError::Bound(_, why) = &err else {
        panic!("{err:?}")
    };
    assert!(why.contains("this export spent `[extensions] fuel`"), "{why}");
}

/// Mesure, hors suite :
/// `cargo test -p lingot-exec --release --test extension_views -- --ignored --nocapture measure`.
/// Le coût par ligne (µs, carburant) d'une fonction triviale et de deux
/// réalistes, sur une page de 20 lignes et sur 1 000 lignes.
#[test]
#[ignore]
fn measure() {
    let big = format!("{TOML}[extensions]\nview_fuel = 1000000000\n");
    let (app, user) = app_with("extv-measure", &big);
    // Un texte de 1 Kio par ligne, pour `score`.
    let mut body = String::new();
    while body.len() < 1024 {
        body.push_str("Le logement est calme et la vue porte loin. Une cuisine, des livres et un jardin. ");
    }
    body.truncate(1024);
    let a = &app.p.actions[app.p.action("add").unwrap()];
    app.store
        .write(false, |w| {
            for n in 1..=2_000i64 {
                let params = vec![Value::Int(n), Value::Int(n * 1_234_567), text("x"), text(&body)];
                run_action(&app.p.schema, w, a, params, Some(user), now())?;
            }
            Ok::<(), ExecError>(())
        })
        .unwrap();
    let r = app.store.read().unwrap();
    let mut base = [0f64; 2];
    for (name, what) in [
        ("bare", "no call"),
        ("doubled", "twice(n): trivial"),
        ("amounts", "amount(cents, 'EUR'): format an amount"),
        ("scored", "score(note): score a text of 1 KiB"),
    ] {
        let v = &app.p.views[app.p.view(name).unwrap()];
        for (k, rows) in [20u64, 1000].into_iter().enumerate() {
            let rounds = if rows == 20 { 2_000 } else { 100 };
            let mut cost = Metered::default();
            let t = std::time::Instant::now();
            for _ in 0..rounds {
                let (res, c) = metered(u64::MAX, None, || {
                    lingot_exec::run_view_sized(
                        &app.p.schema,
                        &r,
                        v,
                        &[],
                        lingot_exec::Caller::User(Some(user)),
                        None,
                        Some(rows),
                        now(),
                    )
                });
                assert_eq!(res.unwrap().rows.len() as u64, rows);
                cost = c;
            }
            let us = t.elapsed().as_secs_f64() * 1e6 / rounds as f64;
            if name == "bare" {
                base[k] = us;
            }
            println!(
                "{what:42} {rows:>5} rows: {us:>9.1} µs per read, {:>6.2} µs and {:>7} fuel per row for the call",
                (us - base[k]) / rows as f64,
                cost.fuel / rows
            );
        }
    }
}

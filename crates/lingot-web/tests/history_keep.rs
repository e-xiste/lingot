//! Rétention d'un historique (8 décembre 2026) par le serveur, sans réseau :
//! un passage de purge (`lingot_web::retention::pass`, lancé au démarrage
//! puis toutes les dix minutes) envoie ses tranches au fil d'écriture, entre
//! les écritures des requêtes ; rien ne part tant que l'horloge est figée.
//! La mesure (ignorée) relève le coût d'une purge d'un million d'entrées
//! pendant des écritures concurrentes.

use lingot_check::ir::{Program, Value};
use lingot_check::{SourceSet, check};
use lingot_exec::{AuthInput, ExecError, run_action_operator};
use lingot_store::{Reader, Store};
use lingot_web::app::App;
use lingot_web::writer::Write;
use std::ops::Bound;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const TOML: &str = "name = \"keep\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/k.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table notes (id id primary key, title text not null, n int not null default 0) with history keep 30 days;
action add(v text) as begin insert into notes (title) values (:v); end;
policy add: operator;
action edit(id id, v text) as begin update notes set title = :v, n = n + 1 where id = :id; end;
policy edit: operator;
view hist(id id) as select h.kind, h.title from history(notes) h where h.row_id = :id order by h.id desc page 20;
policy hist: operator;
page \"/login\" () render \"login.html\";
";

const DAY: i64 = 86_400_000_000;

fn program() -> Program {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

struct Base {
    dir: PathBuf,
    p: Program,
    store: Arc<Store>,
}

impl Drop for Base {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn base(name: &str) -> Base {
    let dir = std::env::temp_dir().join(format!("lingot-web-keep-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = program();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &p.schema.trees, 64 << 20).unwrap());
    lingot_store::migrate::sync(&store, &p.schema, &p.migrations, lingot_store::migrate::Mode::Apply).unwrap();
    Base { dir, p, store }
}

impl Base {
    /// `rows` lignes, puis `old` modifications réparties sur ces lignes,
    /// toutes il y a 100 jours, par transactions de 10 000.
    fn seed(&self, rows: u64, old: u64) {
        let p = &self.p;
        let add = &p.actions[p.action("add").unwrap()];
        let edit = &p.actions[p.action("edit").unwrap()];
        let at = lingot_store::value::now_micros() - 100 * DAY;
        self.store
            .write(true, |w| {
                for i in 0..rows {
                    run_action_operator(&p.schema, w, add, vec![Value::text(&format!("n{i}"))], at, at)?;
                }
                Ok::<_, ExecError>(())
            })
            .unwrap();
        let mut done = 0;
        while done < old {
            let n = (old - done).min(10_000);
            self.store
                .write(true, |w| {
                    for i in done..done + n {
                        let id = i % rows + 1;
                        run_action_operator(
                            &p.schema,
                            w,
                            edit,
                            vec![Value::Id(id), Value::text(&format!("v{i}"))],
                            at,
                            at,
                        )?;
                    }
                    Ok::<_, ExecError>(())
                })
                .unwrap();
            done += n;
        }
    }

    fn entries(&self) -> usize {
        let h = &self.p.schema.tables[self.p.schema.table("history(notes)").unwrap()];
        let r = self.store.read().unwrap();
        let mut n = 0;
        r.scan(h.tree, Bound::Unbounded, Bound::Unbounded, &mut |_, _| {
            n += 1;
            Ok(true)
        })
        .unwrap();
        n
    }
}

fn edit(app: &App, id: u64, v: &str) -> Write {
    let p = app.live().program.clone();
    Write::Action {
        action: p.action("edit").unwrap(),
        params: vec![Value::Id(id), Value::text(v)],
        user: None,
        operator: true,
        auth: AuthInput::default(),
        then: None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_server_purges_in_slices_and_not_while_the_clock_is_fixed() {
    let b = base("pass");
    // 10 lignes, 2 500 modifications anciennes : 2 510 entrées, trois
    // tranches pleines et une partielle.
    b.seed(10, 2_500);
    assert_eq!(b.entries(), 2_510);
    let app = App::new(b.store.clone(), b.p.clone(), None, false).unwrap();
    // Une modification récente, par le fil d'écriture.
    let program = app.live().program.clone();
    app.writer.send(program.clone(), edit(&app, 1, "now")).await.unwrap();

    // Horloge figée : le fil d'écriture refuse la tranche, rien ne part.
    app.clock.set(Some(lingot_store::value::now_micros() + 365 * DAY));
    assert_eq!(lingot_web::retention::pass(&app).await, 0);
    let hi = program.schema.table("history(notes)").unwrap();
    let w = app
        .writer
        .send(
            program.clone(),
            Write::HistoryPurge {
                table: hi,
                budget: 1_000,
            },
        )
        .await
        .unwrap();
    assert!(w.skipped && w.purged.is_none());
    assert_eq!(b.entries(), 2_511);

    // Horloge réelle : un passage retire tout ce qui a plus de 30 jours.
    app.clock.set(None);
    assert_eq!(lingot_web::retention::pass(&app).await, 2_510);
    assert_eq!(b.entries(), 1);
    assert_eq!(lingot_web::retention::pass(&app).await, 0);

    // Une table sans rétention : la tranche ne fait rien.
    let notes = program.schema.table("notes").unwrap();
    let w = app
        .writer
        .send(
            program.clone(),
            Write::HistoryPurge {
                table: notes,
                budget: 1_000,
            },
        )
        .await
        .unwrap();
    assert!(w.skipped);
    app.writer.stop().await;
}

// ---- Mesure ----

/// Écritures concurrentes (`writers` tâches, une modification à la fois
/// chacune) pendant `run` ; rend (écritures, latence p50, p99, max).
async fn load(app: Arc<App>, writers: usize, stop: Arc<AtomicBool>) -> (usize, Duration, Duration, Duration) {
    let mut set = tokio::task::JoinSet::new();
    for k in 0..writers {
        let (app, stop) = (app.clone(), stop.clone());
        set.spawn(async move {
            let mut lat = Vec::new();
            let mut i = 0u64;
            while !stop.load(Ordering::Relaxed) {
                let id = (k as u64 * 97 + i * 31) % 1_000 + 1;
                let program = app.live().program.clone();
                let began = Instant::now();
                app.writer
                    .send(program, edit(&app, id, &format!("w{k}-{i}")))
                    .await
                    .unwrap();
                lat.push(began.elapsed());
                i += 1;
            }
            lat
        });
    }
    let mut all: Vec<Duration> = Vec::new();
    while let Some(l) = set.join_next().await {
        all.extend(l.unwrap());
    }
    all.sort_unstable();
    let q = |f: f64| all[((all.len() as f64 * f) as usize).min(all.len() - 1)];
    (all.len(), q(0.5), q(0.99), *all.last().unwrap())
}

/// Un million d'entrées de plus de 30 jours (1 000 lignes, un index
/// `(row_id, id desc)`), puis, en régime établi, 32 écrivains concurrents :
/// 5 s sans purge (après 2 s de chauffe), puis pendant la purge entière.
/// Base neuve à chaque essai ; les tailles de tranche (`LINGOT_SLICES`,
/// `rows::PURGE_SLICE` par défaut) alternent d'un essai au suivant, le
/// disque ralentissant en chauffant ; puis la purge seule pour chaque
/// taille. Lancer en `--release` avec `--ignored --nocapture` ; le résultat
/// est relevé dans `docs/08`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn measure_purge_of_a_million_entries_under_concurrent_writes() {
    const WRITERS: usize = 32;
    let sizes: Vec<usize> = std::env::var("LINGOT_SLICES")
        .ok()
        .map(|v| v.split(',').map(|x| x.parse().unwrap()).collect())
        .unwrap_or_else(|| vec![lingot_store::rows::PURGE_SLICE]);
    let rounds: usize = std::env::var("LINGOT_ROUNDS").ok().map_or(2, |v| v.parse().unwrap());
    let mut plan: Vec<(usize, bool)> = Vec::new();
    for _ in 0..rounds {
        plan.extend(sizes.iter().map(|s| (*s, false)));
    }
    plan.extend(sizes.iter().map(|s| (*s, true)));
    for (trial, (slice, alone)) in plan.into_iter().enumerate() {
        let b = base(&format!("measure-{trial}"));
        let seeded = Instant::now();
        b.seed(1_000, 999_000);
        let size = std::fs::metadata(b.dir.join("db.redb")).unwrap().len();
        println!(
            "trial {trial} (slice {slice}): seeded {} entries in {:.1} s, data file {} MB",
            b.entries(),
            seeded.elapsed().as_secs_f64(),
            size >> 20
        );
        let app = App::new(b.store.clone(), b.p.clone(), None, false).unwrap();
        if alone {
            let began = Instant::now();
            let removed = lingot_web::retention::pass_by(&app, slice).await;
            let took = began.elapsed();
            println!(
                "trial {trial} (slice {slice}): purge alone: {removed} entries in {:.2} s ({:.0} entries/s)",
                took.as_secs_f64(),
                removed as f64 / took.as_secs_f64()
            );
        } else {
            // Régime établi : 2 s de chauffe, puis 5 s mesurées sans purge.
            for (label, secs) in [("warm-up", 2u64), ("no purge", 5)] {
                let stop = Arc::new(AtomicBool::new(false));
                let h = tokio::spawn(load(app.clone(), WRITERS, stop.clone()));
                tokio::time::sleep(Duration::from_secs(secs)).await;
                stop.store(true, Ordering::Relaxed);
                let (n, p50, p99, max) = h.await.unwrap();
                if label != "warm-up" {
                    println!(
                        "trial {trial} (slice {slice}): {label}: {:.0} writes/s, latency p50 {:.2} ms, p99 {:.2} ms, max {:.2} ms",
                        n as f64 / secs as f64,
                        p50.as_secs_f64() * 1e3,
                        p99.as_secs_f64() * 1e3,
                        max.as_secs_f64() * 1e3
                    );
                }
            }
            let stop = Arc::new(AtomicBool::new(false));
            let h = tokio::spawn(load(app.clone(), WRITERS, stop.clone()));
            let began = Instant::now();
            let removed = lingot_web::retention::pass_by(&app, slice).await;
            let took = began.elapsed();
            stop.store(true, Ordering::Relaxed);
            let (n, p50, p99, max) = h.await.unwrap();
            println!(
                "trial {trial} (slice {slice}): during purge: {removed} entries in {:.2} s ({:.0} entries/s); {:.0} writes/s, latency p50 {:.2} ms, p99 {:.2} ms, max {:.2} ms",
                took.as_secs_f64(),
                removed as f64 / took.as_secs_f64(),
                n as f64 / took.as_secs_f64(),
                p50.as_secs_f64() * 1e3,
                p99.as_secs_f64() * 1e3,
                max.as_secs_f64() * 1e3
            );
        }
        app.writer.stop().await;
    }
}

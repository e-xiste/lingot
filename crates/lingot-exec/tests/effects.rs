//! La file des appels sortants, sur une vraie base : inscription par
//! `perform` dans la transaction de l'action, échéancier, compteurs, purge.

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::jobs::{self, Job, KEEP_MICROS, PURGE_MAX, State, Stored};
use lingot_exec::{ExecError, run_action};
use lingot_store::schema::{TREE_JOBS, TREE_JOBS_DUE};
use lingot_store::{Reader, Store};
use std::ops::Bound;

const TOML: &str = "name = \"q\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/q.redb\"\n";

const SOURCE: &str = "
enum channel ('mail', 'sms');
table sent (id id primary key, who text not null);
effect notify(who text, kind channel, n int, day date, note text = null) as
  post \"https://example.com/notify\" json (who => :who, kind => :kind, n => :n, day => :day, note => :note);
action send(who text, n int) as begin
  insert into sent (who) values (:who);
  perform notify(who => :who, kind => 'sms', n => :n * 2, day => today());
  perform notify(who => 'copy of ' || :who, kind => 'mail', n => 0, day => today(), note => 'cc');
  check :n < 10 else 'too_big';
end;
policy send: public;
";

struct Base {
    p: Program,
    store: Store,
}

fn base(name: &str) -> Base {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let dir = std::env::temp_dir().join(format!("lingot-exec-effects-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("db.redb"), &p.schema.trees, 16 << 20).unwrap();
    Base { p, store }
}

fn now() -> i64 {
    lingot_store::value::parse_timestamp("2026-12-04T12:00:00Z").unwrap()
}

fn rows(b: &Base, tree: usize) -> usize {
    let mut n = 0;
    b.store
        .read()
        .unwrap()
        .scan(tree, Bound::Unbounded, Bound::Unbounded, &mut |_, _| {
            n += 1;
            Ok(true)
        })
        .unwrap();
    n
}

fn send(b: &Base, who: &str, n: i64) -> Result<Vec<Value>, ExecError> {
    let a = &b.p.actions[b.p.action("send").unwrap()];
    b.store.write(true, |w| {
        run_action(&b.p.schema, w, a, vec![Value::text(who), Value::Int(n)], None, now())
    })
}

#[test]
fn perform_enqueues_inside_the_action_transaction() {
    let b = base("enqueue");
    send(&b, "ann", 3).unwrap();
    let r = b.store.read().unwrap();
    assert_eq!(jobs::counts(&r).unwrap(), [2, 0, 0]);
    let first = jobs::load(&r, 1).unwrap().unwrap();
    assert_eq!(
        first,
        Job {
            id: 1,
            effect: "notify".into(),
            params: vec![
                Stored::Text("ann".into()),
                Stored::Enum("sms".into()),
                Stored::Int(6),
                Stored::Date(lingot_store::value::day_of(now())),
                Stored::Null,
            ],
            names: ["who", "kind", "n", "day", "note"].map(String::from).to_vec(),
            attempts: 0,
            next_at: now(),
            state: State::Pending,
            last_status: 0,
            created_at: now(),
            finished_at: 0,
            // L'action s'exécute ici sans compte.
            user: None,
        }
    );
    let second = jobs::load(&r, 2).unwrap().unwrap();
    assert_eq!(second.params[0], Stored::Text("copy of ann".into()));
    assert_eq!(second.params[4], Stored::Text("cc".into()));
    // Les paramètres se relisent contre la déclaration de l'effet.
    let enums = b.p.schema.enum_values();
    let vals = first.values(&b.p.effects[0].params, &enums).unwrap();
    assert_eq!(vals[1], Value::Enum(1));
    // Dus tout de suite, dans l'ordre d'inscription.
    let (due, later) = jobs::due(&r, now(), 10, &|_| false).unwrap();
    assert_eq!(due, [(1, now()), (2, now())]);
    assert_eq!(later, None);
}

#[test]
fn a_failed_action_leaves_no_job_behind() {
    let b = base("rollback");
    // Le `check` échoue après les deux `perform`.
    assert_eq!(send(&b, "ann", 10), Err(ExecError::Failed("too_big".into())));
    assert_eq!(rows(&b, TREE_JOBS), 0);
    assert_eq!(rows(&b, TREE_JOBS_DUE), 0);
    assert_eq!(jobs::counts(&b.store.read().unwrap()).unwrap(), [0, 0, 0]);
    // Dans un lot, l'action défaite ne retire que ses propres travaux.
    let a = &b.p.actions[b.p.action("send").unwrap()];
    b.store
        .write(true, |w| -> Result<(), ExecError> {
            run_action(&b.p.schema, w, a, vec![Value::text("ok"), Value::Int(1)], None, now())?;
            let failed = run_action(&b.p.schema, w, a, vec![Value::text("no"), Value::Int(99)], None, now());
            assert!(failed.is_err());
            Ok(())
        })
        .unwrap();
    let r = b.store.read().unwrap();
    assert_eq!(jobs::counts(&r).unwrap(), [2, 0, 0]);
    let recent = jobs::recent(&r, 100).unwrap();
    // Le plus récent d'abord ; les identifiants repartent d'où l'échec les a rendus.
    assert_eq!(recent.iter().map(|j| j.id).collect::<Vec<_>>(), [2, 1]);
    assert!(recent.iter().all(|j| j.params[0] != Stored::Text("no".into())));
}

#[test]
fn the_schedule_and_the_counters_follow_every_change() {
    let b = base("due");
    for i in 0..5 {
        send(&b, &format!("u{i}"), 1).unwrap();
    }
    // Dix travaux, tous dus à `now`.
    let t = now();
    let step = |f: &dyn Fn(&lingot_store::WriteTx)| {
        b.store
            .write(true, |w| -> Result<(), ExecError> {
                f(w);
                Ok(())
            })
            .unwrap()
    };
    step(&|w| {
        // 1 : repoussé de dix secondes ; 2 : livré ; 3 : échoué.
        let old = jobs::load(w, 1).unwrap().unwrap();
        let mut new = old.clone();
        new.attempts = 1;
        new.last_status = 503;
        new.next_at = t + 10_000_000;
        jobs::save(w, Some(&old), &new).unwrap();
        for (id, state) in [(2, State::Done), (3, State::Failed)] {
            let old = jobs::load(w, id).unwrap().unwrap();
            let mut new = old.clone();
            new.state = state;
            new.finished_at = t;
            jobs::save(w, Some(&old), &new).unwrap();
        }
    });
    let r = b.store.read().unwrap();
    assert_eq!(jobs::counts(&r).unwrap(), [8, 1, 1]);
    assert_eq!(rows(&b, TREE_JOBS_DUE), 8);
    let (due, later) = jobs::due(&r, t, 100, &|_| false).unwrap();
    assert_eq!(due.iter().map(|d| d.0).collect::<Vec<_>>(), [4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(later, Some(t + 10_000_000));
    // La limite, et les appels en cours écartés.
    let (due, _) = jobs::due(&r, t, 3, &|id| id == 4 || id == 6).unwrap();
    assert_eq!(due.iter().map(|d| d.0).collect::<Vec<_>>(), [5, 7, 8]);
    // Dix secondes plus tard, le travail repoussé est dû, après les autres.
    let (due, later) = jobs::due(&r, t + 10_000_000, 100, &|_| false).unwrap();
    assert_eq!(due.last(), Some(&(1, t + 10_000_000)));
    assert_eq!((due.len(), later), (8, None));
    // Avant `now`, rien.
    let (due, later) = jobs::due(&r, t - 1, 100, &|_| false).unwrap();
    assert_eq!((due.len(), later), (0, Some(t)));
    drop(r);
    // Une entrée orpheline de l'échéancier se retire.
    step(&|w| jobs::forget(w, 4, t).unwrap());
    assert_eq!(rows(&b, TREE_JOBS_DUE), 7);
}

#[test]
fn finished_jobs_are_purged_after_seven_days() {
    let b = base("purge");
    let t = now();
    for i in 0..3 {
        send(&b, &format!("u{i}"), 1).unwrap();
    }
    // 1 et 2 : livré et échoué à `t` ; 3 à 6 restent en attente.
    b.store
        .write(true, |w| -> Result<(), ExecError> {
            for (id, state) in [(1, State::Done), (2, State::Failed)] {
                let old = jobs::load(w, id)?.unwrap();
                let mut new = old.clone();
                new.state = state;
                new.finished_at = t;
                jobs::save(w, Some(&old), &new)?;
            }
            Ok(())
        })
        .unwrap();
    let purge = |at: i64| {
        b.store
            .write(true, |w| -> Result<usize, ExecError> { Ok(jobs::purge(w, at)?) })
            .unwrap()
    };
    // Une microseconde avant sept jours : rien ne part.
    assert_eq!(purge(t + KEEP_MICROS - 1), 0);
    assert_eq!(rows(&b, TREE_JOBS), 6);
    // À sept jours : les deux terminés partent, les travaux en attente restent.
    assert_eq!(purge(t + KEEP_MICROS), 2);
    assert_eq!(rows(&b, TREE_JOBS), 4);
    let r = b.store.read().unwrap();
    assert_eq!(jobs::counts(&r).unwrap(), [4, 0, 0]);
    assert!(jobs::load(&r, 1).unwrap().is_none());
    assert!(jobs::load(&r, 3).unwrap().is_some());
    drop(r);
    assert_eq!(purge(t + 10 * KEEP_MICROS), 0);
    // Un passage ne supprime pas plus de `PURGE_MAX` travaux.
    b.store
        .write(true, |w| -> Result<(), ExecError> {
            for _ in 0..PURGE_MAX + 5 {
                let id = jobs::enqueue(w, "notify", Vec::new(), t)?;
                let old = jobs::load(w, id)?.unwrap();
                let mut new = old.clone();
                new.state = State::Done;
                new.finished_at = t;
                jobs::save(w, Some(&old), &new)?;
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(purge(t + KEEP_MICROS), PURGE_MAX);
    assert_eq!(purge(t + KEEP_MICROS), 5);
    assert_eq!(jobs::counts(&b.store.read().unwrap()).unwrap(), [4, 0, 0]);
}

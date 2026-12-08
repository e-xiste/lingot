//! Rétention d'un historique (8 décembre 2026), sans serveur :
//! `with history keep <n> days`. La purge (`rows::purge_history`) retire
//! les entrées plus vieilles que la rétention, lignes supprimées comprises,
//! avec leurs clés d'index, par tranches bornées qui n'enlèvent jamais une
//! entrée plus récente ; l'export et l'import la traversent à l'identique ;
//! `lingot migrate` enregistre une rétention ajoutée, changée ou retirée.

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::{ExecError, run_action_operator, run_view_operator};
use lingot_store::migrate::{Mode, sync};
use lingot_store::rows::{Purge, purge_history};
use lingot_store::{Reader, Store};
use std::ops::Bound;
use std::path::{Path, PathBuf};

const TOML: &str = "name = \"keep\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/k.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const DAY: i64 = 86_400_000_000;

fn program(with: &str) -> Program {
    let src = format!(
        "table notes (id id primary key, title text not null) {with};
action add(v text) as begin insert into notes (title) values (:v); end;
policy add: operator;
action edit(id id, v text) as begin update notes set title = :v where id = :id; end;
policy edit: operator;
action wipe(id id) as begin delete from notes where id = :id; end;
policy wipe: operator;
{}
page \"/login\" () render \"login.html\";
",
        if with.contains("history") {
            "view hist(id id) as select h.kind, h.title from history(notes) h where h.row_id = :id order by h.id desc page 100;
policy hist: operator;"
        } else {
            ""
        }
    );
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), src)],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{with}\n{:#?}", res.errors);
    res.program.unwrap()
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lingot-exec-keep-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn open(path: &Path, p: &Program, mode: Mode) -> Result<(Store, Vec<String>), String> {
    let store = Store::open(path, &p.schema.trees, 16 << 20).unwrap();
    let out = sync(&store, &p.schema, &p.migrations, mode).map_err(|r| format!("{} | {}", r.message, r.fix))?;
    Ok((store, out.plan))
}

fn t(s: &str) -> Value {
    Value::text(s)
}

/// L'action `name` à l'instant `at` (horloge de la source).
fn run(store: &Store, p: &Program, name: &str, params: Vec<Value>, at: i64) {
    let a = &p.actions[p.action(name).unwrap()];
    store
        .write(true, |w| run_action_operator(&p.schema, w, a, params, at, at))
        .unwrap();
}

/// Les entrées d'une ligne, de la plus récente : (sorte, titre).
fn hist(store: &Store, p: &Program, id: u64) -> Vec<(String, String)> {
    let v = &p.views[p.view("hist").unwrap()];
    let r = store.read().unwrap();
    run_view_operator(&p.schema, &r, v, &[Value::Id(id)], None, 0)
        .unwrap()
        .rows
        .into_iter()
        .map(|row| match (&row[0], &row[1]) {
            (Value::Text(k), Value::Text(v)) => (k.to_string(), v.to_string()),
            x => panic!("{x:?}"),
        })
        .collect()
}

fn h(kind: &str, title: &str) -> (String, String) {
    (kind.into(), title.into())
}

/// Nombre de clés d'un arbre.
fn count(store: &Store, tree: usize) -> usize {
    let r = store.read().unwrap();
    let mut n = 0;
    r.scan(tree, Bound::Unbounded, Bound::Unbounded, &mut |_, _| {
        n += 1;
        Ok(true)
    })
    .unwrap();
    n
}

/// (entrées de l'historique, clés de chacun de ses index).
fn sizes(store: &Store, p: &Program) -> (usize, Vec<usize>) {
    let h = &p.schema.tables[p.schema.table("history(notes)").unwrap()];
    (
        count(store, h.tree),
        h.indexes.iter().map(|i| count(store, i.tree)).collect(),
    )
}

fn purge(store: &Store, p: &Program, cutoff: i64, budget: usize) -> Purge {
    let hi = p.schema.table("history(notes)").unwrap();
    store
        .write(true, |w| purge_history(w, &p.schema, hi, cutoff, budget))
        .unwrap()
}

/// Les instants de `ids` dans l'historique, dans l'ordre des entrées.
fn instants(store: &Store, p: &Program) -> Vec<(u64, i64)> {
    let h = &p.schema.tables[p.schema.table("history(notes)").unwrap()];
    let r = store.read().unwrap();
    let mut out = Vec::new();
    r.scan(h.tree, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        let id = u64::from_be_bytes(k.try_into().unwrap());
        match h.layout.decode(v, id)[2] {
            Value::Ts(at) => out.push((id, at)),
            ref x => panic!("{x:?}"),
        }
        Ok(true)
    })
    .unwrap();
    out
}

/// Une base de six entrées anciennes et quatre récentes autour de `now` :
/// les notes 1 et 3 vivent, la note 2 est supprimée il y a longtemps, la
/// note 4 est créée puis supprimée récemment.
fn seed(store: &Store, p: &Program, now: i64) {
    let old = now - 100 * DAY;
    run(store, p, "add", vec![t("a")], old);
    run(store, p, "add", vec![t("b")], old);
    run(store, p, "add", vec![t("c")], old);
    run(store, p, "edit", vec![Value::Id(1), t("a2")], old + DAY);
    run(store, p, "edit", vec![Value::Id(3), t("c2")], old + DAY);
    run(store, p, "wipe", vec![Value::Id(2)], old + 2 * DAY);
    run(store, p, "edit", vec![Value::Id(1), t("a3")], now - 10 * DAY);
    run(store, p, "edit", vec![Value::Id(3), t("c3")], now - 10 * DAY);
    run(store, p, "add", vec![t("d")], now - 5 * DAY);
    run(store, p, "wipe", vec![Value::Id(4)], now - DAY);
}

#[test]
fn old_entries_go_recent_ones_stay_deleted_rows_too() {
    let d = dir("effective");
    let p = program("with history keep 30 days");
    let (store, _) = open(&d.join("db.redb"), &p, Mode::Apply).unwrap();
    let now = 1_900_000_000_000_000;
    seed(&store, &p, now);
    assert_eq!(sizes(&store, &p), (10, vec![10]), "one index: (row_id, id desc)");
    assert_eq!(hist(&store, &p, 2), vec![h("delete", "b"), h("insert", "b")]);

    let done = purge(&store, &p, now - 30 * DAY, 1_000);
    assert_eq!(done, Purge { removed: 6, done: true });
    // Les clés d'index partent avec leurs entrées.
    assert_eq!(sizes(&store, &p), (4, vec![4]));
    assert_eq!(hist(&store, &p, 1), vec![h("update", "a3")]);
    assert_eq!(hist(&store, &p, 3), vec![h("update", "c3")]);
    // La ligne supprimée il y a longtemps : plus rien.
    assert!(hist(&store, &p, 2).is_empty());
    // Supprimée récemment : toute son histoire reste.
    assert_eq!(hist(&store, &p, 4), vec![h("delete", "d"), h("insert", "d")]);

    // Un second passage n'a rien à retirer.
    assert_eq!(
        purge(&store, &p, now - 30 * DAY, 1_000),
        Purge { removed: 0, done: true }
    );
    // La ligne écrite ensuite a son entrée, sous un nouvel `id`.
    run(&store, &p, "edit", vec![Value::Id(1), t("a4")], now);
    assert_eq!(hist(&store, &p, 1), vec![h("update", "a4"), h("update", "a3")]);
    assert_eq!(instants(&store, &p).last().unwrap().0, 11);
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn slices_are_bounded_and_never_remove_a_recent_entry() {
    let d = dir("slices");
    let p = program("with history keep 7 days");
    let (store, _) = open(&d.join("db.redb"), &p, Mode::Apply).unwrap();
    let now = 1_900_000_000_000_000;
    let cutoff = now - 7 * DAY;
    let add = &p.actions[p.action("add").unwrap()];
    let edit = &p.actions[p.action("edit").unwrap()];
    store
        .write(true, |w| {
            // 1 000 entrées anciennes, une seconde d'écart chacune, qui
            // finissent une seconde avant la limite.
            for i in 0..1_000i64 {
                let at = cutoff - (1_000 - i) * 1_000_000;
                if i < 10 {
                    run_action_operator(&p.schema, w, add, vec![t(&format!("n{i}"))], at, at)?;
                } else {
                    let id = (i % 10 + 1) as u64;
                    run_action_operator(&p.schema, w, edit, vec![Value::Id(id), t(&format!("v{i}"))], at, at)?;
                }
            }
            // Une entrée pile à la limite : gardée (seul ce qui la précède part).
            run_action_operator(&p.schema, w, edit, vec![Value::Id(1), t("edge")], cutoff, cutoff)?;
            // 49 récentes.
            for i in 0..49i64 {
                let at = now - i * 1_000_000;
                run_action_operator(&p.schema, w, edit, vec![Value::Id(2), t(&format!("r{i}"))], at, at)?;
            }
            // L'horloge a reculé : une entrée ancienne après des récentes.
            // Elle reste jusqu'à ce que celles qui la précèdent partent.
            let back = cutoff - 50 * DAY;
            run_action_operator(&p.schema, w, edit, vec![Value::Id(3), t("back")], back, back)?;
            Ok::<_, ExecError>(())
        })
        .unwrap();
    let before = instants(&store, &p);
    assert_eq!(before.len(), 1_051);

    let mut slices = Vec::new();
    loop {
        let s = purge(&store, &p, cutoff, 64);
        assert!(s.removed <= 64, "{s:?}");
        slices.push(s);
        // Après chaque tranche : ce qui reste est exactement la fin de la
        // liste d'avant, et rien de ce qui part n'atteint la limite.
        let left = instants(&store, &p);
        let gone = before.len() - left.len();
        assert_eq!(left, before[gone..]);
        assert!(before[..gone].iter().all(|(_, at)| *at < cutoff));
        if s.done {
            break;
        }
        assert!(slices.len() < 100, "the purge does not end");
    }
    assert_eq!(slices.iter().map(|s| s.removed).sum::<usize>(), 1_000);
    // 1 000 / 64 : quinze tranches pleines, une de 40, qui finit.
    assert_eq!(slices.len(), 16, "{slices:?}");
    assert!(slices[..15].iter().all(|s| s.removed == 64 && !s.done));
    assert_eq!(
        slices[15],
        Purge {
            removed: 40,
            done: true
        }
    );
    let left = instants(&store, &p);
    assert_eq!(left.len(), 51);
    assert_eq!(left[0].1, cutoff);
    assert_eq!(left.last().unwrap().1, cutoff - 50 * DAY);
    assert_eq!(sizes(&store, &p), (51, vec![51]));
    // La ligne 3 garde l'entrée de l'horloge reculée.
    assert_eq!(hist(&store, &p, 3), vec![h("update", "back")]);
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            (
                e.file_name().to_string_lossy().into_owned(),
                std::fs::read(e.path()).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

#[test]
fn export_and_import_carry_the_history_as_it_is_then_the_purge_agrees() {
    let d = dir("export");
    let p = program("with history keep 30 days");
    let now = lingot_store::value::now_micros();
    let a = d.join("a.redb");
    let (store, _) = open(&a, &p, Mode::Apply).unwrap();
    seed(&store, &p, now);
    store.close().unwrap();
    drop(store);

    // L'export écrit les entrées telles qu'elles sont, anciennes comprises :
    // la rétention vaut pour la base servie, pas pour une copie.
    let out1 = d.join("out1");
    lingot_store::export::export_closed(&a, &p.schema, &out1).unwrap();
    let csv = String::from_utf8(std::fs::read(out1.join("history(notes).csv")).unwrap()).unwrap();
    assert_eq!(csv.lines().count(), 11, "{csv}");

    let b = d.join("b.redb");
    let (store, _) = open(&b, &p, Mode::Refuse).unwrap();
    let hash = |pw: &[String]| pw.to_vec();
    lingot_store::import::import_dir(&store, &p.schema, &out1, &hash).unwrap();
    store.close().unwrap();
    drop(store);
    let out2 = d.join("out2");
    lingot_store::export::export_closed(&b, &p.schema, &out2).unwrap();
    assert_eq!(files(&out1), files(&out2), "export, import, export: the same bytes");

    // La même purge sur l'original et sur la copie laisse les mêmes entrées.
    let mut left = Vec::new();
    for path in [&a, &b] {
        let (store, plan) = open(path, &p, Mode::Refuse).unwrap();
        assert!(plan.is_empty(), "{plan:?}");
        assert_eq!(purge(&store, &p, now - 30 * DAY, 1_000).removed, 6);
        left.push((
            instants(&store, &p),
            (1..=4).map(|i| hist(&store, &p, i)).collect::<Vec<_>>(),
        ));
    }
    assert_eq!(left[0], left[1]);
    assert_eq!(left[0].0.len(), 4);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn migrate_records_a_retention_added_changed_or_removed() {
    let d = dir("migrate");
    let path = d.join("db.redb");
    let now = lingot_store::value::now_micros();

    // v1 : un historique sans rétention, six entrées de plus de 30 jours.
    let p1 = program("with history");
    let (store, _) = open(&path, &p1, Mode::Apply).unwrap();
    seed(&store, &p1, now);
    drop(store);

    // v2 : `keep 30 days`. `serve` refuse et montre le plan ; `migrate`
    // l'enregistre sans rien retirer (le serveur purge par tranches).
    let p2 = program("with history keep 30 days");
    let refused = open(&path, &p2, Mode::Refuse).err().expect("serve refuses");
    let line = "keep history(notes) 30 days (was: no limit); 6 entries are older, removed by the server in slices";
    assert!(refused.contains(line), "{refused}");
    assert!(refused.contains("lingot migrate"), "{refused}");
    let dry = {
        let store = Store::open(&path, &p2.schema.trees, 16 << 20).unwrap();
        sync(&store, &p2.schema, &p2.migrations, Mode::DryRun).unwrap()
    };
    assert_eq!(dry.plan, vec![line.to_string()]);
    let (store, plan) = open(&path, &p2, Mode::Apply).unwrap();
    assert_eq!(plan, vec![line.to_string()]);
    assert_eq!(sizes(&store, &p2).0, 10, "the migration removes nothing");
    let model = lingot_store::migrate::recorded_model(&store).unwrap().unwrap();
    let h = model.tables.iter().find(|t| t.name == "history(notes)").unwrap();
    assert_eq!(h.keep_days, Some(30));
    assert!(model.to_text().contains("table history(notes)\n"));
    assert!(model.to_text().contains("  keep 30 days\n"));
    assert_eq!(
        lingot_store::migrate::Model::parse(&model.to_text()),
        Some(model.clone())
    );
    drop(store);
    // Recorded : `serve` démarre.
    let (store, plan) = open(&path, &p2, Mode::Refuse).unwrap();
    assert!(plan.is_empty());
    drop(store);

    // v3 : la rétention raccourcit.
    let p3 = program("with history keep 2 days");
    let refused = open(&path, &p3, Mode::Refuse).err().expect("serve refuses");
    assert!(
        refused.contains("keep history(notes) 2 days (was: 30 days); 9 entries are older"),
        "{refused}"
    );
    let (store, _) = open(&path, &p3, Mode::Apply).unwrap();
    drop(store);

    // v4 : la rétention est retirée ; l'historique ne perd plus rien.
    let p4 = program("with history");
    let refused = open(&path, &p4, Mode::Refuse).err().expect("serve refuses");
    assert!(
        refused.contains("keep every entry of history(notes) (was: 2 days)"),
        "{refused}"
    );
    let (store, plan) = open(&path, &p4, Mode::Apply).unwrap();
    assert_eq!(
        plan,
        vec!["keep every entry of history(notes) (was: 2 days)".to_string()]
    );
    let model = lingot_store::migrate::recorded_model(&store).unwrap().unwrap();
    assert!(!model.to_text().contains("keep"), "{}", model.to_text());
    assert_eq!(sizes(&store, &p4).0, 10);
    drop(store);

    // v5 : une table qui prend son historique avec une rétention le crée,
    // vide, avec elle.
    let p5 = program("");
    let refused = open(&path, &p5, Mode::Apply).err().expect("history(notes) has entries");
    assert!(refused.contains("migrate drop table history(notes);"), "{refused}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_new_history_with_a_retention_is_created_with_it() {
    let d = dir("create");
    let path = d.join("db.redb");
    let p1 = program("");
    let (store, _) = open(&path, &p1, Mode::Apply).unwrap();
    run(&store, &p1, "add", vec![t("a")], 1_900_000_000_000_000);
    drop(store);
    let p2 = program("with history keep 90 days");
    let (store, plan) = open(&path, &p2, Mode::Apply).unwrap();
    assert_eq!(plan, vec!["create table history(notes)".to_string()]);
    let model = lingot_store::migrate::recorded_model(&store).unwrap().unwrap();
    assert!(model.to_text().contains("  keep 90 days\n"));
    drop(store);
    let (_, plan) = open(&path, &p2, Mode::Refuse).unwrap();
    assert!(plan.is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

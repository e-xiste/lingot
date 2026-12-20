//! Index comptés (issue #29, 20 décembre 2026) : un agrégat sur la dernière
//! table d'une vue lit une entrée par valeur distincte de ses colonnes, qui
//! pèse son nombre de lignes. Chaque vue est comparée, après une suite
//! d'écritures tirée au hasard (insertions, changements d'état, d'échéance,
//! de liste, suppressions, cascades, `set null`, actions refusées), à un
//! calcul fait à la main sur un modèle tenu à côté. L'index suit aussi
//! l'import et la migration.

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_store::Store;
use std::collections::BTreeMap;

const TOML: &str = "name = \"cnt\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/f.redb\"\n[operator]\ntoken_env = \"OPERATOR_TOKEN\"\nheader = \"X-Operator-Token\"\n";

const TABLES: &str = "
enum prio ('low', 'normal', 'high');
table lists (id id primary key, name text not null);
table shelves (id id primary key, name text not null);
table tasks (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  shelf_id id references shelves(id) on delete set null,
  title text not null,
  done bool not null default false,
  due date,
  prio prio not null default 'normal',
  points int
);
page \"/login\" () render \"login.html\";

action add_list(name text) as begin
  let l = insert into lists (name) values (:name) returning id;
  return :l as id;
end;
policy add_list: operator;

action add_shelf(name text) as begin
  let s = insert into shelves (name) values (:name) returning id;
  return :s as id;
end;
policy add_shelf: operator;

action add_task(list_id id, shelf_id id = null, done bool, due date = null, prio prio, points int = null) as begin
  let t = insert into tasks (list_id, shelf_id, title, done, due, prio, points)
    values (:list_id, :shelf_id, 'tâche', :done, :due, :prio, :points) returning id;
  return :t as id;
end;
policy add_task: operator;

action set_task(id id, list_id id, done bool, due date = null, prio prio, points int = null) as begin
  update tasks set list_id = :list_id, done = :done, due = :due, prio = :prio, points = :points where id = :id;
end;
policy set_task: operator;

action retitle(id id, title text) as begin
  update tasks set title = :title where id = :id;
end;
policy retitle: operator;

-- Insère puis refuse : rien ne doit rester, ni la ligne ni son compte.
action add_then_refuse(list_id id) as begin
  insert into tasks (list_id, title, done, prio) values (:list_id, 'refusée', false, 'high');
  check false else 'refused';
end;
policy add_then_refuse: operator;

action drop_task(id id) as begin
  delete from tasks where id = :id;
end;
policy drop_task: operator;

action drop_list(id id) as begin
  delete from lists where id = :id;
end;
policy drop_list: operator;

action drop_shelf(id id) as begin
  delete from shelves where id = :id;
end;
policy drop_shelf: operator;
";

const VIEWS: &str = "
-- Le tableau de bord de la Todo : chaque liste, ses compteurs, liste vide
-- comprise (`left join`).
view dashboard(today date) as
  select l.id,
         count(t.id) filter (where t.done = false) as open_count,
         count(t.id) filter (where t.done = false and t.due < :today) as late_count,
         count(t.id) filter (where t.done = true) as done_count
  from lists l
  left join tasks t on t.list_id = l.id
  group by l.id
  order by l.id
  limit 1000;
policy dashboard: operator;

-- Somme, plus petit, plus grand, `count(*)`, `count` d'une colonne nulle.
view points(list_id id) returns one as
  select count(*) as n, sum(t.points) as total, min(t.points) as low, max(t.points) as high,
         count(t.points) as with_points, min(t.due) as first_due
  from tasks t
  where t.list_id = :list_id;
policy points: operator;

-- Groupe sur une colonne de la table comptée ; intervalle sur l'échéance.
view by_prio(list_id id, from date, to date) as
  select t.prio, count(*) as n
  from tasks t
  where t.list_id = :list_id and t.due >= :from and t.due < :to
  group by t.prio
  order by t.prio
  limit 10;
policy by_prio: operator;

-- Égalités sur deux colonnes : leur ordre dans la clé est celui de l'index.
view in_state(done bool, prio prio) returns one as
  select count(*) as n from tasks t where t.prio = :prio and t.done = :done;
policy in_state: operator;

-- Agrégat par ligne dans la projection : chaque liste, ses tâches ouvertes.
view open_per_list() as
  select l.id,
         (select count(*) from tasks t where t.list_id = l.id and t.done = false) as open,
         (select coalesce(sum(t.points), 0) from tasks t where t.list_id = l.id) as points
  from lists l
  order by l.id
  limit 1000;
policy open_per_list: operator;

-- L'`id` lu hors d'un `count` : pas d'index compté.
view newest(list_id id) returns one as
  select max(t.id) as id from tasks t where t.list_id = :list_id;
policy newest: operator;

-- Une colonne `text` : pas d'index compté.
view titled(list_id id) returns one as
  select count(t.title) as n from tasks t where t.list_id = :list_id;
policy titled: operator;
";

const NOW: i64 = 1_800_000_000_000_000;
const TODAY: i32 = 20_800;

fn program(views: bool) -> Program {
    let src = if views {
        format!("{TABLES}{VIEWS}")
    } else {
        TABLES.to_string()
    };
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), src)],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

fn tmp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-exec-counted-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[derive(Clone, Debug)]
struct Task {
    list: u64,
    shelf: Option<u64>,
    done: bool,
    due: Option<i32>,
    prio: u8,
    points: Option<i64>,
}

#[derive(Default)]
struct Model {
    lists: Vec<u64>,
    shelves: Vec<u64>,
    tasks: BTreeMap<u64, Task>,
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn act(p: &Program, store: &Store, name: &str, params: Vec<Value>) -> Result<Vec<Value>, lingot_exec::ExecError> {
    let a = &p.actions[p.action(name).unwrap()];
    store.write(true, |w| {
        lingot_exec::run_action_operator(&p.schema, w, a, params, NOW, NOW)
    })
}

fn new_id(out: Vec<Value>) -> u64 {
    match out.first() {
        Some(Value::Id(id)) => *id,
        other => panic!("{other:?}"),
    }
}

fn opt_date(d: Option<i32>) -> Value {
    d.map_or(Value::Null, Value::Date)
}
fn opt_int(n: Option<i64>) -> Value {
    n.map_or(Value::Null, Value::Int)
}

/// Une écriture tirée au hasard, appliquée à la base et au modèle.
fn step(p: &Program, store: &Store, m: &mut Model, rng: &mut Rng) {
    let due = |rng: &mut Rng| (rng.below(4) != 0).then(|| TODAY - 20 + rng.below(40) as i32);
    let points = |rng: &mut Rng| (rng.below(3) != 0).then(|| rng.below(200) as i64 - 50);
    let pick = |rng: &mut Rng, v: &[u64]| v[rng.below(v.len() as u64) as usize];
    match rng.below(100) {
        0..=2 => {
            let id = new_id(act(p, store, "add_list", vec![Value::text("l")]).unwrap());
            m.lists.push(id);
        }
        3..=4 => {
            let id = new_id(act(p, store, "add_shelf", vec![Value::text("s")]).unwrap());
            m.shelves.push(id);
        }
        5..=54 if !m.lists.is_empty() => {
            let list = pick(rng, &m.lists);
            let shelf = (!m.shelves.is_empty() && rng.below(2) == 0).then(|| pick(rng, &m.shelves));
            let t = Task {
                list,
                shelf,
                done: rng.below(3) == 0,
                due: due(rng),
                prio: rng.below(3) as u8,
                points: points(rng),
            };
            let id = new_id(
                act(
                    p,
                    store,
                    "add_task",
                    vec![
                        Value::Id(list),
                        shelf.map_or(Value::Null, Value::Id),
                        Value::Bool(t.done),
                        opt_date(t.due),
                        Value::Enum(t.prio),
                        opt_int(t.points),
                    ],
                )
                .unwrap(),
            );
            m.tasks.insert(id, t);
        }
        55..=74 if !m.tasks.is_empty() => {
            let ids: Vec<u64> = m.tasks.keys().copied().collect();
            let id = pick(rng, &ids);
            let mut t = m.tasks[&id].clone();
            match rng.below(4) {
                0 => t.done = !t.done,
                1 => t.due = due(rng),
                2 => t.list = pick(rng, &m.lists),
                _ => {
                    t.prio = rng.below(3) as u8;
                    t.points = points(rng);
                }
            }
            act(
                p,
                store,
                "set_task",
                vec![
                    Value::Id(id),
                    Value::Id(t.list),
                    Value::Bool(t.done),
                    opt_date(t.due),
                    Value::Enum(t.prio),
                    opt_int(t.points),
                ],
            )
            .unwrap();
            m.tasks.insert(id, t);
        }
        75..=79 if !m.tasks.is_empty() => {
            // Une colonne hors de tout index compté : rien ne change.
            let ids: Vec<u64> = m.tasks.keys().copied().collect();
            act(
                p,
                store,
                "retitle",
                vec![Value::Id(pick(rng, &ids)), Value::text("autre")],
            )
            .unwrap();
        }
        80..=84 if !m.lists.is_empty() => {
            let err = act(p, store, "add_then_refuse", vec![Value::Id(pick(rng, &m.lists))]).unwrap_err();
            assert_eq!(err, lingot_exec::ExecError::Failed("refused".into()));
        }
        85..=94 if !m.tasks.is_empty() => {
            let ids: Vec<u64> = m.tasks.keys().copied().collect();
            let id = pick(rng, &ids);
            act(p, store, "drop_task", vec![Value::Id(id)]).unwrap();
            m.tasks.remove(&id);
        }
        95 if m.lists.len() > 2 => {
            let list = pick(rng, &m.lists);
            act(p, store, "drop_list", vec![Value::Id(list)]).unwrap();
            m.lists.retain(|l| *l != list);
            m.tasks.retain(|_, t| t.list != list);
        }
        98..=99 if !m.shelves.is_empty() => {
            let shelf = pick(rng, &m.shelves);
            act(p, store, "drop_shelf", vec![Value::Id(shelf)]).unwrap();
            m.shelves.retain(|s| *s != shelf);
            for t in m.tasks.values_mut().filter(|t| t.shelf == Some(shelf)) {
                t.shelf = None;
            }
        }
        _ => {}
    }
}

fn view(p: &Program, store: &Store, name: &str, params: &[Value]) -> Vec<Vec<Value>> {
    let r = store.read().unwrap();
    let v = &p.views[p.view(name).unwrap()];
    lingot_exec::run_view_operator(&p.schema, &r, v, params, None, NOW)
        .unwrap()
        .rows
}

/// Chaque vue contre le modèle.
fn compare(p: &Program, store: &Store, m: &Model, rng: &mut Rng) {
    let mut lists = m.lists.clone();
    lists.sort_unstable();
    let today = TODAY - 5 + rng.below(10) as i32;
    let want: Vec<Vec<Value>> = lists
        .iter()
        .map(|&l| {
            let of = || m.tasks.values().filter(move |t| t.list == l);
            let n = |f: &dyn Fn(&Task) -> bool| Value::Int(of().filter(|t| f(t)).count() as i64);
            vec![
                Value::Id(l),
                n(&|t| !t.done),
                n(&|t| !t.done && t.due.is_some_and(|d| d < today)),
                n(&|t| t.done),
            ]
        })
        .collect();
    assert_eq!(view(p, store, "dashboard", &[Value::Date(today)]), want);
    let want: Vec<Vec<Value>> = lists
        .iter()
        .map(|&l| {
            let of = || m.tasks.values().filter(move |t| t.list == l);
            vec![
                Value::Id(l),
                Value::Int(of().filter(|t| !t.done).count() as i64),
                Value::Int(of().filter_map(|t| t.points).sum()),
            ]
        })
        .collect();
    assert_eq!(view(p, store, "open_per_list", &[]), want);
    for &l in lists.iter().take(6) {
        let of: Vec<&Task> = m.tasks.values().filter(|t| t.list == l).collect();
        let pts: Vec<i64> = of.iter().filter_map(|t| t.points).collect();
        let want = vec![
            Value::Int(of.len() as i64),
            if pts.is_empty() {
                Value::Null
            } else {
                Value::Int(pts.iter().sum())
            },
            opt_int(pts.iter().min().copied()),
            opt_int(pts.iter().max().copied()),
            Value::Int(pts.len() as i64),
            opt_date(of.iter().filter_map(|t| t.due).min()),
        ];
        assert_eq!(view(p, store, "points", &[Value::Id(l)]), [want], "points of {l}");
        let (from, to) = (TODAY - 25 + rng.below(30) as i32, TODAY - 10 + rng.below(40) as i32);
        let mut by: BTreeMap<u8, i64> = BTreeMap::new();
        for t in of.iter().filter(|t| t.due.is_some_and(|d| d >= from && d < to)) {
            *by.entry(t.prio).or_default() += 1;
        }
        let want: Vec<Vec<Value>> = by.iter().map(|(k, n)| vec![Value::Enum(*k), Value::Int(*n)]).collect();
        assert_eq!(
            view(p, store, "by_prio", &[Value::Id(l), Value::Date(from), Value::Date(to)]),
            want,
            "by_prio of {l} in {from}..{to}"
        );
        let newest = m.tasks.iter().filter(|(_, t)| t.list == l).map(|(id, _)| *id).max();
        assert_eq!(
            view(p, store, "newest", &[Value::Id(l)]),
            [[newest.map_or(Value::Null, Value::Id)]]
        );
        assert_eq!(
            view(p, store, "titled", &[Value::Id(l)]),
            [[Value::Int(of.len() as i64)]]
        );
    }
    for done in [false, true] {
        for prio in 0..3u8 {
            let n = m.tasks.values().filter(|t| t.done == done && t.prio == prio).count();
            assert_eq!(
                view(p, store, "in_state", &[Value::Bool(done), Value::Enum(prio)]),
                [[Value::Int(n as i64)]]
            );
        }
    }
}

/// Chaque index compté de la base, recompté depuis les lignes.
fn assert_counts_sound(p: &Program, store: &Store) {
    let r = store.read().unwrap();
    for t in &p.schema.tables {
        for idx in &t.counts {
            assert_eq!(lingot_store::counts::verify(&r, t, idx).unwrap(), None);
        }
    }
}

#[test]
fn the_plans_read_counted_indexes_where_they_can() {
    let p = program(true);
    let tasks = &p.schema.tables[p.schema.table("tasks").unwrap()];
    let last = |name: &str| {
        let v = &p.views[p.view(name).unwrap()];
        let st = v.query.steps.last().unwrap();
        let Access::Range { index, .. } = &st.access else {
            panic!("{name}: {:?}", st.access)
        };
        st.counted.then(|| tasks.counts[*index].name.clone())
    };
    // Six demandes sur `tasks`, quatre index au plus (rapport n° 76, M1) :
    // les plus étroites d'abord, chacune le sien (M2 : jamais l'index plus
    // large d'une vue sœur).
    assert_eq!(last("in_state").as_deref(), Some("n(done+prio)"));
    assert_eq!(last("dashboard").as_deref(), Some("n(list_id+done+due)"));
    assert_eq!(last("by_prio"), None);
    assert_eq!(last("points"), None);
    for view in ["by_prio", "points"] {
        assert!(
            p.role_notes
                .iter()
                .any(|n| n.contains(&format!("view `{view}` aggregates `tasks`"))),
            "{:#?}",
            p.role_notes
        );
    }
    assert_eq!(last("newest"), None);
    // Les agrégats par ligne de la projection lisent eux aussi un index compté.
    let v = &p.views[p.view("open_per_list").unwrap()];
    let subs: Vec<&Query> = v
        .query
        .project
        .iter()
        .filter_map(|e| match e {
            CExpr::Scalar(q) => Some(&**q),
            _ => None,
        })
        .collect();
    assert_eq!(subs.len(), 2);
    assert!(subs.iter().all(|q| q.steps.last().unwrap().counted), "{subs:#?}");
    assert_eq!(last("titled"), None);
    let mut names: Vec<&str> = tasks.counts.iter().map(|i| i.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "n(done+prio)",
            "n(list_id+done)",
            "n(list_id+done+due)",
            "n(list_id+points)"
        ]
    );
    let report = lingot_check::report::explain_text(&lingot_check::report::explain(&p, "dashboard").unwrap());
    assert!(report.contains("CountedRange tasks using i/tasks/n("), "{report}");
}

#[test]
fn counted_aggregates_match_the_rows_after_random_writes() {
    let p = program(true);
    let dir = tmp("random");
    let store = Store::open(&dir.join("db.redb"), &p.schema.trees, 16 << 20).unwrap();
    let mut m = Model::default();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for round in 0..40 {
        for _ in 0..60 {
            step(&p, &store, &mut m, &mut rng);
        }
        compare(&p, &store, &m, &mut rng);
        if round % 10 == 9 {
            assert_counts_sound(&p, &store);
        }
    }
    assert!(m.tasks.len() > 300, "{}", m.tasks.len());
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn counted_indexes_follow_import_and_migration() {
    // Base écrite sans les vues : aucun index compté.
    let bare = program(false);
    let full = program(true);
    assert!(bare.schema.tables.iter().all(|t| t.counts.is_empty()));
    let dir = tmp("migrate");
    let path = dir.join("db.redb");
    let mut m = Model::default();
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    {
        let store = Store::open(&path, &bare.schema.trees, 16 << 20).unwrap();
        lingot_store::migrate::sync(
            &store,
            &bare.schema,
            &bare.migrations,
            lingot_store::migrate::Mode::Apply,
        )
        .unwrap();
        for _ in 0..800 {
            step(&bare, &store, &mut m, &mut rng);
        }
    }
    // La source ajoute les vues : `serve` refuse, `migrate` construit les
    // index comptés depuis les lignes.
    let store = Store::open(&path, &full.schema.trees, 16 << 20).unwrap();
    let refused = lingot_store::migrate::sync(
        &store,
        &full.schema,
        &full.migrations,
        lingot_store::migrate::Mode::Refuse,
    );
    assert!(refused.is_err());
    lingot_store::migrate::sync(
        &store,
        &full.schema,
        &full.migrations,
        lingot_store::migrate::Mode::Apply,
    )
    .unwrap();
    assert_counts_sound(&full, &store);
    compare(&full, &store, &m, &mut rng);
    // Export puis import dans une base neuve : mêmes comptes.
    let out = dir.join("export");
    drop(store);
    lingot_store::export::export_closed(&path, &full.schema, &out).unwrap();
    let fresh = Store::open(&dir.join("fresh.redb"), &full.schema.trees, 16 << 20).unwrap();
    lingot_store::import::import_dir(&fresh, &full.schema, &out, &|pw: &[String]| {
        pw.iter().map(|_| "x".to_string()).collect()
    })
    .unwrap();
    assert_counts_sound(&full, &fresh);
    compare(&full, &fresh, &m, &mut rng);
    // L'arbre compté porte une entrée par valeur distincte, pas une par ligne.
    let tasks = &full.schema.tables[full.schema.table("tasks").unwrap()];
    let r = fresh.read().unwrap();
    let state = tasks.counts.iter().find(|i| i.name == "n(done+prio)").unwrap();
    assert!(r.len(state.tree).unwrap() <= 6);
    drop(r);
    drop(fresh);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Rapport n° 76, M3 : un index compté faux (fichier abîmé, défaut) ne fige
/// plus les lignes de sa clé ; `verify` le trouve, `recount` le répare.
#[test]
fn a_wrong_counted_index_does_not_block_writes_and_recounts() {
    let p = program(true);
    let dir = tmp("wrong");
    let store = Store::open(&dir.join("db.redb"), &p.schema.trees, 16 << 20).unwrap();
    let list = new_id(act(&p, &store, "add_list", vec![Value::text("l")]).unwrap());
    let add = |done: bool| {
        new_id(
            act(
                &p,
                &store,
                "add_task",
                vec![
                    Value::Id(list),
                    Value::Null,
                    Value::Bool(done),
                    Value::Null,
                    Value::Enum(1),
                    Value::Null,
                ],
            )
            .unwrap(),
        )
    };
    let task = add(false);
    add(false);
    let tasks = &p.schema.tables[p.schema.table("tasks").unwrap()];
    let idx = tasks.counts.iter().find(|i| i.name == "n(list_id+done+due)").unwrap();
    // L'entrée de la clé (liste, ouverte, sans échéance) disparaît.
    let mut key = Vec::new();
    let vals = vec![
        Value::Id(task),
        Value::Id(list),
        Value::Null,
        Value::text("tâche"),
        Value::Bool(false),
        Value::Null,
        Value::Enum(1),
        Value::Null,
    ];
    lingot_store::counts::count_key(idx, &vals, &mut key);
    store.write(true, |w| w.del(idx.tree, &key).map(|_| ())).unwrap();
    assert!(
        lingot_store::counts::verify(&store.read().unwrap(), tasks, idx)
            .unwrap()
            .is_some()
    );
    // Supprimer la tâche passe (le nombre s'arrête à zéro).
    act(&p, &store, "drop_task", vec![Value::Id(task)]).unwrap();
    let n = store.write(true, |w| lingot_store::counts::recount(w, tasks)).unwrap();
    assert_eq!(n, tasks.counts.len());
    assert_counts_sound(&p, &store);
    let row = view(&p, &store, "dashboard", &[Value::Date(TODAY)]);
    assert_eq!(row, [[Value::Id(list), Value::Int(1), Value::Int(0), Value::Int(0)]]);
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

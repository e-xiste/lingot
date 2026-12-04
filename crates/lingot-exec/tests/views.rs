//! Chaque vue de la référence, sur le petit jeu de données, comparée à un
//! calcul naïf en mémoire (critère du jalon 5).

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_exec::ExecError;
use lingot_store::import::{import_dir, parse_csv};
use lingot_store::value::parse_date;
use std::collections::HashMap;
use std::sync::OnceLock;

struct Member {
    id: u64,
    list: u64,
    user: u64,
    role: u8,
}
struct Task {
    id: u64,
    list: u64,
    title: String,
    done: bool,
    due: Option<i32>,
    priority: u8,
}
struct Data {
    emails: HashMap<u64, String>,
    lists: HashMap<u64, String>,
    members: Vec<Member>,
    tasks: Vec<Task>,
    /// id -> (liste, nom)
    tags: HashMap<u64, (u64, String)>,
    /// (tâche, étiquette)
    links: Vec<(u64, u64)>,
}

fn load(dir: &std::path::Path, file: &str) -> Vec<HashMap<String, String>> {
    let text = std::fs::read_to_string(dir.join(file)).unwrap();
    let mut header: Vec<String> = Vec::new();
    let mut out = Vec::new();
    parse_csv(&text, |_, rec| {
        if header.is_empty() {
            header = rec.to_vec();
        } else {
            out.push(header.iter().cloned().zip(rec.iter().cloned()).collect());
        }
        Ok(())
    })
    .unwrap();
    out
}

fn n(r: &HashMap<String, String>, k: &str) -> u64 {
    r[k].parse().unwrap()
}

fn rank(list: &[&str], v: &str) -> u8 {
    list.iter().position(|x| *x == v).unwrap() as u8
}

const ROLES: [&str; 3] = ["owner", "write", "read"];
const PRIOS: [&str; 3] = ["low", "normal", "high"];

struct World {
    app: App,
    d: Data,
}

fn world() -> &'static World {
    static W: OnceLock<World> = OnceLock::new();
    W.get_or_init(|| {
        let dir = tmp("small-csv");
        let gen_data = root().join("acceptance/tools/gen-data");
        let st = std::process::Command::new(gen_data)
            .args(["--seed", "42", "--small", "--date", "2026-12-04", "--out"])
            .arg(&dir)
            .output()
            .expect("gen-data needs node");
        assert!(st.status.success(), "{}", String::from_utf8_lossy(&st.stderr));
        let app = App::new("views");
        import_dir(&app.store, &app.p.schema, &dir, &|pw| {
            pw.iter().map(|_| "x".to_string()).collect()
        })
        .unwrap();
        let d = Data {
            emails: load(&dir, "auth_user.csv")
                .iter()
                .map(|r| (n(r, "id"), r["email"].clone()))
                .collect(),
            lists: load(&dir, "lists.csv")
                .iter()
                .map(|r| (n(r, "id"), r["name"].clone()))
                .collect(),
            members: load(&dir, "members.csv")
                .iter()
                .map(|r| Member {
                    id: n(r, "id"),
                    list: n(r, "list_id"),
                    user: n(r, "user_id"),
                    role: rank(&ROLES, &r["role"]),
                })
                .collect(),
            tasks: load(&dir, "tasks.csv")
                .iter()
                .map(|r| Task {
                    id: n(r, "id"),
                    list: n(r, "list_id"),
                    title: r["title"].clone(),
                    done: r["done"] == "true",
                    due: (!r["due"].is_empty()).then(|| parse_date(&r["due"]).unwrap()),
                    priority: rank(&PRIOS, &r["priority"]),
                })
                .collect(),
            tags: load(&dir, "tags.csv")
                .iter()
                .map(|r| (n(r, "id"), (n(r, "list_id"), r["name"].clone())))
                .collect(),
            links: load(&dir, "task_tags.csv")
                .iter()
                .map(|r| (n(r, "task_id"), n(r, "tag_id")))
                .collect(),
        };
        assert_eq!(d.tasks.len(), 10_000);
        World { app, d }
    })
}

fn date(d: Option<i32>) -> Value {
    d.map_or(Value::Null, Value::Date)
}

impl Data {
    fn role(&self, list: u64, user: u64) -> Option<u8> {
        self.members
            .iter()
            .find(|m| m.list == list && m.user == user)
            .map(|m| m.role)
    }

    fn tags_of(&self, task: u64) -> Value {
        let mut t: Vec<(&str, u64)> = self
            .links
            .iter()
            .filter(|l| l.0 == task)
            .map(|l| (self.tags[&l.1].1.as_str(), l.1))
            .collect();
        t.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()).then(a.1.cmp(&b.1)));
        t.truncate(20);
        Value::List(
            t.into_iter()
                .map(|(name, id)| vec![Value::Id(id), text(name)])
                .collect(),
        )
    }

    fn lists_of(&self, user: u64) -> Vec<(u64, &str, u8)> {
        let mut l: Vec<(u64, &str, u8)> = self
            .members
            .iter()
            .filter(|m| m.user == user)
            .map(|m| (m.list, self.lists[&m.list].as_str(), m.role))
            .collect();
        l.sort_by(|a, b| a.1.as_bytes().cmp(b.1.as_bytes()).then(a.0.cmp(&b.0)));
        l
    }

    fn list_tasks(&self, list: u64, done: Option<bool>, tag: Option<u64>) -> Vec<Vec<Value>> {
        let mut t: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|t| {
                t.list == list
                    && done.is_none_or(|d| t.done == d)
                    && tag.is_none_or(|g| self.links.contains(&(t.id, g)))
            })
            .collect();
        t.sort_by_key(|t| (t.due.is_none(), t.due, t.id));
        t.iter()
            .map(|t| {
                vec![
                    id(t.id),
                    text(&t.title),
                    Value::Bool(t.done),
                    date(t.due),
                    Value::Enum(t.priority),
                    self.tags_of(t.id),
                ]
            })
            .collect()
    }
}

#[test]
fn dashboard_my_lists_today() {
    let w = world();
    for user in 1..=10 {
        let lists = w.d.lists_of(user);
        assert!(lists.len() >= 20, "owned and shared lists");
        let want: Vec<Vec<Value>> = lists
            .iter()
            .map(|(l, name, role)| {
                let count = |f: &dyn Fn(&Task) -> bool| {
                    Value::Int(w.d.tasks.iter().filter(|t| t.list == *l && f(t)).count() as i64)
                };
                vec![
                    id(*l),
                    text(name),
                    Value::Enum(*role),
                    count(&|t| !t.done),
                    count(&|t| !t.done && t.due.is_some_and(|d| d < today())),
                    count(&|t| t.done),
                ]
            })
            .collect();
        assert_eq!(w.app.view("dashboard", &[], user).unwrap(), want, "dashboard of {user}");

        let want: Vec<Vec<Value>> = lists
            .iter()
            .map(|(l, name, role)| vec![id(*l), text(name), Value::Enum(*role)])
            .collect();
        assert_eq!(w.app.view("my_lists", &[], user).unwrap(), want);

        let mut due: Vec<&Task> =
            w.d.tasks
                .iter()
                .filter(|t| !t.done && t.due.is_some_and(|d| d <= today()) && w.d.role(t.list, user).is_some())
                .collect();
        due.sort_by_key(|t| (t.due, t.id));
        assert!(due.len() > 200, "the small set exercises the limit");
        due.truncate(200);
        let want: Vec<Vec<Value>> = due
            .iter()
            .map(|t| {
                vec![
                    id(t.id),
                    text(&t.title),
                    date(t.due),
                    Value::Enum(t.priority),
                    id(t.list),
                    text(&w.d.lists[&t.list]),
                ]
            })
            .collect();
        assert_eq!(w.app.view("today", &[], user).unwrap(), want, "today of {user}");
    }
}

#[test]
fn list_views() {
    let w = world();
    let mut pages_seen = 0;
    for user in [1, 5, 10] {
        for (list, name, role) in w.d.lists_of(user) {
            let got = w.app.view("list_detail", &[id(list)], user).unwrap();
            assert_eq!(got, [vec![id(list), text(name), Value::Enum(role)]]);

            let mut tags: Vec<(&str, u64)> =
                w.d.tags
                    .iter()
                    .filter(|(_, t)| t.0 == list)
                    .map(|(i, t)| (t.1.as_str(), *i))
                    .collect();
            tags.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()).then(a.1.cmp(&b.1)));
            let want: Vec<Vec<Value>> = tags.iter().map(|(n, i)| vec![id(*i), text(n)]).collect();
            assert_eq!(w.app.view("list_tags", &[id(list)], user).unwrap(), want);

            let members = w.app.view("list_members", &[id(list)], user);
            if role == 0 {
                let mut m: Vec<(&str, u64, u8)> =
                    w.d.members
                        .iter()
                        .filter(|m| m.list == list)
                        .map(|m| (w.d.emails[&m.user].as_str(), m.id, m.role))
                        .collect();
                m.sort();
                let want: Vec<Vec<Value>> = m
                    .iter()
                    .map(|(e, i, r)| vec![id(*i), text(e), Value::Enum(*r)])
                    .collect();
                assert_eq!(members.unwrap(), want);
            } else {
                assert_eq!(members, Err(ExecError::Forbidden));
            }

            let tag = tags.first().map(|t| t.1);
            for (done, tag) in [
                (None, None),
                (Some(true), None),
                (Some(false), None),
                (None, tag),
                (Some(false), tag),
            ] {
                let params = [
                    id(list),
                    done.map_or(Value::Null, Value::Bool),
                    tag.map_or(Value::Null, Value::Id),
                ];
                let want = w.d.list_tasks(list, done, tag);
                let mut got = Vec::new();
                let mut cursor: Option<String> = None;
                loop {
                    let page = w
                        .app
                        .view_at("list_tasks", &params, Some(user), cursor.as_deref())
                        .unwrap();
                    pages_seen += 1;
                    assert!(page.rows.len() <= 50);
                    got.extend(page.rows);
                    match page.next_cursor {
                        Some(c) => {
                            assert_eq!(got.len() % 50, 0, "a full page precedes a cursor");
                            cursor = Some(c);
                        }
                        None => break,
                    }
                }
                assert_eq!(got.len(), want.len(), "list {list} done {done:?} tag {tag:?}");
                assert_eq!(got, want, "list {list} done {done:?} tag {tag:?}");
            }
        }
    }
    assert!(pages_seen > 600, "pagination is exercised: {pages_seen}");
}

#[test]
fn task_detail() {
    let w = world();
    for t in w.d.tasks.iter().step_by(37) {
        for user in 1..=10 {
            let got = w.app.view("task_detail", &[id(t.id)], user);
            match w.d.role(t.list, user) {
                Some(role) => assert_eq!(
                    got.unwrap(),
                    [vec![
                        id(t.id),
                        id(t.list),
                        text(&t.title),
                        Value::Bool(t.done),
                        date(t.due),
                        Value::Enum(t.priority),
                        text(&w.d.lists[&t.list]),
                        Value::Enum(role),
                        w.d.tags_of(t.id)
                    ]]
                ),
                None => assert_eq!(got, Err(ExecError::Forbidden)),
            }
        }
    }
}

#[test]
fn access_is_refused_by_default() {
    let w = world();
    let stranger = (1..=10).find(|u| w.d.role(1, *u).is_none()).unwrap();
    let none = [id(1), Value::Null, Value::Null];
    for (view, params) in [
        ("list_detail", &none[..1]),
        ("list_tasks", &none[..]),
        ("list_tags", &none[..1]),
        ("list_members", &none[..1]),
    ] {
        assert_eq!(w.app.view(view, params, stranger), Err(ExecError::Forbidden), "{view}");
        assert_eq!(
            w.app.view_at(view, params, None, None),
            Err(ExecError::Unauthenticated),
            "{view}"
        );
        assert_eq!(
            w.app.view(
                view,
                &[id(999_999)][..params.len().min(1)]
                    .iter()
                    .cloned()
                    .chain(params[1..].iter().cloned())
                    .collect::<Vec<_>>(),
                1
            ),
            Err(ExecError::Forbidden)
        );
    }
    let foreign_task = w.d.tasks.iter().find(|t| w.d.role(t.list, stranger).is_none()).unwrap();
    assert_eq!(
        w.app.view("task_detail", &[id(foreign_task.id)], stranger),
        Err(ExecError::Forbidden)
    );
    assert_eq!(
        w.app.view("task_detail", &[id(99_999_999)], 1),
        Err(ExecError::Forbidden)
    );
    for view in ["dashboard", "my_lists", "today"] {
        assert_eq!(w.app.view_at(view, &[], None, None), Err(ExecError::Unauthenticated));
        // Un utilisateur inconnu ne voit rien.
        assert_eq!(w.app.view(view, &[], 424242).unwrap(), Vec::<Vec<Value>>::new());
    }
}

#[test]
fn cursors_cannot_widen_access() {
    let w = world();
    let big: Vec<u64> =
        w.d.lists_of(1)
            .iter()
            .map(|l| l.0)
            .filter(|l| w.d.tasks.iter().filter(|t| t.list == *l).count() > 60)
            .collect();
    let (a, b) = (big[0], big[1]);
    let p = |l: u64| [id(l), Value::Null, Value::Null];
    let page = w.app.view_at("list_tasks", &p(a), Some(1), None).unwrap();
    let cursor = page.next_cursor.unwrap();
    // Rejoué sur une autre liste : refusé.
    assert_eq!(
        w.app.view_at("list_tasks", &p(b), Some(1), Some(&cursor)),
        Err(ExecError::BadCursor)
    );
    for bad in [
        "",
        "' OR 1=1 --",
        "AAAA",
        "%00",
        &cursor[..cursor.len() - 1],
        &"A".repeat(5000),
    ] {
        assert_eq!(
            w.app.view_at("list_tasks", &p(a), Some(1), Some(bad)),
            Err(ExecError::BadCursor),
            "{bad}"
        );
    }
    // Un curseur sur une vue non paginée est une erreur.
    assert_eq!(
        w.app.view_at("my_lists", &[], Some(1), Some(&cursor)),
        Err(ExecError::BadCursor)
    );
    // La règle d'accès passe avant le curseur.
    let stranger = (1..=10).find(|u| w.d.role(a, *u).is_none()).unwrap();
    assert_eq!(
        w.app.view_at("list_tasks", &p(a), Some(stranger), Some(&cursor)),
        Err(ExecError::Forbidden)
    );
}

#[test]
fn no_view_scans_a_whole_table() {
    let w = world();
    let per_list = |l: u64| w.d.tasks.iter().filter(|t| t.list == l).count() as u64;
    for (list, _, _) in w.d.lists_of(3) {
        let p = [id(list), Value::Null, Value::Null];
        let r = w.app.view_at("list_tasks", &p, Some(3), None).unwrap();
        // règle (1) + 51 tâches au plus + leurs étiquettes (lien et étiquette, 5 au plus)
        assert!(r.rows_read <= 1 + 51 + 51 * 10, "list_tasks read {}", r.rows_read);
        let r = w.app.view_at("list_detail", &[id(list)], Some(3), None).unwrap();
        assert!(r.rows_read <= 3, "list_detail read {}", r.rows_read);
        let r = w.app.view_at("list_tags", &[id(list)], Some(3), None).unwrap();
        assert!(r.rows_read <= 1 + 5);
    }
    let mine: u64 = w.d.lists_of(3).iter().map(|l| per_list(l.0)).sum();
    let r = w.app.view_at("dashboard", &[], Some(3), None).unwrap();
    assert!(
        r.rows_read <= 30 * 2 + mine,
        "dashboard read {} for {mine} tasks",
        r.rows_read
    );
    let r = w.app.view_at("today", &[], Some(3), None).unwrap();
    assert!(r.rows_read <= 30 * 2 + mine, "today read {}", r.rows_read);
    assert!(r.rows_read < 10_000);
}

//! Historique par ligne (8 décembre 2026), sans serveur : chaque écriture
//! d'une ligne d'une table `with history` ajoute une entrée dans la même
//! transaction, avec son auteur et son action ; une action défaite n'en
//! laisse aucune ; une cascade, un `set null` et un lot écrivent la leur.

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::batches::{Limits, recent, run_one};
use lingot_exec::{ExecError, run_action, run_action_operator, run_view, run_view_operator};
use lingot_store::{Author, Store, insert_row};

const TOML: &str = "name = \"hist\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/h.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table books (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table notes (
  id id primary key,
  book_id id not null references books(id) on delete cascade,
  title text not null,
  rank int not null default 0
) with history;
table tags (
  id id primary key,
  note_id id references notes(id) on delete set null,
  label text not null
) with history;
predicate owns(b id) as exists (select 1 from books x where x.id = :b and x.owner = session.user_id);
predicate owns_note(n id) as
  exists (select 1 from notes x join books b on b.id = x.book_id where x.id = :n and b.owner = session.user_id);
page \"/login\" () render \"login.html\";

action new_book(name text) as begin
  let b = insert into books (name) values (:name) returning id;
  return :b as id;
end;
policy new_book: authenticated;

action add_note(book_id id, title text) as begin
  let n = insert into notes (book_id, title) values (:book_id, :title) returning id;
  return :n as id;
end;
policy add_note: owns(:book_id);

action rename(id id, title text) as begin
  update notes set title = :title where id = :id;
  check length(:title) <= 10 else 'too_long';
end;
policy rename: owns_note(:id);

action tag(id id, label text) as begin
  insert into tags (note_id, label) values (:id, :label);
end;
policy tag: owns_note(:id);

action remove(id id) as begin
  delete from notes where id = :id;
end;
policy remove: owns_note(:id);

action drop_book(book_id id) as begin
  delete from books where id = :book_id;
end;
policy drop_book: owns(:book_id);

action rank_all(book_id id) as begin
  update notes set rank = rank + 1 where book_id = :book_id in batches;
end;
policy rank_all: owns(:book_id);

action op_rename(id id, title text) as begin
  update notes set title = :title where id = :id;
end;
policy op_rename: operator;

view note_history(id id) as
  select h.id, h.at, h.author, h.action, h.kind, h.book_id, h.title, h.rank
  from history(notes) h where h.row_id = :id order by h.id desc page 2;
policy note_history: owns_note(:id);

view any_history(id id) as
  select h.id, h.author, h.action, h.kind, h.title
  from history(notes) h where h.row_id = :id order by h.id desc page 100;
policy any_history: operator;

view tag_history(id id) as
  select h.id, h.author, h.action, h.kind, h.note_id, h.label
  from history(tags) h where h.row_id = :id order by h.id desc page 100;
policy tag_history: operator;
";

const NOW: i64 = 1_800_000_000_123_456;
const AT: i64 = 1_800_000_000_000_000;

struct App {
    p: Program,
    store: Store,
}

fn app(name: &str) -> App {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let dir = std::env::temp_dir().join(format!("lingot-exec-hist-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("db.redb"), &p.schema.trees, 16 << 20).unwrap();
    App { p, store }
}

fn id(v: &[Value]) -> u64 {
    match v[0] {
        Value::Id(i) => i,
        ref x => panic!("{x:?}"),
    }
}

impl App {
    fn user(&self, email: &str) -> u64 {
        self.store
            .write(true, |w| {
                lingot_exec::auth::create_user(w, &self.p.schema, email, "h", NOW)
            })
            .unwrap()
    }
    fn run(&self, name: &str, params: &[Value], user: Option<u64>) -> Result<Vec<Value>, ExecError> {
        let a = &self.p.actions[self.p.action(name).unwrap()];
        self.store
            .write(true, |w| run_action(&self.p.schema, w, a, params.to_vec(), user, NOW))
    }
    /// Les entrées de l'historique d'une note, de la plus récente à la plus
    /// ancienne : (auteur, action, sorte, titre).
    fn entries(&self, view: &str, row: u64) -> Vec<Vec<Value>> {
        let v = &self.p.views[self.p.view(view).unwrap()];
        let r = self.store.read().unwrap();
        run_view_operator(&self.p.schema, &r, v, &[Value::Id(row)], None, NOW)
            .unwrap()
            .rows
    }
}

fn t(s: &str) -> Value {
    Value::text(s)
}

#[test]
fn each_write_leaves_an_entry_with_its_author() {
    let a = app("each");
    let bob = a.user("bob@example.org");
    let book = id(&a.run("new_book", &[t("B")], Some(bob)).unwrap());
    let note = id(&a.run("add_note", &[Value::Id(book), t("one")], Some(bob)).unwrap());
    a.run("rename", &[Value::Id(note), t("two")], Some(bob)).unwrap();
    // Récrite à l'identique : pas une modification.
    a.run("rename", &[Value::Id(note), t("two")], Some(bob)).unwrap();
    // L'opérateur écrit sans utilisateur.
    let op = &a.p.actions[a.p.action("op_rename").unwrap()];
    a.store
        .write(true, |w| {
            run_action_operator(&a.p.schema, w, op, vec![Value::Id(note), t("three")], NOW, NOW)
        })
        .unwrap();
    // La vue de Bob : la plus récente d'abord, deux par page.
    let v = &a.p.views[a.p.view("note_history").unwrap()];
    let r = a.store.read().unwrap();
    let page = run_view(&a.p.schema, &r, v, &[Value::Id(note)], Some(bob), None, NOW).unwrap();
    assert_eq!(page.rows.len(), 2);
    let row = &page.rows[0];
    assert_eq!(row[1], Value::Ts(AT), "the source clock, to the second");
    assert_eq!(
        &row[2..8],
        &[
            Value::Null,
            t("op_rename"),
            t("update"),
            Value::Id(book),
            t("three"),
            Value::Int(0)
        ]
    );
    assert_eq!(&page.rows[1][2..5], &[Value::Id(bob), t("rename"), t("update")]);
    let next = page.next_cursor.expect("a second page");
    let last = run_view(&a.p.schema, &r, v, &[Value::Id(note)], Some(bob), Some(&next), NOW).unwrap();
    assert_eq!(last.rows.len(), 1);
    assert_eq!(
        &last.rows[0][2..7],
        &[Value::Id(bob), t("add_note"), t("insert"), Value::Id(book), t("one")]
    );
    assert!(last.next_cursor.is_none());
    drop(r);
    // Mallory n'a pas le droit de désigner la note : refusée.
    let mallory = a.user("mallory@example.org");
    let r = a.store.read().unwrap();
    assert!(matches!(
        run_view(&a.p.schema, &r, v, &[Value::Id(note)], Some(mallory), None, NOW),
        Err(ExecError::Forbidden)
    ));
    drop(r);
    // Suppression : les valeurs d'avant ; la ligne disparue, plus personne
    // ne lit son histoire par la vue (la règle ne la contrôle plus).
    a.run("remove", &[Value::Id(note)], Some(bob)).unwrap();
    let all = a.entries("any_history", note);
    assert_eq!(all.len(), 4);
    assert_eq!(&all[0][1..5], &[Value::Id(bob), t("remove"), t("delete"), t("three")]);
    let r = a.store.read().unwrap();
    assert!(matches!(
        run_view(&a.p.schema, &r, v, &[Value::Id(note)], Some(bob), None, NOW),
        Err(ExecError::Forbidden)
    ));
}

#[test]
fn a_refused_or_undone_write_leaves_no_entry() {
    let a = app("undone");
    let bob = a.user("bob@example.org");
    let mallory = a.user("mallory@example.org");
    let book = id(&a.run("new_book", &[t("B")], Some(bob)).unwrap());
    let note = id(&a.run("add_note", &[Value::Id(book), t("one")], Some(bob)).unwrap());
    // Règle refusée.
    assert!(matches!(
        a.run("rename", &[Value::Id(note), t("evil")], Some(mallory)),
        Err(ExecError::Forbidden)
    ));
    // `check` après l'écriture : l'action est défaite, son entrée aussi.
    assert_eq!(
        a.run("rename", &[Value::Id(note), t("far too long")], Some(bob)),
        Err(ExecError::Failed("too_long".into()))
    );
    let all = a.entries("any_history", note);
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0][3], t("insert"));
}

#[test]
fn cascades_and_set_null_write_their_entries() {
    let a = app("cascade");
    let bob = a.user("bob@example.org");
    let book = id(&a.run("new_book", &[t("B")], Some(bob)).unwrap());
    let n1 = id(&a.run("add_note", &[Value::Id(book), t("one")], Some(bob)).unwrap());
    let n2 = id(&a.run("add_note", &[Value::Id(book), t("two")], Some(bob)).unwrap());
    a.run("tag", &[Value::Id(n1), t("red")], Some(bob)).unwrap();
    a.run("drop_book", &[Value::Id(book)], Some(bob)).unwrap();
    for (n, title) in [(n1, "one"), (n2, "two")] {
        let all = a.entries("any_history", n);
        assert_eq!(&all[0][1..5], &[Value::Id(bob), t("drop_book"), t("delete"), t(title)]);
    }
    // Le libellé est resté, sa note est partie : `set null`, par la même action.
    let tags = a.entries("tag_history", 1);
    assert_eq!(tags.len(), 2);
    assert_eq!(
        &tags[0][1..6],
        &[Value::Id(bob), t("drop_book"), t("update"), Value::Null, t("red")]
    );
    assert_eq!(&tags[1][3..5], &[t("insert"), Value::Id(n1)]);
}

#[test]
fn a_write_without_author_is_refused() {
    let a = app("noauthor");
    let bob = a.user("bob@example.org");
    let book = id(&a.run("new_book", &[t("B")], Some(bob)).unwrap());
    let notes = a.p.schema.table("notes").unwrap();
    let res = a.store.write(true, |w| {
        let mut vals = vec![Value::Null, Value::Id(book), t("x"), Value::Int(0)];
        insert_row(w, &a.p.schema, notes, &mut vals, false)
    });
    assert!(format!("{res:?}").contains("has no author"), "{res:?}");
    // Avec un auteur, l'entrée le porte.
    a.store
        .write(true, |w| {
            w.set_author(Some(Author {
                user: None,
                action: "import".into(),
                at: AT,
            }));
            let mut vals = vec![Value::Null, Value::Id(book), t("x"), Value::Int(0)];
            insert_row(w, &a.p.schema, notes, &mut vals, false)
        })
        .unwrap();
    assert_eq!(
        &a.entries("any_history", 1)[0][1..4],
        &[Value::Null, t("import"), t("insert")]
    );
}

#[test]
fn every_batch_writes_entries_for_the_action_that_queued_it() {
    let a = app("batches");
    let bob = a.user("bob@example.org");
    let book = id(&a.run("new_book", &[t("B")], Some(bob)).unwrap());
    let add = &a.p.actions[a.p.action("add_note").unwrap()];
    a.store
        .write(false, |w| {
            for i in 0..1500 {
                run_action(
                    &a.p.schema,
                    w,
                    add,
                    vec![Value::Id(book), t(&format!("n{i}"))],
                    Some(bob),
                    NOW,
                )?;
            }
            Ok::<_, ExecError>(())
        })
        .unwrap();
    a.run("rank_all", &[Value::Id(book)], Some(bob)).unwrap();
    let r = a.store.read().unwrap();
    let job = recent(&r, 1).unwrap()[0].id;
    drop(r);
    // Corrigé le 8 décembre 2026 (docs/08, rapport n° 40) : un lot est
    // borné à 1000 lignes et 20 ms d'horloge réelle, et le premier lot,
    // dans l'action, aussi ; un seul `run_one` n'atteignait la note 1500
    // que sur une machine assez rapide. Les lots suivent jusqu'au bout.
    for _ in 0..1500 {
        let p = a
            .store
            .write(true, |w| run_one(w, &a.p, job, Limits::default(), NOW))
            .unwrap();
        if p.state != Some(lingot_exec::jobs::State::Pending) {
            break;
        }
    }
    // La première note : premier lot, dans l'action ; la dernière : un lot
    // suivant, dans sa propre transaction. Même auteur, même action.
    for n in [1, 1500] {
        let all = a.entries("any_history", n);
        assert_eq!(all.len(), 2, "{n}: {all:?}");
        assert_eq!(&all[0][1..4], &[Value::Id(bob), t("rank_all"), t("update")]);
    }
}

// ---- Migrations ----

use lingot_store::migrate::{Mode, sync};

fn program(tables: &str, extra: &str) -> Program {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![(
            "app.lingot".into(),
            format!("{tables}\npage \"/login\" () render \"login.html\";\n{extra}"),
        )],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{tables}\n{extra}\n{:#?}", res.errors);
    res.program.unwrap()
}

/// Ouvre la base avec la source, migre (`mode`), et rend le magasin.
fn open(path: &std::path::Path, p: &Program, mode: Mode) -> Result<(Store, Vec<String>), String> {
    let store = Store::open(path, &p.schema.trees, 16 << 20).unwrap();
    let out = sync(&store, &p.schema, &p.migrations, mode)
        .map_err(|r| format!("{} | {} | {:?}", r.message, r.fix, r.plan))?;
    Ok((store, out.plan))
}

fn add(store: &Store, p: &Program, title: &str) {
    let a = &p.actions[p.action("add").unwrap()];
    store
        .write(true, |w| run_action_operator(&p.schema, w, a, vec![t(title)], NOW, NOW))
        .unwrap();
}

fn edit(store: &Store, p: &Program, id: u64, title: &str) {
    let a = &p.actions[p.action("edit").unwrap()];
    store
        .write(true, |w| {
            run_action_operator(&p.schema, w, a, vec![Value::Id(id), t(title)], NOW, NOW)
        })
        .unwrap();
}

fn hist(store: &Store, p: &Program, id: u64) -> Vec<Vec<Value>> {
    let v = &p.views[p.view("hist").unwrap()];
    let r = store.read().unwrap();
    run_view_operator(&p.schema, &r, v, &[Value::Id(id)], None, NOW)
        .unwrap()
        .rows
}

/// Une table `name`, sa colonne de titre `col`, des colonnes de plus
/// (`more`), et ` with history` ou rien (`with`).
fn tables(name: &str, col: &str, more: &str, with: &str) -> String {
    format!("table {name} (id id primary key, {col} text not null{more}){with};")
}

fn units(name: &str, col: &str, history: Option<&str>) -> String {
    let mut s = format!(
        "action add(v text) as begin insert into {name} ({col}) values (:v); end;
policy add: operator;
action edit(id id, v text) as begin update {name} set {col} = :v where id = :id; end;
policy edit: operator;
"
    );
    if let Some(cols) = history {
        s.push_str(&format!(
            "view hist(id id) as select h.kind, {cols} from history({name}) h where h.row_id = :id order by h.id desc page 50;
policy hist: operator;
"
        ));
    }
    s
}

#[test]
fn a_history_follows_its_table_through_migrations() {
    let dir = std::env::temp_dir().join(format!("lingot-exec-hist-mig-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("db.redb");

    // v1 : sans historique, une ligne.
    let p1 = program(&tables("notes", "title", "", ""), &units("notes", "title", None));
    let (s, _) = open(&path, &p1, Mode::Apply).unwrap();
    add(&s, &p1, "a");
    drop(s);

    // v2 : `with history`. `serve` refuse et montre le plan ; `migrate`
    // crée la table, vide : la ligne d'avant n'a pas d'entrée.
    let p2 = program(
        &tables("notes", "title", "", " with history"),
        &units("notes", "title", Some("h.title")),
    );
    let refused = open(&path, &p2, Mode::Refuse).err().expect("serve refuses");
    assert!(refused.contains("create table history(notes)"), "{refused}");
    let (s, plan) = open(&path, &p2, Mode::Apply).unwrap();
    assert!(plan.iter().any(|l| l == "create table history(notes)"), "{plan:?}");
    assert!(hist(&s, &p2, 1).is_empty());
    edit(&s, &p2, 1, "b");
    assert_eq!(hist(&s, &p2, 1), vec![vec![t("update"), t("b")]]);
    drop(s);

    // v3 : colonne renommée et colonne ajoutée ; l'historique suit sans
    // déclaration de plus, l'ancienne entrée a `null` dans la nouvelle.
    let p3 = program(
        &tables("notes", "name", ", body text not null default 'x'", " with history"),
        &format!(
            "migrate rename column notes.title to name;\n{}",
            units("notes", "name", Some("h.name, h.body"))
        ),
    );
    let (s, plan) = open(&path, &p3, Mode::Apply).unwrap();
    assert!(
        plan.iter()
            .any(|l| l.starts_with("rename column history(notes).title to name")),
        "{plan:?}"
    );
    assert_eq!(hist(&s, &p3, 1), vec![vec![t("update"), t("b"), Value::Null]]);
    edit(&s, &p3, 1, "c");
    assert_eq!(hist(&s, &p3, 1)[0], vec![t("update"), t("c"), t("x")]);
    drop(s);

    // v4 : table renommée ; son historique la suit.
    let p4 = program(
        &tables("items", "name", ", body text not null default 'x'", " with history"),
        &format!(
            "migrate rename table notes to items;\n{}",
            units("items", "name", Some("h.name"))
        ),
    );
    let (s, plan) = open(&path, &p4, Mode::Apply).unwrap();
    assert!(
        plan.iter()
            .any(|l| l.starts_with("rename table history(notes) to history(items)")),
        "{plan:?}"
    );
    assert_eq!(hist(&s, &p4, 1).len(), 2);
    drop(s);

    // v5 : `with history` retiré sans déclaration : refusé, la correction
    // nomme la déclaration ; avec elle, l'historique est supprimé.
    let p5 = program(
        &tables("items", "name", ", body text not null default 'x'", ""),
        &units("items", "name", None),
    );
    let refused = open(&path, &p5, Mode::Apply).err().expect("a declaration is needed");
    assert!(
        refused.contains("table `history(items)` is in the data file (2 rows)"),
        "{refused}"
    );
    assert!(refused.contains("migrate drop table history(items);"), "{refused}");
    let p5 = program(
        &tables("items", "name", ", body text not null default 'x'", ""),
        &format!("migrate drop table history(items);\n{}", units("items", "name", None)),
    );
    let (s, plan) = open(&path, &p5, Mode::Apply).unwrap();
    assert!(
        plan.iter().any(|l| l == "drop table history(items) (2 rows)"),
        "{plan:?}"
    );
    edit(&s, &p5, 1, "d");
    drop(s);

    // v6 : l'historique revient, vide : rien n'a survécu de l'ancien.
    let p6 = program(
        &tables("items", "name", ", body text not null default 'x'", " with history"),
        &units("items", "name", Some("h.name")),
    );
    let (s, _) = open(&path, &p6, Mode::Apply).unwrap();
    assert!(hist(&s, &p6, 1).is_empty());
    let r = s.read().unwrap();
    assert_eq!(lingot_store::format::recorded(&r).unwrap(), lingot_store::DATA_FORMAT);
    // 4 depuis l'index de recherche par paquets (8 décembre 2026) ; 5
    // depuis le magasin d'objets (10 décembre 2026, changement délibéré) ;
    // 6 depuis le journal d'écriture en tête (19 décembre 2026, délibéré).
    // 7 depuis les petites listes de l'index de trigrammes (31 décembre 2026, délibéré).
    assert_eq!(lingot_store::DATA_FORMAT, 7);
    drop(r);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- Mesure ----

/// Débit d'écriture avec et sans historique : 100 000 modifications d'une
/// ligne, par transactions de 1 000 actions validées durablement (la forme
/// du fil d'écriture du serveur sous charge). Lancer en `--release` avec
/// `--ignored --nocapture` ; le résultat est relevé dans `docs/08`.
#[test]
#[ignore]
fn measure_write_throughput_with_and_without_history() {
    for with in ["", " with history"] {
        let p = program(
            &format!("table notes (id id primary key, title text not null, n int not null default 0){with};"),
            &format!(
                "action add(v text) as begin insert into notes (title) values (:v); end;
policy add: operator;
action edit(id id, v text) as begin update notes set title = :v, n = n + 1 where id = :id; end;
policy edit: operator;
{}",
                // Une vue d'historique : l'index `(row_id, id)` est tenu à
                // chaque entrée, comme dans une application qui la lit.
                if with.is_empty() {
                    ""
                } else {
                    "view hist(id id) as select h.kind from history(notes) h where h.row_id = :id order by h.id desc page 20;
policy hist: operator;"
                }
            ),
        );
        let dir = std::env::temp_dir().join(format!(
            "lingot-exec-hist-measure-{}-{}",
            std::process::id(),
            with.len()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open(&dir.join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
        sync(&store, &p.schema, &p.migrations, Mode::Apply).unwrap();
        let add = &p.actions[p.action("add").unwrap()];
        let edit = &p.actions[p.action("edit").unwrap()];
        store
            .write(true, |w| {
                for i in 0..1000 {
                    run_action_operator(&p.schema, w, add, vec![t(&format!("n{i}"))], NOW, NOW)?;
                }
                Ok::<_, ExecError>(())
            })
            .unwrap();
        let began = std::time::Instant::now();
        for batch in 0..100u64 {
            store
                .write(true, |w| {
                    for i in 0..1000u64 {
                        let id = (batch * 7 + i) % 1000 + 1;
                        run_action_operator(
                            &p.schema,
                            w,
                            edit,
                            vec![Value::Id(id), t(&format!("v{batch}-{i}"))],
                            NOW,
                            NOW,
                        )?;
                    }
                    Ok::<_, ExecError>(())
                })
                .unwrap();
        }
        let took = began.elapsed();
        let size = std::fs::metadata(dir.join("db.redb")).unwrap().len();
        println!(
            "history={:5}: 100000 updates in {:.3} s, {:.0} updates/s, data file {} MB",
            !with.is_empty(),
            took.as_secs_f64(),
            100_000.0 / took.as_secs_f64(),
            size >> 20
        );
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn an_upsert_writes_insert_then_update_and_nothing_when_unchanged() {
    let p = program(
        "table notes (id id primary key, slug text not null, title text not null, unique (slug)) with history;",
        "action put(s text, v text) as begin
  insert into notes (slug, title) values (:s, :v) on conflict (slug) do update set title = excluded.title;
end;
policy put: operator;
view hist(id id) as select h.kind, h.title from history(notes) h where h.row_id = :id order by h.id page 50;
policy hist: operator;",
    );
    let dir = std::env::temp_dir().join(format!("lingot-exec-hist-upsert-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (s, _) = open(&dir.join("db.redb"), &p, Mode::Apply).unwrap();
    let put = &p.actions[p.action("put").unwrap()];
    for v in ["a", "b", "b"] {
        s.write(true, |w| {
            run_action_operator(&p.schema, w, put, vec![t("k"), t(v)], NOW, NOW)
        })
        .unwrap();
    }
    assert_eq!(
        hist(&s, &p, 1),
        vec![vec![t("insert"), t("a")], vec![t("update"), t("b")]]
    );
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

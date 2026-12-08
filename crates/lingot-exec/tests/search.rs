//! Recherche plein texte (8 décembre 2026), sans serveur : l'index suit
//! chaque écriture dans sa transaction (insertion, modification,
//! suppression, cascade, action défaite), la recherche trouve les mots sans
//! accents ni casse, le dernier mot comme début de mot, classe par
//! pertinence, pagine, et reste bornée : l'intersection suit le mot le plus
//! rare, le budget de lecture coupe le reste.

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::{ExecError, ViewResult, run_action, run_view};
use lingot_store::{Author, Reader, Store, WriteError, insert_row};
use std::ops::Bound;
use std::sync::Mutex;

const TOML: &str = "name = \"fts\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/f.redb\"\n";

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
  body text
);
predicate owns(b id) as exists (select 1 from books x where x.id = :b and x.owner = session.user_id);
predicate owns_note(n id) as
  exists (select 1 from notes x join books b on b.id = x.book_id where x.id = :n and b.owner = session.user_id);
page \"/login\" () render \"login.html\";

action new_book(name text) as begin
  let b = insert into books (name) values (:name) returning id;
  return :b as id;
end;
policy new_book: authenticated;

action add_note(book_id id, title text, body text = null) as begin
  let n = insert into notes (book_id, title, body) values (:book_id, :title, :body) returning id;
  return :n as id;
end;
policy add_note: owns(:book_id);

action edit(id id, title text, body text = null) as begin
  update notes set title = :title, body = :body where id = :id;
  check length(:title) <= 40 else 'too_long';
end;
policy edit: owns_note(:id);

action move_note(id id, book_id id) as begin
  update notes set book_id = :book_id where id = :id;
end;
policy move_note: owns_note(:id) and owns(:book_id);

action remove(id id) as begin
  delete from notes where id = :id;
end;
policy remove: owns_note(:id);

action drop_book(book_id id) as begin
  delete from books where id = :book_id;
end;
policy drop_book: owns(:book_id);

view find(book_id id, q text) as
  select n.id, n.title from notes n
  where n.book_id = :book_id and matches(n.title, n.body, :q)
  order by rank desc, n.id desc page 3;
policy find: owns(:book_id);

view newest(book_id id, q text) as
  select n.id, n.title from notes n
  where n.book_id = :book_id and matches(n.title, n.body, :q)
  order by n.id desc page 3;
policy newest: owns(:book_id);
";

const NOW: i64 = 1_800_000_000_000_000;

/// Le budget de lecture est global au processus : les essais qui le
/// changent ne courent pas en même temps que les autres.
static BUDGET: Mutex<()> = Mutex::new(());

struct App {
    p: Program,
    store: Store,
    _dir: std::path::PathBuf,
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
    let dir = std::env::temp_dir().join(format!("lingot-exec-fts-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("db.redb"), &p.schema.trees, 16 << 20).unwrap();
    App { p, store, _dir: dir }
}

fn t(s: &str) -> Value {
    Value::text(s)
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
    fn run(&self, name: &str, params: &[Value], user: u64) -> Result<Vec<Value>, ExecError> {
        let a = &self.p.actions[self.p.action(name).unwrap()];
        self.store.write(true, |w| {
            run_action(&self.p.schema, w, a, params.to_vec(), Some(user), NOW)
        })
    }
    fn note(&self, user: u64, book: u64, title: &str, body: Option<&str>) -> u64 {
        let body = body.map_or(Value::Null, t);
        id(&self.run("add_note", &[Value::Id(book), t(title), body], user).unwrap())
    }
    fn view(&self, view: &str, user: u64, book: u64, q: &str, cursor: Option<&str>) -> Result<ViewResult, ExecError> {
        let v = &self.p.views[self.p.view(view).unwrap()];
        let r = self.store.read().unwrap();
        run_view(&self.p.schema, &r, v, &[Value::Id(book), t(q)], Some(user), cursor, NOW)
    }
    /// Toutes les lignes trouvées, page après page : leurs `id`.
    fn ids(&self, view: &str, user: u64, book: u64, q: &str) -> Vec<u64> {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let page = self.view(view, user, book, q, cursor.as_deref()).unwrap();
            out.extend(page.rows.iter().map(|r| id(r)));
            match page.next_cursor {
                Some(c) => cursor = Some(c),
                None => return out,
            }
        }
    }
    /// Contenu de l'index de recherche de `notes`.
    fn index(&self) -> Vec<(Vec<u8>, Vec<u8>)> {
        let notes = &self.p.schema.tables[self.p.schema.table("notes").unwrap()];
        let tree = notes.searches[0].tree;
        let r = self.store.read().unwrap();
        let mut out = Vec::new();
        r.scan(tree, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
            out.push((k.to_vec(), v.to_vec()));
            Ok(true)
        })
        .unwrap();
        out
    }
}

#[test]
fn words_are_found_without_case_or_accents_and_the_last_as_a_prefix() {
    let _g = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let a = app("words");
    let bob = a.user("bob@example.org");
    let book = id(&a.run("new_book", &[t("B")], bob).unwrap());
    let n1 = a.note(bob, book, "Été à Paris", Some("Le CHAT dort."));
    let n2 = a.note(bob, book, "Hiver", Some("Un chaton, un chien."));
    let n3 = a.note(bob, book, "Courses", None);
    assert_eq!(a.ids("newest", bob, book, "ete"), [n1]);
    assert_eq!(a.ids("newest", bob, book, "ÉTÉ paris"), [n1]);
    // Dernier mot : un début de mot.
    assert_eq!(a.ids("newest", bob, book, "cha"), [n2, n1]);
    assert_eq!(a.ids("newest", bob, book, "chat"), [n2, n1]);
    // Les mots entiers, tous présents.
    assert_eq!(a.ids("newest", bob, book, "chat dort"), [n1]);
    // Le dernier mot, début de mot : `chat` trouve `chaton`.
    assert_eq!(a.ids("newest", bob, book, "chien chat"), [n2]);
    assert!(a.ids("newest", bob, book, "chien dort").is_empty());
    assert_eq!(a.ids("newest", bob, book, "chaton chien"), [n2]);
    // Un mot entier n'est pas un début : `chat` ne trouve pas `chaton`.
    assert_eq!(a.ids("newest", bob, book, "chat paris"), [n1]);
    assert_eq!(a.ids("newest", bob, book, "courses"), [n3]);
    // Rien à chercher : aucune ligne.
    assert!(a.ids("newest", bob, book, "").is_empty());
    assert!(a.ids("newest", bob, book, "a , b").is_empty());
    assert!(a.ids("newest", bob, book, "inconnu").is_empty());
    // Trop de mots.
    let many: Vec<String> = (0..17).map(|i| format!("w{i}")).collect();
    assert_eq!(
        a.view("newest", bob, book, &many.join(" "), None).err(),
        Some(ExecError::Failed("too_costly".into()))
    );
}

#[test]
fn rank_puts_the_title_first_and_pages_by_cursor() {
    let _g = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let a = app("rank");
    let bob = a.user("bob@example.org");
    let book = id(&a.run("new_book", &[t("B")], bob).unwrap());
    let body_once = a.note(bob, book, "un", Some("jardin"));
    let title = a.note(bob, book, "Jardin", None);
    let body_many = a.note(bob, book, "deux", Some("jardin jardin jardin jardin jardin"));
    let title_and_body = a.note(bob, book, "Jardin", Some("le jardin"));
    let body_once_2 = a.note(bob, book, "trois", Some("Jardins"));
    // Titre et corps : 2 + 1 ; corps répété : plafonné à 3 ; titre : 2 ;
    // corps une fois : 1, le plus récent d'abord.
    let ranked = a.ids("find", bob, book, "jardin");
    assert_eq!(ranked, [title_and_body, body_many, title, body_once_2, body_once]);
    // Pages de 3, curseur : la suite exacte, sans doublon.
    let first = a.view("find", bob, book, "jardin", None).unwrap();
    assert_eq!(first.rows.len(), 3);
    let next = first.next_cursor.unwrap();
    let second = a.view("find", bob, book, "jardin", Some(&next)).unwrap();
    assert_eq!(
        second.rows.iter().map(|r| id(r)).collect::<Vec<_>>(),
        [body_once_2, body_once]
    );
    assert!(second.next_cursor.is_none());
    // Le plus récent d'abord : l'ordre des `id`.
    assert_eq!(
        a.ids("newest", bob, book, "jardin"),
        [body_once_2, title_and_body, body_many, title, body_once]
    );
    // Un curseur d'une vue ne vaut pas pour l'autre.
    let recent = a
        .view("newest", bob, book, "jardin", None)
        .unwrap()
        .next_cursor
        .unwrap();
    assert_eq!(
        a.view("find", bob, book, "jardin", Some(&recent)).err(),
        Some(ExecError::BadCursor)
    );
}

#[test]
fn the_index_follows_every_write_in_its_transaction() {
    let _g = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let a = app("writes");
    let bob = a.user("bob@example.org");
    let book = id(&a.run("new_book", &[t("B")], bob).unwrap());
    let other = id(&a.run("new_book", &[t("C")], bob).unwrap());
    let n = a.note(bob, book, "pomme", Some("poire"));
    let m = a.note(bob, book, "pomme", None);
    // Modification : l'ancien mot disparaît, le nouveau se trouve.
    a.run("edit", &[Value::Id(n), t("prune"), t("poire")], bob).unwrap();
    assert_eq!(a.ids("newest", bob, book, "pomme"), [m]);
    assert_eq!(a.ids("newest", bob, book, "prune"), [n]);
    assert_eq!(a.ids("newest", bob, book, "poire"), [n]);
    // Une action défaite ne change pas l'index.
    let long = "x".repeat(50);
    let err = a.run("edit", &[Value::Id(n), t(&format!("cerise {long}")), Value::Null], bob);
    assert_eq!(err.err(), Some(ExecError::Failed("too_long".into())));
    assert!(a.ids("newest", bob, book, "cerise").is_empty());
    assert_eq!(a.ids("newest", bob, book, "prune"), [n]);
    // Changement de partition : la note se cherche dans son nouveau carnet.
    a.run("move_note", &[Value::Id(n), Value::Id(other)], bob).unwrap();
    assert!(a.ids("newest", bob, book, "prune").is_empty());
    assert_eq!(a.ids("newest", bob, other, "prune"), [n]);
    // Suppression, puis cascade : plus aucune entrée.
    a.run("remove", &[Value::Id(m)], bob).unwrap();
    assert!(a.ids("newest", bob, book, "pomme").is_empty());
    assert!(!a.index().is_empty());
    a.run("drop_book", &[Value::Id(other)], bob).unwrap();
    assert!(a.index().is_empty(), "{:?}", a.index());
}

#[test]
fn a_rebuilt_index_equals_the_one_kept_by_writes() {
    let _g = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let a = app("rebuild");
    let bob = a.user("bob@example.org");
    let book = id(&a.run("new_book", &[t("B")], bob).unwrap());
    for i in 0..50 {
        let n = a.note(
            bob,
            book,
            &format!("note {i} Été"),
            Some(&format!("corps {} chat chat", i % 7)),
        );
        if i % 5 == 0 {
            a.run("edit", &[Value::Id(n), t(&format!("titre {i}")), t("autre chose")], bob)
                .unwrap();
        }
    }
    let kept = a.index();
    let notes = &a.p.schema.tables[a.p.schema.table("notes").unwrap()];
    a.store
        .write(true, |w| {
            lingot_store::import::rebuild_table_indexes(w, notes).map_err(|_| WriteError::TooCostly)
        })
        .unwrap();
    assert_eq!(a.index(), kept);
}

#[test]
fn an_import_fills_the_search_index() {
    let _g = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let a = app("import");
    let csv = a._dir.join("csv");
    std::fs::create_dir_all(&csv).unwrap();
    std::fs::write(
        csv.join("auth_user.csv"),
        "id,email,password\n1,bob@example.org,motdepasse\n",
    )
    .unwrap();
    std::fs::write(csv.join("books.csv"), "id,owner,name\n4,1,B\n").unwrap();
    std::fs::write(
        csv.join("notes.csv"),
        "id,book_id,title,body\n10,4,Été,un chat\n11,4,Hiver,\"chat, chien\"\n",
    )
    .unwrap();
    let hash = |pw: &[String]| pw.iter().map(|_| "h".to_string()).collect::<Vec<_>>();
    lingot_store::import::import_dir(&a.store, &a.p.schema, &csv, &hash).unwrap();
    assert_eq!(a.ids("newest", 1, 4, "chat"), [11, 10]);
    assert_eq!(a.ids("newest", 1, 4, "ete"), [10]);
    let imported = a.index();
    let notes = &a.p.schema.tables[a.p.schema.table("notes").unwrap()];
    a.store
        .write(true, |w| {
            lingot_store::import::rebuild_table_indexes(w, notes).map_err(|_| WriteError::TooCostly)
        })
        .unwrap();
    assert_eq!(a.index(), imported);
}

#[test]
fn the_rarest_word_drives_and_the_budget_cuts_the_rest() {
    let _g = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let a = app("rare");
    let bob = a.user("bob@example.org");
    let book = id(&a.run("new_book", &[t("B")], bob).unwrap());
    let ti = a.p.schema.table("notes").unwrap();
    // 3 000 notes avec `commun`, dont 3 avec `rare` ; 40 mots en `pre…`.
    let mut rares = Vec::new();
    a.store
        .write(true, |w| {
            w.set_author(Some(Author {
                user: None,
                action: "test".into(),
                at: NOW,
            }));
            for i in 0..3000u64 {
                let body = if i % 1000 == 7 {
                    "commun rare".to_string()
                } else {
                    format!("commun pre{} filler", i % 40)
                };
                let mut vals = vec![Value::Null, Value::Id(book), t("note"), t(&body)];
                let id = insert_row(w, &a.p.schema, ti, &mut vals, false)?.unwrap();
                if i % 1000 == 7 {
                    rares.push(id);
                }
            }
            Ok::<_, WriteError>(())
        })
        .unwrap();
    rares.reverse();
    let page = a.view("newest", bob, book, "commun rare", None).unwrap();
    assert_eq!(page.rows.iter().map(|r| id(r)).collect::<Vec<_>>(), rares);
    assert!(
        page.rows_read < 100,
        "the rare word drives: {} rows read",
        page.rows_read
    );
    // Classées : toutes les lignes trouvées sont lues, pas plus.
    let ranked = a.view("find", bob, book, "commun rare", None).unwrap();
    assert_eq!(ranked.rows.len(), 3);
    assert!(ranked.rows_read < 100, "{}", ranked.rows_read);
    // Un début de mot qui couvre plus de 32 mots est vérifié sur la ligne.
    let p = a.view("newest", bob, book, "filler pre", None).unwrap();
    assert_eq!(p.rows.len(), 3);
    assert!(p.rows_read < 80, "{}", p.rows_read);
    // Une page des plus récentes lit peu, même pour un mot fréquent.
    let p = a.view("newest", bob, book, "commun", None).unwrap();
    assert_eq!(p.rows.len(), 3);
    assert!(p.rows_read < 20, "{}", p.rows_read);
    // Classer un mot fréquent lit toutes ses lignes : le budget coupe.
    let full = a.view("find", bob, book, "commun", None).unwrap();
    assert!(full.rows_read >= 3000, "{}", full.rows_read);
    lingot_exec::set_row_budget(2000);
    let cut = a.view("find", bob, book, "commun", None);
    lingot_exec::set_row_budget(lingot_exec::ROW_BUDGET_DEFAULT);
    assert_eq!(cut.err(), Some(ExecError::Failed("too_costly".into())));
}

#[test]
fn a_search_reads_only_what_its_policy_admits() {
    let _g = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let a = app("policy");
    let bob = a.user("bob@example.org");
    let mallory = a.user("mallory@example.org");
    let bb = id(&a.run("new_book", &[t("B")], bob).unwrap());
    let mb = id(&a.run("new_book", &[t("M")], mallory).unwrap());
    let secret = a.note(bob, bb, "secret", Some("code 1234"));
    a.note(mallory, mb, "secret", Some("autre"));
    assert_eq!(a.ids("find", bob, bb, "secret"), [secret]);
    // Mallory ne désigne pas le carnet de Bob ; le sien ne contient pas la
    // note de Bob.
    assert_eq!(
        a.view("find", mallory, bb, "secret", None).err(),
        Some(ExecError::Forbidden)
    );
    assert!(a.ids("find", mallory, mb, "1234").is_empty());
}

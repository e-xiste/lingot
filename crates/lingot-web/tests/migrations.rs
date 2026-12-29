//! Migrations de schéma, de bout en bout : une base montée avec une source A
//! et des lignes, puis une source B ; la migration est appliquée ou refusée,
//! et la base est relue par les vues de l'application servie.
//!
//! Chaque test a son dossier ; la base n'est ouverte que par un magasin à la
//! fois, comme par des démarrages successifs de `lingot`.

use lingot_check::ir::Program;
use lingot_store::Store;
use lingot_store::migrate::recorded_model;
use lingot_store::schema::TREE_META;
use lingot_web::app::App;
use lingot_web::{Migration, Refusal, SchemaMode};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TOML: &str = "name = \"mig\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/mig.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";
const SECRET: &str = "s3cret-de-test";

/// Les tables de la source A.
const TABLES: &str = "enum color ('red', 'blue');
table lists (id id primary key, name text not null);
table tags (id id primary key, label text not null);
table notes (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  title text not null,
  body text,
  color color not null default 'red',
  ref_id id
);
";

/// Colonnes que la vue `notes_all` lit en plus de `id` et du titre.
const COLS: &str = ", n.body, n.color, n.ref_id";

/// Une application sur `tables` : la table des notes s'appelle `notes`, son
/// titre `title`, et `notes_all` lit en plus `cols`.
fn app(tables: &str, notes: &str, title: &str, cols: &str, extra: &str) -> String {
    format!(
        "{tables}
view notes_all() as select n.id, n.{title} as title{cols} from {notes} n order by n.id limit 50;
policy notes_all: operator;
expose view notes_all as get \"/_test/notes\" rows only;
view notes_of(list_id id) as
  select n.id, n.{title} as title from {notes} n where n.list_id = :list_id order by n.id limit 50;
policy notes_of: operator;
expose view notes_of as get \"/_test/lists/{{list_id}}/notes\" rows only;
action add_note(list_id id, title text) as
begin
  let id = insert into {notes} (list_id, {title}) values (:list_id, :title) returning id;
  return :id as id;
end;
policy add_note: operator;
expose action add_note as post \"/_test/notes\";
page \"/login\" () render \"login.html\";
{extra}"
    )
}

fn source_a() -> String {
    app(TABLES, "notes", "title", COLS, "")
}

/// Remplace un morceau de la source, qui doit s'y trouver.
fn swap(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "`{from}` is not in the source");
    text.replace(from, to)
}

/// Ce que `notes_all` rend sur la source A après `seed`.
const ROWS_A: &str = "{\"rows\":[{\"id\":1,\"title\":\"a\",\"body\":\"x\",\"color\":\"red\",\"ref_id\":null},{\"id\":2,\"title\":\"b\",\"body\":null,\"color\":\"blue\",\"ref_id\":1},{\"id\":3,\"title\":\"c\",\"body\":\"z\",\"color\":\"red\",\"ref_id\":9}]}";

struct Case {
    dir: PathBuf,
}

struct Served {
    port: u16,
    app: Arc<App>,
    store: Arc<Store>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Served {
    async fn get(&self, path: &str) -> String {
        let (status, body) = send(self.port, "GET", path, "").await;
        assert_eq!(status, 200, "{path}: {body}");
        body
    }

    /// Ajoute une note par l'action exposée ; rend son identifiant.
    async fn add(&self, list: u64, title: &str) -> u64 {
        let body = format!("{{\"list_id\":{list},\"title\":\"{title}\"}}");
        let (status, body) = send(self.port, "POST", "/_test/notes", &body).await;
        assert_eq!(status, 200, "{body}");
        body.trim_start_matches("{\"id\":")
            .trim_end_matches('}')
            .parse()
            .unwrap_or_else(|_| panic!("no id in {body}"))
    }

    /// Arrête le serveur et rend la base : le magasin est fermé au retour.
    async fn stop(self) {
        self.server.abort();
        let _ = self.server.await;
        drop(self.app);
        for _ in 0..500 {
            if Arc::strong_count(&self.store) == 1 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the store is still in use");
    }
}

async fn send(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\nx-test-token: {SECRET}\r\n"
    );
    if !body.is_empty() {
        req.push_str(&format!(
            "content-type: application/json\r\ncontent-length: {}\r\n",
            body.len()
        ));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

impl Case {
    fn new(name: &str) -> Case {
        let dir = std::env::temp_dir().join(format!("lingot-web-migrations-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("templates")).unwrap();
        std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
        std::fs::write(dir.join("templates/login.html"), "<p>login</p>").unwrap();
        Case { dir }
    }

    /// Écrit la source et la vérifie.
    fn load(&self, source: &str) -> Program {
        std::fs::write(self.dir.join("app.lingot"), source).unwrap();
        lingot_web::load_program(&self.dir).unwrap_or_else(|e| panic!("{e}"))
    }

    fn open(&self, program: &Program) -> Store {
        Store::open(&self.dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap()
    }

    /// Monte la base avec la source A : deux listes, deux étiquettes, trois
    /// notes. La note 2 n'a pas de corps ; la note 3 porte `ref_id = 9`, qui
    /// n'est l'identifiant d'aucune liste.
    fn seed(&self) {
        let program = self.load(&source_a());
        let store = self.open(&program);
        lingot_web::sync_schema(&store, &program, false).unwrap();
        let csv = self.dir.join("csv");
        std::fs::create_dir_all(&csv).unwrap();
        std::fs::write(csv.join("lists.csv"), "id,name\n1,home\n2,work\n").unwrap();
        std::fs::write(csv.join("tags.csv"), "id,label\n1,x\n2,y\n").unwrap();
        std::fs::write(
            csv.join("notes.csv"),
            "id,list_id,title,body,color,ref_id\n1,1,a,x,red,\n2,1,b,,blue,1\n3,2,c,z,red,9\n",
        )
        .unwrap();
        lingot_store::import::import_dir(&store, &program.schema, &csv, &|pw| {
            pw.iter().map(|_| "x".to_string()).collect()
        })
        .unwrap();
    }

    /// `lingot migrate` (ou `--dry-run`) avec cette source.
    fn migrate(&self, source: &str, mode: SchemaMode) -> Result<Migration, Refusal> {
        let program = self.load(source);
        let store = self.open(&program);
        lingot_web::migrate_schema(&store, &program, mode)
    }

    /// Le plan appliqué par `lingot migrate`.
    fn applied(&self, source: &str) -> Vec<String> {
        let done = self
            .migrate(source, SchemaMode::Apply)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(done.applied);
        done.plan
    }

    /// Le refus de `lingot migrate`, après quoi `--dry-run` refuse de même.
    fn refused(&self, source: &str) -> Refusal {
        let e = self.migrate(source, SchemaMode::Apply).unwrap_err();
        assert!(!e.fix.is_empty(), "{e}");
        assert_eq!(self.migrate(source, SchemaMode::DryRun).unwrap_err(), e);
        e
    }

    /// `lingot serve` avec cette source : démarre sans migrer, ou refuse.
    async fn serve(&self, source: &str) -> Result<Served, String> {
        let program = self.load(source);
        let store = Arc::new(self.open(&program));
        lingot_web::sync_schema(&store, &program, false)?;
        let app = App::with_operator(store.clone(), program, None, false, Some(SECRET.to_string())).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
        Ok(Served {
            port,
            app,
            store,
            server,
        })
    }

    /// Sert la source, lit un chemin, arrête le serveur.
    async fn read(&self, source: &str, path: &str) -> String {
        let s = self.serve(source).await.unwrap_or_else(|e| panic!("{e}"));
        let body = s.get(path).await;
        s.stop().await;
        body
    }

    /// La base est telle que `seed` l'a laissée : la source A la sert sans
    /// rien migrer, avec ses lignes, ses index et son compteur.
    async fn intact(&self) {
        let s = self.serve(&source_a()).await.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(s.get("/_test/notes").await, ROWS_A);
        assert_eq!(
            s.get("/_test/lists/1/notes").await,
            "{\"rows\":[{\"id\":1,\"title\":\"a\"},{\"id\":2,\"title\":\"b\"}]}"
        );
        assert_eq!(s.add(2, "d").await, 4);
        s.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn added_columns_take_their_default_or_null() {
    let c = Case::new("add");
    c.seed();
    let tables = swap(
        TABLES,
        "  ref_id id\n",
        "  ref_id id,\n  priority int not null default 3,\n  memo text,\n  seen date not null default today()\n",
    );
    let b = app(&tables, "notes", "title", ", n.priority, n.memo, n.color", "");

    // `lingot serve` ne migre jamais : il montre le plan et la commande.
    let e = c.serve(&b).await.err().unwrap();
    assert!(e.contains("differ from the tables of the data file"), "{e}");
    assert!(
        e.contains("add column notes.priority int not null default 3 (3 rows)"),
        "{e}"
    );
    assert!(e.contains("fix: run `lingot migrate <app>`"), "{e}");

    // `--dry-run` : le plan, vérifié sur les lignes, rien d'écrit.
    let plan = [
        "add column notes.priority int not null default 3 (3 rows)",
        "add column notes.memo text (3 rows)",
        "add column notes.seen date not null default today() (3 rows)",
    ];
    let dry = c.migrate(&b, SchemaMode::DryRun).unwrap();
    assert_eq!(dry.plan, plan);
    assert!(!dry.applied);
    assert!(c.serve(&b).await.is_err(), "a dry run writes nothing");

    assert_eq!(c.applied(&b), plan);
    assert_eq!(
        c.read(&b, "/_test/notes").await,
        "{\"rows\":[{\"id\":1,\"title\":\"a\",\"priority\":3,\"memo\":null,\"color\":\"red\"},{\"id\":2,\"title\":\"b\",\"priority\":3,\"memo\":null,\"color\":\"blue\"},{\"id\":3,\"title\":\"c\",\"priority\":3,\"memo\":null,\"color\":\"red\"}]}"
    );
    // Rien à refaire.
    let again = c.migrate(&b, SchemaMode::Apply).unwrap();
    assert_eq!((again.plan.len(), again.applied), (0, false));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_not_null_column_needs_a_usable_default() {
    let c = Case::new("add-not-null");
    c.seed();
    for (column, value) in [
        ("rank int not null", "1"),
        ("author id not null default session.user_id", ":list_id"),
    ] {
        let tables = swap(TABLES, "  ref_id id\n", &format!("  ref_id id,\n  {column}\n"));
        let name = column.split(' ').next().unwrap();
        // L'action donne une valeur à la colonne : seules les lignes déjà là
        // n'en ont pas.
        let b = swap(
            &app(&tables, "notes", "title", COLS, ""),
            "(list_id, title) values (:list_id, :title)",
            &format!("(list_id, title, {name}) values (:list_id, :title, {value})"),
        );
        let e = c.refused(&b);
        assert!(e.message.contains("`not null` without a default"), "{e}");
        assert!(
            e.fix.contains("not null default <literal>") && e.fix.contains("without `not null`"),
            "{e}"
        );
    }
    c.intact().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_column_must_be_declared() {
    let c = Case::new("drop-column");
    c.seed();
    let tables = swap(TABLES, "  body text,\n", "");
    let cols = ", n.color, n.ref_id";
    let e = c.refused(&app(&tables, "notes", "title", cols, ""));
    assert!(
        e.message.contains("column `notes.body` is in the data file (3 rows)"),
        "{e}"
    );
    assert!(
        e.fix.contains("`migrate drop column notes.body;`")
            && e.fix.contains("`migrate rename column notes.body to <new_name>;`"),
        "{e}"
    );

    let declared = app(&tables, "notes", "title", cols, "migrate drop column notes.body;");
    assert_eq!(c.applied(&declared), ["drop column notes.body (3 rows)"]);
    assert_eq!(
        c.read(&declared, "/_test/notes").await,
        "{\"rows\":[{\"id\":1,\"title\":\"a\",\"color\":\"red\",\"ref_id\":null},{\"id\":2,\"title\":\"b\",\"color\":\"blue\",\"ref_id\":1},{\"id\":3,\"title\":\"c\",\"color\":\"red\",\"ref_id\":9}]}"
    );

    // La déclaration reste dans la source : déjà appliquée, elle est ignorée.
    let later = app(
        &swap(
            &tables,
            "  ref_id id\n",
            "  ref_id id,\n  pinned bool not null default false\n",
        ),
        "notes",
        "title",
        ", n.pinned",
        "migrate drop column notes.body;",
    );
    assert_eq!(
        c.applied(&later),
        ["add column notes.pinned bool not null default false (3 rows)"]
    );
    assert!(
        c.read(&later, "/_test/notes")
            .await
            .contains("{\"id\":3,\"title\":\"c\",\"pinned\":false}")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn renamed_table_and_column_keep_rows_counter_and_indexes() {
    let c = Case::new("rename");
    c.seed();
    let tables = swap(
        &swap(TABLES, "table notes (", "table memos ("),
        "  title text not null,",
        "  name text not null,",
    );
    // Sans déclaration, un renommage est une disparition.
    let e = c.refused(&app(&tables, "memos", "name", COLS, ""));
    assert!(e.message.contains("table `notes` is in the data file (3 rows)"), "{e}");
    assert!(
        e.fix.contains("`migrate drop table notes;`") && e.fix.contains("`migrate rename table notes to <new_name>;`"),
        "{e}"
    );
    let e = c.refused(&app(
        &tables,
        "memos",
        "name",
        COLS,
        "migrate rename table notes to memos;",
    ));
    assert!(
        e.fix.contains("`migrate rename column memos.title to <new_name>;`"),
        "{e}"
    );

    let b = app(
        &tables,
        "memos",
        "name",
        COLS,
        "migrate rename table notes to memos;\nmigrate rename column memos.title to name;",
    );
    assert_eq!(
        c.applied(&b),
        [
            "rename table notes to memos (3 rows)",
            "rename column memos.title to name (3 rows)"
        ]
    );
    let s = c.serve(&b).await.unwrap();
    // Les données.
    assert_eq!(s.get("/_test/notes").await, ROWS_A);
    // L'index de `list_id`, reconstruit sous le nouveau nom.
    assert_eq!(
        s.get("/_test/lists/1/notes").await,
        "{\"rows\":[{\"id\":1,\"title\":\"a\"},{\"id\":2,\"title\":\"b\"}]}"
    );
    // Le compteur : l'insertion suivante reçoit l'identifiant suivant.
    assert_eq!(s.add(1, "d").await, 4);
    assert_eq!(
        s.get("/_test/lists/1/notes").await,
        "{\"rows\":[{\"id\":1,\"title\":\"a\"},{\"id\":2,\"title\":\"b\"},{\"id\":4,\"title\":\"d\"}]}"
    );
    s.stop().await;
    // La suppression en cascade suit aussi la table renommée : rien à migrer
    // au démarrage suivant.
    let again = c.migrate(&b, SchemaMode::Apply).unwrap();
    assert!(again.plan.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_table_must_be_declared() {
    let c = Case::new("drop-table");
    c.seed();
    let tables = swap(TABLES, "table tags (id id primary key, label text not null);\n", "");
    let e = c.refused(&app(&tables, "notes", "title", COLS, ""));
    assert!(e.message.contains("table `tags` is in the data file (2 rows)"), "{e}");
    assert!(e.fix.contains("`migrate drop table tags;`"), "{e}");

    let b = app(&tables, "notes", "title", COLS, "migrate drop table tags;");
    assert_eq!(c.applied(&b), ["drop table tags (2 rows)"]);
    assert_eq!(c.read(&b, "/_test/notes").await, ROWS_A);
    // Déclarée de nouveau, la table est neuve : vide.
    assert_eq!(c.applied(&source_a()), ["create table tags"]);
    c.intact().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn not_null_is_checked_on_every_row() {
    let c = Case::new("not-null");
    c.seed();
    // `body` est nul dans la note 2.
    let strict = swap(
        &app(
            &swap(TABLES, "  body text,", "  body text not null,"),
            "notes",
            "title",
            COLS,
            "",
        ),
        "(list_id, title) values (:list_id, :title)",
        "(list_id, title, body) values (:list_id, :title, 'x')",
    );
    let e = c.refused(&strict);
    assert!(
        e.message.contains("`notes.body` becomes `not null`") && e.message.contains("id 2"),
        "{e}"
    );
    assert_eq!(e.plan, ["set not null notes.body (3 rows checked)"]);
    c.intact().await;
    // `not null` retiré : rien à vérifier.
    let relaxed = app(
        &swap(TABLES, "  title text not null,", "  title text,"),
        "notes",
        "title",
        COLS,
        "",
    );
    assert_eq!(c.applied(&relaxed), ["drop not null notes.title"]);
    // Remis : toutes les lignes ont un titre.
    assert_eq!(c.applied(&source_a()), ["set not null notes.title (4 rows checked)"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_enum_grows_at_its_end_only() {
    let c = Case::new("enum");
    c.seed();
    for values in ["'blue', 'red'", "'red', 'green', 'blue'", "'red'", "'red', 'navy'"] {
        let tables = swap(TABLES, "'red', 'blue'", values);
        let e = c.refused(&app(&tables, "notes", "title", COLS, ""));
        assert!(e.message.contains("enum `color` changes or reorders"), "{values}: {e}");
        assert!(e.fix.contains("enum color ('red', 'blue', ...);"), "{e}");
    }
    let b = app(
        &swap(TABLES, "'red', 'blue'", "'red', 'blue', 'green'"),
        "notes",
        "title",
        COLS,
        "",
    );
    assert_eq!(c.applied(&b), ["extend enum color with 'green'"]);
    assert_eq!(c.read(&b, "/_test/notes").await, ROWS_A);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_foreign_key_is_checked_on_every_row() {
    let c = Case::new("foreign-key");
    c.seed();
    // La note 3 porte `ref_id = 9` : aucune liste 9.
    let e = c.refused(&app(
        &swap(
            TABLES,
            "  ref_id id\n",
            "  ref_id id references lists(id) on delete cascade\n",
        ),
        "notes",
        "title",
        COLS,
        "",
    ));
    assert!(
        e.message.contains("`notes.ref_id` references `lists`") && e.message.contains("id 3 (ref_id = 9)"),
        "{e}"
    );
    assert_eq!(
        e.plan,
        [
            "add foreign key notes.ref_id -> lists (3 rows checked)",
            "rebuild indexes of notes (3 rows)"
        ]
    );
    c.intact().await;
    // Vers les notes, toutes les valeurs existent... sauf 9 encore.
    let e = c.refused(&app(
        &swap(
            TABLES,
            "  ref_id id\n",
            "  ref_id id references notes(id) on delete cascade\n",
        ),
        "notes",
        "title",
        COLS,
        "",
    ));
    assert!(e.message.contains("id 3 (ref_id = 9)"), "{e}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_unique_constraint_is_checked_on_every_row() {
    let c = Case::new("unique");
    c.seed();
    // Deux notes dans la liste 1.
    let e = c.refused(&app(
        &swap(TABLES, "  ref_id id\n", "  ref_id id,\n  unique (list_id)\n"),
        "notes",
        "title",
        COLS,
        "",
    ));
    assert!(
        e.message
            .contains("rows of `notes` violate unique (list_id), for example id 2"),
        "{e}"
    );
    c.intact().await;
    // Une contrainte que les lignes tiennent passe, et `lingot serve` la
    // refusait tant qu'elle n'était pas migrée.
    let b = app(
        &swap(TABLES, "  ref_id id\n", "  ref_id id,\n  unique (list_id, title)\n"),
        "notes",
        "title",
        COLS,
        "",
    );
    let e = c.serve(&b).await.err().unwrap();
    assert!(
        e.contains("rebuild indexes of notes (4 rows)") && e.contains("lingot migrate"),
        "{e}"
    );
    assert_eq!(c.applied(&b), ["rebuild indexes of notes (4 rows)"]);
    let s = c.serve(&b).await.unwrap();
    let (status, body) = send(s.port, "POST", "/_test/notes", "{\"list_id\":1,\"title\":\"a\"}").await;
    assert!(status >= 400 && body.contains("unique_violation"), "{status} {body}");
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_type_change_is_refused() {
    let c = Case::new("type");
    c.seed();
    let e = c.refused(&app(
        &swap(TABLES, "  body text,", "  body int,"),
        "notes",
        "title",
        COLS,
        "",
    ));
    assert!(
        e.message
            .contains("column `notes.body` changes type from `text` to `int`"),
        "{e}"
    );
    assert!(e.fix.contains("`migrate drop column notes.body;`"), "{e}");
    // `lingot dev` ne l'applique pas davantage.
    let program = c.load(&app(
        &swap(TABLES, "  body text,", "  body int,"),
        "notes",
        "title",
        COLS,
        "",
    ));
    let store = c.open(&program);
    assert!(lingot_web::sync_schema(&store, &program, true).is_err());
    drop(store);
    c.intact().await;
}

/// Un refus tardif, après que toutes les lignes ont été réécrites, une table
/// supprimée et une autre renommée : la transaction est abandonnée en entier.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_migration_changes_nothing() {
    let c = Case::new("atomic");
    c.seed();
    let tables = swap(
        &swap(
            &swap(TABLES, "table tags (id id primary key, label text not null);\n", ""),
            "table lists (",
            "table folders (",
        ),
        "  list_id id not null references lists(id) on delete cascade,\n  title text not null,\n  body text,",
        "  list_id id not null references folders(id) on delete cascade,\n  priority int not null default 1,\n  title text not null,",
    );
    let b = app(
        &swap(&tables, "  ref_id id\n", "  ref_id id,\n  unique (list_id)\n"),
        "notes",
        "title",
        ", n.priority",
        "migrate drop table tags;\nmigrate rename table lists to folders;\nmigrate drop column notes.body;",
    );
    let e = c.refused(&b);
    assert!(e.message.contains("violate unique (list_id)"), "{e}");
    assert_eq!(
        e.plan,
        [
            "drop table tags (2 rows)",
            "rename table lists to folders (2 rows)",
            "add column notes.priority int not null default 1 (3 rows)",
            "drop column notes.body (3 rows)"
        ]
    );
    // Le mode `dev` refuse de même, sans rien écrire.
    let program = c.load(&b);
    let store = c.open(&program);
    assert!(lingot_web::sync_schema(&store, &program, true).is_err());
    drop(store);
    c.intact().await;
    // Les étiquettes sont toujours là : la table supprimée ne l'a pas été.
    let program = c.load(&source_a());
    let store = c.open(&program);
    let model = recorded_model(&store).unwrap().unwrap();
    assert!(model.tables.iter().any(|t| t.name == "tags") && model.tables.iter().all(|t| t.name != "folders"));
    drop(store);

    // Sans la contrainte fautive, le même plan passe.
    let good = swap(&b, "  ref_id id,\n  unique (list_id)\n", "  ref_id id\n");
    assert_eq!(c.applied(&good).len(), 4);
    let s = c.serve(&good).await.unwrap();
    assert_eq!(
        s.get("/_test/notes").await,
        "{\"rows\":[{\"id\":1,\"title\":\"a\",\"priority\":1},{\"id\":2,\"title\":\"b\",\"priority\":1},{\"id\":3,\"title\":\"c\",\"priority\":1},{\"id\":4,\"title\":\"d\",\"priority\":1}]}"
    );
    assert_eq!(
        s.get("/_test/lists/2/notes").await,
        "{\"rows\":[{\"id\":3,\"title\":\"c\"},{\"id\":4,\"title\":\"d\"}]}"
    );
    assert_eq!(s.add(2, "e").await, 5);
    s.stop().await;
}

/// `lingot dev` applique la migration seul.
#[tokio::test(flavor = "multi_thread")]
async fn dev_mode_migrates_by_itself() {
    let c = Case::new("dev");
    c.seed();
    let b = app(
        &swap(
            TABLES,
            "  ref_id id\n",
            "  ref_id id,\n  stars int not null default 5\n",
        ),
        "notes",
        "title",
        ", n.stars",
        "",
    );
    let program = c.load(&b);
    let store = c.open(&program);
    assert!(lingot_web::sync_schema(&store, &program, false).is_err());
    lingot_web::sync_schema(&store, &program, true).unwrap();
    lingot_web::sync_schema(&store, &program, false).unwrap();
    drop(store);
    assert!(
        c.read(&b, "/_test/notes")
            .await
            .starts_with("{\"rows\":[{\"id\":1,\"title\":\"a\",\"stars\":5}")
    );
}

/// Une base écrite avant que Lingot n'enregistre le modèle : la même source
/// l'enregistre ; une autre est refusée tant qu'il manque.
#[tokio::test(flavor = "multi_thread")]
async fn a_data_file_without_recorded_model() {
    let c = Case::new("legacy");
    c.seed();
    let forget = |c: &Case| {
        let program = c.load(&source_a());
        let store = c.open(&program);
        store
            .write(true, |w| w.del(TREE_META, b"schema:model").map(|_| ()))
            .unwrap();
        assert!(recorded_model(&store).unwrap().is_none());
    };
    let b = app(
        &swap(
            TABLES,
            "  ref_id id\n",
            "  ref_id id,\n  stars int not null default 5\n",
        ),
        "notes",
        "title",
        ", n.stars",
        "",
    );

    forget(&c);
    for mode in [SchemaMode::Refuse, SchemaMode::DryRun, SchemaMode::Apply] {
        let e = c.migrate(&b, mode).unwrap_err();
        assert!(e.message.contains("differ from the tables of the data file"), "{e}");
        assert!(e.message.contains("before Lingot recorded the schema"), "{e}");
        assert!(
            e.fix.contains("serve the previous source once with this version"),
            "{e}"
        );
    }
    // La source précédente, servie une fois, enregistre le modèle.
    assert_eq!(c.read(&source_a(), "/_test/notes").await, ROWS_A);
    let program = c.load(&source_a());
    let store = c.open(&program);
    let model = recorded_model(&store).unwrap().unwrap();
    assert_eq!(model, lingot_store::migrate::Model::of(&program.schema));
    drop(store);
    // Après quoi la nouvelle source migre.
    assert_eq!(
        c.applied(&b),
        ["add column notes.stars int not null default 5 (3 rows)"]
    );
    assert!(
        c.read(&b, "/_test/notes")
            .await
            .contains("{\"id\":3,\"title\":\"c\",\"stars\":5}")
    );
}

/// Une base sans ligne n'a rien à migrer : elle prend le schéma de la source,
/// sans déclaration.
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_data_file_takes_the_schema_of_the_source() {
    let c = Case::new("empty");
    let program = c.load(&source_a());
    let store = c.open(&program);
    lingot_web::sync_schema(&store, &program, false).unwrap();
    drop(store);
    let tables = swap(
        &swap(TABLES, "table tags (id id primary key, label text not null);\n", ""),
        "  body text,",
        "  body int,",
    );
    let b = app(&tables, "notes", "title", COLS, "");
    assert_eq!(c.read(&b, "/_test/notes").await, "{\"rows\":[]}");
    let program = c.load(&b);
    let store = c.open(&program);
    assert_eq!(
        recorded_model(&store).unwrap().unwrap(),
        lingot_store::migrate::Model::of(&program.schema)
    );
}

/// Deux renommages successifs du même nom restent déclarés ensemble : une
/// base en retard d'une version ou de deux arrive au même schéma.
#[tokio::test(flavor = "multi_thread")]
async fn successive_renames_stay_declared_together() {
    let named = |col: &str| swap(TABLES, "  title text not null,", &format!("  {col} text not null,"));
    let first = "migrate rename column notes.title to name;";
    let both = "migrate rename column notes.title to name;\nmigrate rename column notes.name to label;";
    let last = app(&named("label"), "notes", "label", COLS, both);

    // Base restée deux versions en arrière.
    let c = Case::new("chain-two");
    c.seed();
    assert_eq!(c.applied(&last), ["rename column notes.title to label (3 rows)"]);
    assert_eq!(c.read(&last, "/_test/notes").await, ROWS_A);

    // Base qui a déjà reçu le premier renommage.
    let c = Case::new("chain-one");
    c.seed();
    c.applied(&app(&named("name"), "notes", "name", COLS, first));
    assert_eq!(c.applied(&last), ["rename column notes.name to label (3 rows)"]);
    assert_eq!(c.read(&last, "/_test/notes").await, ROWS_A);

    // Renommée puis supprimée : la suppression vaut pour l'ancien nom aussi.
    let c = Case::new("chain-drop");
    c.seed();
    let gone = app(
        &swap(TABLES, "  body text,\n", ""),
        "notes",
        "title",
        ", n.color, n.ref_id",
        "migrate rename column notes.body to text;\nmigrate drop column notes.text;",
    );
    assert_eq!(c.applied(&gone), ["drop column notes.body (3 rows)"]);
}

/// Mode `dev` : des écritures arrivent pendant qu'un rechargement migre la
/// base. Aucune ligne ne doit rester à l'ancien format (rapport n° 20).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_hot_migration_under_writes_leaves_no_old_row() {
    let c = Case::new("hot");
    c.seed();
    let s = c.serve(&source_a()).await.unwrap();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut writers = Vec::new();
    for w in 0..3 {
        let (port, stop) = (s.port, stop.clone());
        writers.push(tokio::spawn(async move {
            let mut ok = 0u64;
            let mut i = 0;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                i += 1;
                let body = format!("{{\"list_id\":1,\"title\":\"w{w}-{i}\"}}");
                if send(port, "POST", "/_test/notes", &body).await.0 == 200 {
                    ok += 1;
                }
            }
            ok
        }));
    }
    let with = |cols: &str| {
        app(
            &swap(TABLES, "  ref_id id\n", &format!("  ref_id id{cols}\n")),
            "notes",
            "title",
            "",
            "",
        )
    };
    tokio::time::sleep(Duration::from_millis(150)).await;
    // Trois migrations à chaud de suite, écritures en cours.
    for cols in [
        ",\n  a int not null default 1",
        ",\n  a int not null default 1,\n  b text",
        ",\n  b text",
    ] {
        let source = with(cols);
        let extra = if cols.contains(" a ") {
            ""
        } else {
            "migrate drop column notes.a;"
        };
        std::fs::write(c.dir.join("app.lingot"), format!("{source}{extra}")).unwrap();
        let (app, dir) = (s.app.clone(), c.dir.clone());
        tokio::task::spawn_blocking(move || lingot_web::reload(&app, &dir))
            .await
            .unwrap()
            .unwrap_or_else(|e| panic!("{e}"));
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut written = 0;
    for w in writers {
        written += w.await.unwrap();
    }
    assert!(written > 20, "only {written} writes went through");
    s.stop().await;
    // Une migration de plus relit et réécrit chaque ligne : elle compte
    // exactement les lignes acquittées, et aucune n'est illisible.
    let next = format!(
        "{}migrate drop column notes.a;",
        with(",\n  b text,\n  c int not null default 7")
    );
    assert_eq!(
        c.applied(&next),
        [format!(
            "add column notes.c int not null default 7 ({} rows)",
            written + 3
        )]
    );
}

/// Une colonne `decimal(s)` s'ajoute comme toute autre, avec son défaut
/// écrit à son échelle ; changer d'échelle, ou passer d'`int` à `decimal`,
/// est un changement de type : refusé, sans conversion.
#[tokio::test(flavor = "multi_thread")]
async fn decimal_columns_are_added_but_never_converted() {
    let c = Case::new("decimal");
    c.seed();
    let tables = swap(
        TABLES,
        "  ref_id id\n",
        "  ref_id id,\n  price decimal(2) not null default 9.5,\n  rate decimal(4),\n  qty int not null default 2\n",
    );
    let b = app(&tables, "notes", "title", ", n.price, n.rate, n.qty", "");
    let plan = [
        "add column notes.price decimal(2) not null default 9.50 (3 rows)",
        "add column notes.rate decimal(4) (3 rows)",
        "add column notes.qty int not null default 2 (3 rows)",
    ];
    assert_eq!(c.migrate(&b, SchemaMode::DryRun).unwrap().plan, plan);
    assert_eq!(c.applied(&b), plan);
    // Décimaux : nombres JSON depuis le 29 décembre 2026 (#37), des chaînes avant.
    assert_eq!(
        c.read(&b, "/_test/notes").await,
        "{\"rows\":[{\"id\":1,\"title\":\"a\",\"price\":9.50,\"rate\":null,\"qty\":2},{\"id\":2,\"title\":\"b\",\"price\":9.50,\"rate\":null,\"qty\":2},{\"id\":3,\"title\":\"c\",\"price\":9.50,\"rate\":null,\"qty\":2}]}"
    );
    // Le modèle gardé dans la base nomme l'échelle.
    let again = c.migrate(&b, SchemaMode::Apply).unwrap();
    assert_eq!((again.plan.len(), again.applied), (0, false));

    // Autre échelle.
    let rescaled = app(
        &swap(
            &tables,
            "price decimal(2) not null default 9.5",
            "price decimal(3) not null default 9.5",
        ),
        "notes",
        "title",
        ", n.price, n.rate, n.qty",
        "",
    );
    let e = c.refused(&rescaled);
    assert!(
        e.message.contains(
            "column `notes.price` changes type from `decimal(2)` to `decimal(3)`: a migration does not convert values"
        ),
        "{e}"
    );
    assert!(e.fix.contains("keep `price decimal(2)`"), "{e}");
    // `int` vers `decimal`, et retour.
    let widened = app(
        &swap(
            &tables,
            "qty int not null default 2",
            "qty decimal(2) not null default 2",
        ),
        "notes",
        "title",
        ", n.price, n.rate, n.qty",
        "",
    );
    let e = c.refused(&widened);
    assert!(
        e.message
            .contains("column `notes.qty` changes type from `int` to `decimal(2)`"),
        "{e}"
    );
    let narrowed = app(
        &swap(&tables, "rate decimal(4),", "rate int,"),
        "notes",
        "title",
        ", n.price, n.rate, n.qty",
        "",
    );
    let e = c.refused(&narrowed);
    assert!(
        e.message
            .contains("column `notes.rate` changes type from `decimal(4)` to `int`"),
        "{e}"
    );
    // Rien n'a bougé : la source d'avant sert toujours la base.
    assert!(c.read(&b, "/_test/notes").await.contains("\"price\":9.50"));
}

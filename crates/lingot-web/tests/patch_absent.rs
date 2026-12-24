//! Issue #11 : `expose action … as patch` et les paramètres `= absent`. Un
//! champ omis laisse la colonne ; `null` envoyé l'efface.
use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn call(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw).await;
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (
        head.get(9..12).and_then(|x| x.parse().ok()).unwrap_or(0),
        body.to_string(),
    )
}

const TOML: &str = "name = \"patch\"\n[server]\nport = 8080\n[data]\npath = \"data/p.redb\"\n";

const SOURCE: &str = "
table notes (
  id        id primary key,
  title     text not null,
  remind_on date
);
action add(title text, remind_on date = null) as begin
  insert into notes (title, remind_on) values (:title, :remind_on);
end;
policy add: public;
expose action add as post \"/api/notes\";
action edit(id id, title text = absent, remind_on date = absent) as begin
  check :title is not absent or :remind_on is not absent else 'nothing_to_change';
  update notes set title = :title, remind_on = :remind_on where id = :id;
end;
policy edit: public unscoped (notes);
expose action edit as patch \"/api/notes/{id}\";
view note(id id) returns one as select n.title, n.remind_on from notes n where n.id = :id;
policy note: public;
expose view note as get \"/api/notes/{id}\";
";

async fn start(name: &str) -> (u16, PathBuf) {
    start_as(name, false).await
}

async fn start_as(name: &str, dev: bool) -> (u16, PathBuf) {
    let dir = std::env::temp_dir().join(format!("lingot-web-patch-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::new(store, program, None, dev).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(lingot_web::serve_on(app, listener));
    (port, dir)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_omitted_field_keeps_its_column_and_null_clears_it() {
    let (port, dir) = start("api").await;
    let (s, b) = call(
        port,
        "POST",
        "/api/notes",
        "{\"title\":\"a\",\"remind_on\":\"2027-01-01\"}",
    )
    .await;
    assert_eq!(s, 200, "{b}");
    let note = || call(port, "GET", "/api/notes/1", "");
    // Le titre seul : la date reste.
    let (s, b) = call(port, "PATCH", "/api/notes/1", "{\"title\":\"b\"}").await;
    assert_eq!(s, 200, "{b}");
    assert_eq!(note().await.1, "{\"title\":\"b\",\"remind_on\":\"2027-01-01\"}");
    // `null` envoyé efface la date ; le titre reste.
    let (s, b) = call(port, "PATCH", "/api/notes/1", "{\"remind_on\":null}").await;
    assert_eq!(s, 200, "{b}");
    assert_eq!(note().await.1, "{\"title\":\"b\",\"remind_on\":null}");
    // Rien d'envoyé : le `check` le dit.
    let (s, b) = call(port, "PATCH", "/api/notes/1", "{}").await;
    assert_eq!(s, 400, "{b}");
    assert!(b.contains("nothing_to_change"), "{b}");
    // `null` pour une colonne `not null` : refusé, rien n'est écrit.
    let (s, _) = call(port, "PATCH", "/api/notes/1", "{\"title\":null}").await;
    assert_ne!(s, 200);
    assert_eq!(note().await.1, "{\"title\":\"b\",\"remind_on\":null}");
    // `PATCH` est la seule méthode de la route : `PUT` dit `Allow`.
    assert_eq!(call(port, "PUT", "/api/notes/1", "{}").await.0, 405);
    let _ = std::fs::remove_dir_all(dir);
}

/// `lingot try` lit ses champs comme un formulaire : un champ non nommé est
/// absent, un champ vide est envoyé (`null` pour une date).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn try_reads_a_missing_field_as_absent_like_a_form() {
    let (port, dir) = start_as("try", true).await;
    let tried = |body: &'static str| async move {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let req = format!(
            "POST /_lingot/dev/try/edit HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\nX-Lingot-Try: 1\r\ncontent-type: application/x-www-form-urlencoded\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        );
        s.write_all(req.as_bytes()).await.unwrap();
        let mut raw = Vec::new();
        let _ = s.read_to_end(&mut raw).await;
        String::from_utf8_lossy(&raw).to_string()
    };
    let (s, b) = call(
        port,
        "POST",
        "/api/notes",
        "{\"title\":\"a\",\"remind_on\":\"2027-01-01\"}",
    )
    .await;
    assert_eq!(s, 200, "{b}");
    let r = tried("id=1&title=c").await;
    assert!(r.starts_with("HTTP/1.1 200"), "{r}");
    assert_eq!(
        call(port, "GET", "/api/notes/1", "").await.1,
        "{\"title\":\"c\",\"remind_on\":\"2027-01-01\"}"
    );
    let r = tried("id=1&remind_on=").await;
    assert!(r.starts_with("HTTP/1.1 200"), "{r}");
    assert_eq!(
        call(port, "GET", "/api/notes/1", "").await.1,
        "{\"title\":\"c\",\"remind_on\":null}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

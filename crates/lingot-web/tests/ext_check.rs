//! Fonction d'extension dans le `check` d'une vue (26 décembre 2026) : une
//! fois par lecture, avant la requête. L'agent neuf de Notes v0.2 ne pouvait
//! pas refuser « un mot d'un caractère » dans l'API de recherche : sa règle
//! vivait dans un module, qu'une vue n'appelait qu'en colonne.

use lingot_store::Store;
use lingot_web::app::App;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TOML: &str = "name = \"lignes\"\n[server]\nport = 8080\n[data]\npath = \"data/l.redb\"\n";

const SOURCE: &str = "
table items (id id primary key, n int not null);
extern function twice(n int) returns int from \"lignes.wasm\";
extern function boom(n int) returns int from \"lignes.wasm\";
view big(n int) as
  check twice(:n) > 10 else 'too_small'
  select i.id, i.n from items i where i.n = :n order by i.id limit 10;
view fragile(n int) as
  check boom(:n) > 0 else 'never'
  select i.id from items i where i.n = :n order by i.id limit 10;
policy big: public;
policy fragile: public;
expose view big as get \"/api/big\";
expose view fragile as get \"/api/fragile\";
";

async fn get(port: u16, path: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\naccept: application/json\r\nconnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

#[tokio::test]
async fn a_view_check_calls_an_extension_function_once() {
    let dir = std::env::temp_dir().join(format!("lingot-web-ext-check-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("ext")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../lingot-ext/fixtures/lignes.wasm"),
        dir.join("ext/lignes.wasm"),
    )
    .unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    let (status, body) = get(port, "/api/big?n=6").await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = get(port, "/api/big?n=5").await;
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("too_small"), "{body}");
    // Une panique du module : la lecture échoue, sans réponse partielle.
    let (status, body) = get(port, "/api/fragile?n=13").await;
    assert_eq!(status, 500, "{body}");
    assert!(body.contains("extension_failed"), "{body}");
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

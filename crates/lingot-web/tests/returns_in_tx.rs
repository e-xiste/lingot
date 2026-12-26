//! `expose action ... returns <vue>(...)` (26 décembre 2026, suite cachée de
//! Notes, C2-01) : la vue est lue dans la transaction de l'action, juste
//! après elle. Avant, elle l'était dans une nouvelle lecture après la
//! validation : deux modifications simultanées pouvaient rendre le même
//! numéro de version, celui de la seconde.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TOML: &str = "name = \"rtx\"\n[server]\nport = 8080\n[data]\npath = \"data/a.redb\"\n";

const SRC: &str = "
table counters (
  id id primary key,
  n int not null default 0
);
action make() as
begin
  let c = insert into counters (n) values (0) returning id;
  return :c as id;
end;
policy make: public;
action bump(id id) as
begin
  update counters set n = n + 1 where id = :id;
end;
policy bump: public unscoped (counters);
view counter(id id) returns one as
  select c.id, c.n from counters c where c.id = :id;
policy counter: public;
expose action make as post \"/api/counters\" returns counter(id => id);
expose action bump as post \"/api/counters/{id}/bump\" returns counter(id => id);
";

async fn post(port: u16, path: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "POST {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncontent-type: application/json\r\ncontent-length: 2\r\n\r\n{{}}"
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw).await;
    let text = String::from_utf8_lossy(&raw).to_string();
    let status = text.get(9..12).and_then(|x| x.parse().ok()).unwrap_or(0);
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
    (status, body)
}

fn n_of(body: &str) -> i64 {
    let at = body.find("\"n\":").unwrap_or_else(|| panic!("{body}")) + 4;
    body[at..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_concurrent_write_answers_its_own_state() {
    let dir: PathBuf = std::env::temp_dir().join(format!("lingot-web-rtx-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SRC).unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::new(store, program, None, false).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));

    let (status, body) = post(port, "/api/counters").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(n_of(&body), 0);
    let id: String = body["{\"id\":".len()..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let path = format!("/api/counters/{id}/bump");
    // 16 appelants, 25 incréments chacun, en même temps : chaque réponse
    // porte le compte que son incrément a laissé, donc 1 à 400, chacun une
    // fois.
    let mut tasks = Vec::new();
    for _ in 0..16 {
        let path = path.clone();
        tasks.push(tokio::spawn(async move {
            let mut seen = Vec::new();
            for _ in 0..25 {
                let (status, body) = post(port, &path).await;
                assert_eq!(status, 200, "{body}");
                seen.push(n_of(&body));
            }
            seen
        }));
    }
    let mut all = Vec::new();
    for t in tasks {
        all.extend(t.await.unwrap());
    }
    all.sort_unstable();
    assert_eq!(all, (1..=400).collect::<Vec<i64>>());
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

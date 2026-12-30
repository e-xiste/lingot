//! `canonical` d'une liste numérotée (30 décembre 2026, retour du site
//! zockerfux) : la page N, au-delà de 1, garde `?page=N` et lui seul ; la
//! page 1, un tri ou un paramètre inconnu désignent l'adresse nue.

use lingot_store::Store;
use lingot_web::app::App;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn get(port: u16, path: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nhost: evil.example\r\nconnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let raw = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

const TOML: &str = "name = \"cn\"\n[server]\nport = 8080\n[data]\npath = \"data/c.redb\"\n[seo]\norigin = \"https://www.example.de\"\n";

const SOURCE: &str = "
table places (id id primary key, name text not null);
view list() as
  select p.id, p.name from places p
  order by p.id
  page 3 numbered 5 sort (name)
  scan (places);
policy list: public;
page \"/neu/\" (page int = 1, sort text = null, cursor text = null)
  load places = list(page => :page, sort => :sort, cursor => :cursor)
  render \"home.html\";
";

const HOME: &str = "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>Neu</title></head><body><h1>Neu</h1><ul>{{#each places.rows as p}}<li>{{p.name}}</li>{{/each}}</ul></body></html>";

#[tokio::test]
async fn the_page_number_stays_in_the_canonical() {
    let dir = std::env::temp_dir().join(format!("lingot-web-canon-num-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("templates/home.html"), HOME).unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));

    let bare = "<link rel=\"canonical\" href=\"https://www.example.de/neu/\">";
    for path in ["/neu/", "/neu/?page=1", "/neu/?sort=name", "/neu/?utm=x"] {
        let (st, html) = get(port, path).await;
        assert_eq!(st, 200, "{path}: {html}");
        assert!(html.contains(bare), "{path}: {html}");
    }
    for path in ["/neu/?page=2", "/neu/?sort=name&page=2&utm=x"] {
        let (st, html) = get(port, path).await;
        assert_eq!(st, 200, "{path}: {html}");
        assert!(
            html.contains("<link rel=\"canonical\" href=\"https://www.example.de/neu/?page=2\">"),
            "{path}: {html}"
        );
    }
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

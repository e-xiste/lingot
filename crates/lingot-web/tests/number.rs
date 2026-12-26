//! `{{number}}` (26 décembre 2026) : un `int` ou un `decimal` groupé par
//! milliers dans la langue nommée. Deux agents neufs d'Atlas ont écrit leur
//! propre mise en forme (séparateur insécable compris) faute de l'avoir.

use lingot_store::Store;
use lingot_web::app::App;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn get(port: u16, path: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

const TOML: &str =
    "name = \"number\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/n.redb\"\n";

const SOURCE: &str = "
view pops() as select g.value * 1234567 - 2469134 as n from generate_series(0, 3) g limit 4;
policy pops: public;
view area() returns one as select sum(g.value * 10471.97) as km2 from generate_series(0, 2) g;
policy area: public;
page \"/\" (c int = null) load pops = pops() load area = area() render \"home.html\";
";

const HOME: &str = "<!doctype html><html lang=\"fr\"><head><title>t</title></head><body><h1>t</h1>\
<ul>{{#each pops.rows as p}}<li>{{number p.n 'fr'}}|{{number p.n 'en'}}</li>{{/each}}</ul>\
<p id=\"a\">{{number area.km2 'fr'}}|{{number area.km2 'en'}}</p><p id=\"c\">{{number params.c 'fr'}}</p>\
</body></html>";

#[tokio::test]
async fn a_number_is_grouped_by_thousands_in_the_named_language() {
    let dir = std::env::temp_dir().join(format!("lingot-web-number-{}", std::process::id()));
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
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    let (status, body) = get(port, "/?c=1000").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains(
            "<li>-2\u{202f}469\u{202f}134|-2,469,134</li><li>-1\u{202f}234\u{202f}567|-1,234,567</li><li>0|0</li><li>1\u{202f}234\u{202f}567|1,234,567</li>"
        ),
        "{body}"
    );
    assert!(body.contains("<p id=\"a\">31\u{202f}415,91|31,415.91</p>"), "{body}");
    assert!(body.contains("<p id=\"c\">1\u{202f}000</p>"), "{body}");
    let (_, body) = get(port, "/").await;
    assert!(body.contains("<p id=\"c\"></p>"), "{body}");
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

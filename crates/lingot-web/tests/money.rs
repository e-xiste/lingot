//! `{{money}}` (15 décembre 2026), par HTTP sur un vrai serveur : un `int`
//! en centimes sort comme un montant, dans la langue nommée, sans qu'une vue
//! de page ait à le mettre en forme.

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
    "name = \"money\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/m.redb\"\n";

const SOURCE: &str = "
view prices() as select g.value * 995 - 1990 as cents from generate_series(0, 3) g limit 4;
policy prices: public;
view total() returns one as select sum(g.value * 100000) as cents, count(*) as n from generate_series(1, 5) g;
policy total: public;
page \"/\" (c int = null) load prices = prices() load total = total() render \"home.html\";
";

const HOME: &str = "<!doctype html><html lang=\"fr\"><head><title>t</title></head><body><h1>t</h1>\
<ul>{{#each prices.rows as p}}<li>{{money p.cents 'EUR' 'fr'}}|{{money p.cents 'USD' 'en'}}</li>{{/each}}</ul>\
<p id=\"t\">{{money total.cents 'EUR' 'de'}}</p><p id=\"n\">{{money params.c 'JPY' 'en'}}</p>\
</body></html>";

#[tokio::test]
async fn an_amount_in_cents_is_rendered_as_money() {
    let dir = std::env::temp_dir().join(format!("lingot-web-money-{}", std::process::id()));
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
    let (status, body) = get(port, "/?c=1990").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains(
            "<li>-19,90\u{a0}€|-$19.90</li><li>-9,95\u{a0}€|-$9.95</li><li>0,00\u{a0}€|$0.00</li><li>9,95\u{a0}€|$9.95</li>"
        ),
        "{body}"
    );
    assert!(body.contains("<p id=\"t\">15.000,00\u{a0}€</p>"), "{body}");
    assert!(body.contains("<p id=\"n\">¥1,990</p>"), "{body}");
    // Une valeur absente n'écrit rien.
    let (status, body) = get(port, "/").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("<p id=\"n\"></p>"), "{body}");
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

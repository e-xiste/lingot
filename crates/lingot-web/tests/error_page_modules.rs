//! #46 (31 décembre 2026, retour d'Atlas v0.4) : une page d'erreur rendue
//! dans la mise en page charge les modules que cette mise en page emploie,
//! ceux de l'application et ceux des composants, sous la même politique de
//! contenu qu'une page.

use lingot_store::Store;
use lingot_web::app::App;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TOML: &str = "name = \"lost\"\n[server]\nport = 8080\n[data]\npath = \"data/l.redb\"\n[ui]\n[client]\nhosts = \"https://tiles.example.org\"\n";
const SOURCE: &str = "
table notes (id id primary key, body text not null);
view note(id id) returns one as select n.body from notes n where n.id = :id;
policy note: public;
page \"/\" () render \"home.html\" layout \"base.html\";
page \"/notes/{id}\" (id id) load n = note(id => :id) render \"note.html\" layout \"base.html\";
page \"/bare\" () render \"home.html\" layout \"bare.html\";
";
const BASE: &str = "<!doctype html><html lang=\"en\"><head><title>L</title></head><body><header><div lingot-module=\"menu\"><a href=\"/\">Home</a></div><button ui=\"button\">?<span ui=\"tooltip\">Help</span></button></header><main>{{> content}}</main></body></html>";

async fn get(port: u16, path: &str) -> (u16, String, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let raw = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    (
        head[9..12].parse().unwrap(),
        head.to_ascii_lowercase(),
        body.to_string(),
    )
}

/// Les balises de modules d'une page, et sa politique de contenu.
fn loaded(head: &str, body: &str) -> (Vec<String>, Vec<String>) {
    let tags = |open: &str| -> Vec<String> {
        body.match_indices(open)
            .map(|(i, _)| body[i..i + body[i..].find('>').unwrap()].to_string())
            .collect()
    };
    let mut all = tags("<script");
    all.extend(tags("<link rel=\"modulepreload\""));
    let csp = head
        .lines()
        .filter(|l| l.starts_with("content-security-policy:"))
        .map(String::from)
        .collect();
    (all, csp)
}

#[tokio::test]
async fn an_error_page_loads_the_modules_of_its_layout() {
    let dir = std::env::temp_dir().join(format!("lingot-web-error-modules-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("client")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(
        dir.join("client/menu.js"),
        "export default function (host) { host.hidden = false; }\n",
    )
    .unwrap();
    for (file, html) in [
        ("base.html", BASE),
        (
            "bare.html",
            "<!doctype html><html lang=\"en\"><head><title>B</title></head><body>{{> content}}</body></html>",
        ),
        ("home.html", "<h1>Home</h1>"),
        ("note.html", "<h1>{{n.body}}</h1>"),
        ("404.html", "<h1>Nowhere</h1>"),
    ] {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::new(store, program, None, false).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));

    let (status, head, body) = get(port, "/").await;
    assert_eq!(status, 200, "{body}");
    let page = loaded(&head, &body);
    // Le module, son chargeur et celui de l'infobulle.
    assert_eq!(page.0.len(), 3, "{:?}", page.0);
    assert!(
        page.1.len() == 1 && page.1[0].contains("https://tiles.example.org"),
        "{:?}",
        page.1
    );
    // Route inconnue, ligne absente, paramètre mal formé : les mêmes.
    for (path, want) in [("/nope", 404), ("/notes/9", 404), ("/?x=%zz", 400)] {
        let (status, head, body) = get(port, path).await;
        assert_eq!(status, want, "{path}: {body}");
        assert!(body.contains("lingot-module=\"menu\""), "{path}: {body}");
        assert_eq!(loaded(&head, &body), page, "{path}");
    }
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

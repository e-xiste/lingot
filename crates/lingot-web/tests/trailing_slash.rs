//! Barre finale (9 décembre 2026) : `page "/docs/"` est servie à `/docs/`,
//! `/docs` y mène (308), avec la langue dans le chemin comme sans.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    head: String,
    body: String,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
    }
}

async fn send(port: u16, method: &str, path: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req =
        format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncontent-length: 0\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let lowered: Vec<String> = head
        .lines()
        .map(|l| match l.split_once(": ") {
            Some((k, v)) => format!("{}: {v}", k.to_lowercase()),
            None => l.to_string(),
        })
        .collect();
    Resp {
        status: head[9..12].parse().unwrap(),
        head: lowered.join("\n"),
        body: body.to_string(),
    }
}

const TOML: &str = "name = \"slash\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/s.redb\"\n[i18n]\nlanguages = \"en fr\"\npath = true\n[seo]\norigin = \"https://site.example\"\nsitemap = true\n";

const SOURCE: &str = "
page \"/\" () cache interval '1 hour' render \"home.html\" layout \"base.html\";
page \"/docs/\" () cache interval '1 hour' render \"docs.html\" layout \"base.html\";
page \"/docs/data/\" () cache interval '1 hour' render \"docs.html\" layout \"base.html\";
page \"/plain\" () cache interval '1 hour' render \"docs.html\" layout \"base.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "base.html",
        "<!doctype html><html lang=\"{{request.lang}}\"><head><title>{{t 'app.name'}}</title></head><body><a id=\"docs\" href=\"/docs/\">{{t 'nav.docs'}}</a><main>{{> content}}</main></body></html>",
    ),
    ("home.html", "<h1>{{t 'app.name'}}</h1>"),
    ("docs.html", "<h1>{{t 'nav.docs'}}</h1>"),
];

struct Served {
    port: u16,
    _app: Arc<App>,
    dir: PathBuf,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn start() -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-slash-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["templates", "messages"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    std::fs::write(
        dir.join("messages/en.toml"),
        "app.name = \"Site\"\nnav.docs = \"Docs\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("messages/fr.toml"),
        "app.name = \"Site\"\nnav.docs = \"Documentation\"\n",
    )
    .unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served {
        port,
        _app: app,
        dir,
        server,
    }
}

#[tokio::test]
async fn a_page_with_a_trailing_slash_is_served_and_the_bare_path_leads_to_it() {
    let s = start().await;
    let docs = send(s.port, "GET", "/docs/").await;
    assert_eq!(docs.status, 200, "{}", docs.body);
    assert!(
        docs.body
            .contains("<link rel=\"canonical\" href=\"https://site.example/docs/\">"),
        "{}",
        docs.body
    );
    assert!(
        docs.body
            .contains("hreflang=\"fr\" href=\"https://site.example/fr/docs/\""),
        "{}",
        docs.body
    );
    let fr = send(s.port, "GET", "/fr/docs/data/").await;
    assert_eq!(fr.status, 200, "{}", fr.body);
    assert!(fr.body.contains("id=\"docs\" href=\"/fr/docs/\""), "{}", fr.body);

    // Sans barre : 308 vers l'adresse déclarée, chaîne de requête gardée.
    for (from, to) in [
        ("/docs", "/docs/"),
        ("/docs/data?x=1", "/docs/data/?x=1"),
        ("/fr/docs", "/fr/docs/"),
    ] {
        let r = send(s.port, "GET", from).await;
        assert_eq!(r.status, 308, "{from}: {}", r.head);
        assert_eq!(r.header("location"), Some(to), "{from}");
    }
    // Pas l'inverse, pas hors des GET, pas pour une adresse inconnue.
    assert_eq!(send(s.port, "GET", "/plain/").await.status, 404);
    assert_eq!(send(s.port, "GET", "/plain").await.status, 200);
    assert_eq!(send(s.port, "GET", "/nope").await.status, 404);
    assert_ne!(send(s.port, "POST", "/docs").await.status, 308);
    // Jamais vers une autre origine.
    assert_eq!(send(s.port, "GET", "//docs").await.status, 404);

    let map = send(s.port, "GET", "/sitemap.xml").await;
    assert!(
        map.body.contains("<loc>https://site.example/docs/</loc>"),
        "{}",
        map.body
    );
    assert!(
        map.body.contains("<loc>https://site.example/fr/docs/data/</loc>"),
        "{}",
        map.body
    );
}

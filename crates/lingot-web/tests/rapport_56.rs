//! Rapport n° 56 (10 décembre 2026), de bout en bout par HTTP :
//! - m10 : `X-Lingot-Location` ne mène qu'à une page dont les paramètres
//!   typés du chemin se lisent (`/notes/abc` pour `/notes/{id}` devient `/`) ;
//! - m11 : une réponse qu'un cache partagé peut garder (`public`) ne porte
//!   pas d'`X-Request-Id`, qu'il servirait à tous ; les autres le portent.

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

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    if !body.is_empty() {
        req.push_str(&format!(
            "content-length: {}\r\ncontent-type: application/x-www-form-urlencoded\r\n",
            body.len()
        ));
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let body = String::from_utf8_lossy(raw.get(split + 4..).unwrap_or_default()).to_string();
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
        body,
    }
}

const TOML: &str =
    "name = \"n\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/n.redb\"\n[ui]\n";

const SOURCE: &str = "
table notes (id id primary key, title text not null);
view note(id id) returns one as select n.id, n.title from notes n where n.id = :id;
policy note: public;
action add_note(title text) as
begin
  check length(:title) between 2 and 40 else 'title_length';
  insert into notes (title) values (:title);
end;
policy add_note: public;
page \"/\" () render \"home.html\" layout \"base.html\";
page \"/notes/{id}\" (id id) load note = note(id => :id) render \"note.html\" layout \"base.html\";
page \"/c\" () cache interval '1 hour' render \"c.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>N</title></head><body>{{> content}}</body></html>";
const HOME: &str = "<h1>Notes</h1>\
<form ui=\"form\" lingot-action=\"add_note\" data-form-offline=\"Offline.\" data-form-failed=\"Failed.\" data-form-expired=\"Expired.\">\
<label ui=\"label\">Title <input ui=\"input\" name=\"title\"></label><small ui=\"error\">2 to 40.</small>\
<button ui=\"button\">Add</button></form>";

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

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-r56-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in [
        ("base.html", BASE),
        ("home.html", HOME),
        ("note.html", "<h1>{{note.title}}</h1>"),
        ("c.html", "<h1>Cached</h1>"),
    ] {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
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

fn csrf(page: &str) -> String {
    let at = page.find("name=\"_csrf\" value=\"").unwrap() + 20;
    page[at..at + page[at..].find('"').unwrap()].to_string()
}

fn cookie(r: &Resp) -> String {
    r.head
        .lines()
        .filter_map(|l| l.strip_prefix("set-cookie: "))
        .map(|c| c.split(';').next().unwrap_or("").to_string())
        .collect::<Vec<_>>()
        .join("; ")
}

#[tokio::test]
async fn the_module_goes_only_to_a_page_whose_typed_parameters_read() {
    let s = start("location").await;
    let page = send(s.port, "GET", "/", &[], "").await;
    let (token, jar) = (csrf(&page.body), cookie(&page));
    let host = format!("http://localhost:{}", s.port);
    let headers = [
        ("x-lingot-form", "add_note 1"),
        ("origin", host.as_str()),
        ("cookie", jar.as_str()),
    ];
    for (back, want) in [
        ("%2Fnotes%2F1", "/notes/1"),
        ("%2Fnotes%2Fabc", "/"),
        ("%2Fnotes%2F%25zz", "/"),
        ("%2Fc", "/c"),
    ] {
        let r = send(
            s.port,
            "POST",
            "/_action/add_note",
            &headers,
            &format!("_csrf={token}&_back={back}&_form=1&title=Hello"),
        )
        .await;
        assert_eq!(
            (r.status, r.header("x-lingot-location")),
            (200, Some(want)),
            "{back}: {}",
            r.head
        );
    }
    // Ce que le module évite : `/notes/abc` est un 400, pas une page.
    // Règle changée le 26 décembre 2026 (suite de #3) : un segment du chemin illisible répond 404, raison `invalid_param` gardée.
    assert_eq!(send(s.port, "GET", "/notes/abc", &[], "").await.status, 404);
}

#[tokio::test]
async fn a_response_a_shared_cache_keeps_carries_no_request_id() {
    let s = start("request-id").await;
    let cached = send(s.port, "GET", "/c", &[], "").await;
    assert_eq!(cached.status, 200);
    assert!(
        cached.header("cache-control").is_some_and(|c| c.contains("public")),
        "{}",
        cached.head
    );
    assert_eq!(cached.header("x-request-id"), None, "{}", cached.head);
    let private = send(s.port, "GET", "/", &[], "").await;
    assert!(private.header("x-request-id").is_some(), "{}", private.head);
}

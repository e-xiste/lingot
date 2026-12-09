//! Rapport n° 53 (9 décembre 2026), à l'exécution :
//! - m7 : la réponse gardée tombe sur une écriture qui touche une table,
//!   pas sur une action en échec ou sans ligne écrite ; la forme gzip est
//!   faite à la première demande d'un client qui l'accepte ;
//! - m9 : `request.section` ne reprend jamais un paramètre ;
//! - m4 : un `returns one` vide rend `404.html`.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
    fn cookie(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let v = l.strip_prefix("set-cookie: ")?.strip_prefix(name)?.strip_prefix('=')?;
            Some(v.split(';').next().unwrap_or("").to_string())
        })
    }
    fn hidden(&self, name: &str) -> String {
        let t = self.text();
        let at = t.find(&format!("name=\"{name}\" value=\"")).expect(name);
        let rest = &t[at + name.len() + 15..];
        rest[..rest.find('"').unwrap()].to_string()
    }
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    if method == "POST" {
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
    let body = raw.get(split + 4..).unwrap_or(&[]).to_vec();
    let head: Vec<String> = head
        .lines()
        .map(|l| match l.split_once(": ") {
            Some((k, v)) => format!("{}: {v}", k.to_lowercase()),
            None => l.to_string(),
        })
        .collect();
    assert!(
        !head.iter().any(|l| l == "transfer-encoding: chunked"),
        "a body in chunks"
    );
    Resp {
        status: head[0][9..12].parse().unwrap(),
        head: head.join("\n"),
        body,
    }
}

async fn get(port: u16, path: &str, headers: &[(&str, &str)]) -> Resp {
    send(port, "GET", path, headers, "").await
}

struct Served {
    port: u16,
    dir: PathBuf,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn start(name: &str, files: &[(&str, &str)]) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-r53-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (path, text) in files {
        let at = dir.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
}

const TOML: &str =
    "name = \"r53\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/form\"\n[data]\npath = \"data/r.redb\"\n";

const SOURCE: &str = "table posts (id id primary key, title text not null);
view tick(id id) returns one as select now() as at, p.title from posts p where p.id = :id;
policy tick: public;
action add(title text) as begin insert into posts (title) values (:title); end;
policy add: public;
action ping(n text) as begin check length(:n) between 1 and 5 else 'n_length'; end;
policy ping: public;
action touch() as begin update posts set title = 'x' where id = 0; end;
policy touch: public unscoped (posts);
page \"/\" (id id = 1) load t = tick(id => :id) cache interval '1 hour' render \"p.html\" layout \"base.html\";
page \"/form\" () render \"form.html\" layout \"base.html\";
page \"/post/{id}\" (id id) load t = tick(id => :id) render \"p.html\" layout \"base.html\";
page \"/{slug}\" (slug text) render \"s.html\" layout \"base.html\";
page \"/docs/{slug}\" (slug text) render \"s.html\" layout \"base.html\";
";

const BASE: &str =
    "<!doctype html><html lang=\"fr\"><head><title>R</title></head><body><main>{{> content}}</main></body></html>";

const FORM: &str = "<h1>Formulaires</h1>
<form lingot-action=\"add\"><input name=\"title\"><button>Ajouter</button></form>
<form lingot-action=\"ping\"><input name=\"n\"><button>Ping</button></form>
<form lingot-action=\"touch\"><button>Toucher</button></form>";

const SECTION: &str = "<h1>{{params.slug}}</h1><p id=\"sec\">[{{request.section}}]</p>";

const NOT_FOUND: &str = "<h1>Introuvable ici</h1>";

fn files(page: &'static str) -> Vec<(&'static str, &'static str)> {
    vec![
        ("lingot.toml", TOML),
        ("app.lingot", SOURCE),
        ("templates/base.html", BASE),
        ("templates/form.html", FORM),
        ("templates/p.html", page),
        ("templates/s.html", SECTION),
        ("templates/404.html", NOT_FOUND),
    ]
}

/// Envoie `fields` à `action`, avec le jeton de `/form`.
async fn act(port: u16, action: &str, fields: &str) {
    let form = get(port, "/form", &[]).await;
    let cookie = format!("lingot_anon={}", form.cookie("lingot_anon").expect("anonymous cookie"));
    let body = format!("_csrf={}&_back=%2Fform&{fields}", form.hidden("_csrf"));
    let r = send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[("cookie", &cookie)],
        &body,
    )
    .await;
    assert_eq!(r.status, 303, "{action}: {}", r.head);
}

/// m7 : une action en échec, ou qui n'écrit aucune ligne, laisse la
/// réponse gardée en place ; une écriture la fait tomber.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_53_m7_only_a_write_clears_the_kept_pages() {
    let s = start("m7", &files("<h1>{{t.title}}</h1><p id=\"at\">{{t.at}}</p>")).await;
    act(s.port, "add", "title=premier").await;
    let first = get(s.port, "/", &[]).await;
    assert_eq!(first.status, 200, "{}", first.head);
    let at = |r: &Resp| {
        let t = r.text();
        let i = t.find("<p id=\"at\">").unwrap() + 11;
        t[i..i + t[i..].find('<').unwrap()].to_string()
    };
    // L'heure rendue change d'une seconde à l'autre : une page rendue de
    // nouveau se verrait.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    act(s.port, "ping", "n=beaucoup-trop-long").await;
    act(s.port, "touch", "").await;
    let kept = get(s.port, "/", &[]).await;
    assert_eq!(at(&kept), at(&first), "a failed or empty action cleared the kept page");
    act(s.port, "add", "title=second").await;
    let fresh = get(s.port, "/", &[]).await;
    assert_ne!(at(&fresh), at(&first), "a write left the kept page in place");
}

/// m7 : un client qui refuse gzip ne déclenche pas la compression ; le
/// suivant qui l'accepte la reçoit, gardée ensuite (`ETag` `-gz`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_53_m7_gzip_is_made_on_demand() {
    let long: &'static str =
        Box::leak(format!("<h1>{{{{t.title}}}}</h1><p>{}</p>", "texte ".repeat(400)).into_boxed_str());
    let s = start("gz", &files(long)).await;
    act(s.port, "add", "title=t").await;
    let plain = get(s.port, "/", &[]).await;
    assert_eq!(plain.status, 200);
    assert_eq!(plain.header("content-encoding"), None);
    let tag = plain.header("etag").unwrap().to_string();
    assert!(!tag.contains("-gz"), "{tag}");
    for _ in 0..2 {
        let gz = get(s.port, "/", &[("accept-encoding", "gzip")]).await;
        assert_eq!(gz.header("content-encoding"), Some("gzip"), "{}", gz.head);
        assert_eq!(
            gz.header("etag"),
            Some(format!("{}-gz\"", tag.trim_end_matches('"')).as_str())
        );
        assert!(gz.body.len() < plain.body.len() / 4);
    }
    // La forme sans compression est toujours servie à qui la demande.
    let again = get(s.port, "/", &[("accept-encoding", "identity")]).await;
    assert_eq!(again.body, plain.body);
}

/// m9 : `/{slug}` n'a pas de section ; `/docs/{slug}` a `docs`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_53_m9_the_section_comes_from_the_declared_route() {
    let s = start("m9", &files("<h1>{{t.title}}</h1>")).await;
    for (path, section) in [
        ("/admin", ""),
        ("/%22onx%3D1", ""),
        ("/%2F%2Fevil.com", ""),
        ("/docs/abc", "docs"),
        ("/docs/admin", "docs"),
    ] {
        let r = get(s.port, path, &[]).await;
        assert_eq!(r.status, 200, "{path}: {}", r.head);
        assert!(
            r.text().contains(&format!("<p id=\"sec\">[{section}]</p>")),
            "{path}: {}",
            r.text()
        );
    }
}

/// m4 : `/post/999` (`returns one` vide) rend `404.html`, comme une route
/// inconnue.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_53_m4_an_empty_returns_one_renders_the_not_found_page() {
    let s = start("m4", &files("<h1>{{t.title}}</h1>")).await;
    for path in ["/post/999", "/a/b/c"] {
        let r = get(s.port, path, &[]).await;
        assert_eq!(r.status, 404, "{path}: {}", r.head);
        assert!(r.text().contains("Introuvable ici"), "{path}: {}", r.text());
        assert_eq!(r.header("x-robots-tag"), Some("noindex"));
    }
}

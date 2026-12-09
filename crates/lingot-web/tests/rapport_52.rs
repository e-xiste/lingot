//! Rapport n° 52 (9 décembre 2026), à l'exécution :
//! - m3 : un segment `.` ou `..`, même encodé, répond 404 ;
//! - m4 : `/favicon.ico` (405 sur une autre méthode, 204 sans type, avant
//!   une page `/{slug}`).

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub struct Resp {
    pub status: u16,
    pub head: String,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

pub async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)]) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    if method == "POST" {
        req.push_str("content-length: 0\r\n");
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let body = raw.get(split + 4..).unwrap_or(&[]).to_vec();
    let lowered: Vec<String> = head
        .lines()
        .map(|l| match l.split_once(": ") {
            Some((k, v)) => format!("{}: {v}", k.to_lowercase()),
            None => l.to_string(),
        })
        .collect();
    // Corps en morceaux (`chunked`) : recollé.
    let body = if lowered.iter().any(|l| l == "transfer-encoding: chunked") {
        let mut out = Vec::new();
        let mut rest = &body[..];
        while let Some(eol) = rest.windows(2).position(|w| w == b"\r\n") {
            let n = usize::from_str_radix(std::str::from_utf8(&rest[..eol]).unwrap().trim(), 16).unwrap();
            if n == 0 {
                break;
            }
            out.extend_from_slice(&rest[eol + 2..eol + 2 + n]);
            rest = &rest[eol + 2 + n + 2..];
        }
        out
    } else {
        body
    };
    Resp {
        status: head[9..12].parse().unwrap(),
        head: lowered.join("\n"),
        body,
    }
}

pub async fn get(port: u16, path: &str, headers: &[(&str, &str)]) -> Resp {
    send(port, "GET", path, headers).await
}

pub struct Served {
    pub port: u16,
    dir: PathBuf,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Sert une application écrite dans un dossier temporaire : (chemin
/// relatif, contenu) pour chaque fichier.
pub async fn start(name: &str, files: &[(&str, &str)]) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-r52-{}-{name}", std::process::id()));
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

const TOML: &str = "name = \"site\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/s.redb\"\n[i18n]\nlanguages = \"fr en\"\npath = true\n[seo]\norigin = \"https://site.example\"\n";

const BASE: &str = "<!doctype html><html lang=\"{{request.lang}}\"><head>{{#head}}<title>{{t 'app.name'}}</title>{{/head}}</head><body><a id=\"en\" href=\"/_lingot/lang/en\">{{t 'app.name'}}</a><main>{{> content}}</main></body></html>";

const SLUG: &str = "<h1>{{params.slug}}</h1>";

fn site(source: &'static str) -> Vec<(&'static str, &'static str)> {
    vec![
        ("lingot.toml", TOML),
        ("app.lingot", source),
        ("templates/base.html", BASE),
        ("templates/p.html", SLUG),
        ("messages/fr.toml", "app.name = \"Site\"\n"),
        ("messages/en.toml", "app.name = \"Site\"\n"),
    ]
}

/// m3 : `/en/p/%2e%2e` rendait 200, avec un lien de langue et un
/// `canonical` que le navigateur résout ailleurs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_52_m3_a_dot_segment_is_not_found() {
    let s = start(
        "m3",
        &site("page \"/\" (slug text = 'home') render \"p.html\" layout \"base.html\";\npage \"/p/{slug}\" (slug text) cache interval '1 hour' render \"p.html\" layout \"base.html\";\n"),
    )
    .await;
    for path in ["/p/..", "/p/.", "/en/p/%2e%2e", "/en/p/%2E", "/p/.%2e", "/en/p/..?x=1"] {
        let r = get(s.port, path, &[]).await;
        assert_eq!(r.status, 404, "{path}: {}", r.head);
        assert_eq!(r.header("location"), None, "{path}");
        assert!(!r.text().contains("%2E"), "{path}: {}", r.text());
    }
    for (path, slug) in [("/p/...", "..."), ("/en/p/a.b", "a.b"), ("/p/%2e%2e%2e", "...")] {
        let r = get(s.port, path, &[]).await;
        assert_eq!(r.status, 200, "{path}");
        assert!(r.text().contains(&format!("<h1>{slug}</h1>")), "{}", r.text());
    }
}

/// m4 : 405 sur une autre méthode, aucun type sur le 204, et le 204 passe
/// avant une page `/{slug}` ; une page littérale `/favicon.ico` reste
/// prioritaire.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_52_m4_favicon() {
    let s = start(
        "m4",
        &site("page \"/\" (slug text = 'home') render \"p.html\" layout \"base.html\";\npage \"/{slug}\" (slug text) render \"p.html\" layout \"base.html\";\n"),
    )
    .await;
    for method in ["GET", "HEAD"] {
        let r = send(s.port, method, "/favicon.ico", &[]).await;
        assert_eq!(r.status, 204, "{method}: {}", r.head);
        assert_eq!(r.header("content-type"), None, "{}", r.head);
        assert_eq!(r.header("cache-control"), Some("public, max-age=86400"));
        assert!(r.body.is_empty());
    }
    let r = send(s.port, "POST", "/favicon.ico", &[]).await;
    assert_eq!(r.status, 405, "{}", r.head);
    assert_eq!(r.header("allow"), Some("GET, HEAD"));
    // La page à paramètre reste servie ailleurs.
    let r = get(s.port, "/abc", &[]).await;
    assert!(r.text().contains("<h1>abc</h1>"), "{}", r.text());
    drop(s);
    // Une page littérale l'emporte.
    let s = start(
        "m4-page",
        &site("page \"/\" (slug text = 'home') render \"p.html\" layout \"base.html\";\npage \"/favicon.ico\" (slug text = 'icon') render \"p.html\" layout \"base.html\";\n"),
    )
    .await;
    let r = get(s.port, "/favicon.ico", &[]).await;
    assert_eq!(r.status, 200, "{}", r.head);
    assert!(r.text().contains("<h1>icon</h1>"), "{}", r.text());
}

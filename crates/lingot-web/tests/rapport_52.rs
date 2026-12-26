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
    post(port, method, path, headers, "").await
}

pub async fn post(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    if method == "POST" {
        req.push_str(&format!("content-length: {}\r\n", body.len()));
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

const NOT_FOUND: &str = "{{#head}}<title>{{t 'nf.title'}}</title>{{/head}}<h1>{{t 'nf.title'}}</h1><p><a id=\"home\" href=\"/\">{{t 'nf.home'}}</a></p>";

/// B1 : `templates/404.html`, dans la mise en page, dans la langue du
/// chemin, jamais indexée ; son `{{#head}}` remplace celui de la mise en
/// page. Les autres erreurs gardent la phrase de Lingot.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_52_b1_the_application_has_its_own_not_found_page() {
    let mut files = site(
        "page \"/\" (slug text = 'home') render \"p.html\" layout \"base.html\";\npage \"/n/{n}\" (n int, slug text = 'x') render \"p.html\" layout \"base.html\";\n",
    );
    files.retain(|f| !f.0.starts_with("messages/"));
    files.push(("templates/404.html", NOT_FOUND));
    files.push((
        "messages/fr.toml",
        "app.name = \"Site\"\nnf.title = \"Page introuvable\"\nnf.home = \"Accueil\"\n",
    ));
    files.push((
        "messages/en.toml",
        "app.name = \"Site\"\nnf.title = \"Page not found\"\nnf.home = \"Home\"\n",
    ));
    let s = start("b1", &files).await;
    for (path, title, home) in [
        ("/nope", "Page introuvable", "/"),
        ("/en/nope", "Page not found", "/en/"),
        ("/en/p/..", "Page not found", "/en/"),
    ] {
        let r = get(s.port, path, &[]).await;
        let body = r.text();
        assert_eq!(r.status, 404, "{path}");
        assert_eq!(r.header("x-robots-tag"), Some("noindex"), "{path}");
        assert_eq!(r.header("x-lingot-error"), Some("no_route"), "{path}");
        assert_eq!(r.header("cache-control"), Some("no-store"), "{path}");
        assert!(body.contains(&format!("<title>{title}</title>")), "{path}: {body}");
        assert_eq!(body.matches("<title>").count(), 1, "{body}");
        assert!(body.contains(&format!("<h1>{title}</h1>")), "{body}");
        assert!(body.contains(&format!("id=\"home\" href=\"{home}\"")), "{body}");
        assert!(body.contains("<main>"), "dans la mise en page : {body}");
        assert!(!body.contains("data-lingot-status"), "{body}");
    }
    // Règle changée le 26 décembre 2026 (suite de #3) : un segment du chemin
    // illisible ne désigne rien ; 404, la page introuvable de l'application,
    // non indexée, la raison `invalid_param` dans l'en-tête.
    let r = get(s.port, "/n/abc", &[]).await;
    assert_eq!(r.status, 404);
    assert_eq!(r.header("x-robots-tag"), Some("noindex"));
    assert_eq!(r.header("x-lingot-error"), Some("invalid_param"));
    assert!(r.text().contains("<h1>Page introuvable</h1>"), "{}", r.text());
}

const CACHE_SOURCE: &str = "table notes (id id primary key, title text not null);
view count_notes() returns one as select count(*) as n from notes s scan (notes);
policy count_notes: public;
action add_note(title text) as begin insert into notes (title) values (:title); end;
policy add_note: public;
expose action add_note as post \"/api/notes\";
page \"/\" () load c = count_notes() cache interval '1 hour' render \"count.html\" layout \"base.html\";
";

/// B2 et B3 : une page `cache` se garde au CDN (`s-maxage`), se revalide
/// au navigateur ; sa réponse est gardée rendue et compressée, et tombe à
/// la première écriture.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_52_b2_b3_a_cached_page_is_kept_until_a_write() {
    let mut files = site(CACHE_SOURCE);
    let long: &'static str = Box::leak(
        format!(
            "<h1 id=\"n\">[{{{{c.n}}}}]</h1>{}",
            "<p>{{t 'app.name'}}</p>".repeat(80)
        )
        .into_boxed_str(),
    );
    files.push(("templates/count.html", long));
    files.retain(|f| f.0 != "templates/p.html");
    let s = start("b3", &files).await;
    let first = get(s.port, "/", &[]).await;
    assert_eq!(first.status, 200, "{}", first.text());
    assert_eq!(
        first.header("cache-control"),
        Some("public, max-age=0, must-revalidate, s-maxage=3600")
    );
    assert!(first.text().contains("[0]"), "{}", first.text());
    let etag = first.header("etag").unwrap().to_string();
    // Même réponse, même `ETag` ; 304 avec lui.
    let again = get(s.port, "/", &[]).await;
    assert_eq!(again.body, first.body);
    assert_eq!(again.header("etag"), Some(etag.as_str()));
    let fresh = get(s.port, "/", &[("if-none-match", &etag)]).await;
    assert_eq!(fresh.status, 304);
    assert!(fresh.body.is_empty());
    assert_eq!(fresh.header("content-language"), Some("fr"));
    // Compressée une fois : même corps compressé, son propre `ETag`.
    let gz1 = get(s.port, "/", &[("accept-encoding", "gzip")]).await;
    let gz2 = get(s.port, "/", &[("accept-encoding", "gzip")]).await;
    assert_eq!(gz1.header("content-encoding"), Some("gzip"));
    assert_eq!(gz1.body, gz2.body);
    let gz_tag = gz1.header("etag").unwrap().to_string();
    assert_eq!(gz_tag, format!("{}-gz\"", etag.trim_end_matches('"')));
    let fresh = get(s.port, "/", &[("accept-encoding", "gzip"), ("if-none-match", &gz_tag)]).await;
    assert_eq!(fresh.status, 304);
    // Une écriture : la page est rendue de nouveau.
    let w = post(
        s.port,
        "POST",
        "/api/notes",
        &[("content-type", "application/json")],
        "{\"title\":\"a\"}",
    )
    .await;
    assert_eq!(w.status, 200, "{}", w.text());
    let after = get(s.port, "/", &[]).await;
    assert!(after.text().contains("[1]"), "{}", after.text());
    assert_ne!(after.header("etag"), Some(etag.as_str()));
    let fresh = get(s.port, "/", &[("if-none-match", &etag)]).await;
    assert_eq!(fresh.status, 200);
}

/// B4 à B7 : `public/fonts/`, Open Graph traduit avec `request.url`, un
/// gabarit par langue, `request.section`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_52_b4_to_b7_a_site_written_per_language() {
    let mut files = site(
        "page \"/\" (slug text = 'home') render \"p.html\" layout \"base.html\";\npage \"/docs/{slug}\" (slug text) render \"doc.html\" layout \"base.html\";\n",
    );
    files.retain(|f| f.0 != "templates/base.html");
    files.push((
        "templates/base.html",
        "<!doctype html><html lang=\"{{request.lang}}\"><head>{{#head}}<title>{{t 'app.name'}}</title><meta property=\"og:title\" content=\"{{t 'app.name'}}\"><meta property=\"og:url\" content=\"{{request.url}}\">{{/head}}</head><body class=\"s-{{request.section}}\"><main>{{> content}}</main></body></html>",
    ));
    files.push((
        "templates/doc.fr.html",
        "{{#head}}<meta name=\"description\" content=\"Une page écrite en français.\">{{/head}}<h1>Bonjour {{params.slug}}</h1><p>Voir <a href=\"/docs/acces#regles\">les règles</a>.</p>",
    ));
    files.push((
        "templates/doc.en.html",
        "{{#head}}<meta name=\"description\" content=\"A page written in English.\">{{/head}}<h1>Hello {{params.slug}}</h1><p>See <a href=\"/docs/acces#rules\">the rules</a>.</p>",
    ));
    files.push(("public/fonts/f.woff2", "font"));
    let s = start("b4b7", &files).await;
    let fr = get(s.port, "/docs/x", &[]).await;
    let body = fr.text();
    assert_eq!(fr.status, 200, "{body}");
    assert!(body.contains("<h1>Bonjour x</h1>"), "{body}");
    assert!(body.contains("href=\"/docs/acces#regles\""), "{body}");
    assert!(body.contains("content=\"Une page écrite en français.\""), "{body}");
    assert!(!body.contains("Hello"), "{body}");
    assert!(body.contains("class=\"s-docs\""), "{body}");
    assert_eq!(body.matches("rel=\"canonical\"").count(), 1, "{body}");
    let en = get(s.port, "/en/docs/x", &[]).await;
    let body = en.text();
    assert!(body.contains("<h1>Hello x</h1>"), "{body}");
    assert!(body.contains("href=\"/en/docs/acces#rules\""), "{body}");
    assert!(
        body.contains("<link rel=\"canonical\" href=\"https://site.example/en/docs/x\">"),
        "{body}"
    );
    assert_eq!(body.matches("rel=\"canonical\"").count(), 1, "{body}");
    // Le `{{#head}}` de la mise en page, sans celui d'une page.
    let home = get(s.port, "/en/", &[]).await.text();
    assert!(home.contains("class=\"s-\""), "{home}");
    assert!(
        home.contains("<meta property=\"og:url\" content=\"https://site.example/en/\">"),
        "{home}"
    );
    assert!(home.contains("<meta property=\"og:title\" content=\"Site\">"), "{home}");
    let font = get(s.port, "/fonts/f.woff2", &[]).await;
    assert_eq!(font.status, 200);
    assert_eq!(font.header("content-type"), Some("font/woff2"));
    assert_eq!(get(s.port, "/fonts/", &[]).await.status, 404);
}

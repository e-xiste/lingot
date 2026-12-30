//! Image de partage d'une page (30 décembre 2026, demande du site
//! zockerfux) : `og:image` et `twitter:image` prennent un fichier du site,
//! écrit en dur ou tenu par une valeur de la page, rendu absolu sur
//! `[seo] origin`. Une valeur qui n'est pas un chemin de même origine
//! n'écrit rien.

use lingot_store::Store;
use lingot_web::app::App;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn send(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nhost: evil.example\r\naccept: application/json\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

const TOML: &str = "name = \"og\"\n[server]\nport = 8080\n[data]\npath = \"data/t.redb\"\n[seo]\norigin = \"https://www.example.de\"\n";

const SOURCE: &str = "
table articles (id id primary key, cover text not null);
view article(id id) returns one as select a.cover from articles a where a.id = :id;
policy article: public;
action put(cover text) as
begin
  insert into articles (cover) values (:cover);
end;
policy put: public;
expose action put as post \"/api/articles\" status 201;
page \"/a/{id}\" (id id) load a = article(id => :id) render \"a.html\";
";

const TEMPLATE: &str = "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>A</title><meta property=\"og:image\" content=\"/img/og.webp\"><meta name=\"twitter:image\" content=\"{{a.cover}}\"></head><body><h1>A</h1></body></html>";

fn source(toml: &str, template: &str) -> lingot_check::SourceSet {
    lingot_check::SourceSet {
        toml: Some(toml.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("a.html".into(), template.into())],
        ..Default::default()
    }
}

fn errors(s: &lingot_check::SourceSet) -> Vec<String> {
    lingot_check::check(s)
        .errors
        .iter()
        .map(|e| format!("{} {} | {}", e.code, e.message, e.fix))
        .collect()
}

#[tokio::test]
async fn a_local_image_is_made_absolute_on_the_origin() {
    let dir = std::env::temp_dir().join(format!("lingot-web-og-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("templates/a.html"), TEMPLATE).unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));

    for cover in [
        "/img/zelda&co.webp",
        "@evil.example/x.png",
        "//evil.example/x.png",
        "https://evil.example/x.png",
    ] {
        let (st, b) = send(port, "POST", "/api/articles", &format!("{{\"cover\":\"{cover}\"}}")).await;
        assert_eq!(st, 201, "{b}");
    }
    let (st, html) = send(port, "GET", "/a/1", "").await;
    assert_eq!(st, 200, "{html}");
    assert!(
        html.contains("<meta property=\"og:image\" content=\"https://www.example.de/img/og.webp\">"),
        "{html}"
    );
    assert!(
        html.contains("<meta name=\"twitter:image\" content=\"https://www.example.de/img/zelda&amp;co.webp\">"),
        "{html}"
    );
    for id in 2..=4 {
        let (st, html) = send(port, "GET", &format!("/a/{id}"), "").await;
        assert_eq!(st, 200, "{html}");
        assert!(
            html.contains("<meta name=\"twitter:image\" content=\"\">"),
            "{id}: {html}"
        );
        assert!(!html.contains("evil"), "{id}: {html}");
    }
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_local_image_needs_an_origin_and_a_text() {
    assert_eq!(errors(&source(TOML, TEMPLATE)), Vec::<String>::new());
    let plain = "name = \"og\"\n[server]\nport = 8080\n[data]\npath = \"data/t.redb\"\n";
    let errs = errors(&source(plain, TEMPLATE));
    assert_eq!(
        errs.iter()
            .filter(|e| e.starts_with("E0505") && e.contains("[seo]"))
            .count(),
        2,
        "{errs:?}"
    );
    // `og:url` reste une adresse absolue ou `{{request.url}}`.
    let errs = errors(&source(TOML, &TEMPLATE.replace("og:image", "og:url")));
    assert!(
        errs.iter().any(|e| e.starts_with("E0501") && e.contains("og:url")),
        "{errs:?}"
    );
    // Un chemin `//` n'est pas local.
    let errs = errors(&source(
        TOML,
        &TEMPLATE.replace("\"/img/og.webp\"", "\"//cdn.example/og.webp\""),
    ));
    assert!(
        errs.iter()
            .any(|e| e.starts_with("E0501") && e.contains("/img/cover.webp")),
        "{errs:?}"
    );
}

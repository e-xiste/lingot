//! `{{#jsonld}}` (30 décembre 2026, #44, demande du site zockerfux) : des
//! données structurées déclarées dans le gabarit, rendues dans
//! `<script type="application/ld+json">`, chaque valeur échappée pour une
//! chaîne JSON dans un script.

use lingot_store::Store;
use lingot_web::app::App;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn send(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost\r\naccept: application/json\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

const TOML: &str = "name = \"ld\"\n[server]\nport = 8080\n[data]\npath = \"data/t.redb\"\n[seo]\norigin = \"https://www.example.de\"\n";

const SOURCE: &str = "
table articles (id id primary key, title text not null, published date not null, stars int not null);
view article(id id) returns one as select a.title, a.published, a.stars from articles a where a.id = :id;
policy article: public;
action put(title text, published date, stars int) as
begin
  insert into articles (title, published, stars) values (:title, :published, :stars);
end;
policy put: public;
expose action put as post \"/api/articles\" status 201;
page \"/a/{id}\" (id id) load a = article(id => :id) render \"a.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\">{{#head}}<title>Site</title>{{/head}}</head><body>{{> content}}</body></html>";

const PAGE: &str = "{{#head}}<title>{{a.title}}</title>{{#jsonld}}
{\"@context\": \"https://schema.org\", \"@type\": \"Article\",
 \"headline\": \"{{a.title}}\", \"datePublished\": \"{{a.published}}\",
 \"url\": \"{{request.url}}\", \"review\": {\"ratingValue\": \"{{a.stars}}\"}}
{{/jsonld}}{{/head}}<h1>{{a.title}}</h1>";

fn source(page: &str) -> lingot_check::SourceSet {
    lingot_check::SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("base.html".into(), BASE.into()), ("a.html".into(), page.into())],
        ..Default::default()
    }
}

#[tokio::test]
async fn structured_data_is_rendered_and_escaped() {
    let dir = std::env::temp_dir().join(format!("lingot-web-jsonld-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("templates/base.html"), BASE).unwrap();
    std::fs::write(dir.join("templates/a.html"), PAGE).unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));

    let title = r#"Zelda: \"Tears\" </script><script>alert(1)</script>"#;
    let (st, b) = send(
        port,
        "POST",
        "/api/articles",
        &format!("{{\"title\":\"{title}\",\"published\":\"2026-12-30\",\"stars\":5}}"),
    )
    .await;
    assert_eq!(st, 201, "{b}");
    let (st, html) = send(port, "GET", "/a/1", "").await;
    assert_eq!(st, 200, "{html}");
    let start = html.find("<script type=\"application/ld+json\">").expect(&html) + 35;
    let end = start + html[start..].find("</script>").unwrap();
    let doc = &html[start..end];
    assert!(!doc.contains('<'), "{doc}");
    assert!(
        doc.contains(
            r#""headline": "Zelda: \"Tears\" \u003c/script\u003e\u003cscript\u003ealert(1)\u003c/script\u003e""#
        ),
        "{doc}"
    );
    assert!(doc.contains(r#""datePublished": "2026-12-30""#), "{doc}");
    assert!(doc.contains(r#""url": "https://www.example.de/a/1""#), "{doc}");
    assert!(doc.contains(r#""ratingValue": "5""#), "{doc}");
    // Une seule balise `<script` : le titre n'en a pas ouvert d'autre.
    assert_eq!(html.matches("<script").count(), 1, "{html}");
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_jsonld_block_is_checked() {
    let errs = |page: &str| -> String {
        lingot_check::check(&source(page))
            .errors
            .iter()
            .map(|e| format!("{} {} | {}", e.code, e.message, e.fix))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(errs(PAGE), "");
    for (from, to, want) in [
        (
            "\"ratingValue\": \"{{a.stars}}\"",
            "\"ratingValue\": {{a.stars}}",
            "outside a JSON string",
        ),
        (
            "\"headline\": \"{{a.title}}\"",
            "\"headline\": \"{{#if a.title}}x{{/if}}\"",
            "values only",
        ),
        ("\"review\":", "\"review\" ", "not a JSON object"),
        ("Article", "Article<", "`<` in a"),
        ("{{/jsonld}}", "", "never closed"),
    ] {
        let page = PAGE.replace(from, to);
        assert_ne!(page, PAGE, "{from}");
        let e = errs(&page);
        assert!(e.contains(want), "{want}: {e}");
    }
}

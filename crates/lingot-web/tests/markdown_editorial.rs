//! `{{markdown x editorial}}` (30 décembre 2026, demande du site
//! zockerfux) : le texte d'une rédaction rend des liens suivis, des images
//! de même origine et des tableaux ; le Markdown d'un visiteur garde
//! `rel="nofollow ugc"` et n'a pas d'image.

use lingot_store::Store;
use lingot_web::app::App;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn send(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\naccept: application/json\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

const SOURCE: &str = "
table articles (id id primary key, body text not null, comment text not null);
view article(id id) returns one as select a.body, a.comment from articles a where a.id = :id;
policy article: public;
action put(body text, comment text) as
begin
  insert into articles (body, comment) values (:body, :comment);
end;
policy put: public;
expose action put as post \"/api/articles\" status 201;
page \"/a/{id}\" (id id) load a = article(id => :id) render \"a.html\";
";

const TEMPLATE: &str = "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>A</title></head><body><h1>A</h1><article>{{markdown a.body editorial}}</article><aside>{{markdown a.comment}}</aside></body></html>";

#[tokio::test]
async fn an_editorial_text_renders_followed_links_images_and_tables() {
    let dir = std::env::temp_dir().join(format!("lingot-web-md-ed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(
        dir.join("lingot.toml"),
        "name = \"md\"\n[server]\nport = 8080\n[data]\npath = \"data/t.redb\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("templates/a.html"), TEMPLATE).unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));

    let md = "[Bosse](/spiele/elden-ring/bosse/)\n\n![Karte](/img/karte.webp \"Die Karte\"){width=800 height=450}\n\n| Boss | Ort |\n|---|---|\n| Margit | Burg |";
    let j = md.replace('"', "\\\"").replace('\n', "\\n");
    let body = format!("{{\"body\":\"{j}\",\"comment\":\"{j}\"}}");
    let (st, b) = send(port, "POST", "/api/articles", &body).await;
    assert_eq!(st, 201, "{b}");
    let (st, html) = send(port, "GET", "/a/1", "").await;
    assert_eq!(st, 200, "{html}");
    let (article, aside) = html.split_once("<aside>").unwrap();
    assert!(
        article.contains("<a href=\"/spiele/elden-ring/bosse/\">Bosse</a>"),
        "{article}"
    );
    assert!(
        article.contains("<figure><img src=\"/img/karte.webp\" alt=\"Karte\" width=\"800\" height=\"450\" loading=\"lazy\" decoding=\"async\"><figcaption>Die Karte</figcaption></figure>"),
        "{article}"
    );
    assert!(article.contains("<table><thead><tr><th>Boss</th><th>Ort</th></tr></thead><tbody><tr><td>Margit</td><td>Burg</td></tr></tbody></table>"), "{article}");
    assert!(aside.contains("rel=\"nofollow ugc\""), "{aside}");
    assert!(!aside.contains("<img") && !aside.contains("<table"), "{aside}");
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_unknown_markdown_mode_is_refused() {
    let s = lingot_check::SourceSet {
        toml: Some("name = \"md\"\n[server]\nport = 8080\n[data]\npath = \"data/t.redb\"\n".into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("a.html".into(), TEMPLATE.replace("a.comment}}", "a.comment trusted}}"))],
        ..Default::default()
    };
    let errs = lingot_check::check(&s)
        .errors
        .iter()
        .map(|e| format!("{} {} | {}", e.code, e.message, e.fix))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(errs.contains("unknown mode") && errs.contains("editorial"), "{errs}");
}

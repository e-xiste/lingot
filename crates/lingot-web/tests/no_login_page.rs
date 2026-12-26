//! #39 (26 décembre 2026) : une application sans comptes n'a pas de page de
//! connexion à déclarer. Atlas (public, sans compte) devait en écrire une
//! inutile.

fn check(toml: &str, src: &str) -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!(
        "lingot-web-no-login-{}-{}-{}",
        std::process::id(),
        toml.len(),
        src.len()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app.lingot"), src).unwrap();
    std::fs::write(
        dir.join("templates/home.html"),
        "<!doctype html><html lang=\"en\"><head><title>t</title></head><body><h1>t</h1></body></html>",
    )
    .unwrap();
    let out = lingot_web::load_program(&dir).map(|_| ()).map_err(|e| e.to_string());
    let _ = std::fs::remove_dir_all(&dir);
    out
}

const BARE: &str = "name = \"open\"\n[server]\nport = 8080\n[data]\npath = \"data/o.redb\"\n";
const NAMED: &str =
    "name = \"open\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/in\"\n[data]\npath = \"data/o.redb\"\n";

const PUBLIC: &str = "
table notes (id id primary key, body text not null);
view all_notes() as select n.id, n.body from notes n order by n.id limit 10 scan (notes);
policy all_notes: public;
page \"/\" () load notes = all_notes() render \"home.html\";
";

#[test]
fn an_application_without_accounts_needs_no_login_page() {
    check(BARE, PUBLIC).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_login_page_is_still_required_with_accounts_or_when_named() {
    // Une page `authenticated` : la page de connexion est exigée.
    let src = format!("{PUBLIC}page \"/me\" () authenticated render \"home.html\";\n");
    let e = check(BARE, &src).unwrap_err();
    assert!(e.contains("E0508") && e.contains("\"/login\""), "{e}");
    // Une vue réservée aux comptes : de même.
    let src = PUBLIC.replace("policy all_notes: public;", "policy all_notes: authenticated;");
    let e = check(BARE, &src).unwrap_err();
    assert!(e.contains("E0508"), "{e}");
    // Nommée dans lingot.toml : exigée, comptes ou non.
    let e = check(NAMED, PUBLIC).unwrap_err();
    assert!(e.contains("E0508") && e.contains("\"/in\""), "{e}");
}

/// Sans page de connexion, `404.html` se rend dans la mise en page de la
/// première page qui en a une (l'agent neuf d'Atlas v03 posait
/// `login_page = "/about"` pour l'obtenir).
#[tokio::test]
async fn without_a_login_page_the_404_uses_the_first_layout() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let dir = std::env::temp_dir().join(format!("lingot-web-no-login-404-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), BARE).unwrap();
    std::fs::write(
        dir.join("app.lingot"),
        PUBLIC.replace("render \"home.html\";", "render \"home.html\" layout \"base.html\";"),
    )
    .unwrap();
    std::fs::write(
        dir.join("templates/base.html"),
        "<!doctype html><html lang=\"en\"><head><title>B</title></head><body><nav id=\"site\">Site</nav><main>{{> content}}</main></body></html>",
    )
    .unwrap();
    std::fs::write(dir.join("templates/home.html"), "<h1>Home</h1>").unwrap();
    std::fs::write(
        dir.join("templates/404.html"),
        "<h1>Nowhere</h1><p id=\"lost\">Lost</p>",
    )
    .unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store =
        std::sync::Arc::new(lingot_store::Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = lingot_web::app::App::new(store, program, None, false).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(format!("GET /nope HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let raw = String::from_utf8_lossy(&raw);
    assert!(raw.starts_with("HTTP/1.1 404"), "{raw}");
    assert!(
        raw.contains("<nav id=\"site\">Site</nav>") && raw.contains("<p id=\"lost\">Lost</p>"),
        "{raw}"
    );
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

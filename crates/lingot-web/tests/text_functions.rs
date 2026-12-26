//! `replace`, `substring`, `split_part`, `strpos` (27 décembre 2026) : dans
//! la projection et le filtre d'une vue, dans un `check` et une écriture.
//! L'agent neuf de Notes v0.2 n'avait aucun moyen de découper un texte.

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

const TOML: &str = "name = \"txt\"\n[server]\nport = 8080\n[data]\npath = \"data/t.redb\"\n";

const SOURCE: &str = "
table contacts (id id primary key, email text not null, domain text not null);
action add(email text) as
begin
  check strpos(:email, '@') > 1 else 'invalid';
  insert into contacts (email, domain) values (:email, split_part(:email, '@', -1));
end;
view listed(d text) as
  select c.email, substring(c.email, 1, strpos(c.email, '@') - 1) as name,
         replace(c.domain, '.', ' · ') as shown
  from contacts c where split_part(c.domain, '.', 1) = :d order by c.id limit 20 scan (contacts);
policy add: public;
policy listed: public;
expose action add as post \"/api/contacts\" status 201;
expose view listed as get \"/api/contacts\";
";

#[tokio::test]
async fn text_functions_cut_and_rewrite_text() {
    let dir = std::env::temp_dir().join(format!("lingot-web-textfn-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    for e in ["zoé@exemple.fr", "max@exemple.org", "li@autre.fr"] {
        let (st, body) = send(port, "POST", "/api/contacts", &format!("{{\"email\":\"{e}\"}}")).await;
        assert_eq!(st, 201, "{body}");
    }
    let (st, body) = send(port, "POST", "/api/contacts", "{\"email\":\"@exemple.fr\"}").await;
    assert_eq!(st, 400, "{body}");
    let (st, body) = send(port, "GET", "/api/contacts?d=exemple", "").await;
    assert_eq!(st, 200, "{body}");
    assert!(body.contains("\"name\":\"zoé\""), "{body}");
    assert!(body.contains("\"shown\":\"exemple · fr\""), "{body}");
    assert!(body.contains("\"name\":\"max\""), "{body}");
    assert!(!body.contains("li@autre.fr"), "{body}");
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_wrong_argument_type_names_the_signature() {
    let src = lingot_check::SourceSet {
        toml: Some(TOML.into()),
        files: vec![(
            "app.lingot".into(),
            "table t (id id primary key, n int not null);\nview v() as select substring(x.n, 1, 2) as s from t x order by x.id limit 5 scan (t);\npolicy v: public;\n".into(),
        )],
        ..Default::default()
    };
    let res = lingot_check::check(&src);
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0205")
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(e.message.contains("first argument of `substring`"), "{}", e.message);
    assert!(e.fix.contains("substring(text, start, count)"), "{}", e.fix);
}

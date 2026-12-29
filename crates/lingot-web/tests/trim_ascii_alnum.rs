//! `trim_ascii(t)` et `only_alnum(t, autres)` (30 décembre 2026) : les cinq
//! agents de Notes avaient chacun écrit un module WebAssembly pour retirer
//! les seuls blancs ASCII (l'espace insécable reste) et pour accepter un
//! mot-clé « de lettres Unicode, de chiffres, de `-` et de `_` ».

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
table tags (id id primary key, word text not null, note text not null, unique (word));
action add(word text, note text = '') as
begin
  let w = lower(trim_ascii(:word));
  check length(:w) between 1 and 30 and only_alnum(:w, '-_') else 'invalid';
  insert into tags (word, note) values (:w, trim_ascii(:note));
end;
view listed() as
  select t.word, t.note, length(t.note) as n from tags t order by t.id limit 20 scan (tags);
policy add: public;
policy listed: public;
expose action add as post \"/api/tags\" status 201;
expose view listed as get \"/api/tags\";
";

#[tokio::test]
async fn trim_ascii_keeps_a_no_break_space_and_only_alnum_takes_any_letter() {
    let dir = std::env::temp_dir().join(format!("lingot-web-trimascii-{}", std::process::id()));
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
    // Lettres de toute écriture, chiffres, `-` et `_`.
    for w in ["Été", "  idée-2  ", "日本語", "ελλάδα_1", "\\tŒuvre\\n"] {
        let (st, body) = send(port, "POST", "/api/tags", &format!("{{\"word\":\"{w}\"}}")).await;
        assert_eq!(st, 201, "{w}: {body}");
    }
    for w in ["a b", "x!", "", "   ", "é.", "a\u{a0}"] {
        let (st, body) = send(port, "POST", "/api/tags", &format!("{{\"word\":\"{w}\"}}")).await;
        assert_eq!(st, 400, "{w:?}: {body}");
    }
    // L'espace insécable de bord reste ; les blancs ASCII partent.
    let (st, body) = send(
        port,
        "POST",
        "/api/tags",
        "{\"word\":\"nbsp\",\"note\":\" \\t\u{a0}x\u{a0}\\r\\n \"}",
    )
    .await;
    assert_eq!(st, 201, "{body}");
    let (st, body) = send(port, "GET", "/api/tags", "").await;
    assert_eq!(st, 200, "{body}");
    for w in ["\"été\"", "\"idée-2\"", "\"日本語\"", "\"ελλάδα_1\"", "\"œuvre\""] {
        assert!(body.contains(&format!("\"word\":{w}")), "{w}: {body}");
    }
    assert!(body.contains("\"note\":\"\u{a0}x\u{a0}\",\"n\":3"), "{body}");
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn trim_ascii_and_only_alnum_are_checked() {
    let errs = |src: &str| -> String {
        let s = lingot_check::SourceSet {
            toml: Some(TOML.into()),
            files: vec![("app.lingot".into(), src.into())],
            ..Default::default()
        };
        lingot_check::check(&s)
            .errors
            .iter()
            .map(|e| format!("{} {} | {}", e.code, e.message, e.fix))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let table = "table t (id id primary key, n int not null, s text not null);\n";
    let e = errs(&format!(
        "{table}view v() as select trim_ascii(x.n) as s from t x order by x.id limit 5 scan (t);\npolicy v: public;\n"
    ));
    assert!(e.contains("E0205") && e.contains("trim_ascii"), "{e}");
    let e = errs(&format!(
        "{table}view v() as select only_alnum(x.s) as s from t x order by x.id limit 5 scan (t);\npolicy v: public;\n"
    ));
    assert!(
        e.contains("E0204") && e.contains("only_alnum(text, other characters)"),
        "{e}"
    );
    let e = errs(&format!("{table}function trim_ascii(a text) as :a;\n"));
    assert!(e.contains("E0207"), "{e}");
}

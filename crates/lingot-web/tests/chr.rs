//! `chr(n)` (30 décembre 2026) : une chaîne littérale tient sur une ligne et
//! n'a pas d'échappement ; l'agent de Réservations v0.1 a dû écrire ses
//! e-mails en texte brut sur une seule ligne. `chr(10)` donne le saut de
//! ligne, comme en PostgreSQL.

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

const TOML: &str = "name = \"chr\"\n[server]\nport = 8080\n[data]\npath = \"data/t.redb\"\n";

const SOURCE: &str = "
table mails (id id primary key, body text not null);
action send(name text) as
begin
  check length(:name) between 1 and 50 else 'invalid';
  insert into mails (body) values ('Bonjour ' || :name || ',' || chr(10) || chr(10) || 'Votre réservation' || chr(9) || 'est confirmée.' || chr(8364));
end;
view listed() as select m.body from mails m order by m.id limit 20 scan (mails);
policy send: public;
policy listed: public;
expose action send as post \"/api/mails\" status 201;
expose view listed as get \"/api/mails\";
";

#[tokio::test]
async fn chr_puts_a_line_feed_and_a_tab_in_a_text() {
    let dir = std::env::temp_dir().join(format!("lingot-web-chr-{}", std::process::id()));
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
    let (st, body) = send(port, "POST", "/api/mails", "{\"name\":\"Zoé\"}").await;
    assert_eq!(st, 201, "{body}");
    let (st, body) = send(port, "GET", "/api/mails", "").await;
    assert_eq!(st, 200, "{body}");
    assert!(
        body.contains("\"body\":\"Bonjour Zoé,\\n\\nVotre réservation\\test confirmée.€\""),
        "{body}"
    );
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chr_takes_a_literal_code_point() {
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
    let table = "table t (id id primary key, n int not null);\n";
    for arg in ["0", "x.n", "1114112", "55296", "'a'"] {
        let e = errs(&format!(
            "{table}view v() as select chr({arg}) as s from t x order by x.id limit 5 scan (t);\npolicy v: public;\n"
        ));
        assert!(e.contains("E0205") && e.contains("chr(10)"), "{arg}: {e}");
    }
    let e = errs(&format!("{table}function chr(a int) as :a;\n"));
    assert!(e.contains("E0207"), "{e}");
    // Une chaîne coupée par un saut de ligne : la correction nomme `chr(10)`.
    let e = errs(&format!(
        "{table}view v() as select 'a\nb' as s from t x order by x.id limit 5 scan (t);\n"
    ));
    assert!(e.contains("E0105") && e.contains("chr(10)"), "{e}");
}

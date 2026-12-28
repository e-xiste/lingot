//! `[server] max_view_rows` (28 décembre 2026) : la borne de `limit n` et de
//! `page n max m` (1 000 par défaut) se relève par déclaration. L'agent neuf
//! de Notes v0.2 ne pouvait pas rendre une liste « non paginée » de plus de
//! 1 000 membres.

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

const TOML: &str = "name = \"rows\"\n[server]\nport = 8080\nmax_view_rows = 5000\n[data]\npath = \"data/r.redb\"\n";

const SOURCE: &str = "
table items (id id primary key, n int not null);
action fill(base int) as
begin
  insert into items (n) select :base + g.value from generate_series(1, 1000) g;
end;
view everything() as select i.n from items i order by i.n limit 5000 scan (items);
view paged() as select i.n from items i order by i.n, i.id page 100 max 3000 scan (items);
policy fill: public;
policy everything: public;
policy paged: public;
expose action fill as post \"/api/fill\" status 201;
expose view everything as get \"/api/items\";
expose view paged as get \"/api/paged\";
";

#[tokio::test]
async fn a_raised_bound_returns_more_than_a_thousand_rows() {
    let dir = std::env::temp_dir().join(format!("lingot-web-maxrows-{}", std::process::id()));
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
    for base in [0, 1000, 2000] {
        let (st, body) = send(port, "POST", "/api/fill", &format!("{{\"base\":{base}}}")).await;
        assert!(st == 201 || st == 200, "{st} {body}");
    }
    let (st, body) = send(port, "GET", "/api/items", "").await;
    assert_eq!(st, 200, "{body}");
    assert_eq!(body.matches("\"n\":").count(), 3000, "{}", &body[..200.min(body.len())]);
    assert!(
        body.contains("{\"n\":3000}]"),
        "{}",
        &body[body.len().saturating_sub(200)..]
    );
    // `page 100 max 3000` : `?limit=2500` rend 2 500 lignes ; au-delà du
    // `max`, le paramètre est refusé.
    let (st, body) = send(port, "GET", "/api/paged?limit=2500", "").await;
    assert_eq!(st, 200, "{body}");
    assert_eq!(body.matches("\"n\":").count(), 2500);
    let (st, _) = send(port, "GET", "/api/paged?limit=3001", "").await;
    assert_eq!(st, 400);
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

fn check_with(toml: &str, view: &str) -> lingot_check::Checked {
    lingot_check::check(&lingot_check::SourceSet {
        toml: Some(toml.into()),
        files: vec![(
            "app.lingot".into(),
            format!("table t (id id primary key, n int not null);\n{view}\npolicy v: public;\n"),
        )],
        ..Default::default()
    })
}

#[test]
fn the_default_bound_names_the_setting_that_raises_it() {
    let plain = TOML.replace("max_view_rows = 5000\n", "");
    let r = check_with(
        &plain,
        "view v() as select x.n from t x order by x.id limit 2000 scan (t);",
    );
    let e = r.errors.first().expect("limit 2000 must be refused by default");
    assert_eq!(e.code, "E0402", "{e:?}");
    assert!(e.fix.contains("max_view_rows = 2000"), "{e:?}");
    let r = check_with(
        &plain,
        "view v() as select x.n from t x order by x.id page 50 max 4000 scan (t);",
    );
    let e = r.errors.first().expect("page max 4000 must be refused by default");
    assert!(e.fix.contains("max_view_rows = 4000"), "{e:?}");
    // Relevée, la même vue compile ; au-delà de la borne déclarée, non.
    assert!(
        check_with(
            TOML,
            "view v() as select x.n from t x order by x.id limit 5000 scan (t);"
        )
        .errors
        .is_empty()
    );
    let r = check_with(
        TOML,
        "view v() as select x.n from t x order by x.id limit 5001 scan (t);",
    );
    assert_eq!(r.errors[0].code, "E0402");
    // Au-delà du plafond, la correction ne propose pas de relever la borne.
    let r = check_with(
        &plain,
        "view v() as select x.n from t x order by x.id limit 200000 scan (t);",
    );
    assert!(!r.errors[0].fix.contains("max_view_rows"), "{:?}", r.errors[0]);
}

#[test]
fn the_setting_is_bounded() {
    for bad in ["999", "100001", "x"] {
        let toml = TOML.replace("5000", bad);
        let r = check_with(&toml, "view v() as select x.n from t x order by x.id limit 5 scan (t);");
        let e = r.errors.first().unwrap_or_else(|| panic!("{bad}"));
        assert_eq!(e.code, "E0130", "{bad}: {e:?}");
        assert!(e.fix.contains("max_view_rows = 1000"), "{e:?}");
    }
}

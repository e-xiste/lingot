//! Issue #38 (retours d'Atlas v0.3, 28 décembre 2026) : `download ... as
//! json`, la coupe déclarée `max n`, `as csv plain` (sans marque d'ordre des
//! octets) et le tri choisi par `sort => :sort`. Avant, l'agent d'Atlas
//! avait écrit un module Rust de 215 lignes pour les trois.

use lingot_store::Store;
use lingot_web::app::App;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Statut, en-têtes et corps (morceaux décodés), et si le corps s'est
/// terminé normalement.
async fn get(port: u16, method: &str, path: &str, body: &str) -> (u16, String, Vec<u8>, bool) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\naccept: application/json\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&raw[..at]).to_lowercase();
    let rest = &raw[at + 4..];
    let status = head[9..12].parse().unwrap();
    if !head.contains("transfer-encoding: chunked") {
        return (status, head, rest.to_vec(), true);
    }
    let (mut out, mut i) = (Vec::new(), 0);
    loop {
        let Some(eol) = rest[i..].windows(2).position(|w| w == b"\r\n") else {
            return (status, head, out, false);
        };
        let size = usize::from_str_radix(std::str::from_utf8(&rest[i..i + eol]).unwrap(), 16).unwrap();
        i += eol + 2;
        if size == 0 {
            return (status, head, out, true);
        }
        out.extend_from_slice(&rest[i..i + size]);
        i += size + 2;
    }
}

const TOML: &str = "name = \"exports\"\n[server]\nport = 8080\n[data]\npath = \"data/e.redb\"\n";

const SOURCE: &str = "
table items (id id primary key, n int not null, label text not null);
action fill(base int) as
begin
  insert into items (n, label) select :base + g.value, 'item ' || (:base + g.value) from generate_series(1, 1000) g;
end;
policy fill: public;
expose action fill as post \"/api/fill\" status 201;
view all_items() as
  select i.id, i.n, i.label as item.label, array(select x.n from items x where x.id = i.id order by x.id limit 1) as same
  from items i order by i.id page 500 scan (items);
policy all_items: public;
view sorted_items() as
  select i.id, i.n, i.label from items i order by i.id page 500 sort (n) scan (items);
policy sorted_items: public;
download \"/exports/items.json\" () from all_items() as json;
download \"/exports/first.json\" () from all_items() as json max 1200;
download \"/exports/items.csv\" (sort text = null) from sorted_items(sort => :sort) as csv plain max 1500;
download \"/exports/bom.csv\" () from sorted_items() as csv max 3;
";

#[tokio::test]
async fn json_exports_cut_where_declared_and_follow_the_sort() {
    let dir = std::env::temp_dir().join(format!("lingot-web-exports-json-{}", std::process::id()));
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
    for base in [0, 1000] {
        let (st, _, body, _) = get(port, "POST", "/api/fill", &format!("{{\"base\":{base}}}")).await;
        assert!(st == 201 || st == 200, "{st} {}", String::from_utf8_lossy(&body));
    }

    // Tout, en JSON, sur plusieurs paquets : un objet par ligne, comme l'API
    // (objet imbriqué d'un alias pointé, liste d'un `array`).
    let (st, head, body, complete) = get(port, "GET", "/exports/items.json", "").await;
    let text = String::from_utf8(body).unwrap();
    assert_eq!(st, 200, "{text}");
    assert!(complete);
    assert!(head.contains("content-type: application/json"), "{head}");
    assert!(
        head.contains("content-disposition: attachment; filename=\"items.json\""),
        "{head}"
    );
    assert!(
        text.starts_with("{\"rows\":[{\"id\":1,\"n\":1,\"item\":{\"label\":\"item 1\"},\"same\":[1]},"),
        "{}",
        &text[..120]
    );
    assert!(text.ends_with("\"same\":[2000]}]}"), "{}", &text[text.len() - 80..]);
    assert_eq!(text.matches("\"item\":").count(), 2000);
    assert!(!text.contains(",,") && !text.contains("[,"), "separators");

    // `max 1200` : les 1 200 premières, le fichier complet.
    let (st, _, body, complete) = get(port, "GET", "/exports/first.json", "").await;
    let text = String::from_utf8(body).unwrap();
    assert_eq!(st, 200);
    assert!(complete);
    assert_eq!(text.matches("\"item\":").count(), 1200);
    assert!(text.ends_with("\"same\":[1200]}]}"), "{}", &text[text.len() - 80..]);

    // `as csv plain max 1500`, trié par `sort=-n` : sans marque d'ordre des
    // octets, l'en-tête en premier, les 1 500 plus grands `n`.
    let (st, _, body, complete) = get(port, "GET", "/exports/items.csv?sort=-n", "").await;
    let text = String::from_utf8(body).unwrap();
    assert_eq!(st, 200, "{text}");
    assert!(complete);
    assert!(
        text.starts_with("id,n,label\r\n2000,2000,item 2000\r\n1999,1999,"),
        "{}",
        &text[..60]
    );
    assert_eq!(text.lines().count(), 1501);
    assert!(text.ends_with("501,501,item 501\r\n"), "{}", &text[text.len() - 40..]);
    // Sans tri : l'ordre écrit.
    let (_, _, body, _) = get(port, "GET", "/exports/items.csv", "").await;
    assert!(body.starts_with(b"id,n,label\r\n1,1,item 1\r\n"));
    // Un tri que la vue ne déclare pas : 400, comme pour une page.
    let (st, _, _, _) = get(port, "GET", "/exports/items.csv?sort=label", "").await;
    assert_eq!(st, 400);
    // `as csv` garde la marque d'ordre des octets (Excel).
    let (_, _, body, _) = get(port, "GET", "/exports/bom.csv", "").await;
    assert!(body.starts_with(b"\xEF\xBB\xBFid,n,label\r\n"));
    assert_eq!(String::from_utf8_lossy(&body).lines().count(), 4);
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

fn check_with(toml: &str, extra: &str) -> lingot_check::Checked {
    lingot_check::check(&lingot_check::SourceSet {
        toml: Some(toml.into()),
        files: vec![(
            "app.lingot".into(),
            format!(
                "table t (id id primary key, n int not null);\nview v() as select x.id, x.n from t x order by x.id page 100 scan (t);\npolicy v: public;\n{extra}\n"
            ),
        )],
        ..Default::default()
    })
}

#[test]
fn a_json_export_is_named_json_and_its_bound_fits_the_server() {
    assert!(
        check_with(TOML, "download \"/e.json\" () from v() as json max 10000;")
            .errors
            .is_empty()
    );
    let r = check_with(TOML, "download \"/e.csv\" () from v() as json;");
    assert_eq!(r.errors[0].code, "E0605", "{:?}", r.errors);
    assert!(r.errors[0].fix.contains(".json"), "{:?}", r.errors[0]);
    let r = check_with(TOML, "download \"/e.json\" () from v() as json max 2000000;");
    assert_eq!(r.errors[0].code, "E0605", "{:?}", r.errors);
    assert!(r.errors[0].fix.contains("max_export_rows"), "{:?}", r.errors[0]);
    let r = check_with(TOML, "download \"/e.json\" () from v() as json max;");
    assert_eq!(r.errors[0].code, "E0101", "{:?}", r.errors);
    let r = check_with(TOML, "download \"/e.csv\" () from v() as csv plain local;");
    assert_eq!(r.errors[0].code, "E0101", "{:?}", r.errors);
}

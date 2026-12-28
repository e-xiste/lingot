//! Retours d'Atlas v0.3 (29 décembre 2026) : une vue `returns one` qui
//! projette un `array(select ...)` laisse l'appelant choisir l'ordre de cet
//! `array` par `sort (...)` (`?sort=name`, `?sort=-population`). Avant,
//! l'agent d'Atlas tenait une table des positions de chaque ville dans
//! chacun des quatre tris (4 000 000 de lignes).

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

const TOML: &str = "name = \"arraysort\"\n[server]\nport = 8080\n[data]\npath = \"data/a.redb\"\n";

const SOURCE: &str = "
table worlds (id id primary key, name text not null);
table cities (id id primary key, world_id id not null references worlds(id) on delete cascade, name text not null, population int not null);
action fill() as
begin
  let w = insert into worlds (name) values ('earth') returning id;
  insert into cities (world_id, name, population)
    select :w, 'c' || lpad((g.value * 37) % 300, 3, '0'), (g.value * 7919) % 1000 from generate_series(1, 300) g;
end;
policy fill: public;
expose action fill as post \"/api/fill\" status 201;
view api_cities(size int = null, page int = null) returns one as
  check :size is null or :size between 1 and 100 else 'invalid'
  check :page is null or :page >= 1 else 'invalid'
  select (select count(*) from cities y where y.world_id = w.id) as count,
         coalesce(:page, 1) as page,
         array(select x.id, x.name, x.population from cities x
               where x.world_id = w.id
               order by x.population desc, x.id
               limit coalesce(:size, 25) max 100
               offset (coalesce(:page, 1) - 1) * coalesce(:size, 25)) as rows
  from worlds w where w.id = 1
  sort (name, population);
policy api_cities: public;
expose view api_cities as get \"/api/cities\";
";

fn rows(body: &[u8]) -> Vec<(i64, String, i64)> {
    let text = String::from_utf8_lossy(body);
    let at = text.find("\"rows\":[").unwrap_or_else(|| panic!("{text}"));
    let field = |o: &str, k: &str| -> String {
        let from = o.find(&format!("\"{k}\":")).unwrap_or_else(|| panic!("{k} in {o}")) + k.len() + 3;
        let rest = &o[from..];
        let end = rest.find([',', '}']).unwrap_or(rest.len());
        rest[..end].trim_matches('"').to_string()
    };
    text[at + 8..]
        .split('{')
        .skip(1)
        .map(|o| {
            (
                field(o, "id").parse().unwrap(),
                field(o, "name"),
                field(o, "population").parse().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn the_caller_chooses_the_order_of_the_array() {
    let dir = std::env::temp_dir().join(format!("lingot-web-array-sort-{}", std::process::id()));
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

    let (st, _, body, _) = get(port, "POST", "/api/fill", "{}").await;
    assert_eq!(st, 201, "{}", String::from_utf8_lossy(&body));
    // Toutes les villes, dans l'ordre par défaut : la référence.
    let mut all = Vec::new();
    for page in 1..=3 {
        let (st, _, body, _) = get(port, "GET", &format!("/api/cities?size=100&page={page}"), "").await;
        assert_eq!(st, 200, "{}", String::from_utf8_lossy(&body));
        all.extend(rows(&body));
    }
    assert_eq!(all.len(), 300);
    let mut want = all.clone();
    want.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
    assert_eq!(all, want, "default order");
    for (key, order) in [
        (
            "name",
            Box::new(|a: &(i64, String, i64), b: &(i64, String, i64)| a.1.cmp(&b.1).then(a.0.cmp(&b.0)))
                as Box<dyn Fn(&_, &_) -> std::cmp::Ordering>,
        ),
        (
            "-name",
            Box::new(|a: &(i64, String, i64), b: &(i64, String, i64)| b.1.cmp(&a.1).then(a.0.cmp(&b.0))),
        ),
        (
            "population",
            Box::new(|a: &(i64, String, i64), b: &(i64, String, i64)| a.2.cmp(&b.2).then(a.0.cmp(&b.0))),
        ),
        (
            "-population",
            Box::new(|a: &(i64, String, i64), b: &(i64, String, i64)| b.2.cmp(&a.2).then(a.0.cmp(&b.0))),
        ),
    ] {
        let mut want = all.clone();
        want.sort_by(|a, b| order(a, b));
        let mut got = Vec::new();
        for page in 1..=4 {
            let (st, _, body, _) = get(port, "GET", &format!("/api/cities?sort={key}&size=80&page={page}"), "").await;
            assert_eq!(st, 200, "{key}: {}", String::from_utf8_lossy(&body));
            got.extend(rows(&body));
        }
        assert_eq!(got, want, "sort={key}");
    }
    let (st, _, body, _) = get(port, "GET", "/api/cities?sort=area", "").await;
    assert_eq!(st, 400, "{}", String::from_utf8_lossy(&body));
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sort_of_a_returns_one_view_names_columns_of_its_one_array() {
    let check = |src: &str| {
        let s = lingot_check::SourceSet {
            toml: Some(TOML.into()),
            files: vec![("app.lingot".into(), src.into())],
            ..Default::default()
        };
        lingot_check::check(&s)
            .errors
            .iter()
            .map(|e| format!("{} {}", e.code, e.message))
            .collect::<Vec<_>>()
    };
    let base = "table worlds (id id primary key, name text not null);\ntable cities (id id primary key, world_id id not null references worlds(id) on delete cascade, name text not null, population int not null);\n";
    let none = format!(
        "{base}view one(i id) returns one as select c.name from cities c where c.id = :i sort (name);\npolicy one: public;\n"
    );
    let e = check(&none);
    assert!(
        e.iter()
            .any(|e| e.starts_with("E0410") && e.contains("nothing to sort")),
        "{e:?}"
    );
    let unknown = format!(
        "{base}view one() returns one as select array(select x.id, x.name from cities x where x.world_id = w.id order by x.name, x.id limit 10) as rows from worlds w where w.id = 1 sort (area);\npolicy one: public;\n"
    );
    let e = check(&unknown);
    assert!(
        e.iter()
            .any(|e| e.starts_with("E0410") && e.contains("projects no column `area`")),
        "{e:?}"
    );
    let two = format!(
        "{base}view one() returns one as select array(select x.id from cities x where x.world_id = w.id order by x.id limit 10) as a, array(select x.name from cities x where x.world_id = w.id order by x.name, x.id limit 10) as b from worlds w where w.id = 1 sort (name);\npolicy one: public;\n"
    );
    let e = check(&two);
    assert!(
        e.iter().any(|e| e.starts_with("E0410") && e.contains("2 `array(...)`")),
        "{e:?}"
    );
}

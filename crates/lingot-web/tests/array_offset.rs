//! #39 (26 décembre 2026) : `array(select ... limit <expr> max n offset
//! <expr>)`. L'API d'Atlas veut `{"count", "page", "rows"}` pour toute page,
//! filtre compris ; l'agent neuf écrivait une vue par taille et ne servait
//! que la page 1 sous un filtre.

use lingot_store::Store;
use lingot_web::app::App;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn get(port: u16, path: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\naccept: application/json\r\nconnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

const TOML: &str =
    "name = \"offset\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/o.redb\"\n";

const SOURCE: &str = "
table zones (id id primary key, name text not null);
table places (id id primary key, zone_id id not null references zones(id) on delete cascade, rank int not null, name text not null);
view places_of(zone_id id, size int = null, page int = null) returns one as
  select z.name as zone, coalesce(:page, 1) as page,
    array(select p.rank, p.name from places p where p.zone_id = z.id
          order by p.rank
          limit coalesce(:size, 3) max 10
          offset (coalesce(:page, 1) - 1) * coalesce(:size, 3)) as rows
  from zones z where z.id = :zone_id;
policy places_of: public;
expose view places_of as get \"/api/zones/{zone_id}\";
page \"/\" () render \"home.html\";
";

const HOME: &str = "<!doctype html><html lang=\"en\"><head><title>t</title></head><body><h1>t</h1></body></html>";

fn ranks(body: &str) -> Vec<i64> {
    body.split("\"rank\":")
        .skip(1)
        .map(|t| t.split(|c: char| !c.is_ascii_digit()).next().unwrap().parse().unwrap())
        .collect()
}

#[tokio::test]
async fn an_array_takes_a_computed_limit_and_an_offset() {
    let dir = std::env::temp_dir().join(format!("lingot-web-array-offset-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("templates/home.html"), HOME).unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let seed = dir.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::write(seed.join("zones.csv"), "id,name\n1,A\n2,B\n").unwrap();
    // Zone 1 : rangs 1..=11 ; zone 2 : rangs 101..=102.
    let mut csv = String::from("id,zone_id,rank,name\n");
    for i in 1..=11 {
        csv.push_str(&format!("{i},1,{i},P{i}\n"));
    }
    csv.push_str("12,2,101,Q1\n13,2,102,Q2\n");
    std::fs::write(seed.join("places.csv"), csv).unwrap();
    lingot_store::import::import_dir(&store, &program.schema, &seed, &|p: &[String]| p.to_vec()).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    let cases: [(&str, Vec<i64>); 7] = [
        ("/api/zones/1", vec![1, 2, 3]),
        ("/api/zones/1?page=2", vec![4, 5, 6]),
        ("/api/zones/1?page=4", vec![10, 11]),
        ("/api/zones/1?page=5", vec![]),
        ("/api/zones/1?size=5&page=2", vec![6, 7, 8, 9, 10]),
        ("/api/zones/1?size=10&page=1", (1..=10).collect()),
        ("/api/zones/2?page=1", vec![101, 102]),
    ];
    for (path, want) in cases {
        let (status, body) = get(port, path).await;
        assert_eq!(status, 200, "{path}: {body}");
        assert_eq!(ranks(&body), want, "{path}: {body}");
    }
    // Taille hors de 1..=10, page qui rend un décalage négatif : 400.
    for path in ["/api/zones/1?size=11", "/api/zones/1?size=0", "/api/zones/1?page=0"] {
        let (status, body) = get(port, path).await;
        assert_eq!(status, 400, "{path}: {body}");
    }
    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn offset_and_computed_limit_are_refused_outside_their_place() {
    let check = |src: &str| -> Vec<String> {
        let dir = std::env::temp_dir().join(format!(
            "lingot-web-array-offset-c-{}-{}",
            std::process::id(),
            src.len()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("templates")).unwrap();
        std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
        std::fs::write(
            dir.join("app.lingot"),
            format!("{}\n{src}", &SOURCE[..SOURCE.find("view places_of").unwrap()]),
        )
        .unwrap();
        std::fs::write(dir.join("templates/home.html"), HOME).unwrap();
        let out = match lingot_web::load_program(&dir) {
            Ok(_) => Vec::new(),
            Err(e) => vec![e.to_string()],
        };
        let _ = std::fs::remove_dir_all(&dir);
        out
    };
    // Hors d'un `array(...)` : E0110, comme avant.
    let e = check(
        "view v() as select p.id from places p where p.zone_id = 1 order by p.rank limit 10 offset 5;\npolicy v: public;\npage \"/\" () render \"home.html\";",
    );
    assert!(e.iter().any(|m| m.contains("E0110") && m.contains("numbered")), "{e:?}");
    // Un tri en mémoire (aucun index ne sert une expression) : refusé.
    let e = check(
        "view v(zone_id id) returns one as select z.name, array(select p.name from places p where p.zone_id = z.id order by p.rank * 2 limit 3 max 10 offset 3) as rows from zones z where z.id = :zone_id;\npolicy v: public;\npage \"/\" () render \"home.html\";",
    );
    assert!(e.iter().any(|m| m.contains("E0404") && m.contains("index")), "{e:?}");
    // Une taille calculée sans `max` : la forme est dite.
    let e = check(
        "view v(zone_id id, n int = 3) returns one as select z.name, array(select p.name from places p where p.zone_id = z.id order by p.rank limit :n) as rows from zones z where z.id = :zone_id;\npolicy v: public;\npage \"/\" () render \"home.html\";",
    );
    assert!(e.iter().any(|m| m.contains("max 100")), "{e:?}");
}

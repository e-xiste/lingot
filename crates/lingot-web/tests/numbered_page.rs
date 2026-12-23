//! Issue #4 : `page n numbered k`, sauter à la page N, avec ou sans filtre.
//! Atlas ne pouvait pas servir `?q=…&page=N` (positions précalculées sans
//! filtre seulement).
use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    head: String,
    body: String,
}

async fn get(port: u16, path: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\naccept: application/json\r\nconnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let raw = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    Resp {
        status: head[9..12].parse().unwrap(),
        head: head.to_string(),
        body: body.to_string(),
    }
}

const TOML: &str =
    "name = \"pages\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n[ui]\n";

const SOURCE: &str = "
table places (id id primary key, name text not null, zone int not null);
view list(zone int = null) as
  select p.id, p.name from places p
  where :zone is null or p.zone = :zone
  order by p.id
  page 3 numbered 5
  scan (places);
policy list: public;
expose view list as get \"/api/places\";
page \"/login\" () render \"login.html\";
page \"/\" (zone int = null, page int = 1, cursor text = null)
  load places = list(zone => :zone, page => :page, cursor => :cursor)
  render \"home.html\";
";

const HOME: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Places</title></head><body><h1>Places</h1><ul>{{#each places.rows as p}}<li>{{p.id}}</li>{{/each}}</ul><nav ui=\"paginator places\" aria-label=\"Pages\"><a rel=\"first\">First</a><a rel=\"prev\">Previous</a><a rel=\"next\">Next</a></nav></body></html>";
const LOGIN: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>In</title></head><body><h1>In</h1></body></html>";

async fn start(name: &str) -> (u16, PathBuf) {
    let dir = std::env::temp_dir().join(format!("lingot-web-numbered-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (f, html) in [("home.html", HOME), ("login.html", LOGIN)] {
        std::fs::write(dir.join("templates").join(f), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let seed = dir.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    // 20 lieux ; zone 1 pour les identifiants pairs.
    let mut csv = String::from("id,name,zone\n");
    for i in 1..=20 {
        csv.push_str(&format!("{i},P{i},{}\n", if i % 2 == 0 { 1 } else { 2 }));
    }
    std::fs::write(seed.join("places.csv"), csv).unwrap();
    lingot_store::import::import_dir(&store, &program.schema, &seed, &|p: &[String]| p.to_vec()).unwrap();
    let app = App::new(store, program, None, false).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(lingot_web::serve_on(app, listener));
    (port, dir)
}

fn ids(body: &str) -> Vec<u64> {
    body.split("<li>")
        .skip(1)
        .map(|s| s.split('<').next().unwrap().parse().unwrap())
        .collect()
}

#[tokio::test]
async fn a_numbered_page_jumps_to_page_n_with_or_without_a_filter() {
    let (port, dir) = start("jump").await;
    assert_eq!(ids(&get(port, "/").await.body), [1, 2, 3]);
    assert_eq!(ids(&get(port, "/?page=3").await.body), [7, 8, 9]);
    // Avec le filtre : la page 2 des pairs.
    assert_eq!(ids(&get(port, "/?zone=1&page=2").await.body), [8, 10, 12]);
    assert_eq!(ids(&get(port, "/?zone=1&page=4").await.body), [20]);
    // Au-delà des lignes, une page vide ; au-delà de k, ou 0, refusé.
    let empty = get(port, "/?zone=1&page=5").await;
    assert_eq!(empty.status, 200);
    assert!(ids(&empty.body).is_empty());
    for bad in ["/?page=6", "/?page=0", "/?page=-1"] {
        let r = get(port, bad).await;
        assert_eq!(r.status, 400, "{bad}: {}", r.head);
    }
    // L'API : même numéro, et des curseurs pour poursuivre de là.
    let r = get(port, "/api/places?zone=1&page=2").await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(
        r.body.contains("\"id\":8") && r.body.contains("\"id\":12") && !r.body.contains("\"id\":6,"),
        "{}",
        r.body
    );
    assert!(r.body.contains("\"next_cursor\":\""), "{}", r.body);
    let next = r
        .body
        .split("\"next_cursor\":\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_string();
    let after = get(port, &format!("/api/places?zone=1&cursor={next}")).await;
    assert!(
        after.body.contains("\"id\":14") && after.body.contains("\"id\":18"),
        "{}",
        after.body
    );
    // Un curseur et une page > 1 ensemble : ambigu, refusé.
    let both = get(port, &format!("/api/places?zone=1&cursor={next}&page=2")).await;
    assert_eq!(both.status, 400, "{}", both.body);
    // Rapport n° 83, m3 : le paramètre et l'attendu, comme `limit`.
    assert!(both.body.contains("\"param\":\"page\""), "{}", both.body);
    let r = get(port, "/api/places?page=9").await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(
        r.body.contains("\"param\":\"page\"") && r.body.contains("an integer from 1 to 5"),
        "{}",
        r.body
    );
    // Les liens du composant retirent le numéro : « suivant » de la page 2
    // suit par curseur, sans `page=2` qui le ferait refuser.
    let html = get(port, "/?zone=1&page=2").await.body;
    let next = link(&html, "next").expect("next link");
    assert!(
        next.contains("zone=1") && next.contains("cursor=") && !next.contains("page="),
        "{next}"
    );
    assert_eq!(ids(&get(port, &next).await.body), [14, 16, 18]);
    let prev = link(&html, "prev").expect("previous link");
    assert!(!prev.contains("page="), "{prev}");
    assert_eq!(ids(&get(port, &prev).await.body), [2, 4, 6]);
    let first = link(&html, "first").expect("first link");
    assert!(!first.contains("page="), "{first}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn link(body: &str, rel: &str) -> Option<String> {
    let key = format!("rel=\"{rel}\"");
    let at = body.find(&key)?;
    let tag_start = body[..at].rfind("<a")?;
    let tag = &body[tag_start..body[at..].find('>')? + at];
    let h = tag.find("href=\"")? + 6;
    Some(tag[h..].split('"').next()?.replace("&amp;", "&"))
}

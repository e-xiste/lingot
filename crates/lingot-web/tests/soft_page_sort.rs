//! 26 décembre 2026 (Atlas, agent neuf) : un numéro de page hors de 1..k ou
//! un tri inconnu, bien formés, suivent le `else '<code>'` du paramètre de la
//! page comme une valeur mal formée : son défaut, la page rendue (200) et
//! `request.error`. Sans `else`, toujours 400. Au-delà de k, la page est vide
//! si la liste finit avant (F2-16), sinon refusée (400).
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
view list() as
  select p.id, p.name, p.zone from places p
  order by p.id
  page 3 numbered 5 sort (name, zone)
  scan (places);
policy list: public;
view evens() as
  select p.id, p.name, p.zone from places p
  where p.zone = 1
  order by p.id
  page 3 numbered 5
  scan (places);
policy evens: public;
page \"/evens\" (page int = 1)
  load places = evens(page => :page)
  render \"home.html\";
page \"/login\" () render \"login.html\";
page \"/\" (page int = 1 else 'bad_page', sort text = null else 'bad_sort', cursor text = null)
  load places = list(page => :page, sort => :sort, cursor => :cursor)
  render \"home.html\";
page \"/strict\" (page int = 1, sort text = null, cursor text = null)
  load places = list(page => :page, sort => :sort, cursor => :cursor)
  render \"home.html\";
";

const HOME: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Places</title></head><body><h1>Places</h1>{{#if request.error}}<p id=\"e\">{{request.error}}</p>{{/if}}<ul>{{#each places.rows as p}}<li>{{p.id}}</li>{{/each}}</ul></body></html>";
const LOGIN: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>In</title></head><body><h1>In</h1></body></html>";

async fn start(name: &str) -> (u16, PathBuf) {
    let dir = std::env::temp_dir().join(format!("lingot-web-soft-sort-{}-{name}", std::process::id()));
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

fn ids(body: &str) -> Vec<String> {
    body.split("<li>")
        .skip(1)
        .map(|s| s.split("</li>").next().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn an_out_of_range_page_or_unknown_sort_follows_the_else_code() {
    let (port, dir) = start("soft").await;
    // Admis : page 2, tri connu.
    let r = get(port, "/?page=2").await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(ids(&r.body), ["4", "5", "6"], "{}", r.body);
    assert!(!r.body.contains("id=\"e\""), "{}", r.body);
    // Inférieur à 1 : la page 1, et le code du paramètre.
    for bad in ["0", "-1"] {
        let r = get(port, &format!("/?page={bad}")).await;
        assert_eq!(r.status, 200, "page={bad}: {}", r.head);
        assert_eq!(ids(&r.body), ["1", "2", "3"], "page={bad}: {}", r.body);
        assert!(r.body.contains("<p id=\"e\">bad_page</p>"), "page={bad}: {}", r.body);
    }
    // Mal formé : déjà le cas avant (le défaut et le code).
    let r = get(port, "/?page=x").await;
    assert_eq!(r.status, 200, "{}", r.head);
    assert!(r.body.contains("<p id=\"e\">bad_page</p>"), "{}", r.body);
    // Tri inconnu : l'ordre de la vue, et le code du tri.
    let r = get(port, "/?sort=zz").await;
    assert_eq!(r.status, 200, "{}", r.head);
    assert_eq!(ids(&r.body), ["1", "2", "3"], "{}", r.body);
    assert!(r.body.contains("<p id=\"e\">bad_sort</p>"), "{}", r.body);
    // Au-delà de k = 5 avec 20 lignes (plus de 5 × 3) : refusé, `else` ou non.
    for p in ["/?page=6", "/?page=99", "/strict?page=6"] {
        let r = get(port, p).await;
        assert_eq!(r.status, 400, "{p}: {}", r.head);
    }
    // Au-delà de k avec 10 lignes (la liste finit avant la page 6) : vide.
    for p in ["/evens?page=6", "/evens?page=999999"] {
        let r = get(port, p).await;
        assert_eq!(r.status, 200, "{p}: {}", r.head);
        assert!(ids(&r.body).is_empty(), "{p}: {}", r.body);
        assert!(!r.body.contains("id=\"e\""), "{p}: {}", r.body);
    }
    let r = get(port, "/evens?page=4").await;
    assert_eq!(ids(&r.body), ["20"], "{}", r.body);
    // Sans `else` : 400, comme avant.
    for q in ["page=0", "sort=zz"] {
        let r = get(port, &format!("/strict?{q}")).await;
        assert_eq!(r.status, 400, "{q}: {}", r.head);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

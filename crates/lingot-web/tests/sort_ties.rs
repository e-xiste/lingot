//! Issue #9 : un tri choisi par l'appelant (`sort (...)`) départage les
//! égalités par l'identifiant croissant, dans les deux sens, y compris d'une
//! page à l'autre. Avant, `-c` inversait aussi l'identifiant.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    body: String,
}

async fn get(port: u16, path: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let raw = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    Resp {
        status: head[9..12].parse().unwrap(),
        body: body.to_string(),
    }
}

const TOML: &str =
    "name = \"ties\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/t.redb\"\n[ui]\n";

const SOURCE: &str = "
table places (id id primary key, name text not null, zone int not null);
view list() as
  select p.id, p.name, p.zone from places p
  order by p.name, p.id
  page 2 sort (zone, name)
  scan (places);
policy list: public;
view written() as
  select p.id, p.name, p.zone from places p
  order by p.zone desc, p.id desc
  page 2 sort (zone, name)
  scan (places);
policy written: public;
page \"/written\" (sort text = null, cursor text = null)
  load places = written(sort => :sort, cursor => :cursor)
  render \"home.html\" layout \"base.html\";
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (sort text = null, cursor text = null)
  load places = list(sort => :sort, cursor => :cursor)
  render \"home.html\" layout \"base.html\";
";

const HOME: &str = "<h1>Places</h1><ul>{{#each places.rows as p}}<li class=\"font-bold\">{{p.id}}</li>{{/each}}</ul>
<nav ui=\"paginator places\" aria-label=\"Pages\"><a rel=\"first\">First</a><a rel=\"next\">Next</a></nav>";

// Zone 2 : identifiants 1, 3, 4, 6 ; zone 1 : 2, 5 ; zone 3 : 7.
const ROWS: &[(&str, i64)] = &[
    ("Ain", 2),
    ("Aube", 1),
    ("Cher", 2),
    ("Doubs", 2),
    ("Eure", 1),
    ("Gard", 2),
    ("Jura", 3),
];

struct Served {
    port: u16,
    _app: Arc<App>,
    dir: PathBuf,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-ties-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    let base = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Geo</title></head><body>{{> content}}</body></html>";
    for (file, html) in [("base.html", base), ("login.html", "<h1>In</h1>"), ("home.html", HOME)] {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let seed = dir.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    let mut csv = String::from("id,name,zone\n");
    for (i, (n, z)) in ROWS.iter().enumerate() {
        csv.push_str(&format!("{},{n},{z}\n", i + 1));
    }
    std::fs::write(seed.join("places.csv"), csv).unwrap();
    lingot_store::import::import_dir(&store, &program.schema, &seed, &|p: &[String]| p.to_vec()).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served {
        port,
        _app: app,
        dir,
        server,
    }
}

fn ids(body: &str) -> Vec<u64> {
    body.split("<li class=\"font-bold\">")
        .skip(1)
        .map(|s| s.split('<').next().unwrap().parse().unwrap())
        .collect()
}

/// La valeur de `href` du lien `rel=...` de la pagination, `None` s'il est
/// désactivé.
fn page_link(body: &str, rel: &str) -> Option<String> {
    let at = body.find(&format!("<a rel=\"{rel}\""))?;
    let tag = &body[at..at + body[at..].find('>')?];
    let h = tag.find("href=\"")? + 6;
    Some(tag[h..h + tag[h..].find('"')?].replace("&amp;", "&"))
}

/// Toutes les pages d'un tri, en suivant le lien « suivant ».
async fn all(port: u16, sort: &str) -> Vec<u64> {
    all_at(port, "/", sort).await
}

async fn all_at(port: u16, page: &str, sort: &str) -> Vec<u64> {
    let mut out = Vec::new();
    let mut path = format!("{page}?sort={sort}");
    loop {
        let r = get(port, &path).await;
        assert_eq!(r.status, 200, "{path}: {}", r.body);
        out.extend(ids(&r.body));
        match page_link(&r.body, "next") {
            Some(next) => path = next,
            None => return out,
        }
    }
}

#[tokio::test]
async fn ties_are_broken_by_ascending_id_in_both_directions() {
    let s = start("both").await;
    assert_eq!(all(s.port, "zone").await, [2, 5, 1, 3, 4, 6, 7]);
    assert_eq!(all(s.port, "-zone").await, [7, 1, 3, 4, 6, 2, 5]);
    // Sans égalité, le sens décroissant reste l'inverse exact.
    assert_eq!(all(s.port, "-name").await, [7, 6, 5, 4, 3, 2, 1]);
}

/// Rapport n° 79, M1 : la clé que sert l'ordre écrit (`order by p.zone
/// desc, p.id desc`) le suit tel quel, départage compris : l'ordre par
/// défaut et `?sort=-zone`, annoncés pareils, rendent les mêmes lignes.
/// Les autres clés départagent par `id` croissant.
#[tokio::test]
async fn the_key_of_the_written_order_keeps_its_written_tie_break() {
    let s = start("written").await;
    let written = [7, 6, 4, 3, 1, 5, 2];
    assert_eq!(all_at(s.port, "/written", "").await, written);
    assert_eq!(all_at(s.port, "/written", "-zone").await, written);
    assert_eq!(all_at(s.port, "/written", "zone").await, [2, 5, 1, 3, 4, 6, 7]);
    assert_eq!(all_at(s.port, "/written", "-name").await, [7, 6, 5, 4, 3, 2, 1]);
}

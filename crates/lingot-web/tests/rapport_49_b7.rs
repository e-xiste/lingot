//! Rapport n° 49 (9 décembre 2026), B7 : un `q` de plus de 2 048 octets
//! n'est plus perdu par les liens de tri et de pagination. Ils recopient
//! les paramètres déclarés de la requête de la page elle-même, et non plus
//! l'adresse de retour `back`, bornée à 2 048 octets.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn get(port: u16, path: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let raw = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

const TOML: &str = "name = \"longq\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
table items (id id primary key, title text not null, score int not null);
view items_q(q text = null) as
  select i.id, i.title, i.score from items i
  where :q is null or contains(lower(i.title), lower(:q))
  order by i.title, i.id
  page 2 max 20 sort (title, score)
  scan (items);
policy items_q: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/items\" (q text = null, sort text = null, cursor text = null)
  load items = items_q(q => :q, sort => :sort, cursor => :cursor)
  render \"home.html\" layout \"base.html\";
";

const HOME: &str = "<h1>Items</h1>
<table ui=\"datatable\">
  <thead><tr><th ui=\"sort title\">Title</th><th ui=\"sort score\">Score</th></tr></thead>
  <tbody>{{#each items.rows as r}}<tr><td>{{r.title}}</td><td>{{r.score}}</td></tr>{{/each}}</tbody>
</table>
<nav ui=\"paginator items\" aria-label=\"Pages\"><a rel=\"first\">First</a><a rel=\"next\">Next</a></nav>";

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

async fn start(long: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-r49b7-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    let base = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>P</title></head><body>{{> content}}</body></html>";
    for (file, html) in [("base.html", base), ("login.html", "<h1>In</h1>"), ("home.html", HOME)] {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let seed = dir.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    // Cinq titres qui contiennent le long `q`, deux qui ne le contiennent pas.
    let mut csv = String::from("id,title,score\n");
    for id in 1..=5 {
        csv.push_str(&format!("{id},{long} {id},{id}\n"));
    }
    csv.push_str("6,Other 6,6\n7,Other 7,7\n");
    std::fs::write(seed.join("items.csv"), csv).unwrap();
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

fn hrefs(body: &str) -> Vec<String> {
    body.split("href=\"")
        .skip(1)
        .map(|r| r[..r.find('"').unwrap()].replace("&amp;", "&"))
        .filter(|h| h.starts_with("/items?"))
        .collect()
}

#[tokio::test]
async fn rapport_49_b7_a_long_q_survives_the_sort_and_page_links() {
    let long = "w".repeat(2500);
    let s = start(&long).await;
    let (status, body) = get(s.port, &format!("/items?zz=1&q={long}")).await;
    assert_eq!(status, 200, "{body}");
    let links = hrefs(&body);
    // Deux liens de tri et le lien de la page suivante.
    assert!(links.len() >= 3, "{links:?}");
    for h in &links {
        assert!(h.contains(&format!("q={long}")), "{}", &h[..80.min(h.len())]);
        // Rapport n° 53 : les noms des paramètres, pas une sous-chaîne ; le
        // curseur signé (base64url) contient « zz » une fois sur 200.
        let query = h.split_once('?').map_or("", |p| p.1);
        assert!(
            query.split('&').all(|p| p.split('=').next() != Some("zz")),
            "a parameter the page does not declare: {}",
            &h[..80.min(h.len())]
        );
    }
    // Le lien suivant sert la seconde page du même filtre.
    let next = links.iter().find(|h| h.contains("cursor=")).expect("a next link");
    let (status, body) = get(s.port, next).await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(&format!("{long} 3")) && !body.contains("Other"));
}

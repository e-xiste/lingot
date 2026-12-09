//! Rapport n° 48 (9 décembre 2026), M1 : les curseurs sont signés par le
//! serveur. Un curseur forgé ne place plus la lecture où l'on veut dans un
//! index de tri : plus d'oracle d'existence par le budget de lecture
//! (`too_costly`), ni de curseur rejoué avec un autre tri ou un autre filtre.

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

// Un budget de lecture de 1 000 lignes : les 3 000 lignes cachées d'un
// intervalle de scores le dépassent.
const TOML: &str = "name = \"probe\"\n[server]\nport = 8080\nmax_rows_read = 1000\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n[ui]\nprimary = \"indigo\"\n";

// Le filtre (`or`) n'est pas couvert par un index : la lecture parcourt
// l'index du tri et saute les lignes cachées.
const SOURCE: &str = "
table items (id id primary key, title text not null, score int not null, public bool not null, note text);
view items_or(q text = null) as
  select i.id, i.title, i.score from items i
  where (i.public = true or i.note = 'zzz') and (:q is null or contains(lower(i.title), lower(:q)))
  order by i.title, i.id
  page 5 max 20 sort (title, score)
  scan (items);
policy items_or: public;
expose view items_or as get \"/api/items\";
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (q text = null, sort text = null, cursor text = null, limit int = null)
  load items = items_or(q => :q, sort => :sort, cursor => :cursor, limit => :limit)
  render \"home.html\" layout \"base.html\";
page \"/items\" (q text = null, sort text = null, cursor text = null, limit int = null else 'bad_limit')
  load items = items_or(q => :q, sort => :sort, cursor => :cursor, limit => :limit)
  render \"home.html\" layout \"base.html\";
";

const HOME: &str = "<h1>Items</h1>
<table ui=\"datatable\">
  <thead><tr><th ui=\"sort title\">Title</th><th ui=\"sort score\">Score</th></tr></thead>
  <tbody>{{#each items.rows as r}}<tr><td class=\"font-bold\">{{r.title}}</td><td>{{r.score}}</td></tr>{{/each}}</tbody>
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

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-r48-{}-{name}", std::process::id()));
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
    // 12 lignes publiques (scores 0 à 90, puis 5000 et 5001), 3 000 cachées
    // (scores 500 à 3499).
    let mut csv = String::from("id,title,score,public,note\n");
    let mut id = 0;
    for s in (0..100).step_by(10).chain([5000, 5001]) {
        id += 1;
        csv.push_str(&format!("{id},Pub {id:02},{s},true,\n"));
    }
    for s in 500..3500 {
        id += 1;
        csv.push_str(&format!("{id},Secret {s},{s},false,hidden\n"));
    }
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

fn b64(data: &[u8]) -> String {
    lingot_exec::auth::b64_encode(data)
}

/// Le curseur nu d'avant : la clé de l'index du tri par score, forgée.
fn forged(score: i64) -> String {
    let mut k = ((score as u64) ^ (1 << 63)).to_be_bytes().to_vec();
    k.extend_from_slice(&0u64.to_be_bytes());
    b64(&k)
}

fn next_href(body: &str) -> Option<String> {
    let at = body.find("<a rel=\"next\"")?;
    let tag = &body[at..at + body[at..].find('>')?];
    let h = tag.find("href=\"")? + 6;
    Some(tag[h..h + tag[h..].find('"')?].replace("&amp;", "&"))
}

fn cursor_of(href: &str) -> String {
    href.split("cursor=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn m1_a_forged_cursor_is_refused_before_any_read() {
    let s = start("forged").await;
    // Avant : 400 `too_costly` sous 750, 200 au-delà ; la frontière disait
    // combien de lignes cachées il y avait. Maintenant : toujours
    // `invalid_cursor`, sans lecture.
    for score in [100, 499, 600, 700, 750, 800, 900] {
        let r = get(s.port, &format!("/?sort=score&cursor={}", forged(score))).await;
        assert_eq!(r.status, 400, "score {score}");
        assert!(r.body.contains("invalid_cursor"), "score {score}: {}", r.body);
        assert!(!r.body.contains("too_costly"));
        let r = get(s.port, &format!("/api/items?sort=score&cursor={}", forged(score))).await;
        assert_eq!(r.status, 400, "API, score {score}");
        assert!(r.body.contains("invalid_cursor"), "{}", r.body);
    }
}

#[tokio::test]
async fn m1_a_cursor_serves_only_the_read_it_was_given_for() {
    let s = start("bound").await;
    let r = get(s.port, "/?q=pub").await;
    assert_eq!(r.status, 200);
    let next = next_href(&r.body).expect("a next page");
    // Le curseur suit : seconde page, et `limit` peut changer.
    let r2 = get(s.port, &next).await;
    assert_eq!(r2.status, 200, "{next}");
    assert!(r2.body.contains("Pub 06"));
    let c = cursor_of(&next);
    assert_eq!(get(s.port, &format!("/?q=pub&limit=3&cursor={c}")).await.status, 200);
    // 16 octets de clé (titre « Pub 05 », puis l'id) et 16 de signature.
    assert!(c.len() > 40, "{c}");
    // Un autre filtre, un autre tri, la clé nue, un octet changé : refusés.
    for path in [
        format!("/?q=pu&cursor={c}"),
        format!("/?cursor={c}"),
        format!("/?q=pub&sort=title&cursor={c}"),
        format!("/?q=pub&sort=-title&cursor={c}"),
        format!("/?q=pub&cursor={}", &c[..c.len() - 1]),
        // Dernier caractère remplacé par un autre : `A` ne changeait rien
        // quand il y était déjà (un cas sur quatre, défaut du test corrigé le
        // 9 décembre 2026, voir docs/08-decisions.md).
        format!(
            "/?q=pub&cursor={}{}",
            &c[..c.len() - 1],
            if c.ends_with('A') { 'Q' } else { 'A' }
        ),
        format!(
            "/?q=pub&cursor={}",
            b64(&lingot_exec::auth::b64_decode(&c).unwrap()[..16])
        ),
    ] {
        let r = get(s.port, &path).await;
        assert_eq!(r.status, 400, "{path}");
        assert!(r.body.contains("invalid_cursor"), "{path}");
    }
    // Par l'API : le `next_cursor` rendu sert la page suivante, et elle seule.
    let r = get(s.port, "/api/items?sort=score&limit=2").await;
    assert_eq!(r.status, 200);
    let c = r
        .body
        .split("\"next_cursor\":\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_string();
    let r = get(s.port, &format!("/api/items?sort=score&limit=2&cursor={c}")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains("Pub 03") && !r.body.contains("Pub 02"), "{}", r.body);
    assert_eq!(
        get(s.port, &format!("/api/items?sort=-score&cursor={c}")).await.status,
        400
    );
}

/// Le `href` du premier lien de tri.
fn sort_href(body: &str) -> String {
    let at = body.find("<thead>").unwrap();
    let rest = &body[at..];
    let h = rest.find("href=\"").unwrap() + 6;
    rest[h..h + rest[h..].find('"').unwrap()].replace("&amp;", "&")
}

#[tokio::test]
async fn b4_sort_links_keep_the_path_and_only_declared_parameters() {
    let s = start("links").await;
    // Une adresse de plus de 2 048 octets : le chemin de la page reste.
    let long = "x".repeat(2100);
    let r = get(s.port, &format!("/items?zz={long}")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let h = sort_href(&r.body);
    assert!(h.starts_with("/items?sort="), "{h}");
    // Un paramètre que la page ne déclare pas n'est pas recopié.
    let r = get(s.port, "/items?zz=1&q=pub").await;
    assert_eq!(r.status, 200);
    let h = sort_href(&r.body);
    assert!(
        h.starts_with("/items?") && h.contains("q=pub") && !h.contains("zz"),
        "{h}"
    );
    // Un paramètre écarté par son `else 'code'` n'est pas recopié : le
    // message ne reviendrait pas à chaque tri.
    for bad in ["limit=abc", "limit=-1"] {
        let r = get(s.port, &format!("/items?{bad}&q=pub")).await;
        assert_eq!(r.status, 200, "{}", r.body);
        let h = sort_href(&r.body);
        assert!(h.contains("q=pub") && !h.contains("limit"), "{bad}: {h}");
    }
}

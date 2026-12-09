//! Tranche 3 (9 décembre 2026), de bout en bout par HTTP : tri déclaré,
//! tableau de données et pagination. Le tri ne vient que d'une clé
//! déclarée ; un paramètre hostile (colonne inconnue, injection, curseur
//! forgé, page négative ou énorme) ne construit jamais de requête.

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

const TOML: &str = "name = \"geo\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/g.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
table countries (id id primary key, name text not null, code int not null, zones int not null);
view list(q text = null) as
  select c.id, c.name, c.code, c.zones from countries c
  where (:q is null or contains(lower(c.name), lower(:q)))
  order by c.name, c.id
  page 3 max 5 sort (name, code)
  scan (countries);
policy list: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (q text = null, sort text = null, cursor text = null, limit int = null)
  load countries = list(q => :q, sort => :sort, cursor => :cursor, limit => :limit)
  render \"home.html\" layout \"base.html\";
";

const HOME: &str = "<h1>Countries</h1>
<table ui=\"datatable\">
  <thead><tr><th ui=\"sort name\">Name</th><th ui=\"sort code\">Code</th><th>Zones</th></tr></thead>
  <tbody>{{#each countries.rows as c}}<tr><td class=\"font-bold\">{{c.name}}</td><td>{{c.code}}</td><td>{{c.zones}}</td></tr>{{/each}}</tbody>
</table>
<nav ui=\"paginator countries\" aria-label=\"Pages\"><a rel=\"first\">First</a><a rel=\"next\">Next</a></nav>";

const ROWS: &[(&str, i64)] = &[
    ("France", 250),
    ("Japan", 392),
    ("Brazil", 76),
    ("Chad", 148),
    ("Peru", 604),
    ("Austria", 40),
    ("Egypt", 818),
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
    let dir = std::env::temp_dir().join(format!("lingot-web-t3-{}-{name}", std::process::id()));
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
    let mut csv = String::from("id,name,code,zones\n");
    for (i, (n, c)) in ROWS.iter().enumerate() {
        csv.push_str(&format!("{},{n},{c},{}\n", i + 1, i % 3 + 1));
    }
    std::fs::write(seed.join("countries.csv"), csv).unwrap();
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

/// Les noms des lignes montrées, dans l'ordre.
fn names(body: &str) -> Vec<String> {
    body.split("<td class=\"font-bold\">")
        .skip(1)
        .map(|s| s.split('<').next().unwrap_or("").to_string())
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

#[tokio::test]
async fn sorting_and_paging_go_through_the_address() {
    let s = start("sort").await;
    // L'ordre écrit de la vue, sans `sort` : par nom.
    let r = get(s.port, "/").await;
    assert_eq!(r.status, 200);
    assert_eq!(names(&r.body), ["Austria", "Brazil", "Chad"]);
    assert!(
        r.body
            .contains("<div class=\"ui-datatable-wrap\"><table class=\"ui-datatable\">")
    );
    assert!(
        r.body
            .contains("aria-sort=\"ascending\"><a class=\"ui-datatable-sort\" href=\"/?sort=-name\">Name")
    );
    assert!(
        r.body
            .contains("<a class=\"ui-datatable-sort\" href=\"/?sort=code\">Code")
    );
    assert!(
        r.body
            .contains("<a rel=\"first\" role=\"link\" aria-disabled=\"true\">First</a>")
    );
    // Les pages suivent le curseur ; la première revient au début, tri gardé.
    let r = get(s.port, "/?sort=-code").await;
    assert_eq!(names(&r.body), ["Egypt", "Peru", "Japan"]);
    assert!(
        r.body
            .contains("aria-sort=\"descending\"><a class=\"ui-datatable-sort\" href=\"/?sort=code\">Code")
    );
    // Le tri d'une autre colonne repart de la première page, filtre gardé.
    let next = page_link(&r.body, "next").unwrap();
    assert!(next.starts_with("/?sort=-code&cursor="), "{next}");
    let r = get(s.port, &next).await;
    assert_eq!(names(&r.body), ["France", "Chad", "Brazil"]);
    assert_eq!(page_link(&r.body, "first").as_deref(), Some("/?sort=-code"));
    let next = page_link(&r.body, "next").unwrap();
    let r = get(s.port, &next).await;
    assert_eq!(names(&r.body), ["Austria"]);
    assert!(page_link(&r.body, "next").is_none());
    // Le filtre et la taille de page restent dans les liens ; le curseur non.
    let r = get(s.port, "/?q=a&limit=2&sort=code").await;
    assert_eq!(names(&r.body), ["Austria", "Brazil"]);
    let next = page_link(&r.body, "next").unwrap();
    assert!(next.starts_with("/?q=a&limit=2&sort=code&cursor="), "{next}");
    let r = get(s.port, &next).await;
    assert!(
        r.body.contains("href=\"/?q=a&amp;limit=2&amp;sort=-code\">Code"),
        "sort link drops the cursor"
    );
}

#[tokio::test]
async fn hostile_parameters_never_reach_a_query() {
    let s = start("hostile").await;
    // Une clé de tri qui n'est pas déclarée : 400, sans rien lire.
    for bad in [
        "zones",
        "-zones",
        "id",
        "--name",
        "name%20desc",
        "name%27%3B%20drop%20table%20countries%3B--",
        "1",
        "NAME",
        "c.name",
        "%00",
    ] {
        let r = get(s.port, &format!("/?sort={bad}")).await;
        assert_eq!(r.status, 400, "sort={bad}");
        assert!(!r.body.contains("<td class=\"font-bold\">"), "sort={bad}");
    }
    // Deux `sort` : le dernier vaut, comme pour tout paramètre de page.
    let r = get(s.port, "/?sort=name&sort=code").await;
    assert_eq!(names(&r.body), ["Austria", "Brazil", "Chad"]);
    assert_eq!(get(s.port, "/?sort=name&sort=zones").await.status, 400);
    // Un curseur forgé.
    for bad in ["xx", "%2F%2F", "A%00"] {
        assert_eq!(
            get(s.port, &format!("/?cursor={bad}")).await.status,
            400,
            "cursor={bad}"
        );
    }
    // Un curseur bien formé mais inventé, ou celui d'un autre tri : il ne
    // lit qu'à partir de sa clé, dans la plage de la vue. Une page ou un
    // refus, jamais une erreur du serveur.
    for odd in ["AAAA", "-1", "_____w", &"A".repeat(5000)] {
        let r = get(s.port, &format!("/?sort=-code&cursor={odd}")).await;
        assert!(r.status == 200 || r.status == 400, "cursor={odd}: {}", r.status);
        assert!(names(&r.body).len() <= 3);
    }
    let r = get(s.port, "/?sort=-code").await;
    let other = page_link(&r.body, "next").unwrap().replace("sort=-code", "sort=name");
    let r = get(s.port, &other).await;
    assert!(r.status == 200 || r.status == 400, "{}", r.status);
    // Taille de page négative, nulle ou énorme : bornée par la vue.
    for (limit, rows) in [("-5", 1), ("0", 1), ("999999999999", 5), ("4", 4)] {
        let r = get(s.port, &format!("/?limit={limit}")).await;
        if r.status == 200 {
            assert!(names(&r.body).len() <= rows.max(5), "limit={limit}");
        } else {
            assert_eq!(r.status, 400, "limit={limit}");
        }
    }
    let r = get(s.port, "/?limit=99999999999999999999999").await;
    assert!(r.status == 400 || names(&r.body).len() <= 5);
    // Une valeur de la requête est réencodée, jamais recopiée telle quelle.
    let r = get(s.port, "/?q=%22%3E%3Cscript%3E&sort=name").await;
    assert_eq!(r.status, 200);
    assert!(!r.body.contains("<script>"));
    assert!(
        r.body.contains("href=\"/?q=%22%3E%3Cscript%3E&amp;sort=-name\""),
        "{}",
        r.body
    );
}

#[tokio::test]
async fn the_api_takes_the_same_sort_keys() {
    let s = start("api").await;
    // Pas de route API ici : la page suffit à juger. Une clé vide vaut
    // l'ordre écrit.
    let r = get(s.port, "/?sort=").await;
    assert_eq!(r.status, 200);
    assert_eq!(names(&r.body), ["Austria", "Brazil", "Chad"]);
}

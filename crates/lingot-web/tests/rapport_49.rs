//! Rapport n° 49 (9 décembre 2026), M1 : un curseur d'une vue qui dépend
//! de la session est lié à son lecteur. Celui d'Ann, rejoué par Bob ou par
//! un anonyme, rend 400 `invalid_cursor`, avant toute lecture. Le curseur
//! d'une vue publique qui ne lit pas la session se partage toujours.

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

impl Resp {
    fn cookie(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let v = l.strip_prefix("set-cookie: ")?.strip_prefix(name)?.strip_prefix('=')?;
            Some(v.split(';').next().unwrap_or("").to_string())
        })
    }
    fn hidden(&self, name: &str) -> String {
        let key = format!("name=\"{name}\" value=\"");
        let at = self.body.find(&key).unwrap_or_else(|| panic!("no field {name}")) + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
    /// Le curseur du lien « suivant » (`<a id="next" href="...">`).
    fn next(&self) -> String {
        let at = self
            .body
            .find("id=\"next\" href=\"")
            .unwrap_or_else(|| panic!("no next: {}", self.body))
            + 16;
        let href = self.body[at..].split('"').next().unwrap();
        href.split("cursor=").nth(1).unwrap().to_string()
    }
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    if !body.is_empty() {
        req.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let lowered: Vec<String> = head
        .lines()
        .map(|l| match l.split_once(": ") {
            Some((k, v)) => format!("{}: {v}", k.to_lowercase()),
            None => l.to_string(),
        })
        .collect();
    Resp {
        status: head[9..12].parse().unwrap(),
        head: lowered.join("\n"),
        body: body.to_string(),
    }
}

const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

const TOML: &str = "name = \"lecteur\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/l.redb\"\n";

// `feed` lit `session.user_id` (les lignes publiques et les siennes) ;
// `everyone` ne lit pas la session.
const SOURCE: &str = "
table items (id id primary key, title text not null, score int not null, public bool not null, owner id);
view feed() as
  select i.id, i.title, i.score from items i
  where i.public = true or i.owner = session.user_id
  order by i.score, i.id
  page 2
  scan (items);
policy feed: authenticated;
view everyone() as
  select i.id, i.title, i.score from items i
  where i.public = true
  order by i.score, i.id
  page 2
  scan (items);
policy everyone: public;
page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" (cursor text = null) load items = feed(cursor => :cursor) render \"list.html\";
page \"/all\" (cursor text = null) load items = everyone(cursor => :cursor) render \"list.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\" lingot-then=\"/\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "list.html",
        "<ul>{{#each items.rows as r}}<li>{{r.title}}</li>{{/each}}</ul>{{#if items.next_cursor}}<a id=\"next\" href=\"?cursor={{items.next_cursor}}\">Next</a>{{/if}}",
    ),
];

struct Served {
    port: u16,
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
    let dir = std::env::temp_dir().join(format!("lingot-web-r49-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let seed = dir.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    let mut csv = String::from("id,title,score,public,owner\n");
    for i in 1..=6 {
        csv.push_str(&format!("{i},Pub {i},{},true,\n", i * 10));
    }
    std::fs::write(seed.join("items.csv"), csv).unwrap();
    lingot_store::import::import_dir(&store, &program.schema, &seed, &|p: &[String]| p.to_vec()).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
}

/// Un vrai compte, par le formulaire : le cookie de sa session.
async fn account(port: u16, name: &str) -> String {
    let shown = send(port, "GET", "/signup", &[], "").await;
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").expect("anonymous cookie"));
    let body = format!(
        "_csrf={}&_back=%2Fsignup&email={name}%40example.org&password=motdepasse",
        shown.hidden("_csrf")
    );
    let r = send(port, "POST", "/_action/auth_signup", &[FORM, ("cookie", &anon)], &body).await;
    format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_49_m1_a_cursor_of_a_session_view_serves_its_reader_only() {
    let s = start("reader").await;
    let ann = account(s.port, "ann").await;
    let bob = account(s.port, "bob").await;
    let first = send(s.port, "GET", "/", &[("cookie", &ann)], "").await;
    assert_eq!(first.status, 200, "{}", first.body);
    let c = first.next();
    // Ann suit son lien.
    let again = send(s.port, "GET", &format!("/?cursor={c}"), &[("cookie", &ann)], "").await;
    assert_eq!(again.status, 200, "{}", again.body);
    assert!(
        again.body.contains("Pub 3") && !again.body.contains("Pub 1<"),
        "{}",
        again.body
    );
    // Bob rejoue le curseur d'Ann : refusé, comme un curseur forgé.
    let stolen = send(s.port, "GET", &format!("/?cursor={c}"), &[("cookie", &bob)], "").await;
    assert_eq!(stolen.status, 400, "{}", stolen.body);
    assert!(stolen.body.contains("invalid_cursor"), "{}", stolen.body);
    // Son propre curseur, lui, le sert.
    let own = send(s.port, "GET", "/", &[("cookie", &bob)], "").await.next();
    assert_ne!(own, c, "the same position, another reader: another tag");
    let r = send(s.port, "GET", &format!("/?cursor={own}"), &[("cookie", &bob)], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_49_m1_a_cursor_of_a_public_view_is_shared() {
    let s = start("public").await;
    let ann = account(s.port, "ann").await;
    let bob = account(s.port, "bob").await;
    let c = send(s.port, "GET", "/all", &[("cookie", &ann)], "").await.next();
    for cookie in [Some(&bob), None] {
        let headers: Vec<(&str, &str)> = cookie.iter().map(|c| ("cookie", c.as_str())).collect();
        let r = send(s.port, "GET", &format!("/all?cursor={c}"), &headers, "").await;
        assert_eq!(r.status, 200, "{}", r.body);
        assert!(r.body.contains("Pub 3"), "{}", r.body);
    }
}

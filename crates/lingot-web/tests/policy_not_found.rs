//! Issue #11 : `policy … else not_found`. Un refus de la condition répond
//! comme une ligne absente (404), pour ne pas dire qu'elle existe.
use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

struct Resp {
    status: u16,
    head: String,
    body: String,
}

impl Resp {
    /// Le cookie de navigateur posé par la réponse.
    fn anon(&self) -> Option<String> {
        self.head
            .lines()
            .find_map(|l| l.strip_prefix("set-cookie: lingot_anon="))
            .and_then(|v| v.split(';').next())
            .map(|v| format!("lingot_anon={v}"))
    }
    fn csrf(&self) -> String {
        let key = "name=\"_csrf\" value=\"";
        let at = self.body.find(key).expect("csrf field") + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncontent-length: {}\r\n",
        body.len()
    );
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

const TOML: &str =
    "name = \"hidden\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/h.redb\"\n";

const SOURCE: &str = "
table proposals (
  id      id primary key,
  visitor text not null default session.visitor,
  title   text not null
);
view mine() as
  select p.id, p.title from proposals p where p.visitor = session.visitor order by p.id limit 50;
policy mine: public;
view hidden(id id) returns one as select p.id, p.title from proposals p where p.id = :id;
policy hidden: exists (select 1 from proposals p where p.id = :id and p.visitor = session.visitor) else not_found;
view shown(id id) returns one as select p.id, p.title from proposals p where p.id = :id;
policy shown: exists (select 1 from proposals p where p.id = :id and p.visitor = session.visitor);
action propose(title text) as begin
  insert into proposals (title) values (:title);
end;
policy propose: public;
action withdraw(id id) as begin
  delete from proposals where id = :id;
end;
policy withdraw: exists (select 1 from proposals p where p.id = :id and p.visitor = session.visitor) else not_found;
page \"/login\" () render \"login.html\";
page \"/\" () load mine = mine() render \"home.html\";
page \"/h/{id}\" (id id) load one = hidden(id => :id) render \"one.html\";
page \"/s/{id}\" (id id) load one = shown(id => :id) render \"one.html\";
";

const HOME: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Mine</title></head><body><ul>{{#each mine.rows as p}}<li>{{p.title}}</li><form lingot-action=\"withdraw\"><input type=\"hidden\" name=\"id\" value=\"{{p.id}}\"><button>Withdraw</button></form>{{/each}}</ul><form lingot-action=\"propose\"><input name=\"title\"><button>Propose</button></form></body></html>";
const ONE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>One</title></head><body><h1>{{one.title}}</h1></body></html>";
const LOGIN: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>In</title></head><body><h1>In</h1></body></html>";

async fn start(name: &str) -> (u16, PathBuf) {
    let dir = std::env::temp_dir().join(format!("lingot-web-notfound-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (f, html) in [("home.html", HOME), ("one.html", ONE), ("login.html", LOGIN)] {
        std::fs::write(dir.join("templates").join(f), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    assert!(program.uses_visitor);
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::new(store, program, None, false).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(lingot_web::serve_on(app, listener));
    (port, dir)
}

const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

async fn post(port: u16, cookie: &str, token: &str, action: &str, fields: &str) -> Resp {
    let body = format!("_csrf={token}&_back=%2F&{fields}");
    send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[FORM, ("cookie", cookie)],
        &body,
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refusal_with_else_not_found_looks_like_a_missing_row() {
    let (port, dir) = start("rows").await;
    let first = send(port, "GET", "/", &[], "").await;
    let ana = first.anon().expect("browser cookie");
    let r = post(port, &ana, &first.csrf(), "propose", "title=Ana").await;
    assert_eq!(r.status, 303, "{}\n{}", r.head, r.body);
    // Ana lit sa ligne par les deux pages.
    for path in ["/h/1", "/s/1"] {
        let r = send(port, "GET", path, &[("cookie", &ana)], "").await;
        assert_eq!(r.status, 200, "{path}: {}", r.body);
        assert!(r.body.contains("<h1>Ana</h1>"), "{}", r.body);
    }
    // Bob : 404 avec `else not_found`, comme pour une ligne qui n'existe
    // pas ; 403 sans.
    let other = send(port, "GET", "/", &[], "").await;
    let bob = other.anon().expect("browser cookie");
    let refused = send(port, "GET", "/h/1", &[("cookie", &bob)], "").await;
    let missing = send(port, "GET", "/h/99", &[("cookie", &bob)], "").await;
    assert_eq!(refused.status, 404, "{}", refused.body);
    assert_eq!(missing.status, 404, "{}", missing.body);
    assert_eq!(send(port, "GET", "/s/1", &[("cookie", &bob)], "").await.status, 403);
    // L'action aussi : 404, et la ligne reste.
    let r = post(port, &bob, &other.csrf(), "withdraw", "id=1").await;
    assert_eq!(r.status, 404, "{}\n{}", r.head, r.body);
    assert_eq!(send(port, "GET", "/h/1", &[("cookie", &ana)], "").await.status, 200);
    let _ = std::fs::remove_dir_all(dir);
}

//! Issue #11 : `contains_all(texte, mots)`, la recherche à plusieurs mots
//! dont chacun peut être au milieu d'un mot.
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
    "name = \"words\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/w.redb\"\n";

const SOURCE: &str = "
table notes (
  id    id primary key,
  visitor text not null default session.visitor,
  title text not null,
  body  text not null
);
view mine() as
  select n.id, n.title from notes n where n.visitor = session.visitor order by n.id limit 50;
policy mine: public;
view found(q text) as
  select n.id, n.title from notes n
  where n.visitor = session.visitor and contains_all(lower(n.title || ' ' || n.body), lower(:q))
  order by n.id limit 50;
policy found: public;
action propose(title text, body text) as begin
  insert into notes (title, body) values (:title, :body);
end;
policy propose: public;
page \"/login\" () render \"login.html\";
page \"/\" () load mine = mine() render \"home.html\";
page \"/find\" (q text) load mine = found(q => :q) render \"home.html\";
";

const HOME: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Mine</title></head><body><ul>{{#each mine.rows as p}}<li>{{p.title}}</li>{{/each}}</ul><form lingot-action=\"propose\"><input name=\"title\"><input name=\"body\"><button>Propose</button></form></body></html>";
const LOGIN: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>In</title></head><body><h1>In</h1></body></html>";

impl Resp {
    fn titles(&self) -> Vec<String> {
        self.body
            .split("<li>")
            .skip(1)
            .map(|s| s.split('<').next().unwrap().to_string())
            .collect()
    }
}

async fn start(name: &str) -> (u16, PathBuf) {
    let dir = std::env::temp_dir().join(format!("lingot-web-containsall-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (f, html) in [("home.html", HOME), ("login.html", LOGIN)] {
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
async fn every_word_is_found_anywhere_in_the_text() {
    let (port, dir) = start("words").await;
    let first = send(port, "GET", "/", &[], "").await;
    let ana = first.anon().expect("browser cookie");
    let token = first.csrf();
    for fields in [
        "title=Carnet+d%27oiseaux&body=Merles+et+pinsons",
        "title=Jardin&body=Les+oiseaux+du+jardin",
        "title=100%25+sucre&body=a_b",
    ] {
        let r = post(port, &ana, &token, "propose", fields).await;
        assert_eq!(r.status, 303, "{}\n{}", r.head, r.body);
    }
    let find = |q: &'static str| {
        let ana = ana.clone();
        async move {
            let r = send(port, "GET", &format!("/find?q={q}"), &[("cookie", &ana)], "").await;
            assert_eq!(r.status, 200, "{q}: {}", r.body);
            r.titles()
        }
    };
    // Chaque mot, au milieu d'un mot, dans le titre ou le texte.
    assert_eq!(find("ois").await, ["Carnet d'oiseaux", "Jardin"]);
    assert_eq!(find("OIS+pins").await, ["Carnet d'oiseaux"]);
    assert_eq!(find("jard%09ois%0Ados").await, Vec::<String>::new());
    assert_eq!(find("jard%09ois").await, ["Jardin"]);
    // Aucun caractère spécial : `%` et `_` sont littéraux.
    assert_eq!(find("%25+a_b").await, ["100% sucre"]);
    // Sans mot, tout répond, comme un motif vide pour `contains`.
    assert_eq!(find("+").await.len(), 3);
    // Plus de seize mots : `too_costly`.
    let many = (0..17).map(|i| format!("w{i}")).collect::<Vec<_>>().join("+");
    let r = send(port, "GET", &format!("/find?q={many}"), &[("cookie", &ana)], "").await;
    assert_ne!(r.status, 200, "{}", r.body);
    let _ = std::fs::remove_dir_all(dir);
}

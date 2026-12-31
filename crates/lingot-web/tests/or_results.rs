//! #46 (31 décembre 2026, retour d'Atlas v0.4) : un `or` de vues garde ses
//! résultats, quelle que soit la vue qui répond, pour une route `expose`
//! comme pour une page. Un résultat gardé ne passe jamais devant une règle :
//! les vues sont jugées dans l'ordre à chaque appel, et un droit retiré vaut
//! dès la requête suivante. Le seuil de calcul est mis à zéro : toute
//! lecture se garde.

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
    fn text_of(&self, id: &str) -> Option<String> {
        let at = self.body.find(&format!(" id=\"{id}\">"))?;
        let rest = &self.body[at..];
        Some(rest[rest.find('>')? + 1..].split('<').next()?.to_string())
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

const JSON: (&str, &str) = ("content-type", "application/json");
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

const TOML: &str = "name = \"orr\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/o.redb\"\n";

const SOURCE: &str = "
table members (id id primary key, who id not null default session.user_id references auth_user(id) on delete cascade, unique (who));
table notes (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, title text not null);

action enter() as begin insert into members (who) values (session.user_id); end;
policy enter: authenticated;
action leave() as begin delete from members where who = session.user_id; end;
policy leave: authenticated;
action write(title text) as begin insert into notes (title) values (:title); end;
policy write: authenticated;
expose action enter as post \"/api/enter\";
expose action leave as post \"/api/leave\";
expose action write as post \"/api/write\";

view every() as select n.title from notes n order by n.id limit 50 scan (notes);
policy every: exists (select 1 from members m where m.who = session.user_id);
view own() as select n.title from notes n where n.owner = session.user_id order by n.id limit 50;
policy own: authenticated;
expose view every or own as get \"/api/notes\";

view named(q text = null) as select n.title from notes n where contains(n.title, :q) order by n.id limit 50 scan (notes);
policy named: public;
view recent(q text = null) as select n.title from notes n order by n.id desc limit 50 scan (notes);
policy recent: public;
expose view named when (:q is not null) or recent as get \"/api/find\";

page \"/notes\" () load l = every() or own() render \"notes.html\";
page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/settings\" () render \"settings.html\";
";

const TEMPLATES: [(&str, &str); 4] = [
    (
        "notes.html",
        "<!doctype html><html lang=\"fr\"><head><title>n</title></head><body><h1>n</h1>{{#each l.rows as n}}<p>{{n.title}}</p>{{/each}}</body></html>",
    ),
    (
        "login.html",
        "<form lingot-action=\"auth_login\" lingot-then=\"/settings\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/settings\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "settings.html",
        "{{#if request.result.token}}<code id=\"t\">{{request.result.token}}</code>{{/if}}<form lingot-action=\"auth_create_token\" lingot-then=\"/settings\"><input name=\"label\"><button>ok</button></form>",
    ),
];

struct Served {
    port: u16,
    app: Arc<App>,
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
    lingot_web::results::set_min_us(0);
    let dir = std::env::temp_dir().join(format!("lingot-web-or-results-{}-{name}", std::process::id()));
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
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served { port, app, dir, server }
}

async fn form(port: u16, page: &str, cookie: Option<&str>, action: &str, fields: &str) -> Resp {
    let headers: Vec<(&str, &str)> = cookie.iter().map(|c| ("cookie", *c)).collect();
    let shown = send(port, "GET", page, &headers, "").await;
    assert_eq!(shown.status, 200, "{page}: {}", shown.head);
    let anon;
    let cookie = match cookie {
        Some(c) => c,
        None => {
            anon = format!("lingot_anon={}", shown.cookie("lingot_anon").expect("anonymous cookie"));
            &anon
        }
    };
    let back = page.replace('/', "%2F");
    let body = format!("_csrf={}&_back={back}&{fields}", shown.hidden("_csrf"));
    send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[FORM, ("cookie", cookie)],
        &body,
    )
    .await
}

/// Crée un vrai compte : l'en-tête `Authorization` d'un jeton d'API et le
/// cookie de session.
async fn account(port: u16, name: &str) -> (String, String) {
    let r = form(
        port,
        "/signup",
        None,
        "auth_signup",
        &format!("email={name}%40example.org&password=motdepasse"),
    )
    .await;
    let session = format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    );
    let made = form(port, "/settings", Some(&session), "auth_create_token", "label=feed").await;
    assert_eq!(made.status, 303, "{}", made.head);
    let flash = format!("{session}; lingot_flash={}", made.cookie("lingot_flash").unwrap());
    let shown = send(port, "GET", "/settings", &[("cookie", &flash)], "").await;
    (format!("Bearer {}", shown.text_of("t").expect("a token")), session)
}

async fn post(port: u16, who: &str, path: &str, body: &str) {
    let r = send(port, "POST", path, &[JSON, ("authorization", who)], body).await;
    assert!(r.status < 300, "{path}: {} {}", r.status, r.body);
}

/// Les titres rendus par la route, puis par la page, qui doivent s'accorder.
async fn titles(port: u16, (token, session): &(String, String)) -> Vec<String> {
    let cut = |body: &str, open: &str, close: char| -> Vec<String> {
        body.split(open)
            .skip(1)
            .map(|t| t.split(close).next().unwrap().to_string())
            .collect()
    };
    let r = send(port, "GET", "/api/notes", &[("authorization", token)], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    let api = cut(&r.body, "\"title\":\"", '"');
    let r = send(port, "GET", "/notes", &[("cookie", session)], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(cut(&r.body, "<p>", '<'), api, "the page and the route agree");
    api
}

#[tokio::test]
async fn a_kept_result_of_an_or_never_goes_before_a_rule() {
    let s = start("rule").await;
    let (port, app) = (s.port, s.app.clone());
    let ann = account(port, "ann").await;
    let bob = account(port, "bob").await;
    post(port, &ann.0, "/api/write", "{\"title\":\"a1\"}").await;
    post(port, &bob.0, "/api/write", "{\"title\":\"b1\"}").await;
    post(port, &ann.0, "/api/enter", "{}").await;
    // Première vue : tout. La seconde demande reprend les deux lectures.
    assert_eq!(titles(port, &ann).await, ["a1", "b1"]);
    let hits = app.results.counts().0;
    assert_eq!(titles(port, &ann).await, ["a1", "b1"]);
    assert_eq!(app.results.counts().0, hits + 2);
    // Un autre compte : la règle le refuse, la vue suivante répond.
    assert_eq!(titles(port, &bob).await, ["b1"]);
    assert_eq!(titles(port, &bob).await, ["b1"]);
    // Le droit retiré vaut aussitôt, sans qu'aucune note ait changé.
    post(port, &ann.0, "/api/leave", "{}").await;
    assert_eq!(titles(port, &ann).await, ["a1"]);
    // Le droit donné aussi : le résultat gardé de la seconde vue ne passe
    // pas devant la première.
    post(port, &bob.0, "/api/enter", "{}").await;
    assert_eq!(titles(port, &bob).await, ["a1", "b1"]);
    post(port, &ann.0, "/api/write", "{\"title\":\"a2\"}").await;
    assert_eq!(titles(port, &bob).await, ["a1", "b1", "a2"]);
    assert_eq!(titles(port, &ann).await, ["a1", "a2"]);
}

#[tokio::test]
async fn a_view_chosen_by_when_keeps_its_result() {
    let s = start("when").await;
    let (port, app) = (s.port, s.app.clone());
    let ann = account(port, "ann").await;
    for t in ["salt", "sage", "pepper"] {
        post(port, &ann.0, "/api/write", &format!("{{\"title\":\"{t}\"}}")).await;
    }
    for (path, n) in [("/api/find?q=sa", 2), ("/api/find", 3)] {
        let first = send(port, "GET", path, &[], "").await;
        assert_eq!(first.body.matches("\"title\"").count(), n, "{path}: {}", first.body);
        let hits = app.results.counts().0;
        let again = send(port, "GET", path, &[], "").await;
        assert_eq!(again.body, first.body);
        assert_eq!(app.results.counts().0, hits + 1, "{path}");
    }
}

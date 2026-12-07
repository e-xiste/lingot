//! Rapport n° 33, B1 : sur une route `or` de vues, un paramètre mal formé
//! (ou inconnu) faisait juger la règle de chaque vue avec un budget neuf,
//! jusqu'à quatre budgets par requête. Le budget est unique par requête,
//! partagé par les règles de l'`or` ; épuisé, il se dit `too_costly`, comme
//! sur la voie ordinaire.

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

/// Le plus petit budget admis : 1 000 lignes.
const TOML: &str = "name = \"orb\"\n[server]\nport = 8080\nmax_rows_read = 1000\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/o.redb\"\n";

/// Quatre vues dont la règle lit les 400 lignes du compte puis refuse :
/// chacune passe sous le budget, les quatre ensemble le dépassent.
const SOURCE: &str = "
table big (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, k int not null);

action fill(n int) as
begin
  insert into big (k) select g.value from generate_series(1, :n) g;
end;
policy fill: authenticated;
expose action fill as post \"/api/fill\";

predicate costly(s int) as exists (select 1 from big b where b.owner = session.user_id and b.k - :s = 100000);
view or1(s int) as select b.id from big b where b.owner = session.user_id and b.k = :s order by b.id limit 1;
policy or1: costly(:s);
view or2(s int) as select b.id from big b where b.owner = session.user_id and b.k = :s order by b.id limit 1;
policy or2: costly(:s);
view or3(s int) as select b.id from big b where b.owner = session.user_id and b.k = :s order by b.id limit 1;
policy or3: costly(:s);
view or4(s int) as select b.id from big b where b.owner = session.user_id and b.k = :s order by b.id limit 1;
policy or4: costly(:s);
expose view or1 or or2 or or3 or or4 as get \"/api/or/{s}\";
expose view or1 as get \"/api/one/{s}\";

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/settings\" () render \"settings.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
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
    let dir = std::env::temp_dir().join(format!("lingot-web-or-budget-{}-{name}", std::process::id()));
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
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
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

/// Crée un vrai compte et rend l'en-tête `Authorization` d'un jeton d'API.
async fn account(port: u16, name: &str) -> String {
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
    format!("Bearer {}", shown.text_of("t").expect("a token"))
}

#[tokio::test]
async fn the_rules_of_an_or_share_one_budget_when_a_parameter_is_bad() {
    let s = start("or").await;
    let port = s.port;
    let ann = account(port, "ann").await;
    let r = send(
        port,
        "POST",
        "/api/fill",
        &[JSON, ("authorization", &ann)],
        "{\"n\":400}",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let auth = [("authorization", ann.as_str())];
    // Une vue seule : sa règle lit 400 lignes et refuse.
    let r = send(port, "GET", "/api/one/5", &auth, "").await;
    assert_eq!(r.status, 403, "{}", r.body);
    // L'`or` bien formé : le budget est commun, la troisième règle l'épuise.
    let r = send(port, "GET", "/api/or/5", &auth, "").await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("too_costly"), "{}", r.body);
    // Un paramètre inconnu : les règles se jugent, avec le même budget, pas
    // quatre (avant : 403 après quatre budgets).
    let r = send(port, "GET", "/api/or/5?zz=1", &auth, "").await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("too_costly"), "{}", r.body);
    // Le paramètre que lisent les règles, mal formé : elles ne se jugent pas.
    let r = send(port, "GET", "/api/or/x", &auth, "").await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("invalid_param"), "{}", r.body);
}

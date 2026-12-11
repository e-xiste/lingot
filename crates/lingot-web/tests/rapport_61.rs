//! Rapport du testeur n° 61, point d'extension (M1, M2) : un appelant que la
//! règle écarte ne dépense rien, et le débit des appels d'extension d'un
//! appelant se compte en carburant. Module d'essai :
//! `crates/lingot-ext/fixtures/bornes.wasm`.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// Trois budgets par minute : l'essai reste court sans module rapide.
const TOML: &str = "name = \"r61\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/r.redb\"\n[extensions]\nbudgets_per_minute = 3\n";

const SOURCE: &str = "
table hits (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, n int not null);
table admins (id id primary key, user_id id not null references auth_user(id) on delete cascade, unique (user_id));
table knobs (id id primary key, rounds int not null);

extern function spin(rounds int) returns int from \"bornes.wasm\";

view my_hits() as select h.id, h.n from hits h where h.owner = session.user_id order by h.id limit 100;
policy my_hits: authenticated;
action guarded(rounds int) as
begin
  let r = spin(:rounds);
  insert into hits (n) values (:r);
end;
policy guarded: exists (select 1 from admins a where a.user_id = session.user_id);
action burn(rounds int) as
begin
  let r = spin(:rounds);
  insert into hits (n) values (:r);
end;
policy burn: authenticated;
action late(rounds int) as
begin
  let k = select k.rounds from knobs k where k.id = 1;
  let r = spin(coalesce(:k, :rounds));
  insert into hits (n) values (:r);
end;
policy late: authenticated;
page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () authenticated render \"home.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "login.html",
        "<html><body><form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form></body></html>",
    ),
    (
        "signup.html",
        "<html><body><form lingot-action=\"auth_signup\"><input name=\"email\"><input name=\"password\"><button>ok</button></form></body></html>",
    ),
    (
        "home.html",
        "<html><body><p>{{request.error}}</p><form lingot-action=\"guarded\"><input name=\"rounds\"></form><form lingot-action=\"burn\"><input name=\"rounds\"></form><form lingot-action=\"late\"><input name=\"rounds\"></form></body></html>",
    ),
];

struct Resp {
    status: u16,
    head: String,
    body: String,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
    }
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
    fn error(&self) -> Option<&str> {
        self.header("x-lingot-error").map(|e| e.split(';').next().unwrap())
    }
}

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
    let dir = std::env::temp_dir().join(format!("lingot-web-r61-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("ext")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../lingot-ext/fixtures/bornes.wasm"),
        dir.join("ext/bornes.wasm"),
    )
    .unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
}

async fn send(port: u16, method: &str, path: &str, cookie: &str, body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncookie: {cookie}\r\ncontent-type: application/x-www-form-urlencoded\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    );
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
        status: head.get(9..12).and_then(|s| s.parse().ok()).unwrap_or(0),
        head: lowered.join("\n"),
        body: body.to_string(),
    }
}

async fn signup(port: u16, email: &str) -> String {
    let shown = send(port, "GET", "/signup", "", "").await;
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").unwrap());
    let body = format!(
        "_csrf={}&_back=%2Fsignup&email={}&password=motdepasse",
        shown.hidden("_csrf"),
        email.replace('@', "%40")
    );
    let done = send(port, "POST", "/_action/auth_signup", &anon, &body).await;
    assert_eq!(done.status, 303, "{}", done.head);
    format!("lingot_session={}", done.cookie("lingot_session").expect("session"))
}

/// Appelle `action` par son formulaire ; rend le statut et le code d'erreur.
async fn call(port: u16, cookie: &str, action: &str, rounds: u64) -> (u16, Option<String>) {
    let shown = send(port, "GET", "/", cookie, "").await;
    assert_eq!(shown.status, 200, "{}", shown.head);
    let body = format!("_csrf={}&_back=%2F&rounds={rounds}", shown.hidden("_csrf"));
    let done = send(port, "POST", &format!("/_action/{action}"), cookie, &body).await;
    (done.status, done.error().map(str::to_string))
}

/// Un nombre de tours que le budget d'une action ne couvre pas.
const ENDLESS: u64 = 1 << 40;

/// M1 : un compte que la règle écarte recevait 403 après avoir fait tourner
/// le module un budget entier (8 cœurs tenus, appels légitimes de 254 à 4
/// par seconde). La règle est jugée avant de préparer l'appel : dix refus ne
/// dépensent rien, sinon le quatrième serait `extension_rate_limited`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r61_a_caller_the_rule_refuses_spends_no_fuel() {
    let s = start("rule").await;
    let a = signup(s.port, "a@example.org").await;
    let started = std::time::Instant::now();
    for _ in 0..10 {
        let (status, code) = call(s.port, &a, "guarded", ENDLESS).await;
        assert_eq!((status, code.as_deref()), (403, Some("policy")));
    }
    let refused = started.elapsed();
    // Le même compte a encore tout son débit pour une action qui l'admet.
    let started = std::time::Instant::now();
    let (_, code) = call(s.port, &a, "burn", ENDLESS).await;
    assert_eq!(code.as_deref(), Some("too_costly"));
    let one = started.elapsed();
    assert!(
        refused < one * 5,
        "ten refusals took {refused:?}, one call that runs takes {one:?}"
    );
}

/// M1 : aucune limite de débit ne répondait. Le débit d'un appelant se
/// compte en carburant (`[extensions] budgets_per_minute`, ici 3) : après
/// trois budgets brûlés, `429 extension_rate_limited`, pour les appels
/// faits avant la transaction comme pour ceux faits dedans. Un autre
/// compte garde le sien ; un appel court ne compte presque pas.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r61_extension_calls_are_rate_limited_by_fuel_per_caller() {
    let s = start("rate").await;
    let a = signup(s.port, "a@example.org").await;
    let b = signup(s.port, "b@example.org").await;
    // Des appels courts : aucun effet sur le débit.
    for _ in 0..20 {
        let (status, code) = call(s.port, &a, "burn", 10).await;
        assert_eq!((status, code), (303, None));
    }
    // Deux budgets avant la transaction, un dedans (l'argument vient d'une
    // lecture) : le compte est commun.
    for action in ["burn", "late", "burn"] {
        let (_, code) = call(s.port, &a, action, ENDLESS).await;
        assert_eq!(code.as_deref(), Some("too_costly"), "{action}");
    }
    for action in ["burn", "late"] {
        let limited = send(s.port, "GET", "/", &a, "").await;
        let body = format!("_csrf={}&_back=%2F&rounds=10", limited.hidden("_csrf"));
        let done = send(s.port, "POST", &format!("/_action/{action}"), &a, &body).await;
        assert_eq!(done.error(), Some("extension_rate_limited"), "{action}: {}", done.head);
    }
    // Un autre compte n'en souffre pas.
    let (status, code) = call(s.port, &b, "burn", 10).await;
    assert_eq!((status, code), (303, None));
}

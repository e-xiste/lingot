//! Banc n° 4 (14 décembre 2026), de bout en bout : le débit déclaré dans la
//! règle d'une action ou d'une vue (`limit n [failures] per interval '...'
//! [by account]`).
//!
//! - par adresse cliente (derrière le mandataire déclaré), 429
//!   `rate_limited` avec `Retry-After` exact par une route `expose`, retour
//!   au formulaire avec `request.error` et `request.retry_after` ;
//! - `failures` : seuls les appels refusés comptent, et la limite atteinte
//!   refuse même l'appel juste ;
//! - l'horloge de l'opérateur fait glisser la fenêtre ;
//! - une vue `public` à débit : la page répond 429 ;
//! - `by account` ; l'opérateur n'a pas de débit.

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

const SECRET: &str = "s3cret-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);
const JSON: (&str, &str) = ("content-type", "application/json");
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

const TOML: &str = "name = \"banc4\"\n[server]\nport = 8080\nproxies = 1\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const APP: &str = "
table parcels (
  id id primary key,
  code text not null,
  place text not null,
  unique (code)
);
table visits (
  id id primary key,
  parcel_id id not null references parcels(id) on delete cascade,
  token text not null,
  unique (token)
);
table pings (id id primary key, note text not null);

action add_parcel(code text, place text) as
begin
  insert into parcels (code, place) values (:code, :place);
end;
policy add_parcel: operator limit_none;
";

const APP_REST: &str = "
expose action add_parcel as post \"/_test/parcels\";

-- Le code faux est refusé par un `check` : seul l'échec compte.
action open(code text) as
begin
  let pid = select p.id from parcels p where p.code = :code;
  check :pid is not null else 'unknown_code' status 404;
  let token = random_token();
  insert into visits (parcel_id, token) values (:pid, :token);
  return :token as token;
end;
policy open: public limit 3 failures per interval '10 minutes';
expose action open as post \"/api/open\";

-- Chaque appel compte.
action ping(note text) as
begin
  insert into pings (note) values (:note);
end;
policy ping: public limit 2 per interval '1 minute';
expose action ping as post \"/api/ping\";

action mine(note text) as
begin
  insert into pings (note) values (:note);
end;
policy mine: authenticated limit 1 per interval '1 minute' by account;

view by_code(code text) returns one as
  select p.place from parcels p where p.code = :code;
policy by_code: public limit 2 per interval '1 minute';
expose view by_code as get \"/api/parcels/{code}\";

page \"/login\" () render \"login.html\";
page \"/track\" () render \"track.html\";
page \"/p/{code}\" (code text) load p = by_code(code => :code) render \"parcel.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "track.html",
        "{{#if request.error == 'rate_limited'}}<p id=\"wait\">{{request.retry_after}}</p>{{/if}}{{#if request.error}}<p id=\"e\">{{request.error}}</p>{{/if}}<form lingot-action=\"open\"><input name=\"code\"><button>ok</button></form>",
    ),
    ("parcel.html", "<p id=\"place\">{{p.place}}</p>"),
];

struct Served {
    port: u16,
    dir: PathBuf,
    app: Arc<App>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-banc4-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    let src = format!("{}{APP_REST}", APP.replace(" limit_none", ""));
    std::fs::write(dir.join("app.lingot"), src).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, Some(SECRET.to_string())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    let s = Served { port, dir, app, server };
    let made = send(
        port,
        "POST",
        "/_test/parcels",
        &[OP, JSON],
        "{\"code\":\"12345678\",\"place\":\"quai 4\"}",
    )
    .await;
    assert!(made.status < 300, "{} {}", made.head, made.body);
    s
}

async fn open(port: u16, from: &str, code: &str) -> Resp {
    send(
        port,
        "POST",
        "/api/open",
        &[JSON, ("x-forwarded-for", from)],
        &format!("{{\"code\":\"{code}\"}}"),
    )
    .await
}

/// Trois codes faux d'une adresse en dix minutes : le quatrième appel est
/// refusé avant de lire quoi que ce soit, même avec le bon code. Les
/// réussites ne comptent pas ; une autre adresse n'est pas touchée ; la
/// fenêtre glisse avec l'horloge de l'opérateur.
#[tokio::test(flavor = "multi_thread")]
async fn b4_failures_are_counted_per_client_address() {
    let s = start("failures").await;
    let t0 = 1_800_000_000_000_000i64;
    s.app.clock.set(Some(t0));
    // Dix réussites : aucune place gardée.
    for _ in 0..10 {
        let ok = open(s.port, "203.0.113.5", "12345678").await;
        assert_eq!(ok.status, 200, "{}", ok.body);
    }
    for k in 0..3 {
        s.app.clock.set(Some(t0 + k * 60_000_000));
        let bad = open(s.port, "203.0.113.5", "00000000").await;
        assert_eq!(
            (bad.status, bad.body.as_str()),
            (404, "{\"error\":{\"code\":\"unknown_code\"}}")
        );
    }
    // À t0 + 2 min 30 s : le premier échec sort à t0 + 10 min, dans 450 s.
    s.app.clock.set(Some(t0 + 150_000_000));
    let refused = open(s.port, "203.0.113.5", "12345678").await;
    assert_eq!(refused.status, 429, "{}", refused.head);
    assert_eq!(refused.body, "{\"error\":{\"code\":\"rate_limited\"}}");
    assert_eq!(refused.header("retry-after"), Some("450"), "{}", refused.head);
    // Une autre adresse, et le même /64 qu'aucune : chacune son compte.
    assert_eq!(open(s.port, "203.0.113.6", "12345678").await.status, 200);
    assert_eq!(open(s.port, "2001:db8:1:2::1", "00000000").await.status, 404);
    // La fenêtre a glissé d'un échec : une place, et la réussite la rend.
    s.app.clock.set(Some(t0 + 600_000_000));
    assert_eq!(open(s.port, "203.0.113.5", "12345678").await.status, 200);
    assert_eq!(open(s.port, "203.0.113.5", "00000000").await.status, 404);
    let again = open(s.port, "203.0.113.5", "12345678").await;
    assert_eq!(
        (again.status, again.header("retry-after")),
        (429, Some("60")),
        "{}",
        again.head
    );
    // L'opérateur n'est pas une adresse : `add_parcel` reste ouvert.
    let made = send(
        s.port,
        "POST",
        "/_test/parcels",
        &[OP, JSON],
        "{\"code\":\"9\",\"place\":\"x\"}",
    )
    .await;
    assert!(made.status < 300);
}

/// Par un formulaire : retour à la page avec `request.error` et
/// `request.retry_after`.
#[tokio::test(flavor = "multi_thread")]
async fn b4_a_form_comes_back_with_the_delay() {
    let s = start("form").await;
    let t0 = 1_800_000_000_000_000i64;
    s.app.clock.set(Some(t0));
    let from = ("x-forwarded-for", "198.51.100.7");
    let shown = send(s.port, "GET", "/track", &[from], "").await;
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").expect("anonymous cookie"));
    let body = format!("_csrf={}&_back=%2Ftrack&code=00000000", shown.hidden("_csrf"));
    let mut last = None;
    for _ in 0..4 {
        last = Some(send(s.port, "POST", "/_action/open", &[FORM, ("cookie", &anon), from], &body).await);
    }
    let last = last.unwrap();
    assert_eq!(last.status, 303, "{}", last.head);
    assert_eq!(last.header("x-lingot-error"), Some("rate_limited"));
    assert_eq!(last.header("retry-after"), None, "a redirect carries no Retry-After");
    let flash = format!("{anon}; lingot_flash={}", last.cookie("lingot_flash").unwrap());
    let page = send(s.port, "GET", "/track", &[("cookie", &flash), from], "").await;
    assert!(page.body.contains("<p id=\"wait\">600</p>"), "{}", page.body);
    assert!(page.body.contains("<p id=\"e\">rate_limited</p>"), "{}", page.body);
}

/// `limit n per interval` sans `failures` : chaque appel compte ; un refus
/// n'est pas compté. Vue `public` : la route et la page répondent 429.
#[tokio::test(flavor = "multi_thread")]
async fn b4_every_call_counts_and_a_view_is_limited_too() {
    let s = start("calls").await;
    let t0 = 1_800_000_000_000_000i64;
    s.app.clock.set(Some(t0));
    let from = ("x-forwarded-for", "198.51.100.9");
    let ping = async |at: i64| {
        s.app.clock.set(Some(t0 + at));
        send(s.port, "POST", "/api/ping", &[JSON, from], "{\"note\":\"a\"}").await
    };
    assert!(ping(0).await.status < 300);
    assert!(ping(10_000_000).await.status < 300);
    let r = ping(20_000_000).await;
    assert_eq!((r.status, r.header("retry-after")), (429, Some("40")), "{}", r.head);
    // Le refus n'a rien compté : à 60 s la première place est libre.
    assert!(ping(60_000_000).await.status < 300);
    assert_eq!(ping(60_000_000).await.status, 429);

    // La vue : deux lectures par minute et par adresse, route et page.
    let other = ("x-forwarded-for", "198.51.100.10");
    assert_eq!(
        send(s.port, "GET", "/api/parcels/12345678", &[other], "").await.status,
        200
    );
    let page = send(s.port, "GET", "/p/12345678", &[other], "").await;
    assert!(page.body.contains("quai 4"), "{}", page.body);
    let r = send(s.port, "GET", "/p/12345678", &[other], "").await;
    assert_eq!((r.status, r.header("retry-after")), (429, Some("60")), "{}", r.head);
    assert_eq!(r.header("x-lingot-error"), Some("rate_limited"));
    let r = send(s.port, "GET", "/api/parcels/12345678", &[other], "").await;
    assert_eq!(r.status, 429);
    assert_eq!(r.body, "{\"error\":{\"code\":\"rate_limited\"}}");
    assert_eq!(send(s.port, "GET", "/p/12345678", &[from], "").await.status, 200);
}

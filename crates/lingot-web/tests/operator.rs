//! L'opérateur de bout en bout : secret, 404 indiscernable, `put` et
//! `delete`, nombre de lignes touchées, horloge, travaux planifiés.
//!
//! Le secret arrive par `App::with_operator` : aucun test ne touche à
//! l'environnement du processus.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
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
    /// Tout ce que voit le client, sauf la date.
    fn seen(&self) -> (u16, Vec<String>, String) {
        let head = self
            .head
            .lines()
            .filter(|l| !l.starts_with("date: "))
            .map(str::to_string)
            .collect();
        (self.status, head, self.body.clone())
    }
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    // Une requête sans corps n'annonce pas de longueur.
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

/// En-têtes d'une requête.
type Headers<'a> = Vec<(&'a str, &'a str)>;

const SECRET: &str = "s3cret-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);
const JSON: (&str, &str) = ("content-type", "application/json");

const TOML: &str = "name = \"resa\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/resa.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const BASE: &str = "
enum booking_status ('pending', 'confirmed', 'cancelled');
table bookings (
  id id primary key,
  note text not null default '',
  status booking_status not null default 'pending',
  created_at timestamp not null default now(),
  day date not null default today()
);
table outbox (id id primary key, kind text not null, booking_id id, body text not null, sent_at timestamp not null default now());

action book(note text = '') as begin
  let id = insert into bookings (note) values (:note) returning id;
  return :id as id;
end;
policy book: public;
expose action book as post \"/api/bookings\";

view booking(id id) returns one as
  select b.status, b.created_at, b.day, now() as n, today() as d, now() + interval '90 minutes' as later
  from bookings b where b.id = :id;
policy booking: public;
expose view booking as get \"/api/bookings/{id}\";

action touch(id id, note text) as begin
  let n = update bookings set note = :note where id = :id;
  return :n as updated;
end;
policy touch: public unscoped (bookings);
expose action touch as put \"/api/bookings/{id}\";

action drop(id id) as begin
  let n = delete from bookings where id = :id;
  return :n as deleted;
end;
policy drop: public unscoped (bookings);
expose action drop as delete \"/api/bookings/{id}\";

view outbox_all() as select o.id, o.kind, o.booking_id, o.body, o.sent_at from outbox o order by o.id limit 1000;
policy outbox_all: operator;
expose view outbox_all as get \"/_test/outbox\";
action outbox_clear() as begin let n = delete from outbox; return :n as deleted; end;
policy outbox_clear: operator;
expose action outbox_clear as delete \"/_test/outbox\";
action outbox_drop(kind text) as begin let n = delete from outbox where kind = :kind; return :n as deleted; end;
policy outbox_drop: operator;
expose action outbox_drop as delete \"/_test/outbox/by-kind\";
expose action clock_set as put \"/_test/clock\";
expose action clock_read as get \"/_test/clock\";
action run_jobs() as
begin
  insert into outbox (kind, booking_id, body)
    select 'booking_cancelled', b.id, 'expired' from bookings b
    where b.status = 'pending' and b.created_at <= now() - interval '2 hours';
  let expired = update bookings set status = 'cancelled'
    where status = 'pending' and created_at <= now() - interval '2 hours';
  return :expired as expired;
end;
policy run_jobs: operator;
expose action run_jobs as post \"/_test/jobs/run\";

view who() returns one as select count(*) as n, session.user_id as me from outbox o;
policy who: operator;
expose view who as get \"/api/ops/who\";

view mine() returns one as select u.email from auth_user u where u.id = session.user_id;
policy mine: authenticated;
page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () load me = mine() render \"home.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    ("home.html", "<p>me={{me.email}}</p>"),
];

struct Served {
    port: u16,
    app: Arc<App>,
    dir: PathBuf,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

/// Sert `BASE` et `extra`. `token` : ce que la variable d'environnement
/// aurait donné au démarrage.
async fn start(name: &str, extra: &str, token: Option<&str>) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-op-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), format!("{BASE}\n{extra}")).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, token.map(str::to_string)).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served { port, app, dir, server }
}

async fn book(port: u16) -> String {
    let r = send(port, "POST", "/api/bookings", &[JSON], "{}").await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body
}

async fn set_clock(port: u16, body: &str) -> Resp {
    send(port, "PUT", "/_test/clock", &[OP, JSON], body).await
}

/// Sans le secret, une route `operator` répond exactement comme une route
/// inconnue : mêmes octets, mêmes en-têtes.
#[tokio::test(flavor = "multi_thread")]
async fn without_the_secret_an_operator_route_is_an_unknown_route() {
    let long = "x".repeat(4000);
    // (ce que valait la variable, en-têtes présentés)
    let attempts: Vec<(Option<&str>, Headers)> = vec![
        // Variable absente : même le « bon » en-tête ne passe pas.
        (None, vec![]),
        (None, vec![OP]),
        (None, vec![("x-test-token", "")]),
        // Variable vide : un en-tête vide ne passe pas.
        (Some(""), vec![]),
        (Some(""), vec![("x-test-token", "")]),
        (Some(""), vec![OP]),
        // Variable définie : sans en-tête, avec un mauvais en-tête.
        (Some(SECRET), vec![]),
        (Some(SECRET), vec![("x-test-token", "")]),
        (Some(SECRET), vec![("x-test-token", "s3cret-de-tesT")]),
        (Some(SECRET), vec![("x-test-token", "s3cret-de-test2")]),
        (Some(SECRET), vec![("x-test-token", "s3cret-de-tes")]),
        (Some(SECRET), vec![("x-test-token", &long)]),
        (Some(SECRET), vec![("x-other-token", SECRET)]),
        (Some(SECRET), vec![("authorization", "Bearer s3cret-de-test")]),
        // Donné deux fois : refusé, même si l'un des deux est le bon.
        (Some(SECRET), vec![OP, ("x-test-token", "autre")]),
    ];
    let mut servers: Vec<(Option<&str>, Served)> = Vec::new();
    for (i, env) in [None, Some(""), Some(SECRET)].into_iter().enumerate() {
        servers.push((env, start(&format!("hidden{i}"), "", env).await));
    }
    for (env, headers) in &attempts {
        let port = servers.iter().find(|s| s.0 == *env).unwrap().1.port;
        // (méthode, route `operator`, route inconnue voisine)
        for (method, hidden, unknown) in [
            ("GET", "/_test/outbox", "/_test/nothing"),
            ("HEAD", "/_test/outbox", "/_test/nothing"),
            ("DELETE", "/_test/outbox", "/_test/nothing"),
            ("POST", "/_test/outbox", "/_test/nothing"),
            ("PATCH", "/_test/outbox", "/_test/nothing"),
            ("DELETE", "/_test/outbox/by-kind?kind=a", "/_test/nothing?kind=a"),
            ("PUT", "/_test/clock", "/_test/nothing"),
            ("GET", "/_test/clock", "/_test/nothing"),
            ("POST", "/_test/jobs/run", "/_test/nothing"),
            ("GET", "/_test/jobs/run", "/_test/nothing"),
            ("GET", "/api/ops/who", "/api/ops/nothing"),
            ("POST", "/api/ops/who", "/api/ops/nothing"),
            // Pas de route de formulaire pour une action `operator`.
            ("POST", "/_action/outbox_clear", "/_action/nothing"),
            ("POST", "/_action/run_jobs", "/_action/nothing"),
            ("POST", "/_action/clock_set", "/_action/nothing"),
            ("GET", "/_action/clock_read", "/_action/nothing"),
        ] {
            let body = if matches!(method, "PUT" | "POST") { "{}" } else { "" };
            let mut hs = headers.clone();
            if !body.is_empty() {
                hs.push(JSON);
            }
            let a = send(port, method, hidden, &hs, body).await;
            let b = send(port, method, unknown, &hs, body).await;
            assert_eq!(a.status, 404, "{env:?} {headers:?} {method} {hidden}: {}", a.body);
            assert_eq!(a.seen(), b.seen(), "{env:?} {headers:?} {method} {hidden}");
        }
    }
    // Rien n'a été exécuté : la boîte d'envoi et l'horloge sont intactes.
    let s = &servers[2].1;
    assert_eq!(s.app.clock.fixed(), None);
    // Les routes de formulaire n'existent pas non plus avec le secret.
    for path in ["/_action/outbox_clear", "/_action/clock_set"] {
        let a = send(s.port, "POST", path, &[OP], "").await;
        let b = send(s.port, "POST", "/_action/nothing", &[OP], "").await;
        assert_eq!((a.status, a.seen()), (404, b.seen()), "{path}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn with_the_secret_no_session_is_needed() {
    let s = start("open", "", Some(SECRET)).await;
    let port = s.port;
    // Ni session, ni jeton d'API, ni CSRF ; le nom de l'en-tête est sans casse.
    for h in [OP, ("X-Test-Token", SECRET), ("X-TEST-TOKEN", SECRET)] {
        let r = send(port, "GET", "/_test/outbox", &[h], "").await;
        assert_eq!(
            (r.status, r.body.as_str()),
            (200, "{\"rows\":[],\"next_cursor\":null}"),
            "{}",
            r.head
        );
    }
    // `session.user_id` vaut `null`.
    let r = send(port, "GET", "/api/ops/who", &[OP], "").await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"n\":0,\"me\":null}"));
    // Un `Authorization` présent n'est pas lu sur une route `operator`.
    let r = send(port, "GET", "/api/ops/who", &[OP, ("authorization", "Bearer faux")], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    // Une unité ordinaire ne s'ouvre pas avec le secret.
    let r = send(port, "GET", "/", &[OP], "").await;
    assert_eq!(r.status, 303, "{}", r.head);
    // Mauvaise méthode, avec le secret : `Allow` dit tout ; sans, seulement
    // ce que tout le monde peut savoir.
    let r = send(port, "PATCH", "/_test/outbox", &[OP], "").await;
    assert_eq!((r.status, r.header("allow")), (405, Some("GET, HEAD, DELETE")));
    let r = send(port, "POST", "/_test/clock", &[OP, JSON], "{}").await;
    assert_eq!((r.status, r.header("allow")), (405, Some("GET, HEAD, PUT")));
    let r = send(port, "PATCH", "/api/bookings/1", &[], "").await;
    assert_eq!((r.status, r.header("allow")), (405, Some("GET, HEAD, PUT, DELETE")));
    let r = send(port, "POST", "/", &[], "").await;
    assert_eq!((r.status, r.header("allow")), (405, Some("GET, HEAD")));
}

#[tokio::test(flavor = "multi_thread")]
async fn put_delete_and_row_counts() {
    let s = start("methods", "", Some(SECRET)).await;
    let port = s.port;
    for _ in 0..3 {
        book(port).await;
    }
    // `put` lit un corps JSON, comme `post` ; dans une action ordinaire,
    // `let n = update` compte une ligne, ou aucune.
    let r = send(port, "PUT", "/api/bookings/2", &[JSON], "{\"note\":\"vu\"}").await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"updated\":1}"), "{}", r.head);
    let r = send(port, "PUT", "/api/bookings/99", &[JSON], "{\"note\":\"vu\"}").await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"updated\":0}"));
    let r = send(port, "PUT", "/api/bookings/2", &[], "{\"note\":\"vu\"}").await;
    assert_eq!(r.status, 415, "{}", r.body);
    let r = send(port, "PUT", "/api/bookings/2", &[JSON], "{\"note\":").await;
    assert_eq!((r.status, r.body.contains("invalid_json")), (400, true));
    let r = send(port, "PUT", "/api/bookings/2", &[JSON], "{}").await;
    assert_eq!(r.status, 400, "missing parameter: {}", r.body);
    // `delete` : ni corps ni `Content-Type`.
    let r = send(port, "DELETE", "/api/bookings/3", &[], "").await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"deleted\":1}"), "{}", r.head);
    let r = send(port, "DELETE", "/api/bookings/3", &[], "").await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"deleted\":0}"));
    let r = send(port, "GET", "/api/bookings/3", &[], "").await;
    assert_eq!(r.status, 404);
    let r = send(port, "DELETE", "/api/bookings/abc", &[], "").await;
    assert_eq!(r.status, 400, "{}", r.body);
    let r = send(port, "DELETE", "/api/bookings/1?nope=1", &[], "").await;
    assert_eq!(r.status, 400, "{}", r.body);

    // Action `operator` sans `where` : zéro ligne, puis plusieurs.
    let r = send(port, "DELETE", "/_test/outbox", &[OP], "").await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"deleted\":0}"), "{}", r.head);
    let r = send(port, "POST", "/_test/jobs/run", &[OP, JSON], "{}").await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"expired\":0}"), "{}", r.head);
    // Deux heures plus tard, les deux réservations restantes expirent.
    let at = lingot_store::value::now_micros() + 3 * 3_600_000_000;
    s.app.clock.set(Some(at));
    let r = send(port, "POST", "/_test/jobs/run", &[OP, JSON], "{}").await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"expired\":2}"));
    let r = send(port, "POST", "/_test/jobs/run", &[OP, JSON], "{}").await;
    assert_eq!(r.body, "{\"expired\":0}");
    let r = send(port, "GET", "/_test/outbox", &[OP], "").await;
    assert!(
        r.body.starts_with(
            "{\"rows\":[{\"id\":1,\"kind\":\"booking_cancelled\",\"booking_id\":1,\"body\":\"expired\",\"sent_at\":\""
        ) && r
            .body
            .contains("{\"id\":2,\"kind\":\"booking_cancelled\",\"booking_id\":2,"),
        "{}",
        r.body
    );
    // Les paramètres d'un `delete` viennent de la chaîne de requête.
    let r = send(port, "DELETE", "/_test/outbox/by-kind?kind=autre", &[OP], "").await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"deleted\":0}"), "{}", r.head);
    let r = send(port, "DELETE", "/_test/outbox/by-kind", &[OP], "").await;
    assert_eq!(r.status, 400, "{}", r.body);
    let r = send(
        port,
        "DELETE",
        "/_test/outbox/by-kind?kind=booking_cancelled",
        &[OP],
        "",
    )
    .await;
    assert_eq!(r.body, "{\"deleted\":2}");
    let r = send(port, "GET", "/api/bookings/1", &[], "").await;
    assert!(r.body.starts_with("{\"status\":\"cancelled\","), "{}", r.body);
}

async fn signup(port: u16, email: &str) -> String {
    let form = ("content-type", "application/x-www-form-urlencoded");
    let page = send(port, "GET", "/signup", &[], "").await;
    assert_eq!(page.status, 200);
    let anon = page.cookie("lingot_anon").unwrap();
    let body = format!(
        "_csrf={}&_back=%2Fsignup&_then=%2F&email={email}&password=motdepasse",
        page.hidden("_csrf")
    );
    let done = send(
        port,
        "POST",
        "/_action/auth_signup",
        &[form, ("cookie", &format!("lingot_anon={anon}"))],
        &body,
    )
    .await;
    assert_eq!(done.status, 303, "{}", done.head);
    format!("lingot_session={}", done.cookie("lingot_session").unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_clock_is_frozen_moved_back_and_released() {
    let s = start("clock", "", Some(SECRET)).await;
    let port = s.port;
    let alice = signup(port, "alice@example.com").await;
    // Réelle au démarrage.
    let r = send(port, "GET", "/_test/clock", &[OP], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(
        r.body.starts_with("{\"now\":\"20") && r.body.ends_with("Z\",\"fixed\":false}"),
        "{}",
        r.body
    );
    book(port).await;

    // Figée : la forme d'un instant est celle de toute l'API.
    let r = set_clock(port, "{\"now\":\"2027-03-01T08:00:00Z\"}").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (200, "{\"now\":\"2027-03-01T08:00:00Z\",\"fixed\":true}"),
        "{}",
        r.head
    );
    tokio::time::sleep(Duration::from_millis(30)).await;
    // Elle n'avance pas.
    let r = send(port, "GET", "/_test/clock", &[OP], "").await;
    assert_eq!(r.body, "{\"now\":\"2027-03-01T08:00:00Z\",\"fixed\":true}");
    // `now()`, `today()`, un calcul, et les défauts de colonne la voient.
    assert_eq!(book(port).await, "{\"id\":2}");
    let r = send(port, "GET", "/api/bookings/2", &[], "").await;
    assert_eq!(
        r.body,
        "{\"status\":\"pending\",\"created_at\":\"2027-03-01T08:00:00Z\",\"day\":\"2027-03-01\",\"n\":\"2027-03-01T08:00:00Z\",\"d\":\"2027-03-01\",\"later\":\"2027-03-01T09:30:00Z\"}"
    );
    // La réservation faite avant garde son heure réelle.
    let r = send(port, "GET", "/api/bookings/1", &[], "").await;
    assert!(
        !r.body.contains("\"created_at\":\"2027-03-01") && r.body.contains("\"n\":\"2027-03-01T08:00:00Z\""),
        "{}",
        r.body
    );

    // Le calcul de l'exemple : juste avant deux heures, puis à deux heures.
    set_clock(port, "{\"now\":\"2027-03-01T09:59:59Z\"}").await;
    let r = send(port, "POST", "/_test/jobs/run", &[OP, JSON], "{}").await;
    // Seule la réservation d'avant le gel (2026) a plus de deux heures.
    assert_eq!(r.body, "{\"expired\":1}");
    set_clock(port, "{\"now\":\"2027-03-01T10:00:00Z\"}").await;
    let r = send(port, "POST", "/_test/jobs/run", &[OP, JSON], "{}").await;
    assert_eq!(r.body, "{\"expired\":1}");
    let r = send(port, "GET", "/_test/outbox", &[OP], "").await;
    assert!(
        r.body
            .contains("\"booking_id\":1,\"body\":\"expired\",\"sent_at\":\"2027-03-01T09:59:59Z\"")
            && r.body
                .contains("\"booking_id\":2,\"body\":\"expired\",\"sent_at\":\"2027-03-01T10:00:00Z\""),
        "{}",
        r.body
    );

    // Elle recule.
    let r = set_clock(port, "{\"now\":\"2020-01-01T00:00:00Z\"}").await;
    assert_eq!(r.body, "{\"now\":\"2020-01-01T00:00:00Z\",\"fixed\":true}");
    assert_eq!(book(port).await, "{\"id\":3}");
    let r = send(port, "GET", "/api/bookings/3", &[], "").await;
    assert!(
        r.body
            .contains("\"created_at\":\"2020-01-01T00:00:00Z\",\"day\":\"2020-01-01\""),
        "{}",
        r.body
    );

    // Les sessions gardent l'heure réelle : celle d'Alice vaut toujours,
    // dans le passé comme dans un futur lointain, et une inscription faite
    // sous horloge figée vaut encore une fois l'heure réelle revenue.
    let r = send(port, "GET", "/", &[("cookie", &alice)], "").await;
    assert_eq!(
        (r.status, r.body.contains("me=alice@example.com")),
        (200, true),
        "{}",
        r.head
    );
    set_clock(port, "{\"now\":\"2099-06-01T00:00:00Z\"}").await;
    let r = send(port, "GET", "/", &[("cookie", &alice)], "").await;
    assert_eq!(r.status, 200, "{}", r.head);
    let bob = signup(port, "bob@example.com").await;
    let r = send(port, "GET", "/", &[("cookie", &bob)], "").await;
    assert_eq!((r.status, r.body.contains("me=bob@example.com")), (200, true));

    // Valeurs refusées : rien ne change.
    for bad in [
        "{\"now\":\"demain\"}",
        "{\"now\":12}",
        "{\"at\":\"2027-03-01T08:00:00Z\"}",
    ] {
        let r = set_clock(port, bad).await;
        assert_eq!(r.status, 400, "{bad}: {}", r.body);
    }
    let r = send(port, "GET", "/_test/clock", &[OP], "").await;
    assert_eq!(r.body, "{\"now\":\"2099-06-01T00:00:00Z\",\"fixed\":true}");

    // Retour à l'heure réelle : `null`, ou rien.
    let r = set_clock(port, "{\"now\":null}").await;
    assert!(
        r.status == 200 && r.body.starts_with("{\"now\":\"20") && r.body.ends_with("\"fixed\":false}"),
        "{}",
        r.body
    );
    assert!(!r.body.contains("2099"), "{}", r.body);
    assert_eq!(s.app.clock.fixed(), None);
    set_clock(port, "{\"now\":\"2027-03-01T08:00:00Z\"}").await;
    let r = set_clock(port, "{}").await;
    assert!(r.body.ends_with("\"fixed\":false}"), "{}", r.body);
    assert_eq!(book(port).await, "{\"id\":4}");
    let r = send(port, "GET", "/api/bookings/4", &[], "").await;
    assert!(!r.body.contains("2027-03-01") && !r.body.contains("2099"), "{}", r.body);
    for cookie in [&alice, &bob] {
        let r = send(port, "GET", "/", &[("cookie", cookie)], "").await;
        assert_eq!(r.status, 200, "{}", r.head);
    }
}

/// Attend qu'une condition devienne vraie, au plus `ms` millisecondes.
async fn eventually(ms: u64, mut cond: impl FnMut() -> bool) -> bool {
    for _ in 0..ms / 20 {
        if cond() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    cond()
}

const JOBS: &str = "
table ticks (id id primary key, at timestamp not null default now());
table once (id id primary key, k text not null, unique (k));
action tick() as begin insert into ticks (at) values (now()); end;
policy tick: operator;
schedule tick every interval '1 second';
view ticks_count() returns one as select count(*) as n from ticks t;
policy ticks_count: operator;
expose view ticks_count as get \"/_test/ticks\";
action fragile() as begin insert into once (k) values ('a'); end;
policy fragile: operator;
schedule fragile every interval '1 second';
";

async fn ticks(port: u16) -> u64 {
    let r = send(port, "GET", "/_test/ticks", &[OP], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body
        .trim_start_matches("{\"n\":")
        .trim_end_matches('}')
        .parse()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn scheduled_jobs_run_stop_with_the_clock_and_with_the_server() {
    let s = start("jobs", JOBS, Some(SECRET)).await;
    let port = s.port;
    let runs = || s.app.schedule_runs.load(Ordering::Relaxed);
    let failures = || s.app.schedule_failures.load(Ordering::Relaxed);
    // La première exécution vient un intervalle après le démarrage.
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!((runs(), ticks(port).await), (0, 0));
    assert!(eventually(3000, || runs() >= 2).await, "no automatic run");
    assert!(ticks(port).await >= 1);
    // Un travail qui échoue (clé unique dès la deuxième fois) est compté et
    // n'arrête pas l'autre.
    assert!(eventually(4000, || failures() >= 1).await, "no failure seen");
    let before = ticks(port).await;
    let mut after = before;
    for _ in 0..30 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        after = ticks(port).await;
        if after > before {
            break;
        }
    }
    assert!(after > before, "a failing job stopped the others");

    // Horloge figée : plus aucune exécution automatique.
    let r = set_clock(port, "{\"now\":\"2027-03-01T08:00:00Z\"}").await;
    assert_eq!(r.status, 200, "{}", r.body);
    let (frozen_ticks, frozen_runs, frozen_failures) = (ticks(port).await, runs(), failures());
    tokio::time::sleep(Duration::from_millis(2600)).await;
    assert_eq!(
        (ticks(port).await, runs(), failures()),
        (frozen_ticks, frozen_runs, frozen_failures),
        "a job ran while the clock was frozen"
    );
    // Reprise au retour de l'heure réelle.
    set_clock(port, "{}").await;
    assert!(
        eventually(3000, || runs() > frozen_runs).await,
        "no run after the clock was released"
    );
    assert!(ticks(port).await > frozen_ticks);

    // Rechargement (`dev`) : la source ne planifie plus `tick`, il ne
    // s'exécute plus ; `fragile` reste, en un seul exemplaire.
    let source = format!("{BASE}\n{JOBS}").replace("schedule tick every interval '1 second';", "");
    std::fs::write(s.dir.join("app.lingot"), source).unwrap();
    lingot_web::reload(&s.app, &s.dir).unwrap();
    assert!(s.app.live().program.schedules.len() == 1);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let (ticks_then, failures_then) = (ticks(port).await, failures());
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(ticks(port).await, ticks_then, "a ghost job survived the reload");
    let more = failures() - failures_then;
    assert!(
        (1..=3).contains(&more),
        "one copy of the job that stayed: {more} runs in 2.5 s"
    );

    // Arrêt du serveur : plus aucun travail.
    s.server.abort();
    let _ = s.server.await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let (runs_end, failures_end) = (runs(), failures());
    tokio::time::sleep(Duration::from_millis(2300)).await;
    assert_eq!(
        (runs(), failures()),
        (runs_end, failures_end),
        "a job survived the server"
    );
}

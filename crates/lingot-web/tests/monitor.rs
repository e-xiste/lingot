//! Supervision de bout en bout (8 décembre 2026) : accès au tableau de bord,
//! en-têtes, collecte par route déclarée, journal, absence de valeurs,
//! persistance des séries.
//!
//! Le secret de l'opérateur arrive par `App::with_operator` : aucun test ne
//! touche à l'environnement du processus.

use lingot_store::Store;
use lingot_web::app::App;
use lingot_web::monitor::journal::{self, Console};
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
    fn set_cookie(&self) -> Option<&str> {
        self.header("set-cookie")
    }
    fn hidden(&self, name: &str) -> String {
        let key = format!("name=\"{name}\" value=\"");
        let at = self.body.find(&key).unwrap_or_else(|| panic!("no field {name}")) + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
    /// Ce que voit le client, sauf la date et l'identifiant de requête.
    fn seen(&self) -> (u16, Vec<String>, String) {
        let head = self
            .head
            .lines()
            .filter(|l| !l.starts_with("date: ") && !l.starts_with("x-request-id: "))
            .map(str::to_string)
            .collect();
        (self.status, head, self.body.clone())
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

const SECRET: &str = "jeton-operateur-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);

const TOML: &str = "name = \"shop\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/shop.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n[oidc.idp]\nissuer = \"http://127.0.0.1:9\"\nclient_id = \"shop\"\nclient_secret = \"SHOP_IDP\"\nredirect_uri = \"http://127.0.0.1:9/_lingot/oidc/idp/callback\"\nallow_http = true\n";

const SOURCE: &str = "
table items (id id primary key, note text not null default '');

action add(note text) as begin
  check length(:note) <= 20 else 'note_too_long';
  let id = insert into items (note) values (:note) returning id;
  return :id as id;
end;
policy add: public;
expose action add as post \"/api/items\";

view item(id id) returns one as select i.note from items i where i.id = :id;
policy item: public;
expose view item as get \"/api/items/{id}\";
page \"/items/{id}\" (id id) load it = item(id => :id) render \"item.html\";

view mine() returns one as select u.email from auth_user u where u.id = session.user_id;
policy mine: authenticated;
page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () load me = mine() render \"home.html\";
";

const TEMPLATES: [(&str, &str); 4] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    ("home.html", "<p>me={{me.email}}</p>"),
    ("item.html", "<p>{{it.note}}</p>"),
];

struct Served {
    port: u16,
    app: Arc<App>,
    dir: PathBuf,
}

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-monitor-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_secrets(
        store,
        program,
        None,
        false,
        Some(SECRET.to_string()),
        vec![("SHOP_IDP".into(), "client-secret-de-test".into())],
    )
    .unwrap();
    app.monitor
        .journal
        .start(Some(dir.join("journal")), Console::Off)
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served { port, app, dir }
}

async fn signup(port: u16, email: &str) -> String {
    let form = ("content-type", "application/x-www-form-urlencoded");
    let page = send(port, "GET", "/signup", &[], "").await;
    let anon = page
        .head
        .lines()
        .find_map(|l| l.strip_prefix("set-cookie: lingot_anon="))
        .and_then(|v| v.split(';').next())
        .unwrap()
        .to_string();
    let body = format!(
        "_csrf={}&_back=%2Fsignup&_then=%2F&email={email}&password=motdepasse-secret",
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
    let v = done
        .head
        .lines()
        .find_map(|l| l.strip_prefix("set-cookie: lingot_session="))
        .and_then(|v| v.split(';').next())
        .unwrap();
    format!("lingot_session={v}")
}

/// Sans accès, chaque route de la supervision répond exactement comme une
/// route inconnue ; avec l'en-tête juste, ou le cookie d'un ticket, elle
/// répond. Le cookie ne vaut nulle part ailleurs.
#[tokio::test(flavor = "multi_thread")]
async fn the_dashboard_is_never_public() {
    let s = start("access").await;
    let p = s.port;
    let unknown = send(p, "GET", "/_lingot/nothing-here", &[], "").await;
    let session = signup(p, "ann@example.com").await;
    for path in [
        "/_lingot/monitor",
        "/_lingot/monitor.json",
        "/_lingot/monitor/json",
        "/_lingot/monitor/logs",
    ] {
        for headers in [
            vec![],
            vec![("cookie", session.as_str())],
            vec![("x-test-token", "faux")],
            vec![("x-test-token", "")],
            vec![("cookie", "lingot_monitor=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA")],
            vec![("authorization", "Bearer jeton-operateur-de-test")],
        ] {
            let r = send(p, "GET", path, &headers, "").await;
            assert_eq!(r.seen().0, 404, "{path} {headers:?}");
            assert_eq!(r.seen().2, unknown.seen().2, "{path} {headers:?}");
            assert_eq!(r.seen().1, unknown.seen().1, "{path} {headers:?}");
        }
        // Une autre méthode ne trahit pas la route.
        let r = send(p, "POST", path, &[], "").await;
        assert_eq!(r.status, 404, "POST {path}");
        // Un ticket inventé non plus.
        let r = send(
            p,
            "GET",
            &format!("{path}?ticket=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"),
            &[],
            "",
        )
        .await;
        assert_eq!(r.status, 404, "{path} forged ticket");
    }
    // L'opérateur passe.
    let r = send(p, "GET", "/_lingot/monitor.json", &[OP], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.starts_with("{\"app\":\"shop\""), "{}", r.body);
    let r = send(p, "GET", "/_lingot/monitor", &[OP], "").await;
    assert_eq!(r.status, 200);
    // Un ticket : une fois, contre un cookie limité au tableau de bord.
    // Changement délibéré (rapport n° 42, 8 décembre 2026) : `GET` sert une
    // page dont le formulaire `POST` fait l'échange ; `GET` et `HEAD` ne
    // consomment plus le ticket.
    let ticket = s.app.monitor_ticket();
    let r = send(p, "GET", &format!("/_lingot/monitor?ticket={ticket}"), &[], "").await;
    assert_eq!(r.status, 200);
    assert_eq!(r.hidden("ticket"), ticket);
    let form = ("content-type", "application/x-www-form-urlencoded");
    let r = send(p, "POST", "/_lingot/monitor", &[form], &format!("ticket={ticket}")).await;
    assert_eq!(r.status, 303);
    assert_eq!(r.header("location"), Some("/_lingot/monitor"));
    let set = r.set_cookie().unwrap().to_string();
    for attr in [
        "Path=/_lingot/monitor",
        "HttpOnly",
        "Secure",
        "SameSite=Strict",
        "Max-Age=43200",
    ] {
        assert!(set.contains(attr), "{set}");
    }
    let again = send(p, "GET", &format!("/_lingot/monitor?ticket={ticket}"), &[], "").await;
    assert_eq!(again.status, 404, "a ticket works once");
    let again = send(p, "POST", "/_lingot/monitor", &[form], &format!("ticket={ticket}")).await;
    assert_eq!(again.seen().2, unknown.seen().2, "a ticket works once");
    let cookie = set.split(';').next().unwrap().to_string();
    let r = send(p, "GET", "/_lingot/monitor", &[("cookie", &cookie)], "").await;
    assert_eq!(r.status, 200);
    let r = send(p, "GET", "/_lingot/monitor/logs", &[("cookie", &cookie)], "").await;
    assert_eq!(r.status, 200);
    // Volé et présenté ailleurs : rien.
    let r = send(p, "GET", "/_lingot/jobs", &[("cookie", &cookie)], "").await;
    assert_eq!(r.seen().2, unknown.seen().2);
    let r = send(p, "GET", "/", &[("cookie", &cookie)], "").await;
    assert_eq!(r.status, 303, "the monitor cookie is no session");
    let _ = std::fs::remove_dir_all(&s.dir);
}

/// En-têtes de sécurité, aucun script, et les routes déclarées comptées
/// sous leur nom, jamais sous l'URL.
#[tokio::test(flavor = "multi_thread")]
async fn traffic_is_counted_by_declared_route_without_values() {
    let s = start("traffic").await;
    let p = s.port;
    let json = ("content-type", "application/json");
    let mut first_id = 0u64;
    for i in 0..20 {
        let r = send(p, "POST", "/api/items", &[json], "{\"note\":\"note-confidentielle\"}").await;
        assert_eq!(r.status, 200, "{}", r.body);
        let rid = r.header("x-request-id").unwrap();
        assert_eq!(rid.len(), 16);
        if i == 0 {
            first_id = u64::from_str_radix(rid, 16).unwrap();
        }
    }
    // Un `check` en échec, des lignes absentes, des paramètres et cookies
    // qui ne doivent apparaître nulle part.
    let r = send(
        p,
        "POST",
        "/api/items",
        &[json],
        "{\"note\":\"beaucoup-trop-long-pour-passer-valeur-secrete\"}",
    )
    .await;
    assert_eq!(r.status, 400);
    for id in [987_654_321u64, 123_456_789] {
        send(
            p,
            "GET",
            &format!("/api/items/{id}?utm=valeur-de-parametre"),
            &[("cookie", "trace=cookie-prive")],
            "",
        )
        .await;
        send(p, "GET", &format!("/items/{id}"), &[], "").await;
    }
    send(p, "GET", "/does/not/exist/555444333", &[], "").await;
    // Connexion par un fournisseur d'identité : comptée sous la route
    // déclarée, jamais avec `code` ni `state`.
    send(p, "GET", "/_lingot/oidc/idp/start?then=/", &[], "").await;
    let cb = send(
        p,
        "GET",
        "/_lingot/oidc/idp/callback?code=code-secret-oidc&state=etat-secret-oidc",
        &[],
        "",
    )
    .await;
    assert!(cb.status >= 300, "{}", cb.head);
    let session = signup(p, "bob@example.com").await;
    send(p, "GET", "/", &[("cookie", &session)], "").await;
    lingot_web::monitor::run::tick(&s.app);

    let r = send(p, "GET", "/_lingot/monitor.json", &[OP], "").await;
    assert_eq!(r.status, 200);
    for (h, v) in [
        ("x-content-type-options", "nosniff"),
        ("cache-control", "no-store"),
        ("referrer-policy", "no-referrer"),
    ] {
        assert_eq!(r.header(h), Some(v), "{h}");
    }
    let body = &r.body;
    assert!(
        lingot_syntax::json::parse(body.as_bytes()).is_some(),
        "valid JSON: {body}"
    );
    assert!(
        body.contains("{\"route\":\"POST /api/items\",\"kind\":\"api\",\"requests\":21,"),
        "{body}"
    );
    assert!(body.contains("\"route\":\"GET /api/items/{id}\""), "{body}");
    assert!(body.contains("\"route\":\"GET /items/{id}\""), "{body}");
    assert!(body.contains("\"note_too_long\":1"), "{body}");
    assert!(body.contains("\"route\":\"(no route)\""), "{body}");
    assert!(
        body.contains("\"route\":\"GET /_lingot/oidc/idp/start\",\"kind\":\"lingot\""),
        "{body}"
    );
    assert!(
        body.contains("\"route\":\"GET /_lingot/oidc/idp/callback\",\"kind\":\"lingot\""),
        "{body}"
    );
    for secret in [
        "note-confidentielle",
        "valeur-secrete",
        "987654321",
        "123456789",
        "555444333",
        "valeur-de-parametre",
        "cookie-prive",
        "bob@example.com",
        "motdepasse-secret",
        SECRET,
        "code-secret-oidc",
        "etat-secret-oidc",
        "client-secret-de-test",
    ] {
        assert!(!body.contains(secret), "{secret} in {body}");
    }

    let r = send(p, "GET", "/_lingot/monitor", &[OP], "").await;
    assert_eq!(r.status, 200);
    let csp = r.header("content-security-policy").unwrap();
    assert!(csp.starts_with("default-src 'none'; style-src 'sha256-"), "{csp}");
    assert!(!csp.contains("script") && !csp.contains("unsafe"), "{csp}");
    assert_eq!(r.header("x-frame-options"), Some("DENY"));
    assert!(!r.body.to_ascii_lowercase().contains("<script"), "no script");
    assert!(r.body.contains("http-equiv=\"refresh\""));
    assert!(r.body.contains("POST /api/items"));
    for secret in [
        "note-confidentielle",
        "987654321",
        "valeur-de-parametre",
        "bob@example.com",
    ] {
        assert!(!r.body.contains(secret), "{secret} in the dashboard");
    }

    // Le journal : une ligne par requête, l'identifiant rendu au client, le
    // compte en identifiant ; aucune valeur.
    s.app.monitor.journal.flush();
    let dir = s.dir.join("journal");
    let text: String = journal::segments(&dir)
        .iter()
        .map(|f| std::fs::read_to_string(f).unwrap())
        .collect();
    assert!(text.contains(&format!("\"id\":\"{first_id:016x}\"")), "{text}");
    assert!(
        text.contains("\"route\":\"GET /\",\"method\":\"GET\",\"status\":200"),
        "{text}"
    );
    assert!(text.contains("\"user\":1"), "{text}");
    assert!(text.contains("\"code\":\"note_too_long\""));
    assert!(text.contains("\"route\":\"GET /_lingot/oidc/idp/callback\""), "{text}");
    for secret in [
        "note-confidentielle",
        "valeur-secrete",
        "987654321",
        "555444333",
        "valeur-de-parametre",
        "cookie-prive",
        "bob@example.com",
        "motdepasse",
        "lingot_session",
        "code-secret-oidc",
        "etat-secret-oidc",
        "client-secret-de-test",
    ] {
        assert!(!text.contains(secret), "{secret} in the journal");
    }
    // Consultable, filtré, dans le tableau de bord.
    let r = send(
        p,
        "GET",
        &format!("/_lingot/monitor/logs?id={first_id:016x}"),
        &[OP],
        "",
    )
    .await;
    assert_eq!(r.status, 200);
    assert!(r.body.contains("1 entry"), "{}", r.body);
    let r = send(p, "GET", "/_lingot/monitor/logs?status=4xx&level=warn", &[OP], "").await;
    assert!(
        r.body.contains("note_too_long") && !r.body.contains(">200<"),
        "{}",
        r.body
    );
    assert!(!r.body.to_ascii_lowercase().contains("<script"));
    let _ = std::fs::remove_dir_all(&s.dir);
}

/// Les séries, erreurs et requêtes lentes survivent à un redémarrage : le
/// fichier d'à côté est relu.
#[tokio::test(flavor = "multi_thread")]
async fn series_survive_a_restart() {
    let s = start("restart").await;
    let p = s.port;
    for _ in 0..5 {
        send(p, "GET", "/items/1", &[], "").await;
    }
    let file = s.dir.join(".monitor");
    lingot_web::monitor::run::load(&s.app, file.clone());
    {
        let mut series = s.app.monitor.series.lock().unwrap();
        let mut point = [0u64; lingot_web::monitor::series::G];
        point[0] = 4242;
        series.global[1].put(29_000_000, point);
    }
    s.app.monitor.record_error(
        "GET /items/{id}",
        500,
        "internal",
        "storage error: page 17 'ann@example.com'",
        1,
        99,
    );
    lingot_web::monitor::run::save(&s.app);
    assert!(std::fs::metadata(&file).unwrap().len() < 4_000_000);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }

    let again = start("restart-2").await;
    lingot_web::monitor::run::load(&again.app, file.clone());
    let kept = again.app.monitor.series.lock().unwrap().global[1]
        .get(29_000_000)
        .copied();
    assert_eq!(kept.unwrap()[0], 4242);
    let errors = again.app.monitor.errors();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].message, "storage error: page N …");
    assert_eq!(errors[0].request, 99);
    assert!(!again.app.monitor.slow().is_empty(), "the slow requests come back");
    // Un fichier abîmé ne bloque rien : la supervision repart vide.
    std::fs::write(&file, b"LINGOTMON1\ngarbage").unwrap();
    let third = start("restart-3").await;
    lingot_web::monitor::run::load(&third.app, file);
    assert!(third.app.monitor.errors().is_empty());
    for d in [&s.dir, &again.dir, &third.dir] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// Coût du chemin d'une requête, morceau par morceau, sur 8 fils qui
/// frappent la même route (le pire cas de contention). Mesure, pas un
/// contrôle : `cargo test --release -p lingot-web --test monitor -- --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn hot_path_cost_per_request() {
    use lingot_web::monitor::journal::{Entry, EntryKind, Level};
    let s = start("bench").await;
    let live = s.app.live();
    let slot = 7.min(live.routes.list.len() - 1);
    const N: u64 = 2_000_000;
    let run = |name: &str, f: &(dyn Fn(u64) + Sync)| {
        let t = std::time::Instant::now();
        std::thread::scope(|sc| {
            for _ in 0..8 {
                sc.spawn(|| {
                    for i in 0..N / 8 {
                        f(i);
                    }
                });
            }
        });
        println!(
            "{name:<28} {:>6.0} ns/request (8 threads)",
            t.elapsed().as_nanos() as f64 * 8.0 / N as f64
        );
    };
    let app = &s.app;
    run("request_id", &|_| {
        std::hint::black_box(app.monitor.journal.request_id());
    });
    run("record", &|i| {
        app.monitor.record(
            &live.routes,
            slot,
            200,
            10 + i % 7,
            0,
            None,
            None,
            i,
            1_800_000_000_000_000,
        )
    });
    run("now_micros", &|_| {
        std::hint::black_box(lingot_store::value::now_micros());
    });
    run("id header", &|i| {
        std::hint::black_box(hyper::header::HeaderValue::from_bytes(&journal::id_bytes(i)).unwrap());
    });
    run("journal entry + send", &|i| {
        if !app
            .monitor
            .journal
            .admit(Level::Info, lingot_store::value::now_micros())
        {
            return;
        }
        app.monitor.journal.send_admitted(Entry {
            at: lingot_store::value::now_micros(),
            level: Level::Info,
            kind: EntryKind::Request,
            id: i,
            route: live.routes.list[slot].name.clone(),
            method: "GET",
            status: 200,
            total_us: 10,
            exec_us: 0,
            ext_fuel: 0,
            user: None,
            code: String::new(),
            msg: String::new(),
        })
    });
    let headers = |extra: bool| {
        use hyper::header::{self, HeaderValue};
        let mut r = hyper::Response::new(());
        if extra {
            *r.headers_mut() = hyper::HeaderMap::with_capacity(12);
        }
        let h = r.headers_mut();
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        );
        h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'self'"),
        );
        h.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
        h.insert(
            header::SET_COOKIE,
            HeaderValue::from_str("lingot_anon=abc; Path=/").unwrap(),
        );
        if extra {
            h.insert(
                hyper::header::HeaderName::from_static("x-request-id"),
                HeaderValue::from_bytes(&journal::id_bytes(7)).unwrap(),
            );
        }
        std::hint::black_box(r);
    };
    run("6 headers", &|_| headers(false));
    run("6 headers + id, sized map", &|_| headers(true));
    println!(
        "journal: written {} sampled {} dropped {}",
        app.monitor.journal.written.load(std::sync::atomic::Ordering::Relaxed),
        app.monitor.journal.sampled_total(),
        app.monitor.journal.dropped.load(std::sync::atomic::Ordering::Relaxed)
    );
    let _ = std::fs::remove_dir_all(&s.dir);
}

/// Rapport n° 42, défauts 4, 5 et 9 : un `HEAD` ou un `GET` (robot
/// d'aperçu, préchargement) ne consomme pas le ticket ; l'échange se fait
/// par le formulaire `POST`, et pas sur `http://` hors de la boucle locale ;
/// le cookie ouvre aussi les mesures JSON sous son chemin.
#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_is_exchanged_only_by_the_form() {
    let s = start("ticket").await;
    let p = s.port;
    let unknown = send(p, "GET", "/_lingot/nothing-here", &[], "").await;
    let ticket = s.app.monitor_ticket();
    let link = format!("/_lingot/monitor?ticket={ticket}");
    for method in ["HEAD", "GET", "GET", "HEAD"] {
        let r = send(p, method, &link, &[], "").await;
        assert_eq!(r.status, 200, "{method}");
        assert!(r.set_cookie().is_none(), "{method} sets no cookie");
    }
    let page = send(p, "GET", &link, &[], "").await;
    assert!(page.body.contains("<form method=\"post\" action=\"/_lingot/monitor\">"));
    assert!(!page.body.to_ascii_lowercase().contains("<script"));
    assert!(
        page.header("content-security-policy")
            .unwrap()
            .contains("form-action 'self'")
    );
    assert_eq!(page.header("referrer-policy"), Some("no-referrer"));
    // Sur `http://` avec un autre hôte que la boucle locale : refusé, ticket
    // intact.
    let form = ("content-type", "application/x-www-form-urlencoded");
    let body = format!("ticket={ticket}");
    for (name, value) in [("host", "203.0.113.7:8080"), ("host", "shop.example.com")] {
        let r = send_host(p, "GET", &link, value, &[], "").await;
        assert_eq!(r.status, 400, "{name} {value}");
        assert!(r.body.contains("HTTPS needed"));
        let r = send_host(p, "POST", "/_lingot/monitor", value, &[form], &body).await;
        assert_eq!(r.status, 400);
        assert!(r.set_cookie().is_none());
    }
    // Changement délibéré (rapport n° 44, B4, 8 décembre 2026) : sans
    // `[server] proxies`, `X-Forwarded-Proto: https` n'est plus cru (le cas
    // d'un mandataire déclaré est dans `rapport_44.rs`) ; l'échange se fait
    // en boucle locale.
    let r = send_host(
        p,
        "POST",
        "/_lingot/monitor",
        "shop.example.com",
        &[form, ("x-forwarded-proto", "https")],
        &body,
    )
    .await;
    assert_eq!(r.status, 400, "{}", r.body);
    let r = send(p, "POST", "/_lingot/monitor", &[form], &body).await;
    assert_eq!(r.status, 303, "{}", r.body);
    let cookie = r.set_cookie().unwrap().split(';').next().unwrap().to_string();
    // Le ticket a servi : la page n'existe plus pour lui.
    let r = send(p, "GET", &link, &[], "").await;
    assert_eq!(r.seen().2, unknown.seen().2);
    let r = send(p, "POST", "/_lingot/monitor", &[form], "ticket=").await;
    assert_eq!(r.seen().2, unknown.seen().2);
    // Le cookie ouvre `/_lingot/monitor/json` (sous son chemin) ; l'ancien
    // `/_lingot/monitor.json` reste ouvert à l'en-tête de l'opérateur.
    let r = send(p, "GET", "/_lingot/monitor/json?series=0", &[("cookie", &cookie)], "").await;
    assert_eq!(r.status, 200);
    assert!(r.body.contains("\"journal_sampled_warn\":"), "{}", r.body);
    let r = send(p, "GET", "/_lingot/monitor.json?series=0", &[OP], "").await;
    assert_eq!(r.status, 200);
    // L'échange est inscrit dans la part réservée du journal.
    s.app.monitor.journal.flush();
    let f = journal::Filter {
        q: "ticket_redeemed".into(),
        ..journal::Filter::default()
    };
    assert_eq!(journal::query(&s.dir.join("journal"), &f).len(), 1);
    let _ = std::fs::remove_dir_all(&s.dir);
}

/// Comme `send`, avec un autre `Host`.
async fn send_host(port: u16, method: &str, path: &str, host: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: {host}\r\nconnection: close\r\n");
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

/// Rapport n° 42, défauts 1 et 12 : un `since` non ASCII ou démesuré ne
/// fait plus tomber le serveur ; il est ignoré comme toute valeur illisible
/// de la page, et la recherche se fait hors des fils du serveur.
#[tokio::test(flavor = "multi_thread")]
async fn odd_log_filters_are_ignored_not_fatal() {
    let s = start("since").await;
    let p = s.port;
    for q in [
        "since=1%C3%A9",
        "since=%C3%A9",
        "since=",
        "since=99999999999999999d",
        "since=9223372036854775807s",
        "status=%C3%A9%C3%A9",
        "id=%C3%A9",
        "limit=99999999999999999999999",
        "level=%FF",
    ] {
        let r = send(p, "GET", &format!("/_lingot/monitor/logs?{q}"), &[OP], "").await;
        assert_eq!(r.status, 200, "{q}");
    }
    let r = send(p, "GET", "/_lingot/health", &[], "").await;
    assert_eq!(r.status, 200, "the server is still up");
    // Des recherches simultanées : chacune répond.
    let all: Vec<_> = (0..8)
        .map(|_| tokio::spawn(send(p, "GET", "/_lingot/monitor/logs?q=x", &[OP], "")))
        .collect();
    for h in all {
        assert_eq!(h.await.unwrap().status, 200);
    }
    let _ = std::fs::remove_dir_all(&s.dir);
}

/// Rapport n° 42, défaut 10 : un fichier des séries illisible faute de
/// droits n'est pas écrasé à l'arrêt ; le journal le dit.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_monitor_file_is_kept() {
    use std::os::unix::fs::PermissionsExt;
    let s = start("perm").await;
    let file = s.dir.join(".monitor");
    std::fs::write(&file, b"thirty days of series").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&file).is_ok() {
        // Superutilisateur : les droits ne l'arrêtent pas, rien à vérifier.
        let _ = std::fs::remove_dir_all(&s.dir);
        return;
    }
    lingot_web::monitor::run::load(&s.app, file.clone());
    lingot_web::monitor::run::save(&s.app);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"thirty days of series");
    s.app.monitor.journal.flush();
    let f = journal::Filter {
        q: "monitor_file_unreadable".into(),
        ..journal::Filter::default()
    };
    assert_eq!(journal::query(&s.dir.join("journal"), &f).len(), 1);
    let _ = std::fs::remove_dir_all(&s.dir);
}

/// Rapport n° 42, défaut 14 : `lingot serve` ne démarre pas sans le secret
/// du webhook des alertes, et le message le nomme.
#[test]
fn serve_refuses_to_start_without_the_alert_secret() {
    let dir = std::env::temp_dir().join(format!("lingot-web-monitor-{}-alert-secret", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    let toml = TOML.replace("data/shop.redb", &dir.join("db.redb").display().to_string())
        + "[monitor.alerts]\nwebhook = \"https://hooks.example.com/x\"\nsecret = \"ALERT_HOOK_NO_ONE_SETS_42\"\np95_ms = 500\n";
    std::fs::write(dir.join("lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let err = lingot_web::prepare(&dir, lingot_web::Mode::Serve)
        .err()
        .expect("serve started without the alert secret");
    assert!(err.contains("LINGOT_SECRET_ALERT_HOOK_NO_ONE_SETS_42"), "{err}");
    assert!(err.contains("monitor alerts"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

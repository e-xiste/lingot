//! Rapport n° 44 (8 décembre 2026, contre-essai des rapports n° 42 et 43,
//! binaire e90e70a), de bout en bout : échange du ticket (`X-Forwarded-Proto`
//! sans mandataire déclaré, origine, corps, adresse notée : B4, B5),
//! messages dans `<textarea>` et `<option>` sans marques qui s'accumulent,
//! isolement bidi robuste (B6), flux du direct comptés et journalisés
//! (B10).

use lingot_store::Store;
use lingot_web::app::App;
use lingot_web::monitor::journal::{self, Console};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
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
    fn set_cookie(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| {
            l.strip_prefix("set-cookie: ")
                .filter(|v| v.starts_with(&format!("{name}=")))
        })
    }
    fn hidden(&self, name: &str) -> String {
        let key = format!("name=\"{name}\" value=\"");
        let at = self
            .body
            .find(&key)
            .unwrap_or_else(|| panic!("no field {name}: {}", self.body))
            + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
    /// Le contenu de l'élément d'identifiant `id`, jusqu'à la balise suivante.
    fn text_of(&self, id: &str) -> String {
        let at = self
            .body
            .find(&format!("id=\"{id}\""))
            .unwrap_or_else(|| panic!("no #{id}: {}", self.body));
        let rest = &self.body[at..];
        rest[rest.find('>').unwrap() + 1..]
            .split('<')
            .next()
            .unwrap()
            .to_string()
    }
}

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

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    send_host(port, method, path, &format!("localhost:{port}"), headers, body).await
}

const SECRET: &str = "jeton-operateur-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);

const TOML: &str = "name = \"notes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/n.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n[i18n]\nlanguages = \"fr en\"\n";

const SOURCE: &str = "
table notes (id id primary key, title text not null);
view all_notes() as
  select n.id, n.title from notes n order by n.id limit 50 scan (notes);
policy all_notes: public;
action add_note(title text) as
begin
  insert into notes (title) values (:title);
end;
policy add_note: public;
page \"/login\" () render \"login.html\";
page \"/\" () load notes = all_notes() render \"home.html\";
";

const TEMPLATES: [(&str, &str); 2] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>{{t 'login.go'}}</button></form>",
    ),
    (
        "home.html",
        "<ul lingot-live>{{#each notes.rows as n}}<li id=\"n{{n.id}}\">{{t 'note.shown' title=n.title}}</li><select><option id=\"o{{n.id}}\">{{t 'note.edit' title=n.title}}</option></select><form lingot-action=\"add_note\"><textarea id=\"t{{n.id}}\" name=\"title\">{{t 'note.edit' title=n.title}}</textarea><button>{{t 'note.save'}}</button></form>{{/each}}</ul><form lingot-action=\"add_note\"><input name=\"title\"><button>{{t 'note.save'}}</button></form>",
    ),
];

const FR: &str = "login.go = \"Se connecter\"\nnote.shown = \"Note « {title} »\"\nnote.edit = \"{title}\"\nnote.save = \"Enregistrer\"\n";
const EN: &str =
    "login.go = \"Sign in\"\nnote.shown = \"Note \\\"{title}\\\"\"\nnote.edit = \"{title}\"\nnote.save = \"Save\"\n";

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

/// `proxies` : ajoute `[server] proxies = 1` (un mandataire déclaré).
async fn start(name: &str, proxies: bool) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-r44-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("messages")).unwrap();
    let toml = if proxies {
        TOML.replace("port = 8080\n", "port = 8080\nproxies = 1\n")
    } else {
        TOML.to_string()
    };
    std::fs::write(dir.join("lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    std::fs::write(dir.join("messages/fr.toml"), FR).unwrap();
    std::fs::write(dir.join("messages/en.toml"), EN).unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, false, Some(SECRET.to_string())).unwrap();
    app.monitor
        .journal
        .start(Some(dir.join("journal")), Console::Off)
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served { port, app, dir, server }
}

fn form_value(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

async fn add_note(port: u16, title: &str) {
    let shown = send(port, "GET", "/", &[], "").await;
    let anon = shown
        .set_cookie("lingot_anon")
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let body = format!("_csrf={}&_back=%2F&title={}", shown.hidden("_csrf"), form_value(title));
    let r = send(
        port,
        "POST",
        "/_action/add_note",
        &[("content-type", "application/x-www-form-urlencoded"), ("cookie", &anon)],
        &body,
    )
    .await;
    assert_eq!(r.status, 303, "{}", r.head);
    assert!(r.header("x-lingot-error").is_none(), "{}", r.head);
}

/// L'entité HTML d'un caractère telle que `esc_text` l'écrit, ou le
/// caractère lui-même.
fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// B6 : dans le contenu d'un élément, un PDI de la donnée ne ferme plus
/// l'isolement de Lingot ; dans `<textarea>` et `<option>`, aucune marque :
/// un aller-retour par le formulaire rend la donnée telle quelle.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn field_contents_round_trip_without_marks_and_isolation_holds() {
    let s = start("bidi", false).await;
    add_note(s.port, "\u{2069}\u{202e}gnp.exe").await;
    add_note(s.port, "abc").await;
    let r = send(s.port, "GET", "/", &[("accept-language", "en")], "").await;
    assert_eq!(r.text_of("n1"), "Note \"\u{2068}\u{202e}gnp.exe\u{2069}\"");
    assert_eq!(r.text_of("n2"), "Note \"\u{2068}abc\u{2069}\"");
    for id in ["t2", "o2"] {
        assert_eq!(r.text_of(id), "abc", "{id}");
    }
    // Trois allers-retours : ce que la zone de texte montre est renvoyé.
    let mut last = "abc".to_string();
    for round in 3..6 {
        add_note(s.port, &unescape(&last)).await;
        let r = send(s.port, "GET", "/", &[], "").await;
        last = r.text_of(&format!("t{round}"));
        assert_eq!(last, "abc", "round {round}");
        assert_eq!(r.text_of(&format!("o{round}")), "abc", "round {round}");
    }
    // La donnée elle-même n'a reçu aucune marque.
    assert!(!r.body.contains("\u{2068}abc\u{2069}\u{2069}"));
}

/// B4 : sans mandataire déclaré, `X-Forwarded-Proto: https` n'ouvre pas
/// l'échange ; derrière un mandataire déclaré, si.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn forwarded_proto_counts_only_behind_a_declared_proxy() {
    let form = ("content-type", "application/x-www-form-urlencoded");
    let tls = ("x-forwarded-proto", "https");
    let s = start("noproxy", false).await;
    let ticket = s.app.monitor_ticket();
    let link = format!("/_lingot/monitor?ticket={ticket}");
    let r = send_host(s.port, "GET", &link, "203.0.113.5:8096", &[tls], "").await;
    assert_eq!(r.status, 400, "GET: {}", r.body);
    let r = send_host(
        s.port,
        "POST",
        "/_lingot/monitor",
        "203.0.113.5:8096",
        &[form, tls],
        &format!("ticket={ticket}"),
    )
    .await;
    assert_eq!(r.status, 400, "POST: {}", r.body);
    assert!(r.set_cookie("lingot_monitor").is_none());
    // Le ticket reste valable : en boucle locale, il sert.
    let r = send(s.port, "POST", "/_lingot/monitor", &[form], &format!("ticket={ticket}")).await;
    assert_eq!(r.status, 303, "{}", r.body);
    drop(s);

    let s = start("proxy", true).await;
    let ticket = s.app.monitor_ticket();
    let r = send_host(
        s.port,
        "POST",
        "/_lingot/monitor",
        "shop.example.com",
        &[form, tls, ("x-forwarded-for", "198.51.100.7")],
        &format!("ticket={ticket}"),
    )
    .await;
    assert_eq!(r.status, 303, "{}", r.body);
    assert!(r.set_cookie("lingot_monitor").is_some());
}

/// B5 : l'échange ne vient que de la page du ticket (même origine, corps
/// de formulaire) ; refusé comme une route inconnue, le ticket intact.
/// L'événement note l'adresse cliente et l'agent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_exchange_refuses_other_sites_and_notes_who_made_it() {
    let s = start("origin", false).await;
    let p = s.port;
    let unknown = send(p, "POST", "/_lingot/nothing-here", &[], "").await;
    let ticket = s.app.monitor_ticket();
    let body = format!("ticket={ticket}");
    let form = ("content-type", "application/x-www-form-urlencoded");
    for headers in [
        vec![form, ("origin", "https://evil.example")],
        vec![form, ("origin", "null")],
        vec![form, ("origin", "null"), ("sec-fetch-site", "cross-site")],
        vec![form, ("sec-fetch-site", "cross-site")],
        vec![form, ("referer", "https://evil.example/")],
        vec![("content-type", "text/plain")],
        vec![],
    ] {
        let r = send(p, "POST", "/_lingot/monitor", &headers, &body).await;
        assert_eq!(r.status, 404, "{headers:?}");
        assert_eq!(r.body, unknown.body, "{headers:?}");
    }
    // La page du ticket elle-même : `Origin: null` (elle est en
    // `no-referrer`) et `Sec-Fetch-Site: same-origin`.
    let r = send(
        p,
        "POST",
        "/_lingot/monitor",
        &[
            form,
            ("origin", "null"),
            ("sec-fetch-site", "same-origin"),
            ("user-agent", "Mozilla/5.0 \u{202e}\"x\""),
        ],
        &body,
    )
    .await;
    assert_eq!(r.status, 303, "{}", r.body);
    s.app.monitor.journal.flush();
    let f = journal::Filter {
        q: "ticket_redeemed".into(),
        ..journal::Filter::default()
    };
    let found = journal::query(&s.dir.join("journal"), &f);
    assert_eq!(found.len(), 1);
    let msg = &found[0].msg;
    assert!(msg.contains("client 127.0.0.1"), "{msg}");
    assert!(msg.contains("agent \"Mozilla/5.0 x\""), "{msg}");
}

/// Un flux du direct ouvert pour `/`.
async fn open_stream(port: u16) -> (tokio::net::TcpStream, String) {
    let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    tcp.write_all(format!("GET /_lingot/live?page=%2F HTTP/1.1\r\nhost: localhost:{port}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut seen = String::new();
    let began = Instant::now();
    let mut buf = [0u8; 1024];
    while !(seen.contains("retry: 2000") || seen.contains("\r\n\r\nbusy")) {
        assert!(began.elapsed() < Duration::from_secs(5), "no answer: {seen:?}");
        if let Ok(Ok(n)) = tokio::time::timeout(Duration::from_millis(50), tcp.read(&mut buf)).await {
            seen.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
    }
    (tcp, seen)
}

/// B10 : les flux ouverts et refusés comptent dans les mesures (route fixe
/// `GET /_lingot/live`) et au journal, refus compris (un avertissement).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_streams_and_their_refusals_are_counted_and_logged() {
    let s = start("live", false).await;
    let max = lingot_web::live::MAX_STREAMS_PER_CLIENT as usize;
    let mut open = Vec::new();
    for _ in 0..max {
        let (tcp, seen) = open_stream(s.port).await;
        assert!(seen.contains("retry: 2000"), "{seen}");
        assert!(seen.to_lowercase().contains("x-request-id: "), "{seen}");
        open.push(tcp);
    }
    let (_, refused) = open_stream(s.port).await;
    assert!(refused.starts_with("HTTP/1.1 503"), "{refused}");
    let script = send(s.port, "GET", "/_lingot/live.js", &[], "").await;
    assert_eq!(script.status, 200);
    let r = send(s.port, "GET", "/_lingot/monitor.json?series=0", &[OP], "").await;
    assert_eq!(r.status, 200);
    let at = r
        .body
        .find("{\"route\":\"GET /_lingot/live\"")
        .unwrap_or_else(|| panic!("no live route: {}", r.body));
    let route = &r.body[at..at + r.body[at..].find("}}").unwrap()];
    assert!(route.contains(&format!("\"requests\":{}", max + 2)), "{route}");
    assert!(route.contains("\"busy\":1"), "{route}");
    s.app.monitor.journal.flush();
    let f = journal::Filter {
        route: "GET /_lingot/live".into(),
        ..journal::Filter::default()
    };
    let found = journal::query(&s.dir.join("journal"), &f);
    assert!(
        found
            .iter()
            .any(|e| e.status == 503 && e.code == "busy" && e.level == "warn"),
        "{} lines",
        found.len()
    );
    drop(open);
}

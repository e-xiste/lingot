//! Rapport n° 35, M2 : l'usage unique du cookie `lingot_flash` ne dépend
//! plus d'une table globale qu'un client anonyme sature. Pendant qu'un
//! visiteur anonyme envoie des formulaires ratés et lit chaque message (un
//! seul cookie anonyme, puis un cookie neuf par message), une utilisatrice
//! connectée voit son erreur de formulaire et son jeton d'API, une fois, et
//! le même cookie rejoué n'affiche plus rien.
//!
//! Nombre de formulaires du flot : `LINGOT_FLASH_FLOOD` (défaut 1 000 ; la
//! borne de la table elle-même est éprouvée à 300 000 par le test unitaire
//! de `flash.rs`).

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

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
        let at = self
            .body
            .find(&key)
            .unwrap_or_else(|| panic!("no field {name}: {}", self.body))
            + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
    fn text_of(&self, id: &str) -> Option<String> {
        let at = self.body.find(&format!(" id=\"{id}\">"))?;
        let rest = &self.body[at..];
        Some(rest[rest.find('>')? + 1..].split('<').next()?.to_string())
    }
}

/// Une connexion persistante, comme un navigateur (ou un client d'attaque).
struct Conn {
    s: BufReader<TcpStream>,
    port: u16,
}

impl Conn {
    async fn open(port: u16) -> Conn {
        Conn {
            s: BufReader::new({
                let s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
                s.set_nodelay(true).unwrap();
                s
            }),
            port,
        }
    }

    async fn send(&mut self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
        let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{}\r\n", self.port);
        req.push_str(&format!("content-length: {}\r\n", body.len()));
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        req.push_str("\r\n");
        req.push_str(body);
        self.s.get_mut().write_all(req.as_bytes()).await.unwrap();
        let mut lines = Vec::new();
        loop {
            let mut line = String::new();
            self.s.read_line(&mut line).await.unwrap();
            let line = line.trim_end().to_string();
            if line.is_empty() {
                break;
            }
            lines.push(match line.split_once(": ") {
                Some((k, v)) => format!("{}: {v}", k.to_lowercase()),
                None => line,
            });
        }
        let head = lines.join("\n");
        let header = |n: &str| {
            lines
                .iter()
                .find_map(|l| l.strip_prefix(n)?.strip_prefix(": ").map(str::to_string))
        };
        let mut raw = Vec::new();
        if let Some(n) = header("content-length") {
            raw.resize(n.parse().unwrap(), 0);
            self.s.read_exact(&mut raw).await.unwrap();
        } else if header("transfer-encoding").is_some_and(|v| v.contains("chunked")) {
            loop {
                let mut size = String::new();
                self.s.read_line(&mut size).await.unwrap();
                let n = usize::from_str_radix(size.trim(), 16).unwrap();
                let mut chunk = vec![0; n + 2];
                self.s.read_exact(&mut chunk).await.unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&chunk[..n]);
            }
        }
        Resp {
            status: lines[0][9..12].parse().unwrap(),
            head,
            body: String::from_utf8_lossy(&raw).into_owned(),
        }
    }
}

const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

const TOML: &str = "name = \"flood\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/f.redb\"\n";

const SOURCE: &str = "
table pins (id id primary key, label text not null);

action set_pin(label text) as
begin
  check length(:label) between 1 and 3 else 'label_length';
  insert into pins (label) values (:label);
end;
policy set_pin: public;

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () render \"pin.html\";
page \"/settings\" () render \"settings.html\";
";

const TEMPLATES: [(&str, &str); 4] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\" lingot-then=\"/settings\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/settings\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>ok</button></form>",
    ),
    (
        "pin.html",
        "{{#if request.error}}<p id=\"error\">{{request.error}}</p>{{/if}}<form lingot-action=\"set_pin\"><input name=\"label\"><button>set</button></form>",
    ),
    (
        "settings.html",
        "{{#if request.result.token}}<code id=\"t\">{{request.result.token}}</code>{{/if}}{{#if request.error}}<p id=\"error\">{{request.error}}</p>{{/if}}<form lingot-action=\"auth_create_token\" lingot-then=\"/settings\"><input name=\"label\"><button>ok</button></form><form lingot-action=\"set_pin\"><input name=\"label\"><button>set</button></form>",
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

async fn start(name: &str) -> (Served, Arc<App>) {
    let dir = std::env::temp_dir().join(format!("lingot-web-flash-flood-{}-{name}", std::process::id()));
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
    (Served { port, dir, server }, app)
}

/// Envoie un formulaire de `page` vers `action` avec le cookie `cookie`
/// (session ou cookie anonyme) et le jeton CSRF `csrf` ; rend le cookie du
/// message.
async fn post(c: &mut Conn, cookie: &str, csrf: &str, page: &str, action: &str, fields: &str) -> String {
    let back = page.replace('/', "%2F");
    let body = format!("_csrf={csrf}&_back={back}&{fields}");
    let r = c
        .send(
            "POST",
            &format!("/_action/{action}"),
            &[FORM, ("cookie", cookie)],
            &body,
        )
        .await;
    assert_eq!(r.status, 303, "{}", r.head);
    r.cookie("lingot_flash").expect("a message")
}

/// Le visiteur anonyme : `n` formulaires ratés, chacun lu. Un sur deux avec
/// le même cookie anonyme, l'autre avec un cookie neuf.
async fn flood(port: u16, n: usize) -> usize {
    let mut c = Conn::open(port).await;
    let page = c.send("GET", "/", &[], "").await;
    let anon = format!("lingot_anon={}", page.cookie("lingot_anon").unwrap());
    let csrf = page.hidden("_csrf");
    let mut shown = 0;
    for i in 0..n {
        let (cookie, csrf) = if i % 2 == 0 {
            (anon.clone(), csrf.clone())
        } else {
            let fresh = c.send("GET", "/", &[], "").await;
            (
                format!("lingot_anon={}", fresh.cookie("lingot_anon").unwrap()),
                fresh.hidden("_csrf"),
            )
        };
        let flash = post(&mut c, &cookie, &csrf, "/", "set_pin", "label=toolong").await;
        let read = c
            .send(
                "GET",
                "/",
                &[("cookie", &format!("{cookie}; lingot_flash={flash}"))],
                "",
            )
            .await;
        shown += usize::from(read.text_of("error").is_some());
    }
    shown
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_anonymous_flood_hides_no_message_and_no_api_token() {
    let n: usize = std::env::var("LINGOT_FLASH_FLOOD")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1_000);
    let (s, _app) = start("flood").await;
    let port = s.port;

    // Ana s'inscrit par le formulaire, avant le flot.
    let mut ana = Conn::open(port).await;
    let page = ana.send("GET", "/signup", &[], "").await;
    let anon = format!("lingot_anon={}", page.cookie("lingot_anon").unwrap());
    let body = format!(
        "_csrf={}&_back=%2Fsignup&email=ana%40example.org&password=motdepasse",
        page.hidden("_csrf")
    );
    let r = ana
        .send("POST", "/_action/auth_signup", &[FORM, ("cookie", &anon)], &body)
        .await;
    assert_eq!(r.status, 303, "{}", r.head);
    let session = format!("lingot_session={}", r.cookie("lingot_session").unwrap());

    let attack = tokio::spawn(flood(port, n));
    let mut rounds = 0;
    loop {
        rounds += 1;
        let settings = ana.send("GET", "/settings", &[("cookie", &session)], "").await;
        assert_eq!(settings.status, 200, "{}", settings.head);
        let csrf = settings.hidden("_csrf");
        // Son erreur de formulaire : affichée une fois.
        let flash = post(&mut ana, &session, &csrf, "/settings", "set_pin", "label=toolong").await;
        let with = format!("{session}; lingot_flash={flash}");
        let first = ana.send("GET", "/settings", &[("cookie", &with)], "").await;
        assert_eq!(
            first.text_of("error").as_deref(),
            Some("label_length"),
            "round {rounds}"
        );
        let again = ana.send("GET", "/settings", &[("cookie", &with)], "").await;
        assert_eq!(again.text_of("error"), None, "round {rounds}: replay shown");
        // Son jeton d'API : montré une fois.
        let flash = post(
            &mut ana,
            &session,
            &csrf,
            "/settings",
            "auth_create_token",
            &format!("label=r{rounds}"),
        )
        .await;
        let with = format!("{session}; lingot_flash={flash}");
        let first = ana.send("GET", "/settings", &[("cookie", &with)], "").await;
        let token = first.text_of("t").unwrap_or_else(|| panic!("round {rounds}: no token"));
        assert!(token.starts_with("lgt_"), "{token}");
        let again = ana.send("GET", "/settings", &[("cookie", &with)], "").await;
        assert_eq!(again.text_of("t"), None, "round {rounds}: token shown twice");
        if attack.is_finished() && rounds >= 3 {
            break;
        }
    }
    // Le flot lui-même : chaque message anonyme s'est affiché.
    assert_eq!(attack.await.unwrap(), n);
}

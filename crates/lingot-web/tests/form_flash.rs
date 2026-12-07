//! Le cookie du message après le rapport n° 34 : usage unique (un cookie
//! rejoué n'affiche rien), aucun champ `type="password"` mis dans le cookie
//! ni réécrit quel que soit son nom, borne comptée en octets du texte (un
//! texte accentué n'est pas pénalisé), fichier `static/` absent en 404 nue.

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
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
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
    fn value_of(&self, name: &str) -> Option<String> {
        let key = format!("name=\"{name}\" value=\"");
        let at = self.body.find(&key)? + key.len();
        Some(self.body[at..].split('"').next()?.to_string())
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

const TOML: &str = "name = \"pins\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/p.redb\"\n";

const SOURCE: &str = "
table pins (id id primary key, label text not null, code text not null);

-- `code` ne s'appelle pas `password` et ne va à aucun `auth_*` : seul le
-- `type=\"password\"` de son champ dit qu'il est secret.
action set_pin(label text, code text) as
begin
  check length(:label) between 1 and 3 else 'label_length';
  insert into pins (label, code) values (:label, :code);
end;
policy set_pin: public;

page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () render \"pin.html\" layout \"base.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "base.html",
        "<!doctype html><html><head><title>Pins</title></head><body><header id=\"nav\">pins</header><main>{{> content}}</main></body></html>",
    ),
    (
        "login.html",
        "<form lingot-action=\"auth_login\" lingot-then=\"/\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>in</button></form>",
    ),
    (
        "pin.html",
        "{{#if request.error}}<p id=\"error\">{{request.error}}</p>{{/if}}<form lingot-action=\"set_pin\"><input name=\"label\" value=\"{{request.input.label}}\"><input type=\"password\" name=\"code\"><button>set</button></form>",
    ),
];

struct Served {
    port: u16,
    _app: Arc<App>,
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
    start_with(name, TEMPLATES[2].1).await
}

/// Comme `start`, avec un autre gabarit pour `/`.
async fn start_with(name: &str, pin: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-form-flash-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        let html = if file == "pin.html" { pin } else { html };
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served {
        port,
        _app: app,
        dir,
        server,
    }
}

/// Encodage d'un champ de formulaire.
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

/// Envoie le formulaire de `/` ; rend la réponse et le cookie anonyme.
async fn post(port: u16, fields: &str) -> (Resp, String) {
    let shown = send(port, "GET", "/", &[], "").await;
    assert_eq!(shown.status, 200, "{}", shown.head);
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").expect("anonymous cookie"));
    let body = format!("_csrf={}&_back=%2F&{fields}", shown.hidden("_csrf"));
    let r = send(
        port,
        "POST",
        "/_action/set_pin",
        &[("content-type", "application/x-www-form-urlencoded"), ("cookie", &anon)],
        &body,
    )
    .await;
    assert_eq!(r.status, 303, "{}", r.head);
    (r, anon)
}

/// Le contenu du cookie du message, décodé.
fn payload(r: &Resp) -> String {
    let v = r.cookie("lingot_flash").expect("a message");
    let b64 = v.split('.').next().unwrap();
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = Vec::new();
    for c in b64.bytes() {
        let d = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => continue,
        };
        bits = (bits << 6) | d as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn read(port: u16, anon: &str, flash: &str) -> Resp {
    send(
        port,
        "GET",
        "/",
        &[("cookie", &format!("{anon}; lingot_flash={flash}"))],
        "",
    )
    .await
}

#[tokio::test]
async fn a_message_is_shown_once_and_a_replayed_cookie_shows_nothing() {
    let s = start("replay").await;
    let (r, anon) = post(s.port, "label=toolong&code=0000").await;
    let flash = r.cookie("lingot_flash").unwrap();
    let first = read(s.port, &anon, &flash).await;
    assert_eq!(
        first.text_of("error").as_deref(),
        Some("label_length"),
        "{}",
        first.body
    );
    assert_eq!(first.value_of("label").as_deref(), Some("toolong"));
    // Le même cookie, renvoyé : rien.
    for _ in 0..2 {
        let again = read(s.port, &anon, &flash).await;
        assert_eq!(again.status, 200);
        assert_eq!(again.text_of("error"), None, "{}", again.body);
        assert_eq!(again.value_of("label").as_deref(), Some(""));
    }
    // L'instant d'émission et l'aléa sont dans la charge signée.
    let p = payload(&r);
    assert!(p.starts_with("1:t10:"), "{p}");
    assert!(p.contains("1:n16:"), "{p}");
    // Une charge changée (instant reculé) ne passe pas la signature.
    let (r2, anon2) = post(s.port, "label=toolong&code=0000").await;
    let flash2 = r2.cookie("lingot_flash").unwrap();
    let (b64, mac) = flash2.split_once('.').unwrap();
    let forged = format!("{}A.{mac}", &b64[..b64.len() - 1]);
    let page = read(s.port, &anon2, &forged).await;
    assert_eq!(page.text_of("error"), None);
}

#[tokio::test]
async fn a_password_field_of_any_name_never_enters_the_cookie() {
    let s = start("pin").await;
    let (r, anon) = post(s.port, "label=toolong&code=SecretCode-42").await;
    let p = payload(&r);
    assert!(p.contains("label_length"), "{p}");
    assert!(!p.contains("SecretCode"), "le code est dans le cookie : {p}");
    let page = read(s.port, &anon, &r.cookie("lingot_flash").unwrap()).await;
    assert!(!page.body.contains("SecretCode"));
    assert_eq!(page.value_of("label").as_deref(), Some("toolong"));
}

/// Rapport n° 35, B3 : `type="&#112;assword"` est un champ masqué pour le
/// navigateur ; Lingot le lit de même, et sa valeur n'entre pas dans le cookie.
#[tokio::test]
async fn an_encoded_password_type_is_still_a_password() {
    let pin = TEMPLATES[2].1.replace("type=\"password\"", "type=\"&#112;assword\"");
    assert!(pin.contains("&#112;assword"));
    let s = start_with("encoded", &pin).await;
    let (r, anon) = post(s.port, "label=toolong&code=CODE-SECRET-1234").await;
    let p = payload(&r);
    assert!(p.contains("label_length"), "{p}");
    assert!(!p.contains("CODE-SECRET"), "le code est dans le cookie : {p}");
    let page = read(s.port, &anon, &r.cookie("lingot_flash").unwrap()).await;
    assert!(!page.body.contains("CODE-SECRET"), "{}", page.body);
}

#[tokio::test]
async fn accented_text_is_counted_in_bytes_not_escapes() {
    let s = start("utf8").await;
    // 466 lettres accentuées (932 octets) : réécrites. Avant le rapport
    // n° 34, l'encodage en pourcent les triplait et elles ne tenaient plus.
    for n in [466, 1300] {
        let label = "é".repeat(n);
        let (r, anon) = post(s.port, &format!("label={}&code=1", form_value(&label))).await;
        assert!(r.cookie("lingot_flash").unwrap().len() < 4000);
        let page = read(s.port, &anon, &r.cookie("lingot_flash").unwrap()).await;
        assert_eq!(page.text_of("error").as_deref(), Some("label_length"));
        assert_eq!(page.value_of("label").as_deref(), Some(label.as_str()), "{n}");
    }
    // Au-delà de la borne : non réécrite, jamais coupée.
    let label = "é".repeat(1500);
    let (r, anon) = post(s.port, &format!("label={}&code=1", form_value(&label))).await;
    let page = read(s.port, &anon, &r.cookie("lingot_flash").unwrap()).await;
    assert_eq!(page.text_of("error").as_deref(), Some("label_length"));
    assert_eq!(page.value_of("label").as_deref(), Some(""));
}

#[tokio::test]
async fn a_missing_static_file_is_a_bare_404() {
    let s = start("static").await;
    let r = send(s.port, "GET", "/static/nope.css", &[], "").await;
    assert_eq!(r.status, 404);
    assert_eq!(r.header("x-lingot-error"), Some("no_route"));
    assert!(!r.body.contains("<header"), "{}", r.body);
    // Une route inconnue ailleurs reste dans la mise en page.
    let r = send(s.port, "GET", "/nope", &[], "").await;
    assert_eq!(r.status, 404);
    assert!(r.body.contains("<header"), "{}", r.body);
}

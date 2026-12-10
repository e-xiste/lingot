//! Rapport n° 45 (8 décembre 2026), de bout en bout : le budget des envois
//! se compte par compte (D1), et la borne dure d'une requête tient même
//! quand le formulaire admet davantage (D8).

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    head: String,
    body: Vec<u8>,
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
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
    fn hidden(&self, name: &str) -> String {
        let text = self.text();
        let key = format!("name=\"{name}\" value=\"");
        let at = text.find(&key).unwrap_or_else(|| panic!("no field {name}")) + key.len();
        text[at..].split('"').next().unwrap().to_string()
    }
    fn error(&self) -> Option<&str> {
        self.header("x-lingot-error").map(|e| e.split(';').next().unwrap())
    }
}

fn parse(raw: &[u8]) -> Resp {
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..at]).to_string();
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
        body: raw.get(at + 4..).unwrap_or(&[]).to_vec(),
    }
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    if !body.is_empty() {
        req.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    let mut bytes = req.into_bytes();
    bytes.extend_from_slice(body);
    // Le serveur peut répondre (413) avant d'avoir tout lu : l'écriture peut
    // alors échouer, la réponse reste lisible.
    let _ = s.write_all(&bytes).await;
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw).await;
    parse(&raw)
}

async fn get(port: u16, path: &str, cookie: &str) -> Resp {
    send(port, "GET", path, &[("cookie", cookie)], b"").await
}

const BOUNDARY: &str = "----LingotUploadsBoundary9d1e";
const MULTIPART: (&str, &str) = (
    "content-type",
    "multipart/form-data; boundary=----LingotUploadsBoundary9d1e",
);
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

type Part<'a> = (&'a str, Option<&'a str>, &'a [u8]);

fn part_head(name: &str, filename: Option<&str>) -> Vec<u8> {
    let mut out = format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"").into_bytes();
    if let Some(f) = filename {
        out.extend_from_slice(format!("; filename=\"{f}\"\r\nContent-Type: image/jpeg").as_bytes());
    }
    out.extend_from_slice(b"\r\n\r\n");
    out
}

fn multipart(parts: &[Part]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, filename, data) in parts {
        out.extend_from_slice(&part_head(name, *filename));
        out.extend_from_slice(data);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    out
}

/// Borne du formulaire `publish` : un fichier de 2 Mio et 64 Kio de champs.
const FORM_BOUND: usize = (2 << 20) + 65_536;
const TOML: &str = "name = \"fil\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/f.redb\"\n[uploads]\nmax_request_bytes = 4194304\n";

/// `publish` : un fichier. `album` : trois fichiers de 2 Mio, plus que la
/// borne dure de 4 Mio (aucune image à réduire : `lingot check` l'admet).
const SOURCE: &str = "
table posts (
  id id primary key,
  author id not null default session.user_id references auth_user(id) on delete cascade,
  body text not null,
  photo file,
  b file,
  c file
);

action publish(body text, photo file = null) as
begin
  insert into posts (body, photo) values (:body, :photo);
end;
policy publish: authenticated;

action album(body text, photo file = null, b file = null, c file = null) as
begin
  insert into posts (body, photo, b, c) values (:body, :photo, :b, :c);
end;
policy album: authenticated;

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () authenticated render \"home.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "home.html",
        "<form lingot-action=\"publish\"><textarea name=\"body\"></textarea><input type=\"file\" name=\"photo\"><button>ok</button></form>
<form lingot-action=\"album\"><textarea name=\"body\"></textarea><input type=\"file\" name=\"photo\"><input type=\"file\" name=\"b\"><input type=\"file\" name=\"c\"><button>ok</button></form>",
    ),
];

struct Served {
    port: u16,
    dir: PathBuf,
    store: Arc<Store>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-r45-{}-{name}", std::process::id()));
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
    let app = App::with_operator(store.clone(), program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served {
        port,
        dir,
        store,
        server,
    }
}

/// Fichiers rangés. Comptés par le magasin d'objets depuis le 10 décembre
/// 2026 (changement délibéré : les contenus ne sont plus dans l'arbre
/// `files`, seules leurs références sont dans la base).
fn blobs(store: &Store) -> usize {
    let r = store.read().unwrap();
    let u = lingot_store::objects::usage(&r).unwrap();
    (u.refs + u.legacy) as usize
}

/// Une session de `email` : inscription (`auth_signup`) ou connexion.
async fn session(port: u16, action: &str, email: &str) -> String {
    let page = if action == "auth_signup" { "/signup" } else { "/login" };
    let shown = send(port, "GET", page, &[], b"").await;
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").unwrap());
    let body = format!(
        "_csrf={}&_back=%2F&email={}&password=motdepasse",
        shown.hidden("_csrf"),
        email.replace('@', "%40")
    );
    let done = send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[FORM, ("cookie", &anon)],
        body.as_bytes(),
    )
    .await;
    assert_eq!(done.status, 303, "{}", done.head);
    format!("lingot_session={}", done.cookie("lingot_session").expect("session"))
}

async fn csrf(port: u16, cookie: &str) -> String {
    let home = get(port, "/", cookie).await;
    assert_eq!(home.status, 200, "{}", home.head);
    home.hidden("_csrf")
}

fn jpeg(n: usize) -> Vec<u8> {
    let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0];
    v.extend((0..n.saturating_sub(4)).map(|i| (i % 251) as u8));
    v
}

/// Un envoi lent : en-tête annonçant un formulaire entier, le début du
/// corps (jeton juste, début de la photo), puis plus rien. Rend la
/// connexion, et la réponse si elle arrive sous 300 ms.
async fn slow_upload(port: u16, cookie: &str, token: &str) -> (tokio::net::TcpStream, Option<Resp>) {
    let mut c = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = format!(
        "POST /_action/publish HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncookie: {cookie}\r\ncontent-type: multipart/form-data; boundary={BOUNDARY}\r\ncontent-length: {FORM_BOUND}\r\n\r\n"
    );
    let mut start = multipart(&[
        ("_csrf", None, token.as_bytes()),
        ("_back", None, b"/"),
        ("body", None, b"lent"),
    ]);
    start.truncate(start.len() - format!("--{BOUNDARY}--\r\n").len());
    start.extend_from_slice(&part_head("photo", Some("slow.jpg")));
    start.extend_from_slice(&jpeg(4096));
    let _ = c.write_all(head.as_bytes()).await;
    let _ = c.write_all(&start).await;
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    while let Ok(Ok(n)) = tokio::time::timeout(std::time::Duration::from_millis(300), c.read(&mut buf)).await {
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
    }
    let answer = (!raw.is_empty()).then(|| parse(&raw));
    (c, answer)
}

/// D1 : un compte ouvre autant de sessions qu'il veut, et deux envois lents
/// par session. Avant, chaque session comptait pour un client et chaque
/// envoi réservait d'emblée la taille annoncée : le budget de tous (256 Mio
/// au plus) était plein, et l'envoi d'un autre compte refusé en 503. Deux
/// envois par compte, réservés au fil de la lecture : les suivants sont
/// refusés à leur compte, l'autre compte publie.
#[tokio::test(flavor = "multi_thread")]
async fn slow_sessions_of_one_account_do_not_block_another_account() {
    let s = start("slow").await;
    let port = s.port;
    let bea = session(port, "auth_signup", "bea@example.org").await;
    let _ = session(port, "auth_signup", "mallory@example.org").await;
    // Assez de connexions pour remplir l'ancien budget (le quart de la
    // mémoire du groupe de contrôle, 8 à 256 Mio).
    let budget_kib = lingot_web::app::memory_limit()
        .map_or(256 * 1024, |b| (b / 4 / 1024) as usize)
        .clamp(8 * 1024, 256 * 1024);
    let held = budget_kib / (FORM_BOUND / 1024 + 1) + 2;
    let mut streams = Vec::new();
    let mut busy = 0;
    let mut open = 0;
    for _ in 0..held.div_ceil(2) {
        let mallory = session(port, "auth_login", "mallory@example.org").await;
        let token = csrf(port, &mallory).await;
        for _ in 0..2 {
            let (c, answer) = slow_upload(port, &mallory, &token).await;
            match answer {
                Some(r) => {
                    assert_eq!((r.status, r.error()), (503, Some("busy")), "{}", r.head);
                    busy += 1;
                }
                None => open += 1,
            }
            streams.push(c);
        }
    }
    assert_eq!(open, 2, "two uploads at once per account ({busy} refused)");

    // L'autre compte publie, pendant que les envois lents tiennent.
    let token = csrf(port, &bea).await;
    let body = multipart(&[
        ("_csrf", None, token.as_bytes()),
        ("_back", None, b"/"),
        ("body", None, b"photo"),
        ("photo", Some("ok.jpg"), &jpeg(200_000)),
    ]);
    let done = send(port, "POST", "/_action/publish", &[MULTIPART, ("cookie", &bea)], &body).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(blobs(&s.store), 1);
    drop(streams);
}

/// D8 : la borne dure n'est plus relevée à la borne du formulaire. Trois
/// fichiers de 2 Mio admis, mais 4 Mio par requête : un corps de 5 Mio
/// reçoit 413, et le serveur cesse de lire à la borne dure.
#[tokio::test(flavor = "multi_thread")]
async fn the_hard_bound_holds_even_when_the_form_admits_more() {
    let s = start("hard").await;
    let port = s.port;
    let ana = session(port, "auth_signup", "ana@example.org").await;
    let token = csrf(port, &ana).await;
    let mut c = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = format!(
        "POST /_action/album HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncookie: {ana}\r\ncontent-type: multipart/form-data; boundary={BOUNDARY}\r\ntransfer-encoding: chunked\r\n\r\n"
    );
    c.write_all(head.as_bytes()).await.unwrap();
    let mut start = multipart(&[
        ("_csrf", None, token.as_bytes()),
        ("_back", None, b"/"),
        ("body", None, b"x"),
    ]);
    start.truncate(start.len() - format!("--{BOUNDARY}--\r\n").len());
    // Trois fichiers de 1,6 Mio : chacun sous sa borne, le tout au-delà.
    for name in ["photo", "b", "c"] {
        start.extend_from_slice(&part_head(name, Some("p.jpg")));
        start.extend_from_slice(&jpeg(1_600_000));
        start.extend_from_slice(b"\r\n");
    }
    start.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    let mut sent = 0usize;
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    for chunk in start.chunks(65_536) {
        if c.write_all(format!("{:x}\r\n", chunk.len()).as_bytes()).await.is_err()
            || c.write_all(chunk).await.is_err()
            || c.write_all(b"\r\n").await.is_err()
        {
            break;
        }
        sent += chunk.len();
        if let Ok(Ok(n)) = tokio::time::timeout(std::time::Duration::from_millis(1), c.read(&mut buf)).await {
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
            if raw.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
    }
    let _ = c.write_all(b"0\r\n\r\n").await;
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), c.read_to_end(&mut raw)).await;
    let r = parse(&raw);
    assert_eq!(
        (r.status, r.error()),
        (413, Some("body_too_large")),
        "{}",
        String::from_utf8_lossy(&raw)
    );
    assert!(sent < start.len(), "the server read the whole body ({sent} bytes)");
    assert_eq!(blobs(&s.store), 0);
}

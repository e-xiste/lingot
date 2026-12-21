//! `[auth] session_days` (issue #6).
use lingot_store::Store;
use lingot_web::app::App;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

struct Resp {
    status: u16,
    head: String,
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), target).unwrap();
        }
    }
}

/// Comme `start`, avec des lignes ajoutées sous `[auth]`.
async fn start_with(name: &str, auth: &str) -> u16 {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("lingot-web-session-days-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(&root.join("reference/todo/app"), &dir.join("app"));
    let toml = std::fs::read_to_string(dir.join("app/lingot.toml")).unwrap();
    let toml = toml.replace("[server]\n", "[server]\nproxies = 1\n");
    assert!(toml.contains("proxies = 1"), "{toml}");
    let toml = toml.replace("[auth]\n", &format!("[auth]\n{auth}"));
    std::fs::write(dir.join("app/lingot.toml"), toml).unwrap();
    let program = lingot_web::load_program(&dir.join("app")).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::new(store, program, None, false).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(lingot_web::serve_on(app, listener));
    port
}

fn request(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> String {
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncontent-length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    req
}

async fn read(mut s: TcpStream) -> (Resp, String) {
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
    let resp = Resp {
        status: head[9..12].parse().unwrap(),
        head: lowered.join("\n"),
    };
    (resp, body.to_string())
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (Resp, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(request(port, method, path, headers, body).as_bytes())
        .await
        .unwrap();
    read(s).await
}

/// Le cookie anonyme et le jeton CSRF d'une page de formulaire.
async fn csrf(port: u16, page: &str) -> (String, String) {
    let (r, body) = send(port, "GET", page, &[], "").await;
    assert_eq!(r.status, 200, "{}", r.head);
    let anon = r
        .head
        .lines()
        .find_map(|l| l.strip_prefix("set-cookie: lingot_anon="))
        .and_then(|v| v.split(';').next())
        .expect("anonymous cookie")
        .to_string();
    let key = "name=\"_csrf\" value=\"";
    let at = body.find(key).expect("csrf field") + key.len();
    let token = body[at..].split('"').next().unwrap().to_string();
    (format!("lingot_anon={anon}"), token)
}

const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");
const PASSWORD: &str = "motdepasse";

/// Issue #6 : `[auth] session_days` règle la durée de la session et de son
/// cookie. Atlas demandait au moins un an ; le défaut reste trente jours.
/// Un seul essai dans ce fichier : la durée est un réglage du processus.
#[tokio::test]
async fn session_days_sets_the_life_of_the_session_and_its_cookie() {
    let port = start_with("year", "session_days = 400\n").await;
    let (cookie, token) = csrf(port, "/signup").await;
    let body = format!("_csrf={token}&_back=%2Fsignup&_then=%2F&email=ana%40example.org&password={PASSWORD}");
    let (r, _) = send(
        port,
        "POST",
        "/_action/auth_signup",
        &[FORM, ("cookie", &cookie), ("x-forwarded-for", "192.0.2.250")],
        &body,
    )
    .await;
    let set = r
        .head
        .lines()
        .find(|l| l.starts_with("set-cookie: lingot_session="))
        .unwrap_or_else(|| panic!("{}", r.head));
    assert!(set.contains("Max-Age=34560000"), "{set}");
    // La règle de validité (`session_user`, le balayage des sessions) lit
    // la même durée.
    let day = 24 * 3600 * 1_000_000_i64;
    assert_eq!(lingot_exec::auth::session_micros(), 400 * day);
}

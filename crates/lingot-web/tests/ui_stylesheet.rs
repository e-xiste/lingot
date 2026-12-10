//! Feuille de style d'une application `[ui]` (8 décembre 2026), de bout en
//! bout par HTTP : liée avant `</head>`, servie sous un nom à empreinte,
//! gardée pour toujours, compressée pour le client qui l'accepte ; un champ
//! refusé revient marqué `aria-invalid` et décrit par son message.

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
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
    fn cookie(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let v = l.strip_prefix("set-cookie: ")?.strip_prefix(name)?.strip_prefix('=')?;
            Some(v.split(';').next().unwrap_or("").to_string())
        })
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
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let body = raw.get(split + 4..).unwrap_or_default().to_vec();
    let lowered: Vec<String> = head
        .lines()
        .map(|l| match l.split_once(": ") {
            Some((k, v)) => format!("{}: {v}", k.to_lowercase()),
            None => l.to_string(),
        })
        .collect();
    // Les réponses de ce test ne sont pas découpées (`content-length`).
    assert!(!head.to_lowercase().contains("transfer-encoding: chunked"));
    Resp {
        status: head[9..12].parse().unwrap(),
        head: lowered.join("\n"),
        body,
    }
}

const TOML: &str = "name = \"notes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/n.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
table notes (id id primary key, title text not null);
view all_notes() as select n.id, n.title from notes n order by n.id limit 50 scan (notes);
policy all_notes: public;
action add_note(title text) as begin
  check length(:title) between 1 and 20 else 'title_length';
  insert into notes (title) values (:title);
end;
policy add_note: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () load notes = all_notes() render \"home.html\" layout \"base.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "base.html",
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><!-- </head> --><title>Notes</title></head><body class=\"p-4\">{{> content}}</body></html>",
    ),
    (
        "login.html",
        "<h1>In</h1><form lingot-action=\"auth_login\"><label>Email <input ui=\"input\" name=\"email\"></label><label>Password <input ui=\"input\" type=\"password\" name=\"password\"></label><button ui=\"button\">in</button></form>",
    ),
    (
        "home.html",
        "<h1 class=\"text-2xl\">Notes</h1><form lingot-action=\"add_note\"><label ui=\"label\">Title <input ui=\"input\" name=\"title\" value=\"{{request.input.title}}\"></label><small ui=\"error\">1 to 20 characters.</small><button ui=\"button\">Add</button></form>{{#each notes.rows as n}}<p>{{n.title}}</p>{{/each}}",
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
    let dir = std::env::temp_dir().join(format!("lingot-web-ui-{}-{name}", std::process::id()));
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
    Served {
        port,
        _app: app,
        dir,
        server,
    }
}

fn sheet_path(html: &str) -> String {
    let at = html
        .find("<link rel=\"stylesheet\" href=\"")
        .expect("a stylesheet link")
        + 29;
    html[at..].split('"').next().unwrap().to_string()
}

#[tokio::test]
async fn the_stylesheet_is_linked_hashed_cached_and_compressed() {
    let s = start("sheet").await;
    let page = send(s.port, "GET", "/", &[], "").await;
    assert_eq!(page.status, 200);
    let html = page.text();
    let path = sheet_path(&html);
    assert!(path.starts_with("/_lingot/ui/") && path.ends_with(".css"), "{path}");
    // Le lien va avant le vrai `</head>`, pas dans le commentaire.
    // Changé le 10 décembre 2026 (rapport n° 60, M5) : Lingot pose ensuite
    // `<meta name="viewport">`, que ce gabarit n'écrit pas.
    assert!(
        html.contains(&format!(
            "<title>Notes</title><link rel=\"stylesheet\" href=\"{path}\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"></head>"
        )),
        "{html}"
    );
    // La politique de la page reste la même : aucun style en ligne.
    assert_eq!(
        page.header("content-security-policy"),
        Some("default-src 'self'; frame-ancestors 'none'")
    );

    let plain = send(s.port, "GET", &path, &[], "").await;
    assert_eq!(plain.status, 200);
    assert_eq!(plain.header("content-type"), Some("text/css; charset=utf-8"));
    assert_eq!(
        plain.header("cache-control"),
        Some("public, max-age=31536000, immutable")
    );
    assert_eq!(plain.header("vary"), Some("Accept-Encoding"));
    assert_eq!(plain.header("content-encoding"), None);
    let css = plain.text();
    assert!(css.contains(".ui-inputtext") && css.contains(".text-2xl") && css.contains(".p-4"));
    let etag = plain.header("etag").unwrap().to_string();

    let gz = send(s.port, "GET", &path, &[("accept-encoding", "br, gzip")], "").await;
    assert_eq!(gz.header("content-encoding"), Some("gzip"));
    assert_eq!(&gz.body[..2], &[0x1f, 0x8b]);
    assert!(gz.body.len() < plain.body.len());
    let refused = send(s.port, "GET", &path, &[("accept-encoding", "gzip;q=0")], "").await;
    assert_eq!(refused.header("content-encoding"), None);

    let again = send(s.port, "GET", &path, &[("if-none-match", &etag)], "").await;
    assert_eq!(again.status, 304);
    assert!(again.body.is_empty());

    // Une autre empreinte : 404 nue.
    let other = send(s.port, "GET", "/_lingot/ui/0000000000000000.css", &[], "").await;
    assert_eq!(other.status, 404);
}

#[tokio::test]
async fn a_refused_field_is_marked_and_described() {
    let s = start("field").await;
    let home = send(s.port, "GET", "/", &[], "").await;
    let html = home.text();
    assert!(html.contains("class=\"ui-inputtext\""), "{html}");
    assert!(
        !html.contains("aria-invalid") && !html.contains("1 to 20 characters."),
        "{html}"
    );
    let anon = format!("lingot_anon={}", home.cookie("lingot_anon").expect("anonymous cookie"));
    let token_at = html.find("name=\"_csrf\" value=\"").unwrap() + 20;
    let token = html[token_at..].split('"').next().unwrap();
    let body = format!("_csrf={token}&_back=%2F&title=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let back = send(
        s.port,
        "POST",
        "/_action/add_note",
        &[("content-type", "application/x-www-form-urlencoded"), ("cookie", &anon)],
        &body,
    )
    .await;
    assert_eq!(back.status, 303, "{}", back.head);
    let flash = back.cookie("lingot_flash").expect("a message");
    let cookies = [anon, format!("lingot_flash={flash}")];
    let after = send(s.port, "GET", "/", &[("cookie", &cookies.join("; "))], "").await;
    let html = after.text();
    assert!(
        html.contains(
            "class=\"ui-inputtext ui-invalid\" aria-invalid=\"true\" aria-describedby=\"add_note-title-error\""
        ),
        "{html}"
    );
    assert!(
        html.contains("<small class=\"ui-error\" id=\"add_note-title-error\">1 to 20 characters.</small>"),
        "{html}"
    );
}

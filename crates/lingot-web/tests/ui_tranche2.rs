//! Composants d'interface, tranche 2 (9 décembre 2026), de bout en bout par
//! HTTP : le module de la liste filtrée part seulement avec les pages qui
//! l'emploient, sous un nom à empreinte, gardé pour toujours, compressé ;
//! la politique des pages ne change pas ; icônes et dialogue sont écrits
//! dans la page.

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

const TOML: &str = "name = \"shop\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/s.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () render \"home.html\" layout \"base.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "base.html",
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Shop</title></head><body>{{> content}}</body></html>",
    ),
    (
        "login.html",
        "<h1>In</h1><form lingot-action=\"auth_login\"><label>Email <input ui=\"input\" name=\"email\"></label><label>Password <input ui=\"input\" type=\"password\" name=\"password\"></label><button ui=\"button\"><svg ui=\"icon sign-in\"></svg> in</button></form>",
    ),
    (
        "home.html",
        "<h1>Shop</h1><form method=\"get\" action=\"/\"><label ui=\"label\">Country <select ui=\"select filter\" name=\"country\"><option value=\"\">Choose</option><option>France</option></select></label></form><button ui=\"button\" commandfor=\"bye\" command=\"show-modal\"><svg ui=\"icon trash\"></svg><span ui=\"tooltip\">Delete</span></button><dialog ui=\"dialog\" id=\"bye\" aria-label=\"Delete\"><p>Sure?</p></dialog>",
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
    let dir = std::env::temp_dir().join(format!("lingot-web-ui2-{}-{name}", std::process::id()));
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

fn script_path(html: &str) -> String {
    let at = html.find("<script type=\"module\" src=\"").expect("a module script") + 27;
    html[at..].split('"').next().unwrap().to_string()
}

#[tokio::test]
async fn the_filtered_list_module_goes_only_with_its_pages() {
    let s = start("module").await;
    let page = send(s.port, "GET", "/", &[], "").await;
    assert_eq!(page.status, 200);
    let html = page.text();
    let path = script_path(&html);
    assert!(
        path.starts_with("/_lingot/ui/combobox.") && path.ends_with(".js"),
        "{path}"
    );
    // Les modules juste avant `</body>`, et aucun script en ligne.
    // Tranche 4 (9 décembre 2026), changement délibéré : l'infobulle de la
    // page a son module (Échap la cache), servi après celui de la liste.
    assert_eq!(html.matches("<script").count(), 2, "{html}");
    assert!(
        html.contains(&format!(
            "<script type=\"module\" src=\"{path}\"></script><script type=\"module\" src=\"/_lingot/ui/tooltip."
        )),
        "{html}"
    );
    assert!(html.ends_with(".js\"></script></body></html>"), "{html}");
    assert_eq!(
        page.header("content-security-policy"),
        Some("default-src 'self'; frame-ancestors 'none'")
    );
    // La page de connexion n'emploie pas la liste filtrée : pas de script.
    let login = send(s.port, "GET", "/login", &[], "").await;
    assert!(!login.text().contains("<script"), "{}", login.text());

    let plain = send(s.port, "GET", &path, &[], "").await;
    assert_eq!(plain.status, 200);
    assert_eq!(plain.header("content-type"), Some("text/javascript; charset=utf-8"));
    assert_eq!(
        plain.header("cache-control"),
        Some("public, max-age=31536000, immutable")
    );
    assert_eq!(plain.header("vary"), Some("Accept-Encoding"));
    let js = plain.text();
    assert!(js.contains("ui-select-filter") && js.contains("combobox"));
    assert!(!js.contains("eval(") && !js.contains("innerHTML"));
    let etag = plain.header("etag").unwrap().to_string();
    let gz = send(s.port, "GET", &path, &[("accept-encoding", "gzip")], "").await;
    assert_eq!(gz.header("content-encoding"), Some("gzip"));
    assert!(gz.body.len() * 2 < plain.body.len());
    let again = send(s.port, "GET", &path, &[("if-none-match", &etag)], "").await;
    assert_eq!(again.status, 304);
    let other = send(s.port, "GET", "/_lingot/ui/combobox.0000000000000000.js", &[], "").await;
    assert_eq!(other.status, 404);

    // La feuille garde les classes que le module pose.
    let css_at = html.find("<link rel=\"stylesheet\" href=\"").unwrap() + 29;
    let css_path = html[css_at..].split('"').next().unwrap().to_string();
    let css = send(s.port, "GET", &css_path, &[], "").await.text();
    for class in [
        ".ui-combobox-list",
        ".ui-combobox-option",
        ".ui-dialog",
        ".ui-tooltip",
        ".ui-icon",
        ".ui-button-icon-only",
    ] {
        assert!(css.contains(class), "{class}");
    }
}

#[tokio::test]
async fn icons_and_dialogs_are_written_in_the_page() {
    let s = start("icons").await;
    let html = send(s.port, "GET", "/", &[], "").await.text();
    // Le dessin est dans la page ; décoratif, l'icône est cachée.
    assert!(
        html.contains("<svg class=\"ui-icon\" viewBox=\"0 0 24 24\" width=\"1em\""),
        "{html}"
    );
    assert!(html.contains("aria-hidden=\"true\"><path d=\""), "{html}");
    // Le bouton reçoit le repli en popover, le dialogue `popover`.
    assert!(
        html.contains("commandfor=\"bye\" command=\"show-modal\" popovertarget=\"bye\" popovertargetaction=\"show\""),
        "{html}"
    );
    assert!(
        html.contains("<dialog id=\"bye\" aria-label=\"Delete\" class=\"ui-dialog\" popover=\"auto\">"),
        "{html}"
    );
}

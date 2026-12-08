//! Rapport du testeur n° 46 (8 décembre 2026), de bout en bout par HTTP :
//! un échec ne marque que le formulaire envoyé (H1), un champ fichier a son
//! message (H2), la feuille se négocie selon la RFC 9110 (B1).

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
    let mut raw_req = req.into_bytes();
    raw_req.extend_from_slice(body);
    s.write_all(&raw_req).await.unwrap();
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
    Resp {
        status: head[9..12].parse().unwrap(),
        head: lowered.join("\n"),
        body,
    }
}

const TOML: &str = "name = \"items\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/i.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
table items (id id primary key, title text not null);
view all_items() as select i.id, i.title from items i order by i.id limit 50 scan (items);
policy all_items: public;
action add_item(title text) as begin
  check length(:title) between 1 and 10 else 'title_length';
  insert into items (title) values (:title);
end;
policy add_item: public;
action retitle(item_id id, title text) as begin
  check length(:title) between 1 and 10 else 'title_length';
  update items set title = :title where id = :item_id;
end;
policy retitle: public unscoped (items);
action attach(doc file) as begin
  insert into items (title) values ('doc');
end;
policy attach: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () load items = all_items() render \"home.html\" layout \"base.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "base.html",
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Items</title></head><body>{{> content}}</body></html>",
    ),
    (
        "login.html",
        "<h1>In</h1><form lingot-action=\"auth_login\"><label>Email <input ui=\"input\" name=\"email\"></label><label>Password <input ui=\"input\" type=\"password\" name=\"password\"></label><button ui=\"button\">in</button></form>",
    ),
    (
        "home.html",
        "<h1>Items</h1>\
<form lingot-action=\"add_item\"><label ui=\"label\">New <input ui=\"input\" name=\"title\"></label><small ui=\"error\">Bad new title</small><button ui=\"button\">Add</button></form>\
<ul>{{#each items.rows as it}}<li><form lingot-action=\"retitle\"><input type=\"hidden\" name=\"item_id\" value=\"{{it.id}}\"><label ui=\"label\">Title <input ui=\"input\" name=\"title\" value=\"{{it.title}}\"></label><small ui=\"error\">Bad title for {{it.title}}</small><button ui=\"button\">Save</button></form></li>{{/each}}</ul>\
<form lingot-action=\"attach\"><label ui=\"label\">Document <input ui=\"file\" type=\"file\" name=\"doc\"></label><small ui=\"error\">This file is empty.</small><button ui=\"button\">Send</button></form>",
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
    let dir = std::env::temp_dir().join(format!("lingot-web-r46-{}-{name}", std::process::id()));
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

const FORM: &str = "application/x-www-form-urlencoded";

/// Le jeton CSRF et le cookie anonyme d'une page.
async fn session(port: u16) -> (String, String, String) {
    let home = send(port, "GET", "/", &[], b"").await;
    let html = home.text();
    let anon = format!("lingot_anon={}", home.cookie("lingot_anon").expect("anonymous cookie"));
    let at = html.find("name=\"_csrf\" value=\"").unwrap() + 20;
    let token = html[at..].split('"').next().unwrap().to_string();
    (anon, token, html)
}

/// Envoie un formulaire, suit le renvoi avec le message, rend la page.
async fn post_then_page(port: u16, anon: &str, action: &str, ctype: &str, body: &[u8]) -> String {
    let back = send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[("content-type", ctype), ("cookie", anon)],
        body,
    )
    .await;
    assert_eq!(back.status, 303, "{}", back.head);
    let flash = back.cookie("lingot_flash").expect("a message");
    let cookies = format!("{anon}; lingot_flash={flash}");
    send(port, "GET", "/", &[("cookie", &cookies)], b"").await.text()
}

#[tokio::test]
async fn h1_only_the_failed_form_is_marked() {
    let s = start("h1").await;
    let (anon, token, _) = session(s.port).await;
    for t in ["one", "two", "three"] {
        let body = format!("_csrf={token}&_back=%2F&title={t}");
        let r = send(
            s.port,
            "POST",
            "/_action/add_item",
            &[("content-type", FORM), ("cookie", &anon)],
            body.as_bytes(),
        )
        .await;
        assert_eq!(r.status, 303);
    }
    let html = send(s.port, "GET", "/", &[("cookie", &anon)], b"").await.text();
    // Les formulaires à champ `ui` portent leur rang parmi ceux de leur
    // action ; celui sans champ `ui` (déconnexion, etc.) n'en porte pas.
    assert!(
        html.contains("<input type=\"hidden\" name=\"_form\" value=\"1\">"),
        "{html}"
    );
    assert!(
        html.contains("<input type=\"hidden\" name=\"_form\" value=\"3\">"),
        "{html}"
    );
    assert!(!html.contains("value=\"4\">"), "{html}");

    // La deuxième ligne échoue.
    let body = format!("_csrf={token}&_back=%2F&_form=2&item_id=2&title=waytoolongtitle");
    let page = post_then_page(s.port, &anon, "retitle", FORM, body.as_bytes()).await;
    assert_eq!(page.matches("aria-invalid=\"true\"").count(), 1, "{page}");
    assert_eq!(page.matches("ui-error").count(), 1, "{page}");
    assert!(page.contains("Bad title for two</small>"), "{page}");
    assert_eq!(page.matches("id=\"retitle-title-error\"").count(), 1, "{page}");
    // Le champ marqué est celui de la ligne 2, décrit par son message.
    let at = page.find("aria-invalid=\"true\"").unwrap();
    let before = &page[..at];
    assert!(before.rfind("value=\"2\"") > before.rfind("value=\"1\""), "{page}");
    assert!(!page.contains("Bad new title"), "{page}");

    // Le formulaire d'une autre action, avec un champ du même nom.
    let body = format!("_csrf={token}&_back=%2F&_form=1&title=waytoolongtitle");
    let page = post_then_page(s.port, &anon, "add_item", FORM, body.as_bytes()).await;
    assert_eq!(page.matches("aria-invalid=\"true\"").count(), 1, "{page}");
    assert!(page.contains("Bad new title"), "{page}");
    assert!(!page.contains("Bad title for"), "{page}");

    // Sans `_form` (client qui n'a pas lu la page) : le premier formulaire
    // de l'action, jamais plusieurs.
    let body = format!("_csrf={token}&_back=%2F&item_id=3&title=waytoolongtitle");
    let page = post_then_page(s.port, &anon, "retitle", FORM, body.as_bytes()).await;
    assert_eq!(page.matches("aria-invalid=\"true\"").count(), 1, "{page}");
    assert!(page.contains("Bad title for one</small>"), "{page}");

    // Un `_form` illisible vaut un `_form` absent (et n'est pas un champ
    // inconnu) ; un rang sans formulaire ne marque rien.
    let body = format!("_csrf={token}&_back=%2F&_form=0x2&item_id=3&title=waytoolongtitle");
    let page = post_then_page(s.port, &anon, "retitle", FORM, body.as_bytes()).await;
    assert_eq!(page.matches("aria-invalid=\"true\"").count(), 1, "{page}");
    assert!(page.contains("Bad title for one</small>"), "{page}");
    let body = format!("_csrf={token}&_back=%2F&_form=9&item_id=3&title=waytoolongtitle");
    let page = post_then_page(s.port, &anon, "retitle", FORM, body.as_bytes()).await;
    assert!(!page.contains("aria-invalid"), "{page}");
}

#[tokio::test]
async fn h2_a_refused_file_shows_its_message() {
    let s = start("h2").await;
    let (anon, token, html) = session(s.port).await;
    assert!(html.contains("enctype=\"multipart/form-data\""), "{html}");
    let b = "XyZbound";
    let body = format!(
        "--{b}\r\nContent-Disposition: form-data; name=\"_csrf\"\r\n\r\n{token}\r\n--{b}\r\nContent-Disposition: form-data; name=\"_back\"\r\n\r\n/\r\n--{b}\r\nContent-Disposition: form-data; name=\"_form\"\r\n\r\n1\r\n--{b}\r\nContent-Disposition: form-data; name=\"doc\"; filename=\"empty.txt\"\r\nContent-Type: text/plain\r\n\r\n\r\n--{b}--\r\n"
    );
    let ctype = format!("multipart/form-data; boundary={b}");
    let page = post_then_page(s.port, &anon, "attach", &ctype, body.as_bytes()).await;
    assert!(
        page.contains("class=\"ui-file ui-invalid\" aria-invalid=\"true\" aria-describedby=\"attach-doc-error\""),
        "{page}"
    );
    assert!(
        page.contains("<small class=\"ui-error\" id=\"attach-doc-error\">This file is empty.</small>"),
        "{page}"
    );
}

fn sheet_path(html: &str) -> String {
    let at = html
        .find("<link rel=\"stylesheet\" href=\"")
        .expect("a stylesheet link")
        + 29;
    html[at..].split('"').next().unwrap().to_string()
}

#[tokio::test]
async fn b1_the_stylesheet_is_negotiated_as_rfc_9110_says() {
    let s = start("b1").await;
    let html = send(s.port, "GET", "/", &[], b"").await.text();
    let path = sheet_path(&html);
    let get = |ae: &'static str| {
        let path = path.clone();
        async move { send(s.port, "GET", &path, &[("accept-encoding", ae)], b"").await }
    };
    for (ae, gz) in [
        ("gzip", true),
        ("*", true),
        ("br;q=1, gzip;q=0.5", true),
        ("gzip;q=0, *", false),
        ("gzip;Q=0", false),
        ("gzip;q=nan", false),
        ("gzip;q=abc", false),
        ("*;q=0", false),
        ("identity", false),
        ("x-gzip", false),
    ] {
        let r = get(ae).await;
        assert_eq!(r.status, 200, "{ae}");
        assert_eq!(r.header("content-encoding") == Some("gzip"), gz, "{ae}");
    }
    let plain = send(s.port, "GET", &path, &[], b"").await;
    let gz = get("gzip").await;
    let (e1, e2) = (
        plain.header("etag").unwrap().to_string(),
        gz.header("etag").unwrap().to_string(),
    );
    assert_ne!(e1, e2, "two encodings, two validators");
    assert!(e2.ends_with("-gz\""), "{e2}");
    for (inm, ae, fresh) in [
        (format!("W/{e1}"), "", true),
        ("*".to_string(), "", true),
        (e2.clone(), "gzip", true),
        (e1.clone(), "gzip", false),
        (format!("\"x\", {e1}"), "", true),
    ] {
        let mut h = vec![("if-none-match", inm.as_str())];
        if !ae.is_empty() {
            h.push(("accept-encoding", ae));
        }
        let r = send(s.port, "GET", &path, &h, b"").await;
        assert_eq!(r.status == 304, fresh, "{inm} {ae}");
    }
}

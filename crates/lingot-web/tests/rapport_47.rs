//! Rapport du testeur n° 47 (9 décembre 2026), de bout en bout par HTTP :
//! les pages partent compressées par gzip au client qui l'accepte, avec un
//! jeton CSRF masqué à chaque réponse (M10, BREACH) ; le script du direct a
//! un nom à empreinte, un `ETag` et sa version gzip (B14).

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
    /// Le corps, décompressé s'il est parti en gzip.
    fn html(&self) -> String {
        if self.header("content-encoding") == Some("gzip") {
            let b = &self.body;
            assert_eq!(&b[..3], &[0x1f, 0x8b, 8]);
            let raw = miniz_oxide::inflate::decompress_to_vec(&b[10..b.len() - 8]).expect("valid deflate");
            assert_eq!(&b[b.len() - 4..], &(raw.len() as u32).to_le_bytes());
            String::from_utf8(raw).unwrap()
        } else {
            String::from_utf8_lossy(&self.body).to_string()
        }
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

const TOML: &str = "name = \"icons\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/i.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
table items (id id primary key, title text not null);
view all_items() as select i.id, i.title from items i order by i.id limit 50 scan (items);
policy all_items: public;
action add_item(title text) as begin
  check length(:title) between 1 and 80 else 'title_length';
  insert into items (title) values (:title);
end;
policy add_item: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () load items = all_items() render \"home.html\" layout \"base.html\";
";

fn templates() -> Vec<(&'static str, String)> {
    // Une page de 200 icônes : la mesure du rapport.
    let icons: String = ["home", "trash", "pencil", "bell"]
        .iter()
        .cycle()
        .take(200)
        .map(|i| format!("<li><svg ui=\"icon {i}\"></svg> {i}</li>"))
        .collect();
    vec![
        (
            "base.html",
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Icons</title></head><body>{{> content}}</body></html>".into(),
        ),
        ("login.html", "<h1>In</h1>".into()),
        (
            "home.html",
            format!(
                "<h1>Icons</h1><form lingot-action=\"add_item\"><label ui=\"label\">New <input ui=\"input\" name=\"title\"></label><button ui=\"button\">Add</button></form>\
<ul lingot-live>{{{{#each items.rows as it}}}}<li>{{{{it.title}}}}</li>{{{{/each}}}}</ul><ul>{icons}</ul>"
            ),
        ),
    ]
}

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
    let dir = std::env::temp_dir().join(format!("lingot-web-r47-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in templates() {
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

const GZIP: (&str, &str) = ("accept-encoding", "gzip, deflate, br, zstd");
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

fn csrf(html: &str) -> String {
    let at = html.find("name=\"_csrf\" value=\"").expect("a CSRF field") + 20;
    html[at..].split('"').next().unwrap().to_string()
}

#[tokio::test]
async fn m10_a_page_is_gzipped_for_a_client_that_accepts_it() {
    let s = start("gzip").await;
    let plain = send(s.port, "GET", "/", &[], b"").await;
    assert_eq!(plain.status, 200);
    assert_eq!(plain.header("content-encoding"), None);
    assert_eq!(plain.header("vary"), Some("Accept-Encoding"));
    let anon = format!("lingot_anon={}", plain.cookie("lingot_anon").unwrap());
    let gz = send(s.port, "GET", "/", &[GZIP, ("cookie", &anon)], b"").await;
    assert_eq!(gz.status, 200);
    assert_eq!(gz.header("content-encoding"), Some("gzip"));
    assert_eq!(gz.header("vary"), Some("Accept-Encoding"));
    let (a, b) = (plain.html(), gz.html());
    // Même page, au jeton près.
    assert_eq!(a.replace(&csrf(&a), "T"), b.replace(&csrf(&b), "T"));
    assert_eq!(a.matches("class=\"ui-icon\"").count(), 200);
    // Mesure : la page de 200 icônes, avant et après.
    eprintln!("200 icons: {} B, {} B gzip", plain.body.len(), gz.body.len());
    assert!(
        gz.body.len() * 8 < plain.body.len(),
        "{} vs {}",
        gz.body.len(),
        plain.body.len()
    );
    // `gzip;q=0` : refusé, la page part telle quelle.
    let no = send(s.port, "GET", "/", &[("accept-encoding", "gzip;q=0")], b"").await;
    assert_eq!(no.header("content-encoding"), None);
}

#[tokio::test]
async fn m10_the_csrf_token_is_masked_anew_in_each_response() {
    let s = start("csrf").await;
    let first = send(s.port, "GET", "/", &[GZIP], b"").await;
    let anon = format!("lingot_anon={}", first.cookie("lingot_anon").unwrap());
    let second = send(s.port, "GET", "/", &[GZIP, ("cookie", &anon)], b"").await;
    let (t1, t2) = (csrf(&first.html()), csrf(&second.html()));
    assert_ne!(t1, t2, "the token must change from one response to the next");
    // Les deux sont admis pour ce navigateur.
    for (k, t) in [t1.clone(), t2].iter().enumerate() {
        let body = format!("_csrf={t}&_back=%2F&title=item{k}");
        let r = send(
            s.port,
            "POST",
            "/_action/add_item",
            &[FORM, ("cookie", &anon)],
            body.as_bytes(),
        )
        .await;
        assert_eq!(r.status, 303, "{}", r.head);
    }
    // Un octet changé, ou le jeton d'un autre navigateur : refusés.
    let mut bad = t1.clone().into_bytes();
    let last = bad.len() - 1;
    bad[last] = if bad[last] == b'A' { b'B' } else { b'A' };
    let bad = String::from_utf8(bad).unwrap();
    let other = send(s.port, "GET", "/", &[], b"").await;
    let foreign = csrf(&other.html());
    for t in [bad.as_str(), foreign.as_str(), "", "AAAA"] {
        let body = format!("_csrf={t}&_back=%2F&title=x");
        let r = send(
            s.port,
            "POST",
            "/_action/add_item",
            &[FORM, ("cookie", &anon)],
            body.as_bytes(),
        )
        .await;
        assert_eq!(r.status, 403, "{t}");
    }
}

#[tokio::test]
async fn b14_the_live_script_has_a_hashed_name_an_etag_and_gzip() {
    let s = start("live").await;
    let page = send(s.port, "GET", "/", &[], b"").await.html();
    let tag = &lingot_web::live::script().tag;
    assert!(page.contains(tag.as_str()), "{page}");
    let path = &lingot_web::live::script().path;
    assert!(path.starts_with("/_lingot/live.") && path.len() == "/_lingot/live.".len() + 16 + 3);
    let gz = send(s.port, "GET", path, &[GZIP], b"").await;
    assert_eq!(gz.status, 200);
    assert_eq!(gz.header("content-encoding"), Some("gzip"));
    assert!(gz.header("cache-control").unwrap().contains("immutable"));
    let raw = send(s.port, "GET", path, &[], b"").await;
    assert_eq!(raw.body, lingot_ui::scripts::LIVE.as_bytes());
    assert!(gz.body.len() < raw.body.len());
    let etag = raw.header("etag").unwrap().to_string();
    let again = send(s.port, "GET", path, &[("if-none-match", &etag)], b"").await;
    assert_eq!(again.status, 304);
    // L'ancien nom reste servi, revalidé.
    let old = send(s.port, "GET", "/_lingot/live.js", &[], b"").await;
    assert_eq!(old.status, 200);
    assert_eq!(old.header("cache-control"), Some("no-cache"));
    assert_eq!(old.header("etag"), Some(etag.as_str()));
}

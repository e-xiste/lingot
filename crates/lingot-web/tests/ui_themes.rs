//! Composants d'interface, tranche 4 (9 décembre 2026) : thèmes offerts au
//! visiteur (`[ui] themes`), choisis côté serveur par `/_lingot/theme/<nom>`
//! et le cookie `lingot_theme`, sans JavaScript.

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

async fn get(port: u16, path: &str, cookie: Option<&str>) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let cookie = cookie.map(|c| format!("cookie: {c}\r\n")).unwrap_or_default();
    let req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\n{cookie}connection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let raw = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    Resp {
        status: head[9..12].parse().unwrap(),
        head: head.to_ascii_lowercase(),
        body: body.to_string(),
    }
}

const TOML: &str = "name = \"themes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/t.redb\"\n[ui]\ntheme = \"aura\"\nthemes = \"lara nora\"\nprimary = \"indigo\"\n";

const SOURCE: &str = "
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () render \"home.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>T</title></head><body>{{> content}}</body></html>";

const HOME: &str = "<h1>Themes</h1><p id=\"now\">[{{request.theme}}]</p>
<nav aria-label=\"Theme\"><a href=\"/_lingot/theme/aura?then={{request.target}}\">Aura</a><a href=\"/_lingot/theme/lara?then={{request.target}}\">Lara</a><a href=\"/_lingot/theme/nora?then={{request.target}}\">Nora</a></nav>
<button ui=\"button\">Go</button>";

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
    let dir = std::env::temp_dir().join(format!("lingot-web-themes-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in [("base.html", BASE), ("login.html", "<h1>In</h1>"), ("home.html", HOME)] {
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

fn sheet(body: &str) -> String {
    let at = body.find("<link rel=\"stylesheet\" href=\"").unwrap() + 29;
    body[at..at + body[at..].find('"').unwrap()].to_string()
}

#[tokio::test]
async fn a_visitor_chooses_an_offered_theme_on_the_server() {
    let s = start("choose").await;
    let r = get(s.port, "/", None).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains("[aura]"), "{}", r.body);
    assert!(r.head.contains("vary: cookie"), "{}", r.head);
    let aura = sheet(&r.body);
    // Aucun script : le choix est un lien.
    assert!(!r.body.contains("<script"), "{}", r.body);
    // Choisir Lara : cookie d'un an, retour à la page.
    let c = get(s.port, "/_lingot/theme/lara?then=/%3Fx%3D1", None).await;
    assert_eq!(c.status, 303);
    assert!(c.head.contains("location: /?x=1"), "{}", c.head);
    assert!(c.head.contains("set-cookie: lingot_theme=lara;"), "{}", c.head);
    assert!(
        c.head.contains("httponly") && c.head.contains("samesite=lax"),
        "{}",
        c.head
    );
    let r = get(s.port, "/", Some("lingot_theme=lara")).await;
    assert!(r.body.contains("[lara]"));
    let lara = sheet(&r.body);
    assert_ne!(lara, aura);
    assert_eq!(r.body.matches("rel=\"stylesheet\"").count(), 1);
    // Chaque feuille est servie, immuable, et elles diffèrent.
    let a = get(s.port, &aura, None).await;
    let l = get(s.port, &lara, None).await;
    assert_eq!((a.status, l.status), (200, 200));
    assert!(
        l.head.contains("immutable") && l.head.contains("text/css"),
        "{}",
        l.head
    );
    assert_ne!(a.body, l.body);
    assert!(l.body.contains(".ui-button"));
    let n = get(s.port, "/", Some("lingot_theme=nora")).await;
    assert!(n.body.contains("[nora]"));
    assert_ne!(sheet(&n.body), lara);
    // Un cookie qui ne nomme pas un thème offert : le thème par défaut.
    for bad in ["lingot_theme=material", "lingot_theme=", "lingot_theme=x%22%3E"] {
        let r = get(s.port, "/", Some(bad)).await;
        assert_eq!(sheet(&r.body), aura, "{bad}");
        assert!(r.body.contains("[aura]"), "{bad}");
    }
    // Un thème non offert, ou inconnu, n'a pas de route ; un autre
    // paramètre est refusé ; `then` reste local.
    assert_eq!(get(s.port, "/_lingot/theme/material", None).await.status, 404);
    assert_eq!(get(s.port, "/_lingot/theme/zzz", None).await.status, 404);
    assert_eq!(get(s.port, "/_lingot/theme/lara?x=1", None).await.status, 400);
    let c = get(s.port, "/_lingot/theme/aura?then=https://evil.example/", None).await;
    assert_eq!(c.status, 303);
    assert!(
        c.head.contains("location: /\r") || c.head.ends_with("location: /"),
        "{}",
        c.head
    );
}

#[test]
fn offered_themes_are_checked() {
    use lingot_check::{SourceSet, check};
    let run = |toml: &str, home: &str| {
        check(&SourceSet {
            toml: Some(toml.into()),
            files: vec![("app.lingot".into(), SOURCE.into())],
            templates: vec![
                ("base.html".into(), BASE.into()),
                ("home.html".into(), home.into()),
                ("login.html".into(), "<h1>In</h1>".into()),
            ],
            ..Default::default()
        })
        .errors
    };
    assert!(run(TOML, HOME).is_empty(), "{:#?}", run(TOML, HOME));
    let find = |errs: &[lingot_syntax::Diagnostic], code: &str, msg: &str| {
        let e = errs
            .iter()
            .find(|e| e.code == code && e.message.contains(msg))
            .unwrap_or_else(|| panic!("{code} {msg}: {errs:#?}"));
        assert!(!e.fix.is_empty());
        e.fix.clone()
    };
    // Un lien vers un thème qui n'est pas offert.
    let errs = run(TOML, &HOME.replace("/_lingot/theme/nora", "/_lingot/theme/material"));
    let fix = find(
        &errs,
        "E0517",
        "theme link names `material`, which the application does not offer",
    );
    assert!(fix.contains("themes = \"material\""), "{fix}");
    let errs = run(TOML, &HOME.replace("/_lingot/theme/nora", "/_lingot/theme/{{x}}"));
    find(
        &errs,
        "E0517",
        "theme link in attribute `href` is not `/_lingot/theme/<name>`",
    );
    // `themes` : noms connus, une fois chacun, sans le thème par défaut.
    let errs = run(&TOML.replace("lara nora", "lara norra"), HOME);
    let fix = find(&errs, "E0130", "`norra` is not a known theme");
    assert!(fix.starts_with("did you mean `nora`?"), "{fix}");
    let errs = run(&TOML.replace("lara nora", "lara lara"), HOME);
    find(&errs, "E0130", "theme `lara` is offered twice");
    let errs = run(&TOML.replace("lara nora", "aura lara nora"), HOME);
    find(&errs, "E0130", "theme `aura` is both `theme` and one of `themes`");
    let errs = run(&TOML.replace("lara nora", ""), HOME);
    find(&errs, "E0130", "`themes` is empty");
    // `request.theme` sans `[ui]`.
    let plain =
        "name = \"themes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/t.redb\"\n";
    let errs = run(plain, "<h1>x</h1><p>{{request.theme}}</p>");
    find(&errs, "E0505", "`request.theme`");
}

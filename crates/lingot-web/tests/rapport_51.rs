//! Rapport n° 51 (9 décembre 2026), à l'exécution :
//! - C1 : une page `cache` est rendue pour un visiteur anonyme, même si
//!   l'analyse statique (E0523) est contournée ;
//! - M1 : aucune redirection vers une autre origine (`//hôte`, `/\hôte`),
//!   ni par le préfixe de langue (308), ni par `/_lingot/lang` (303) ;
//! - M2 : le lien de langue d'une page d'erreur mène à la racine de la
//!   langue, celui d'une page est fait de sa route ;
//! - m2, m7, `/favicon.ico`.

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
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
    }
    fn cookie(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let v = l.strip_prefix("set-cookie: ")?.strip_prefix(name)?.strip_prefix('=')?;
            Some(v.split(';').next().unwrap_or("").to_string())
        })
    }
    fn hidden(&self, name: &str) -> String {
        let key = format!("name=\"{name}\" value=\"");
        let at = self.body.find(&key).unwrap_or_else(|| panic!("no field {name}")) + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
    fn href(&self, id: &str) -> &str {
        let key = format!("id=\"{id}\" href=\"");
        let at = self
            .body
            .find(&key)
            .unwrap_or_else(|| panic!("no #{id}: {}", self.body));
        self.body[at + key.len()..].split('"').next().unwrap()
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

async fn get(port: u16, path: &str, headers: &[(&str, &str)]) -> Resp {
    send(port, "GET", path, headers, "").await
}

const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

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

/// Sert l'application ; `cached` : chemins des pages à passer en `cache`
/// après la vérification, comme si E0523 s'était trompé.
async fn start(
    name: &str,
    toml: &str,
    source: &str,
    templates: &[(&str, &str)],
    messages: &[(&str, &str)],
    cached: &[&str],
) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-r51-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("messages")).unwrap();
    std::fs::write(dir.join("lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app.lingot"), source).unwrap();
    for (file, html) in templates {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    for (file, text) in messages {
        std::fs::write(dir.join("messages").join(file), text).unwrap();
    }
    let mut program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    for path in cached {
        let page = program.pages.iter_mut().find(|p| p.path == *path).unwrap();
        assert_eq!(page.cache, None, "{path} is not cached by its source");
        page.cache = Some(60);
    }
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
}

const LEAK_TOML: &str = "name = \"fuite\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/f.redb\"\n";

// La reproduction du rapport : une adresse et un titre privés, lus par un
// `filter (where ...)` sur la session, dans une vue `public`.
const LEAK_SOURCE: &str = "
table items (id id primary key, owner id not null references auth_user(id) on delete cascade, title text not null);
view whoami() returns one as
  select max(u.email) filter (where u.id = session.user_id) as email
  from auth_user u
  scan (auth_user);
policy whoami: public;
predicate mine(o id) as :o = session.user_id;
view my_last() returns one as
  select max(i.title) filter (where mine(i.owner)) as title
  from items i
  scan (items);
policy my_last: public;
action add(title text) as
begin
  insert into items (owner, title) values (session.user_id, :title);
end;
policy add: authenticated;
page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/new\" () authenticated render \"new.html\";
page \"/me\" () load w = whoami() load l = my_last() render \"me.html\";
page \"/me-cached\" () load w = whoami() load l = my_last() render \"me.html\";
";

const LEAK_TEMPLATES: [(&str, &str); 4] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\" lingot-then=\"/\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "new.html",
        "<form lingot-action=\"add\" lingot-then=\"/me\"><input name=\"title\"><button>ok</button></form>",
    ),
    (
        "me.html",
        "<p id=\"email\">[{{w.email}}]</p><p id=\"last\">[{{l.title}}]</p>",
    ),
];

async fn account(port: u16, name: &str) -> String {
    let shown = get(port, "/signup", &[]).await;
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").expect("anonymous cookie"));
    let body = format!(
        "_csrf={}&_back=%2Fsignup&email={name}%40example.org&password=motdepasse",
        shown.hidden("_csrf")
    );
    let r = send(port, "POST", "/_action/auth_signup", &[FORM, ("cookie", &anon)], &body).await;
    format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    )
}

/// C1, défense en profondeur : `/me-cached` est passée en `cache` après la
/// vérification, que E0523 aurait refusée. Rendue pour Ann connectée, elle
/// ne montre ni son adresse ni son titre privé : la page `cache` ne lit
/// aucune session. La même vue, sur une page sans `cache`, les montre.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_51_c1_a_cached_page_never_reads_the_session() {
    let s = start("leak", LEAK_TOML, LEAK_SOURCE, &LEAK_TEMPLATES, &[], &["/me-cached"]).await;
    let ann = account(s.port, "ann").await;
    let shown = get(s.port, "/new", &[("cookie", &ann)]).await;
    let body = format!("_csrf={}&_back=%2Fnew&title=Secret+A1", shown.hidden("_csrf"));
    let r = send(s.port, "POST", "/_action/add", &[FORM, ("cookie", &ann)], &body).await;
    assert_eq!(r.status, 303, "{}", r.head);

    // Sans `cache`, la vue lit bien la session.
    let own = get(s.port, "/me", &[("cookie", &ann)]).await;
    assert_eq!(own.status, 200, "{}", own.body);
    assert!(own.body.contains("[ann@example.org]"), "{}", own.body);
    assert!(own.body.contains("[Secret A1]"), "{}", own.body);

    // Avec `cache` : rendue pour un anonyme, quoi que porte la requête.
    let cached = get(s.port, "/me-cached", &[("cookie", &ann)]).await;
    assert_eq!(cached.status, 200, "{}", cached.body);
    assert!(
        cached
            .header("cache-control")
            .is_some_and(|c| c.starts_with("public, max-age=")),
        "{}",
        cached.head
    );
    assert!(!cached.body.contains("ann@example.org"), "{}", cached.body);
    assert!(!cached.body.contains("Secret A1"), "{}", cached.body);
    assert!(cached.body.contains("<p id=\"email\">[]</p>"), "{}", cached.body);
    assert!(!cached.head.contains("set-cookie"), "{}", cached.head);
    // Le même corps pour l'anonyme : le même ETag.
    let anon = get(s.port, "/me-cached", &[]).await;
    assert_eq!(anon.body, cached.body);
    assert_eq!(anon.header("etag"), cached.header("etag"));
}

const SITE_TOML: &str = "name = \"site\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/s.redb\"\n[i18n]\nlanguages = \"fr en\"\npath = true\n[seo]\norigin = \"https://site.example\"\n";

const SITE_SOURCE: &str = "
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () cache interval '10 minutes' render \"home.html\" layout \"base.html\";
page \"/docs\" (q text = null) cache interval '1 hour' render \"home.html\" layout \"base.html\";
page \"/p/{slug}\" (slug text) cache interval '1 hour' render \"home.html\" layout \"base.html\";
";

const SITE_TEMPLATES: [(&str, &str); 3] = [
    (
        "base.html",
        "<!doctype html><html lang=\"{{request.lang}}\"><head>{{#head}}<title>{{t 'app.name'}}</title>{{/head}}</head><body><a id=\"fr\" href=\"/_lingot/lang/fr\">{{t 'lang.fr'}}</a><a id=\"en\" href=\"/_lingot/lang/en\">{{t 'lang.en'}}</a><main>{{> content}}</main></body></html>",
    ),
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>{{t 'login.go'}}</button></form>",
    ),
    (
        "home.html",
        "{{#head}}<title>{{t 'home.title'}}</title><meta name=\"description\" content=\"{{t 'home.summary'}}\">{{/head}}<h1>{{t 'home.title'}}</h1>",
    ),
];

const SITE_MESSAGES: [(&str, &str); 2] = [
    (
        "fr.toml",
        "app.name = \"Site\"\nlang.fr = \"Français\"\nlang.en = \"English\"\nlogin.go = \"Entrer\"\nhome.title = \"Accueil\"\nhome.summary = \"Le site \\\"exemple\\\" & ses pages\"\n",
    ),
    (
        "en.toml",
        "app.name = \"Site\"\nlang.fr = \"Français\"\nlang.en = \"English\"\nlogin.go = \"Sign in\"\nhome.title = \"Home\"\nhome.summary = \"The example site\"\n",
    ),
];

async fn site(name: &str) -> Served {
    start(name, SITE_TOML, SITE_SOURCE, &SITE_TEMPLATES, &SITE_MESSAGES, &[]).await
}

/// M1 : chaque vecteur du rapport ne mène qu'au site lui-même.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_51_m1_no_redirection_leaves_the_site() {
    let s = site("m1").await;
    // Le préfixe de la première langue devant un chemin à double barre :
    // 404, jamais 308 vers `//evil.com`.
    for path in [
        "/fr//evil.com",
        "/fr///evil.com",
        "/fr/\\evil.com",
        "/fr//evil.com/%2e%2e",
        "//evil.com",
        "/en//evil.com",
        "/en/\\evil.com",
        "/docs//x",
    ] {
        let r = get(s.port, path, &[]).await;
        assert_eq!(r.status, 404, "{path}: {}", r.head);
        assert_eq!(r.header("location"), None, "{path}");
    }
    // Les redirections fixes restent.
    let r = get(s.port, "/fr/docs?q=1", &[]).await;
    assert_eq!((r.status, r.header("location")), (308, Some("/docs?q=1")));
    let r = get(s.port, "/en", &[]).await;
    assert_eq!((r.status, r.header("location")), (308, Some("/en/")));
    // `then` validé après la réécriture : la racine de la langue.
    for (path, want) in [
        ("/_lingot/lang/fr?then=/en//evil.com", "/"),
        ("/_lingot/lang/fr?then=/fr//evil.com", "/"),
        ("/_lingot/lang/fr?then=/en/%2Fevil.com", "/"),
        ("/_lingot/lang/en?then=/en//evil.com", "/en/"),
        ("/_lingot/lang/en?then=/%2F%2Fevil.com", "/en/"),
        ("/_lingot/lang/fr?then=//evil.com", "/"),
        ("/_lingot/lang/fr?then=/%5Cevil.com", "/"),
        ("/_lingot/lang/fr?then=https://evil.com", "/"),
        // m2 : `/en` se lit `/en/`.
        ("/_lingot/lang/en?then=/en", "/en/"),
        ("/_lingot/lang/fr?then=/en", "/"),
        ("/_lingot/lang/en?then=/fr/docs", "/en/docs"),
        ("/_lingot/lang/en?then=/docs%3Fq%3D2", "/en/docs?q=2"),
    ] {
        let r = get(s.port, path, &[]).await;
        assert_eq!((r.status, r.header("location")), (303, Some(want)), "{path}");
    }
}

/// M2 : sur une page d'erreur, les liens de langue mènent à la racine de
/// chaque langue ; sur une page, ils sont faits de la route reconnue.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_51_m2_language_links_never_leave_the_site() {
    let s = site("m2").await;
    for path in [
        "//evil.com",
        "/en//evil.com",
        "/en//evil.com/x?y=1",
        "/en/\\evil.com",
        "/nope",
        "/en/nope",
    ] {
        let r = get(s.port, path, &[]).await;
        assert_eq!(r.status, 404, "{path}");
        assert_eq!(r.href("fr"), "/", "{path}: {}", r.body);
        assert_eq!(r.href("en"), "/en/", "{path}");
        assert!(!r.body.contains("evil"), "{path}: {}", r.body);
    }
    // Un paramètre de chemin réencodé ; un paramètre non déclaré (`a`)
    // n'est pas recopié.
    let r = get(s.port, "/en/p/%2F%2Fevil.com?a=1", &[]).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.href("fr"), "/p/%2F%2Fevil.com");
    assert_eq!(r.href("en"), "/en/p/%2F%2Fevil.com");
    let r = get(s.port, "/p/..", &[]).await;
    if r.status == 200 {
        assert_eq!(r.href("en"), "/en/p/%2E%2E");
    }
    // Un paramètre déclaré l'est.
    let r = get(s.port, "/en/docs?q=a%20b&utm_source=x", &[]).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.href("fr"), "/docs?q=a%20b");
}

/// m7 : une page `cache` ignore les paramètres qu'elle ne déclare pas : le
/// même corps, le même `ETag`. `{{#head}}` : son titre et sa description,
/// la valeur échappée comme un attribut.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_51_m7_a_cached_page_ignores_undeclared_parameters() {
    let s = site("m7").await;
    let plain = get(s.port, "/docs", &[]).await;
    let noisy = get(s.port, "/docs?utm_source=%22%3E%3Cx&fbclid=1", &[]).await;
    assert_eq!(noisy.status, 200);
    assert_eq!(noisy.body, plain.body);
    assert_eq!(noisy.header("etag"), plain.header("etag"));
    assert_eq!(noisy.href("en"), "/en/docs");
    assert!(
        plain.body.contains(
            "<head><title>Accueil</title><meta name=\"description\" content=\"Le site &quot;exemple&quot; &amp; ses pages\">"
        ),
        "{}",
        plain.body
    );
    assert_eq!(plain.body.matches("<title>").count(), 1);
    let en = get(s.port, "/en/docs", &[]).await;
    assert!(en.body.contains("<title>Home</title>"), "{}", en.body);
    // La page de connexion, sans `{{#head}}`, garde le titre de la mise en
    // page ; une page d'erreur aussi.
    let login = get(s.port, "/login", &[]).await;
    assert!(login.body.contains("<head><title>Site</title>"), "{}", login.body);
    let missing = get(s.port, "/nope", &[]).await;
    assert!(missing.body.contains("<head><title>Site</title>"), "{}", missing.body);
}

/// `/favicon.ico` sans `public/favicon.ico` : 204, gardé un jour, sans
/// cookie ; sous un préfixe de langue, 404 comme tout fichier.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapport_51_favicon_is_no_content_by_default() {
    let s = site("favicon").await;
    let r = get(s.port, "/favicon.ico", &[]).await;
    assert_eq!(r.status, 204, "{}", r.head);
    assert_eq!(r.header("cache-control"), Some("public, max-age=86400"));
    assert!(r.body.is_empty());
    assert!(!r.head.contains("set-cookie"));
    assert_eq!(get(s.port, "/en/favicon.ico", &[]).await.status, 404);
    let post = send(s.port, "POST", "/favicon.ico", &[], "").await;
    assert_ne!(post.status, 204);
}

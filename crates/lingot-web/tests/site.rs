//! Sites publics (9 décembre 2026) : la langue dans le chemin
//! (`[i18n] path = true`), les pages `cache` (`Cache-Control: public`,
//! `ETag`, 304, jamais de cookie), les fichiers de `public/` servis à la
//! racine et le sitemap écrit par Lingot.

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
    fn cookies(&self) -> Vec<&str> {
        self.head
            .lines()
            .filter_map(|l| l.strip_prefix("set-cookie: "))
            .collect()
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

const TOML: &str = "name = \"site\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/s.redb\"\n[i18n]\nlanguages = \"fr en\"\npath = true\n[seo]\norigin = \"https://site.example\"\nsitemap = true\n";

const SOURCE: &str = "
table notes (id id primary key, title text not null);
view all_notes() as select n.id, n.title from notes n order by n.id limit 20 scan (notes);
policy all_notes: public;
action add_note(title text) as
begin
  insert into notes (title) values (:title);
end;
policy add_note: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () cache interval '10 minutes' render \"home.html\" layout \"base.html\";
page \"/docs\" () load notes = all_notes() cache interval '1 hour' render \"docs.html\" layout \"base.html\";
page \"/write\" () render \"write.html\" layout \"base.html\";
";

const TEMPLATES: [(&str, &str); 5] = [
    (
        "base.html",
        "<!doctype html><html lang=\"{{request.lang}}\"><head><title>{{t 'app.name'}}</title></head><body><a id=\"home\" href=\"/\">{{t 'nav.home'}}</a><a id=\"docs\" href=\"/docs\">{{t 'nav.docs'}}</a><a id=\"fr\" href=\"/_lingot/lang/fr\">{{t 'lang.fr'}}</a><a id=\"en\" href=\"/_lingot/lang/en\">{{t 'lang.en'}}</a><a id=\"robots\" href=\"/robots.txt\">{{t 'nav.robots'}}</a><main>{{> content}}</main></body></html>",
    ),
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>{{t 'login.go'}}</button></form>",
    ),
    ("home.html", "<h1>{{t 'home.title'}}</h1>"),
    (
        "docs.html",
        "<h1>{{t 'docs.title'}}</h1>{{#each notes.rows as n}}<p>{{n.title}}</p>{{/each}}",
    ),
    (
        "write.html",
        "<form lingot-action=\"add_note\" lingot-then=\"/docs\"><input name=\"title\"><button>{{t 'home.title'}}</button></form>",
    ),
];

const FR: &str = "app.name = \"Site\"
nav.home = \"Accueil\"
nav.docs = \"Documentation\"
nav.robots = \"Robots\"
lang.fr = \"Français\"
lang.en = \"English\"
login.go = \"Se connecter\"
home.title = \"Bienvenue\"
docs.title = \"Notes\"
";

const EN: &str = "app.name = \"Site\"
nav.home = \"Home\"
nav.docs = \"Documentation\"
nav.robots = \"Robots\"
lang.fr = \"Français\"
lang.en = \"English\"
login.go = \"Sign in\"
home.title = \"Welcome\"
docs.title = \"Notes\"
";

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
    let dir = std::env::temp_dir().join(format!("lingot-web-site-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["templates", "messages", "public/.well-known"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    // Un titre long : la page dépasse 1 Kio et part compressée en gzip.
    let long = |t: &str| format!("docs.title = \"{}\"", t.repeat(120));
    std::fs::write(
        dir.join("messages/fr.toml"),
        FR.replace("docs.title = \"Notes\"", &long("Notes ")),
    )
    .unwrap();
    std::fs::write(
        dir.join("messages/en.toml"),
        EN.replace("docs.title = \"Notes\"", &long("Notes ")),
    )
    .unwrap();
    std::fs::write(dir.join("public/robots.txt"), "User-agent: *\nAllow: /\n").unwrap();
    std::fs::write(
        dir.join("public/.well-known/security.txt"),
        "Contact: mailto:a@site.example\n",
    )
    .unwrap();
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

fn href_of<'a>(body: &'a str, id: &str) -> &'a str {
    let key = format!("id=\"{id}\" href=\"");
    let at = body.find(&key).unwrap_or_else(|| panic!("no #{id}: {body}"));
    let rest = &body[at + key.len()..];
    rest.split('"').next().unwrap()
}

#[tokio::test]
async fn the_language_comes_from_the_path_and_links_keep_it() {
    let s = start("path").await;
    // Racine : la première langue, quel que soit `Accept-Language` ou le
    // cookie. Jamais de redirection selon le navigateur.
    let fr = get(
        s.port,
        "/docs",
        &[("accept-language", "en"), ("cookie", "lingot_lang=en")],
    )
    .await;
    assert_eq!(fr.status, 200, "{}", fr.body);
    assert!(fr.body.contains("<html lang=\"fr\">"), "{}", fr.body);
    assert_eq!(fr.header("content-language"), Some("fr"));
    assert!(!fr.head.contains("Cookie"), "{}", fr.head);
    assert_eq!(href_of(&fr.body, "home"), "/");
    assert_eq!(href_of(&fr.body, "docs"), "/docs");
    assert_eq!(href_of(&fr.body, "en"), "/en/docs");
    assert_eq!(href_of(&fr.body, "fr"), "/docs");
    // Un fichier de la racine n'est pas une page : jamais préfixé.
    assert_eq!(href_of(&fr.body, "robots"), "/robots.txt");

    let en = get(s.port, "/en/docs?q=1", &[]).await;
    assert_eq!(en.status, 200, "{}", en.body);
    assert!(en.body.contains("<html lang=\"en\">"));
    assert_eq!(en.header("content-language"), Some("en"));
    assert_eq!(href_of(&en.body, "home"), "/en/");
    assert_eq!(href_of(&en.body, "docs"), "/en/docs");
    // Rapport n° 51 (m7, M2), changement de règle délibéré : le lien de
    // langue ne recopie que les paramètres déclarés ; `/docs` n'en a pas.
    assert_eq!(href_of(&en.body, "fr"), "/docs");
    assert_eq!(href_of(&en.body, "en"), "/en/docs");
    assert_eq!(href_of(&en.body, "robots"), "/robots.txt");
    for link in [
        "<link rel=\"canonical\" href=\"https://site.example/en/docs\">",
        "<link rel=\"alternate\" hreflang=\"fr\" href=\"https://site.example/docs\">",
        "<link rel=\"alternate\" hreflang=\"en\" href=\"https://site.example/en/docs\">",
        "<link rel=\"alternate\" hreflang=\"x-default\" href=\"https://site.example/docs\">",
    ] {
        assert!(en.body.contains(link), "{link}: {}", en.body);
    }
    let root = get(s.port, "/en/", &[]).await;
    assert_eq!(root.status, 200);
    assert!(
        root.body
            .contains("<link rel=\"canonical\" href=\"https://site.example/en/\">")
    );
    assert!(root.body.contains("hreflang=\"fr\" href=\"https://site.example/\""));

    // Adresses stables : `/en` va à `/en/`, la langue par défaut à la racine.
    let bare = get(s.port, "/en?a=1", &[]).await;
    assert_eq!(bare.status, 308);
    assert_eq!(bare.header("location"), Some("/en/?a=1"));
    let default = get(s.port, "/fr/docs", &[]).await;
    assert_eq!(default.status, 308);
    assert_eq!(default.header("location"), Some("/docs"));
    // Hors des pages, pas de préfixe.
    for path in [
        "/en/_lingot/health",
        "/en/robots.txt",
        "/en/nope",
        "/en/_action/add_note",
    ] {
        assert_eq!(get(s.port, path, &[]).await.status, 404, "{path}");
    }
    // Le lien de langue écrit à la main : la même page, sans cookie.
    let switch = get(s.port, "/_lingot/lang/en?then=/docs%3Fq%3D2", &[]).await;
    assert_eq!(switch.status, 303);
    assert_eq!(switch.header("location"), Some("/en/docs?q=2"));
    assert!(switch.cookies().is_empty(), "{}", switch.head);
    let back = get(s.port, "/_lingot/lang/fr?then=/en/docs", &[]).await;
    assert_eq!(back.header("location"), Some("/docs"));
}

#[tokio::test]
async fn a_cached_page_is_public_revalidated_and_sets_no_cookie() {
    let s = start("cache").await;
    let first = get(s.port, "/en/docs", &[]).await;
    assert_eq!(first.status, 200);
    assert_eq!(
        first.header("cache-control"),
        Some("public, max-age=0, must-revalidate, s-maxage=3600")
    );
    let etag = first.header("etag").unwrap().to_string();
    assert!(etag.starts_with('"') && !etag.starts_with("W/"), "{etag}");
    assert!(first.cookies().is_empty(), "{}", first.head);
    // Deux visiteurs, même corps, même `ETag` : rien de propre au visiteur.
    let again = get(s.port, "/en/docs", &[("cookie", "lingot_flash=x; lingot_anon=y")]).await;
    assert_eq!(again.body, first.body);
    assert_eq!(again.header("etag"), Some(etag.as_str()));
    assert!(again.cookies().is_empty(), "{}", again.head);
    // 304 quand le client l'a déjà.
    let fresh = get(s.port, "/en/docs", &[("if-none-match", &etag)]).await;
    assert_eq!(fresh.status, 304);
    assert!(fresh.body.is_empty());
    assert_eq!(
        fresh.header("cache-control"),
        Some("public, max-age=0, must-revalidate, s-maxage=3600")
    );
    // Corps compressé : un autre `ETag`.
    let gz = get(s.port, "/en/docs", &[("accept-encoding", "gzip")]).await;
    let gz_tag = gz.header("etag").unwrap();
    assert_ne!(gz_tag, etag);
    // La langue change le corps, donc l'`ETag`.
    let fr = get(s.port, "/docs", &[]).await;
    assert_ne!(fr.header("etag"), Some(etag.as_str()));
    // Une page à formulaire reste `no-store`, avec son cookie anonyme.
    let write = get(s.port, "/en/write", &[]).await;
    assert_eq!(write.header("cache-control"), Some("no-store"));
    assert!(write.cookies().iter().any(|c| c.starts_with("lingot_anon=")));
    assert!(
        write.body.contains("name=\"_then\" value=\"/en/docs\""),
        "{}",
        write.body
    );
}

#[tokio::test]
async fn files_of_public_are_served_at_the_root_with_the_sitemap() {
    let s = start("public").await;
    let robots = get(s.port, "/robots.txt", &[]).await;
    assert_eq!(robots.status, 200);
    assert_eq!(robots.header("content-type"), Some("text/plain; charset=utf-8"));
    assert_eq!(robots.body, "User-agent: *\nAllow: /\n");
    let tag = robots.header("etag").unwrap().to_string();
    assert_eq!(get(s.port, "/robots.txt", &[("if-none-match", &tag)]).await.status, 304);
    let security = get(s.port, "/.well-known/security.txt", &[]).await;
    assert_eq!(security.status, 200);
    let map = get(s.port, "/sitemap.xml", &[]).await;
    assert_eq!(map.status, 200);
    assert_eq!(map.header("content-type"), Some("application/xml; charset=utf-8"));
    for loc in [
        "<loc>https://site.example/</loc>",
        "<loc>https://site.example/en/</loc>",
        "<loc>https://site.example/docs</loc>",
        "<loc>https://site.example/en/docs</loc>",
        "hreflang=\"x-default\" href=\"https://site.example/docs\"",
    ] {
        assert!(map.body.contains(loc), "{loc}: {}", map.body);
    }
    // Ni la page de connexion ni une page sans `cache`.
    assert!(
        !map.body.contains("/login") && !map.body.contains("/write"),
        "{}",
        map.body
    );
}

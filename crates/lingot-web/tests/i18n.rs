//! Traductions de bout en bout (8 décembre 2026) : choix de la langue
//! (`lingot_lang`, `Accept-Language`, langue par défaut), lien
//! `/_lingot/lang/<code>`, `Content-Language` et `<html lang>`, pluriels,
//! nombres et dates selon la langue, échappement des valeurs, page
//! d'erreur dans la langue de la requête.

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
    fn set_cookie(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| {
            l.strip_prefix("set-cookie: ")
                .filter(|v| v.starts_with(&format!("{name}=")))
        })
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
    /// Le contenu de l'élément d'identifiant `id`, jusqu'à la balise suivante.
    fn text_of(&self, id: &str) -> String {
        let at = self
            .body
            .find(&format!("id=\"{id}\""))
            .unwrap_or_else(|| panic!("no #{id}: {}", self.body));
        let rest = &self.body[at..];
        rest[rest.find('>').unwrap() + 1..]
            .split('<')
            .next()
            .unwrap()
            .to_string()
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

const TOML: &str = "name = \"posts\"\n[server]\nport = 8080\ntimezone = \"Europe/Paris\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n[i18n]\nlanguages = \"fr en\"\n";

const SOURCE: &str = "
table posts (id id primary key, title text not null, likes int not null, price decimal(2) not null, at timestamp not null);
view all_posts() as
  select p.id, p.title, p.likes, p.price, p.at from posts p order by p.id limit 50 scan (posts);
policy all_posts: public;
action add_post(title text, likes int, price decimal(2), at timestamp) as
begin
  insert into posts (title, likes, price, at) values (:title, :likes, :price, :at);
end;
policy add_post: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () load posts = all_posts() render \"home.html\" layout \"base.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "base.html",
        "<!doctype html><html lang=\"{{request.lang}}\"><head><title>{{t 'app.name'}}</title></head><body><a id=\"fr\" href=\"/_lingot/lang/fr?then={{request.path}}\">{{t 'lang.fr'}}</a><a id=\"en\" href=\"/_lingot/lang/en?then={{request.path}}\">{{t 'lang.en'}}</a><main>{{> content}}</main></body></html>",
    ),
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>{{t 'login.go'}}</button></form>",
    ),
    (
        "home.html",
        "{{#each posts.rows as p}}<p id=\"p{{p.id}}\" title=\"{{t 'post.title' title=p.title}}\">{{t 'post.likes' count=p.likes}} | {{t 'post.meta' price=p.price at=p.at}}</p>{{else}}<p id=\"empty\">{{t 'home.empty'}}</p>{{/each}}<form lingot-action=\"add_post\"><input name=\"title\"><input name=\"likes\"><input name=\"price\"><input name=\"at\"><button>{{t 'home.add'}}</button></form>",
    ),
];

const FR: &str = "app.name = \"Billets\"
lang.fr = \"Français\"
lang.en = \"English\"
login.go = \"Se connecter\"
home.empty = \"Aucun billet\"
home.add = \"Publier\"
post.title = \"Billet « {title} »\"
post.likes.one = \"{count} j'aime\"
post.likes.other = \"{count} j'aime\"
post.meta = \"{price} €, le {at}\"
";

const EN: &str = "app.name = \"Posts\"
lang.fr = \"Français\"
lang.en = \"English\"
login.go = \"Sign in\"
home.empty = \"No posts\"
home.add = \"Publish\"
post.title = \"Post \\\"{title}\\\"\"
post.likes.one = \"{count} like\"
post.likes.other = \"{count} likes\"
post.meta = \"€{price}, {at}\"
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
    let dir = std::env::temp_dir().join(format!("lingot-web-i18n-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("messages")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    std::fs::write(dir.join("messages/fr.toml"), FR).unwrap();
    std::fs::write(dir.join("messages/en.toml"), EN).unwrap();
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

async fn add_post(port: u16, title: &str, likes: i64, price: &str, at: &str) {
    let shown = send(port, "GET", "/", &[], "").await;
    let anon = shown
        .set_cookie("lingot_anon")
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let body = format!(
        "_csrf={}&_back=%2F&title={}&likes={likes}&price={price}&at={}",
        shown.hidden("_csrf"),
        form_value(title),
        form_value(at)
    );
    let r = send(
        port,
        "POST",
        "/_action/add_post",
        &[("content-type", "application/x-www-form-urlencoded"), ("cookie", &anon)],
        &body,
    )
    .await;
    assert_eq!(r.status, 303, "{}", r.head);
    assert!(r.header("location").is_some_and(|l| l == "/"), "{}", r.head);
    assert!(r.header("x-lingot-error").is_none(), "{}", r.head);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_language_comes_from_the_cookie_then_accept_language_then_the_default() {
    let s = start("choice").await;
    let lang = |r: &Resp| {
        let tag = r.header("content-language").unwrap_or("").to_string();
        assert!(r.body.contains(&format!("<html lang=\"{tag}\">")), "{}", r.body);
        tag
    };
    // Sans préférence : la première langue déclarée.
    let r = send(s.port, "GET", "/", &[], "").await;
    assert_eq!(r.status, 200);
    assert_eq!(lang(&r), "fr");
    assert!(r.body.contains("<title>Billets</title>"), "{}", r.body);
    assert_eq!(r.text_of("empty"), "Aucun billet");
    for (accept, want) in [
        ("en-GB,en;q=0.9", "en"),
        ("de-CH, de;q=0.9, en;q=0.5", "en"),
        ("en;q=0.4, fr-CA;q=0.6", "fr"),
        ("de, it", "fr"),
        ("*", "fr"),
        ("en;q=0", "fr"),
    ] {
        let r = send(s.port, "GET", "/", &[("accept-language", accept)], "").await;
        assert_eq!(lang(&r), want, "{accept}");
    }
    let r = send(s.port, "GET", "/", &[("accept-language", "en")], "").await;
    assert!(
        r.body.contains("<title>Posts</title>") && r.text_of("empty") == "No posts",
        "{}",
        r.body
    );
    // Le cookie l'emporte sur l'en-tête ; une valeur inconnue est ignorée.
    let r = send(
        s.port,
        "GET",
        "/login",
        &[("accept-language", "fr"), ("cookie", "lingot_lang=en")],
        "",
    )
    .await;
    assert_eq!(lang(&r), "en");
    assert!(r.body.contains("<button>Sign in</button>"), "{}", r.body);
    let r = send(
        s.port,
        "GET",
        "/login",
        &[("accept-language", "en"), ("cookie", "lingot_lang=de")],
        "",
    )
    .await;
    assert_eq!(lang(&r), "en");
    // Une page d'erreur, dans sa mise en page, parle la langue choisie.
    let r = send(s.port, "GET", "/nowhere", &[("accept-language", "en")], "").await;
    assert_eq!(r.status, 404);
    assert_eq!(lang(&r), "en");
    assert!(r.body.contains("<title>Posts</title>"), "{}", r.body);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_language_link_sets_the_cookie_and_returns_to_a_local_page() {
    let s = start("link").await;
    let r = send(s.port, "GET", "/login", &[], "").await;
    assert!(
        r.body
            .contains("<a id=\"en\" href=\"/_lingot/lang/en?then=%2Flogin\">English</a>"),
        "{}",
        r.body
    );
    let r = send(s.port, "GET", "/_lingot/lang/en?then=/login", &[], "").await;
    assert_eq!(r.status, 303);
    assert_eq!(r.header("location"), Some("/login"));
    assert_eq!(
        r.set_cookie("lingot_lang"),
        Some("lingot_lang=en; Path=/; HttpOnly; SameSite=Lax; Max-Age=31536000")
    );
    let r = send(
        s.port,
        "GET",
        "/_lingot/lang/fr?then=%2F",
        &[("x-forwarded-proto", "https")],
        "",
    )
    .await;
    assert_eq!(r.header("location"), Some("/"));
    assert!(
        r.set_cookie("lingot_lang")
            .is_some_and(|c| c.starts_with("lingot_lang=fr;") && c.ends_with("; Secure"))
    );
    // Jamais hors du site.
    for then in [
        "//evil.example/",
        "https://evil.example/",
        "%2F%2Fevil.example",
        "/%5Cevil",
        "",
    ] {
        let r = send(s.port, "GET", &format!("/_lingot/lang/en?then={then}"), &[], "").await;
        assert_eq!((r.status, r.header("location")), (303, Some("/")), "{then}");
    }
    let r = send(s.port, "GET", "/_lingot/lang/en", &[], "").await;
    assert_eq!((r.status, r.header("location")), (303, Some("/")));
    // Un autre paramètre : refusé, sans cookie.
    let r = send(s.port, "GET", "/_lingot/lang/en?lang=fr", &[], "").await;
    assert_eq!(r.status, 400);
    assert!(r.set_cookie("lingot_lang").is_none());
    // Une langue non déclarée : la route n'existe pas.
    let unknown = send(s.port, "GET", "/_lingot/lang/nothing", &[], "").await;
    let r = send(s.port, "GET", "/_lingot/lang/de", &[], "").await;
    assert_eq!(r.status, 404);
    assert_eq!(r.body, unknown.body.replace("nothing", "de"));
    let r = send(s.port, "POST", "/_lingot/lang/en", &[], "").await;
    assert_eq!(r.status, 405);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn messages_choose_their_plural_format_values_and_escape_them() {
    let s = start("format").await;
    add_post(s.port, "<b>\"x\" & 'y'</b>", 1, "1234.5", "2026-12-08T13:05:00Z").await;
    add_post(s.port, "zero", 0, "0.07", "2026-07-01T22:30:00Z").await;
    add_post(s.port, "many", 1234567, "-2", "2026-01-31T00:00:00Z").await;
    let en = send(s.port, "GET", "/", &[("accept-language", "en")], "").await;
    // Fuseau de l'application (Europe/Paris) : 13:05 UTC est 14:05.
    assert_eq!(en.text_of("p1"), "1 like | €1,234.50, December 8, 2026 at 2:05 PM");
    assert_eq!(en.text_of("p2"), "0 likes | €0.07, July 2, 2026 at 12:30 AM");
    assert_eq!(
        en.text_of("p3"),
        "1,234,567 likes | €-2.00, January 31, 2026 at 1:00 AM"
    );
    let fr = send(s.port, "GET", "/", &[("accept-language", "fr")], "").await;
    assert_eq!(
        fr.text_of("p1"),
        "1 j'aime | 1\u{202f}234,50 €, le 8 décembre 2026 à 14:05"
    );
    assert_eq!(fr.text_of("p2"), "0 j'aime | 0,07 €, le 2 juillet 2026 à 00:30");
    assert_eq!(
        fr.text_of("p3"),
        "1\u{202f}234\u{202f}567 j'aime | -2,00 €, le 31 janvier 2026 à 01:00"
    );
    // La valeur d'un paramètre est échappée, en attribut comme en texte ;
    // le texte du catalogue aussi.
    assert!(
        en.body
            .contains("title=\"Post &quot;&lt;b&gt;&quot;x&quot; &amp; &#39;y&#39;&lt;/b&gt;&quot;\""),
        "{}",
        en.body
    );
    assert!(
        fr.body
            .contains("title=\"Billet « &lt;b&gt;&quot;x&quot; &amp; &#39;y&#39;&lt;/b&gt; »\""),
        "{}",
        fr.body
    );
    assert!(!en.body.contains("<b>"), "{}", en.body);
}

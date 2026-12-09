//! Rapport n° 43 (8 décembre 2026, testeur sous-agent, traductions), de
//! bout en bout : lien de langue avec une espace ou un accent,
//! `{{request.target}}`, `Vary`, isolement bidirectionnel des paramètres.
//! Application et aides reprises de `i18n.rs`.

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
        "<!doctype html><html lang=\"{{request.lang}}\"><head><title>{{t 'app.name'}}</title></head><body><a id=\"fr\" href=\"/_lingot/lang/fr?then={{request.path}}\">{{t 'lang.fr'}}</a><a id=\"en\" href=\"/_lingot/lang/en?then={{request.path}}\">{{t 'lang.en'}}</a><a id=\"tg\" href=\"/_lingot/lang/en?then={{request.target}}\">{{t 'lang.en'}}</a><main>{{> content}}</main></body></html>",
    ),
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>{{t 'login.go'}}</button></form>",
    ),
    (
        "home.html",
        "{{#each posts.rows as p}}<p id=\"p{{p.id}}\" title=\"{{t 'post.title' title=p.title}}\">{{t 'post.likes' count=p.likes}} | {{t 'post.meta' price=p.price at=p.at}}</p><span id=\"t{{p.id}}\">{{t 'post.title' title=p.title}} | {{t 'post.likes' count=p.likes}}</span>{{else}}<p id=\"empty\">{{t 'home.empty'}}</p>{{/each}}<form lingot-action=\"add_post\"><input name=\"title\"><input name=\"likes\"><input name=\"price\"><input name=\"at\"><button>{{t 'home.add'}}</button></form>",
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
    let dir = std::env::temp_dir().join(format!("lingot-web-r43-{}-{name}", std::process::id()));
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

/// Défaut 2 : un chemin avec une espace ou un caractère non ASCII est
/// réencodé, plus jamais remplacé par `/` ; la redirection ouverte reste
/// impossible.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_language_link_keeps_spaces_and_accents_never_leaves_the_site() {
    let s = start("then").await;
    for (then, want) in [
        ("/u/%C3%A9lodie", "/u/%C3%A9lodie"),
        ("%2Fu%2F%C3%A9lodie", "/u/%C3%A9lodie"),
        ("/a%20b", "/a%20b"),
        ("/a+b", "/a%20b"),
        ("%2Fsearch%3Fq%3Da%2520b%26x%3D1", "/search?q=a%20b&x=1"),
        ("/%EF%BC%8Fevil.example", "/%EF%BC%8Fevil.example"),
        ("/%C2%A0/evil.example", "/%C2%A0/evil.example"),
    ] {
        let r = send(s.port, "GET", &format!("/_lingot/lang/en?then={then}"), &[], "").await;
        assert_eq!((r.status, r.header("location")), (303, Some(want)), "{then}");
    }
    // Les cas du testeur : toujours `/`.
    for then in [
        "//evil.example/",
        "%2F%2Fevil.example",
        "/%5Cevil.example",
        "/%5C/evil.example",
        "/%09/evil.example",
        "%09//evil.example",
        "/%0D%0ASet-Cookie:%20x=1",
        "/%C2%85/evil",
        "https://evil.example/",
        "https:%2F%2Fevil.example",
        "javascript:alert(1)",
        "%EF%BC%8F%2Fevil.example",
        "%EF%BC%8F%EF%BC%8Fevil.example",
        "%20//evil.example",
        "",
    ] {
        let r = send(s.port, "GET", &format!("/_lingot/lang/en?then={then}"), &[], "").await;
        assert_eq!((r.status, r.header("location")), (303, Some("/")), "{then}");
    }
}

/// `{{request.target}}` : chemin et chaîne de requête, pour revenir sur la
/// même recherche après un changement de langue.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn request_target_carries_the_query_string() {
    let s = start("target").await;
    let r = send(s.port, "GET", "/login?next=%2Fa%20b&x=1", &[], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    let href = |id: &str| {
        let key = format!("id=\"{id}\" href=\"");
        let at = r.body.find(&key).unwrap() + key.len();
        r.body[at..].split('"').next().unwrap().to_string()
    };
    assert_eq!(href("en"), "/_lingot/lang/en?then=%2Flogin");
    let target = href("tg");
    assert_eq!(target, "/_lingot/lang/en?then=%2Flogin%3Fnext%3D%252Fa%2520b%26x%3D1");
    let r = send(s.port, "GET", &target, &[], "").await;
    assert_eq!(r.header("location"), Some("/login?next=%2Fa%20b&x=1"));
}

/// Défaut 6 : une page d'une application à deux langues dit de quoi elle
/// dépend.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_multilingual_page_varies_on_cookie_and_accept_language() {
    let s = start("vary").await;
    for path in ["/", "/login", "/nothing/here"] {
        let r = send(s.port, "GET", path, &[], "").await;
        // Rapport n° 47 (9 décembre 2026), changement délibéré : une page
        // varie aussi selon `Accept-Encoding` (gzip) ; deux lignes `Vary`
        // forment une seule liste (RFC 9110, § 5.3). On les lit toutes.
        let vary: Vec<&str> = r.head.lines().filter_map(|l| l.strip_prefix("vary: ")).collect();
        assert!(vary.contains(&"Cookie, Accept-Language"), "{path}: {}", r.head);
        assert!(r.header("content-language").is_some(), "{path}");
    }
}

/// Défaut 5 : un paramètre texte est isolé (FSI, PDI) dans le contenu d'un
/// élément ; un U+202E ne retourne pas la suite du message. Pas dans un
/// attribut.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_text_parameter_is_isolated_in_element_content() {
    let s = start("bidi").await;
    add_post(s.port, "\u{202e}gnp.exe", 2, "1", "2026-12-08T13:05:00Z").await;
    let en = send(s.port, "GET", "/", &[("accept-language", "en")], "").await;
    assert_eq!(en.text_of("t1"), "Post \"\u{2068}\u{202e}gnp.exe\u{2069}\" | 2 likes");
    // Nombres et dates : écrits par Lingot, sans marque.
    assert!(
        en.text_of("p1").starts_with("2 likes | €1.00, December 8, 2026"),
        "{}",
        en.body
    );
    // Attribut : la valeur telle quelle, échappée.
    assert!(
        en.body.contains("title=\"Post &quot;\u{202e}gnp.exe&quot;\""),
        "{}",
        en.body
    );
}

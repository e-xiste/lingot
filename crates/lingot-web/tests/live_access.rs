//! Qui est prévenu par le direct, et qui peut ouvrir un flux (rapport n° 24),
//! de bout en bout par HTTP : inscriptions, connexions et formulaires passent
//! par les mêmes routes qu'un navigateur.
//!
//! 1. L'inscription d'un tiers ne prévient que les pages qui lisent vraiment
//!    `auth_user`.
//! 2. Le flux d'une page qui exige une session exige une session ; un chemin
//!    qui n'est pas une page n'a pas de flux en `serve` ; `page` est borné.
//! 3. Un mot de passe changé, une déconnexion : seuls les flux du compte sont
//!    prévenus, et ceux d'une page à session se terminent.

use lingot_store::Store;
use lingot_web::app::App;
use lingot_web::live::{MAX_PAGE_PATH, QUIET};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const SECRET: &str = "s3cret-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);
const JSON: (&str, &str) = ("content-type", "application/json");
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

const TOML: &str = "name = \"acces\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table items (id id primary key, owner id not null references auth_user(id) on delete cascade, n int not null);

action add_item(n int) as
begin
  insert into items (owner, n) values (session.user_id, :n);
end;
policy add_item: authenticated;

action change_password(password text) as begin auth_set_password(session.user_id, :password); end;
policy change_password: authenticated;

action setpw(u id, password text) as begin auth_set_password(:u, :password); end;
policy setpw: operator;
expose action setpw as post \"/_t/setpw\";

view my_items() as
  select i.id, i.n as name from items i where i.owner = session.user_id order by i.id limit 50;
policy my_items: authenticated;
view all_items() as select i.id, i.n as name from items i order by i.id limit 50 scan (items);
policy all_items: public;
view me() as select u.id, u.email as name from auth_user u where u.id = session.user_id limit 1;
policy me: authenticated;

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/mine\" () load l = my_items() render \"list.html\";
page \"/private\" () authenticated render \"zone.html\";
page \"/hello\" () render \"hello.html\";
page \"/me\" () load l = me() render \"list.html\";
page \"/public\" () load l = all_items() render \"list.html\";
page \"/settings\" () authenticated render \"settings.html\";
";

const TEMPLATES: [(&str, &str); 6] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\" lingot-then=\"/hello\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/hello\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "list.html",
        "<ul lingot-live>{{#each l.rows as x}}<li>{{x.name}}</li>{{/each}}</ul>",
    ),
    ("zone.html", "<p lingot-live>ok</p>"),
    (
        "hello.html",
        "<p lingot-live>{{#if session.user_id}}in{{else}}out{{/if}}</p>",
    ),
    (
        "settings.html",
        "<form lingot-action=\"auth_logout\" lingot-then=\"/login\"><button>out</button></form><form lingot-action=\"add_item\"><input name=\"n\"><button>ok</button></form><form lingot-action=\"change_password\"><input name=\"password\"><button>ok</button></form>",
    ),
];

struct Served {
    port: u16,
    app: Arc<App>,
    dir: PathBuf,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// `dev` : faux pour `lingot serve`, vrai pour `lingot dev`.
async fn start(name: &str, dev: bool) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-live-access-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, dev, Some(SECRET.to_string())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served { port, app, dir, server }
}

// ---- Client HTTP ----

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
    // Une réponse qui ne finit pas (un flux ouvert là où un refus était
    // attendu) est lue cinq secondes : le test échoue, il ne reste pas pendu.
    if let Ok(read) = tokio::time::timeout(Duration::from_secs(5), s.read_to_end(&mut raw)).await {
        read.unwrap();
    }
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

/// Inscrit un compte par le formulaire ; rend son cookie de session.
async fn signup(port: u16, email: &str) -> String {
    let page = send(port, "GET", "/signup", &[], "").await;
    assert_eq!(page.status, 200, "{}", page.body);
    let anon = page.cookie("lingot_anon").expect("anonymous cookie");
    let body = format!(
        "_csrf={}&_back=%2Fsignup&email={email}&password=motdepasse",
        page.hidden("_csrf")
    );
    let cookie = format!("lingot_anon={anon}");
    let done = send(
        port,
        "POST",
        "/_action/auth_signup",
        &[FORM, ("cookie", &cookie)],
        &body,
    )
    .await;
    assert_eq!(done.status, 303, "{} {}", done.head, done.body);
    format!("lingot_session={}", done.cookie("lingot_session").expect("a session"))
}

/// Une seconde session du même compte, par le formulaire de connexion.
async fn login(port: u16, email: &str) -> String {
    let page = send(port, "GET", "/login", &[], "").await;
    let anon = page.cookie("lingot_anon").expect("anonymous cookie");
    let body = format!(
        "_csrf={}&_back=%2Flogin&email={email}&password=motdepasse",
        page.hidden("_csrf")
    );
    let cookie = format!("lingot_anon={anon}");
    let done = send(port, "POST", "/_action/auth_login", &[FORM, ("cookie", &cookie)], &body).await;
    assert_eq!(done.status, 303, "{} {}", done.head, done.body);
    format!("lingot_session={}", done.cookie("lingot_session").expect("a session"))
}

/// Envoie un formulaire de la page `/settings` avec la session `cookie`.
async fn form(port: u16, cookie: &str, action: &str, fields: &str) -> Resp {
    let shown = send(port, "GET", "/settings", &[("cookie", cookie)], "").await;
    assert_eq!(shown.status, 200, "{}", shown.head);
    let body = format!("_csrf={}&_back=%2Fsettings&{fields}", shown.hidden("_csrf"));
    let path = format!("/_action/{action}");
    send(port, "POST", &path, &[FORM, ("cookie", cookie)], &body).await
}

/// Le statut de la réponse à l'ouverture d'un flux qui est refusé.
async fn refusal(port: u16, query: &str, cookie: Option<&str>) -> Resp {
    let headers: Vec<(&str, &str)> = cookie.iter().map(|c| ("cookie", *c)).collect();
    let r = send(port, "GET", &format!("/_lingot/live{query}"), &headers, "").await;
    assert_ne!(r.header("content-type"), Some("text/event-stream"), "{}", r.head);
    assert!(!r.body.contains("retry:") && !r.body.contains("data:"), "{}", r.body);
    r
}

fn page_query(path: &str) -> String {
    format!("?page={}", path.replace('/', "%2F"))
}

/// Un flux du direct ouvert pour une page.
struct Stream {
    tcp: tokio::net::TcpStream,
    seen: String,
}

impl Stream {
    async fn open(port: u16, path: &str, cookie: Option<&str>) -> Stream {
        let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let mut req = format!(
            "GET /_lingot/live{} HTTP/1.1\r\nhost: localhost:{port}\r\n",
            page_query(path)
        );
        if let Some(c) = cookie {
            req.push_str(&format!("cookie: {c}\r\n"));
        }
        req.push_str("\r\n");
        tcp.write_all(req.as_bytes()).await.unwrap();
        let mut s = Stream {
            tcp,
            seen: String::new(),
        };
        let began = Instant::now();
        while !s.seen.contains("retry: 2000") {
            assert!(began.elapsed() < Duration::from_secs(5), "no stream: {:?}", s.seen);
            s.read(Duration::from_millis(50)).await;
        }
        assert!(s.seen.starts_with("HTTP/1.1 200"), "{:?}", s.seen);
        assert!(s.seen.to_lowercase().contains("content-type: text/event-stream"));
        s
    }

    async fn read(&mut self, d: Duration) {
        let mut buf = [0u8; 1024];
        if let Ok(n) = tokio::time::timeout(d, self.tcp.read(&mut buf)).await {
            let n = n.unwrap();
            if n == 0 {
                tokio::time::sleep(d.min(Duration::from_millis(20))).await;
            }
            self.seen.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
    }

    fn signals(&self) -> usize {
        self.seen.matches("data: 1").count()
    }

    /// Le serveur a-t-il terminé le flux (dernier morceau du corps) ?
    fn ended(&self) -> bool {
        self.seen.ends_with("0\r\n\r\n")
    }

    /// Écoute pendant `d` ; rend le nombre de signaux reçus depuis l'ouverture.
    async fn listen(&mut self, d: Duration) -> usize {
        let until = Instant::now() + d;
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            self.read(left).await;
        }
        self.signals()
    }

    /// Attend le `n`-ième signal.
    async fn wait(&mut self, n: usize) {
        let began = Instant::now();
        while self.signals() < n {
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "signal {n} never came: {:?}",
                self.seen
            );
            self.read(Duration::from_millis(100)).await;
        }
    }

    /// Attend que le serveur termine le flux.
    async fn wait_end(&mut self) {
        let began = Instant::now();
        while !self.ended() {
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "the stream is still open: {:?}",
                self.seen
            );
            self.read(Duration::from_millis(100)).await;
        }
    }
}

/// Le délai du direct, et de quoi laisser arriver un signal retenu.
const AFTER_QUIET: Duration = Duration::from_millis(QUIET.as_millis() as u64 + 500);
/// Assez pour qu'un signal levé arrive.
const SOON: Duration = Duration::from_millis(400);

// ---- 1.1 Inscription d'un tiers ----

#[tokio::test(flavor = "multi_thread")]
async fn a_signup_tells_only_the_pages_that_really_read_the_accounts() {
    let s = start("signup", false).await;
    let port = s.port;
    let ana = signup(port, "ana%40example.org").await;
    let c = Some(ana.as_str());
    // Pages de compte qui ne lisent pas `auth_user` : vue `authenticated`
    // filtrée par `session.user_id`, page `authenticated` sans `load`,
    // gabarit qui lit `session.user_id`.
    let mut mine = Stream::open(port, "/mine", c).await;
    let mut private = Stream::open(port, "/private", c).await;
    let mut hello = Stream::open(port, "/hello", c).await;
    let mut hello_anon = Stream::open(port, "/hello", None).await;
    let mut public = Stream::open(port, "/public", None).await;
    // Une page dont la vue lit `auth_user`.
    let mut me = Stream::open(port, "/me", c).await;

    // Un tiers s'inscrit, trois fois.
    for who in ["bob", "cy", "dan"] {
        signup(port, &format!("{who}%40example.org")).await;
    }
    me.wait(1).await;
    assert_eq!(mine.listen(AFTER_QUIET).await, 0, "{:?}", mine.seen);
    assert_eq!(private.listen(SOON).await, 0, "{:?}", private.seen);
    assert_eq!(hello.listen(SOON).await, 0, "{:?}", hello.seen);
    assert_eq!(hello_anon.listen(SOON).await, 0, "{:?}", hello_anon.seen);
    assert_eq!(public.listen(SOON).await, 0, "{:?}", public.seen);

    // La page de compte reste prévenue des écritures dans la table qu'elle lit.
    let done = form(port, &ana, "add_item", "n=7").await;
    assert_eq!(done.status, 303, "{}", done.body);
    mine.wait(1).await;
    public.wait(1).await;
    let told = me.listen(AFTER_QUIET).await;
    assert_eq!(me.listen(SOON).await, told, "{:?}", me.seen);
    assert_eq!(private.listen(SOON).await, 0, "{:?}", private.seen);
}

// ---- 1.2 et 1.4 Qui peut ouvrir un flux ----

#[tokio::test(flavor = "multi_thread")]
async fn the_stream_of_a_page_that_asks_for_a_session_asks_for_one() {
    let s = start("open", false).await;
    let port = s.port;
    let ana = signup(port, "ana%40example.org").await;

    // Anonyme, ou cookie qui n'est pas une session : 401, aucun flux.
    let fake = format!("lingot_session={}", "A".repeat(43));
    for path in ["/mine", "/private", "/me", "/settings"] {
        // Le rendu renvoie ce même visiteur à la connexion.
        assert_eq!(send(port, "GET", path, &[], "").await.status, 303, "{path}");
        for cookie in [None, Some(fake.as_str())] {
            let r = refusal(port, &page_query(path), cookie).await;
            assert_eq!(r.status, 401, "{path}: {}", r.head);
            assert_eq!(r.header("x-lingot-error"), Some("unauthenticated"));
            assert_eq!(r.header("cache-control"), Some("no-store"));
        }
    }
    // Aucune place prise par un refus.
    assert_eq!(s.app.live_streams.load(Ordering::Relaxed), 0);

    // Avec une session : le flux, et il est prévenu.
    let mut mine = Stream::open(port, "/mine", Some(&ana)).await;
    let _private = Stream::open(port, "/private", Some(&ana)).await;
    // Une page publique s'ouvre sans session.
    let mut public = Stream::open(port, "/public", None).await;
    let _hello = Stream::open(port, "/hello", None).await;
    assert_eq!(form(port, &ana, "add_item", "n=1").await.status, 303);
    mine.wait(1).await;
    public.wait(1).await;
    assert_eq!(s.app.live_streams.load(Ordering::Relaxed), 4);
    // Un seul compte écoute, quel que soit le nombre de ses flux.
    assert_eq!(s.app.hub.accounts_listening(), 1);

    // En `serve`, un chemin qui n'est pas une page, ou pas de `page` : 404.
    for query in [
        "",
        "?other=1",
        "?page=",
        "?page=%2Fnope",
        "?page=%2F_lingot%2Fhealth",
        "?page=%2F_t%2Fsetpw",
        "?page=%2F_action%2Fadd_item",
        "?page=%ff",
    ] {
        let r = refusal(port, query, Some(&ana)).await;
        assert_eq!(r.status, 404, "{query}: {}", r.head);
    }
    // `page` est borné : 400 au-delà, le chemin n'est pas même cherché.
    let long = format!("?page=%2F{}", "a".repeat(MAX_PAGE_PATH));
    let r = refusal(port, &long, Some(&ana)).await;
    assert_eq!(r.status, 400, "{}", r.head);
    assert_eq!(r.header("x-lingot-error"), Some("invalid_param"));
    let at_most = format!("?page=%2F{}", "a".repeat(MAX_PAGE_PATH - 1));
    assert_eq!(refusal(port, &at_most, None).await.status, 404);
    assert_eq!(s.app.live_streams.load(Ordering::Relaxed), 4);

    // Plus de flux « toute écriture » : rien n'a fui vers la page publique
    // que ce que sa table a reçu.
    assert_eq!(public.listen(AFTER_QUIET).await, 1, "{:?}", public.seen);
}

#[tokio::test(flavor = "multi_thread")]
async fn in_dev_a_stream_opens_on_an_unknown_path_but_not_on_a_page_that_asks_for_a_session() {
    let s = start("dev", true).await;
    let port = s.port;
    let ana = signup(port, "ana%40example.org").await;
    assert_eq!(refusal(port, &page_query("/mine"), None).await.status, 401);
    let long = format!("?page=%2F{}", "a".repeat(MAX_PAGE_PATH));
    assert_eq!(refusal(port, &long, None).await.status, 400);
    // Chemin inconnu : un flux, qui ne reçoit pas les écritures...
    let mut lost = Stream::open(port, "/soon", None).await;
    let mut mine = Stream::open(port, "/mine", Some(&ana)).await;
    assert_eq!(form(port, &ana, "add_item", "n=1").await.status, 303);
    mine.wait(1).await;
    assert_eq!(lost.listen(AFTER_QUIET).await, 0, "{:?}", lost.seen);
    // ... mais le rechargement, puis les tables de la page née à ce chemin.
    let more = "page \"/soon\" () load l = all_items() render \"list.html\";\n";
    std::fs::write(s.dir.join("app.lingot"), format!("{SOURCE}{more}")).unwrap();
    lingot_web::reload(&s.app, &s.dir).unwrap();
    lost.wait(1).await;
    let told = lost.listen(AFTER_QUIET).await;
    assert_eq!(form(port, &ana, "add_item", "n=2").await.status, 303);
    lost.wait(told + 1).await;

    // Une page née à ce chemin qui exige une session : le flux anonyme ouvert
    // avant elle ne reçoit pas ses écritures.
    let mut early = Stream::open(port, "/later", None).await;
    let more = "page \"/later\" () load l = my_items() render \"list.html\";\n";
    std::fs::write(s.dir.join("app.lingot"), format!("{SOURCE}{more}")).unwrap();
    lingot_web::reload(&s.app, &s.dir).unwrap();
    early.wait(1).await;
    let told = early.listen(AFTER_QUIET).await;
    assert_eq!(form(port, &ana, "add_item", "n=3").await.status, 303);
    mine.wait(2).await;
    assert_eq!(early.listen(AFTER_QUIET).await, told, "{:?}", early.seen);
}

// ---- 1.3 Mot de passe changé, déconnexion ----

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_password_tells_the_streams_of_that_account_and_no_other() {
    let s = start("setpw", false).await;
    let port = s.port;
    let ana = signup(port, "ana%40example.org").await;
    let bob = signup(port, "bob%40example.org").await;
    let mut ana_mine = Stream::open(port, "/mine", Some(&ana)).await;
    let mut ana_private = Stream::open(port, "/private", Some(&ana)).await;
    let mut ana_hello = Stream::open(port, "/hello", Some(&ana)).await;
    let mut bob_mine = Stream::open(port, "/mine", Some(&bob)).await;
    let mut bob_private = Stream::open(port, "/private", Some(&bob)).await;
    let mut anon_hello = Stream::open(port, "/hello", None).await;
    assert_eq!(s.app.hub.accounts_listening(), 2);

    // L'opérateur change le mot de passe d'Ana (compte 1).
    let done = send(
        port,
        "POST",
        "/_t/setpw",
        &[OP, JSON],
        "{\"u\":1,\"password\":\"nouveau-mot\"}",
    )
    .await;
    assert_eq!(done.status, 200, "{}", done.body);
    // Ses flux sont prévenus ; ceux d'une page à session se terminent.
    ana_mine.wait(1).await;
    ana_private.wait(1).await;
    ana_hello.wait(1).await;
    ana_mine.wait_end().await;
    ana_private.wait_end().await;
    // La relecture que fait le script est renvoyée à la connexion.
    let again = send(port, "GET", "/mine", &[("cookie", &ana), ("x-lingot-live", "1")], "").await;
    assert_eq!((again.status, again.header("location")), (303, Some("/login")));
    // Et le flux ne se rouvre pas avec la session fermée.
    assert_eq!(refusal(port, &page_query("/mine"), Some(&ana)).await.status, 401);
    // Le flux d'une page publique reste ouvert, sans compte.
    assert_eq!(ana_hello.listen(AFTER_QUIET).await, 1, "{:?}", ana_hello.seen);
    assert!(!ana_hello.ended());

    // Personne d'autre n'est prévenu.
    assert_eq!(bob_mine.listen(SOON).await, 0, "{:?}", bob_mine.seen);
    assert_eq!(bob_private.listen(SOON).await, 0, "{:?}", bob_private.seen);
    assert_eq!(anon_hello.listen(SOON).await, 0, "{:?}", anon_hello.seen);
    assert!(!bob_mine.ended() && !bob_private.ended());
    assert_eq!(s.app.hub.accounts_listening(), 1);
    // Le flux de Bob vit toujours.
    assert_eq!(form(port, &bob, "add_item", "n=1").await.status, 303);
    bob_mine.wait(1).await;

    // Bob change son propre mot de passe par un formulaire : même chose.
    let done = form(port, &bob, "change_password", "password=autre-mot-de-passe").await;
    assert_eq!(done.status, 303, "{}", done.body);
    bob_private.wait(1).await;
    bob_private.wait_end().await;
    bob_mine.wait_end().await;
    assert_eq!(anon_hello.listen(SOON).await, 0, "{:?}", anon_hello.seen);
    assert_eq!(s.app.hub.accounts_listening(), 0);
    drop((ana_hello, anon_hello));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_logout_tells_the_streams_of_that_account_and_no_other() {
    let s = start("logout", false).await;
    let port = s.port;
    let ana = signup(port, "ana%40example.org").await;
    let ana_phone = login(port, "ana%40example.org").await;
    let bob = signup(port, "bob%40example.org").await;
    // Deux onglets de la même session, une autre session du compte, un autre
    // compte.
    let mut tab1 = Stream::open(port, "/mine", Some(&ana)).await;
    let mut tab2 = Stream::open(port, "/private", Some(&ana)).await;
    let mut phone = Stream::open(port, "/mine", Some(&ana_phone)).await;
    let mut other = Stream::open(port, "/mine", Some(&bob)).await;

    let out = form(port, &ana, "auth_logout", "_then=%2Flogin").await;
    assert_eq!((out.status, out.header("location")), (303, Some("/login")));
    // Les onglets de la session fermée : prévenus, puis terminés.
    tab1.wait(1).await;
    tab2.wait(1).await;
    tab1.wait_end().await;
    tab2.wait_end().await;
    assert_eq!(send(port, "GET", "/mine", &[("cookie", &ana)], "").await.status, 303);
    // L'autre session du compte : prévenue (elle relit, sa page ne change
    // pas), et son flux reste ouvert.
    phone.wait(1).await;
    assert_eq!(phone.listen(AFTER_QUIET).await, 1, "{:?}", phone.seen);
    assert!(!phone.ended());
    assert_eq!(
        send(port, "GET", "/mine", &[("cookie", &ana_phone)], "").await.status,
        200
    );
    // L'autre compte : rien.
    assert_eq!(other.listen(SOON).await, 0, "{:?}", other.seen);
    assert!(!other.ended());
}

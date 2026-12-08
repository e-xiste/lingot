//! Recherche plein texte (8 décembre 2026), de bout en bout avec de vrais
//! comptes (inscription par formulaire, session, jeton d'API), sur un port
//! éphémère.
//!
//! Bob et Mallory tiennent chacun un carnet. Bob trouve ses notes par mots,
//! sans accents ni casse, le dernier mot comme début de mot ; jamais celles
//! de Mallory, qui ne peut pas chercher dans le carnet de Bob. Une
//! modification et une suppression se voient dans la recherche suivante, et
//! la page de recherche est tenue à jour en direct. Une table déjà remplie
//! reçoit son index de recherche par `lingot migrate`, jamais par `serve`.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    head: String,
    body: String,
}

impl Resp {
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
    fn text_of(&self, id: &str) -> Option<String> {
        let at = self.body.find(&format!(" id=\"{id}\">"))?;
        let rest = &self.body[at..];
        Some(rest[rest.find('>')? + 1..].split('<').next()?.to_string())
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

const JSON: (&str, &str) = ("content-type", "application/json");
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

const TOML: &str = "name = \"search\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n";

/// La source sans recherche : celle d'une base déjà remplie.
const BASE: &str = "
table books (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table notes (
  id id primary key,
  book_id id not null references books(id) on delete cascade,
  title text not null,
  body text not null default ''
);
table ads (
  id id primary key,
  title text not null
);
predicate owns(b id) as exists (select 1 from books x where x.id = :b and x.owner = session.user_id);
predicate owns_note(n id) as
  exists (select 1 from notes x join books b on b.id = x.book_id where x.id = :n and b.owner = session.user_id);

action new_book(name text) as
begin
  let b = insert into books (name) values (:name) returning id;
  return :b as id;
end;
policy new_book: authenticated;
expose action new_book as post \"/api/books\";

action add_note(book_id id, title text, body text = '') as
begin
  let n = insert into notes (book_id, title, body) values (:book_id, :title, :body) returning id;
  return :n as id;
end;
policy add_note: owns(:book_id);
expose action add_note as post \"/api/notes\";

action edit_note(id id, title text, body text = '') as
begin
  update notes set title = :title, body = :body where id = :id;
end;
policy edit_note: owns_note(:id);
expose action edit_note as put \"/api/notes/{id}\";

action remove_note(id id) as
begin
  delete from notes where id = :id;
end;
policy remove_note: owns_note(:id);
expose action remove_note as delete \"/api/notes/{id}\";

view me() returns one as
  select u.id from auth_user u where u.id = session.user_id;
policy me: authenticated;
expose view me as get \"/api/me\";

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/settings\" () render \"settings.html\";
";

/// Ce que la recherche ajoute à la source.
const SEARCH: &str = "
view find(book_id id, q text = null) as
  select n.id, n.title from notes n
  where n.book_id = :book_id and matches(n.title, n.body, :q)
  order by rank desc, n.id desc
  page 2;
policy find: owns(:book_id);
expose view find as get \"/api/books/{book_id}/search\";

view find_ads(q text) as
  select a.id, a.title from ads a
  where matches(a.title, :q)
  order by a.id desc
  limit 20;
policy find_ads: public;
expose view find_ads as get \"/api/ads\";

page \"/books/{book_id}/search\" (book_id id, q text = null, cursor text = null)
  load found = find(book_id => :book_id, q => :q, cursor => :cursor)
  render \"search.html\";
";

const TEMPLATES: [(&str, &str); 4] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\" lingot-then=\"/settings\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/settings\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "settings.html",
        "{{#if request.result.token}}<code id=\"t\">{{request.result.token}}</code>{{/if}}<form lingot-action=\"auth_create_token\" lingot-then=\"/settings\"><input name=\"label\"><button>ok</button></form>",
    ),
    (
        "search.html",
        "<html><body><form method=\"get\" action=\"/books/{{params.book_id}}/search\"><input name=\"q\" value=\"{{params.q}}\"></form><ul lingot-live>{{#each found.rows as n}}<li>{{n.title}}</li>{{else}}<li>none</li>{{/each}}</ul></body></html>",
    ),
];

struct Served {
    port: u16,
    dir: PathBuf,
    store: Arc<Store>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Served {
    /// Arrête le serveur et rend la base, sans effacer le dossier.
    async fn stop(mut self) {
        self.server.abort();
        let _ = (&mut self.server).await;
        // Ferme la base même si une tâche du serveur la tient encore.
        self.store.close().unwrap();
        self.dir = PathBuf::new();
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        if !self.dir.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

fn write_app(dir: &Path, source: &str) {
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), source).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
}

fn fresh_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-web-search-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Sert la source de `dir` sur un port éphémère, sans migrer.
async fn serve(dir: PathBuf) -> Served {
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store.clone(), program, None, false, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served {
        port,
        dir,
        store,
        server,
    }
}

async fn form(port: u16, page: &str, cookie: Option<&str>, action: &str, fields: &str) -> Resp {
    let headers: Vec<(&str, &str)> = cookie.iter().map(|c| ("cookie", *c)).collect();
    let shown = send(port, "GET", page, &headers, "").await;
    assert_eq!(shown.status, 200, "{page}: {}", shown.head);
    let anon;
    let cookie = match cookie {
        Some(c) => c,
        None => {
            anon = format!("lingot_anon={}", shown.cookie("lingot_anon").expect("anonymous cookie"));
            &anon
        }
    };
    let back = page.replace('/', "%2F");
    let body = format!("_csrf={}&_back={back}&{fields}", shown.hidden("_csrf"));
    send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[FORM, ("cookie", cookie)],
        &body,
    )
    .await
}

/// Un vrai compte, inscrit par le formulaire : (en-tête `Authorization`
/// d'un jeton d'API, cookie de session).
async fn account(port: u16, name: &str) -> (String, String) {
    let r = form(
        port,
        "/signup",
        None,
        "auth_signup",
        &format!("email={name}%40example.org&password=motdepasse"),
    )
    .await;
    let session = format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    );
    let made = form(port, "/settings", Some(&session), "auth_create_token", "label=api").await;
    assert_eq!(made.status, 303, "{}", made.head);
    let flash = format!("{session}; lingot_flash={}", made.cookie("lingot_flash").unwrap());
    let shown = send(port, "GET", "/settings", &[("cookie", &flash)], "").await;
    let bearer = format!("Bearer {}", shown.text_of("t").expect("a token"));
    let me = send(port, "GET", "/api/me", &[("authorization", &bearer)], "").await;
    assert_eq!(me.status, 200, "{}", me.body);
    (bearer, session)
}

fn id_of(body: &str) -> u64 {
    body.split("\"id\":")
        .nth(1)
        .unwrap_or_else(|| panic!("{body}"))
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap()
}

async fn call(port: u16, method: &str, bearer: &str, path: &str, body: &str) -> Resp {
    send(port, method, path, &[JSON, ("authorization", bearer)], body).await
}

/// Les titres trouvés, toutes pages lues, et le statut de la première.
async fn search(port: u16, bearer: &str, book: u64, q: &str) -> (u16, Vec<String>) {
    let mut titles = Vec::new();
    let mut cursor = String::new();
    loop {
        let path = format!("/api/books/{book}/search?q={}{cursor}", q.replace(' ', "%20"));
        let r = send(port, "GET", &path, &[("authorization", bearer)], "").await;
        if r.status != 200 {
            return (r.status, titles);
        }
        titles.extend(
            r.body
                .split("\"title\":\"")
                .skip(1)
                .map(|x| x.split('"').next().unwrap().to_string()),
        );
        match r.body.split("\"next_cursor\":\"").nth(1) {
            Some(c) => cursor = format!("&cursor={}", c.split('"').next().unwrap()),
            None => return (200, titles),
        }
    }
}

async fn note(port: u16, bearer: &str, book: u64, title: &str, body: &str) -> u64 {
    let r = call(
        port,
        "POST",
        bearer,
        "/api/notes",
        &format!("{{\"book_id\":{book},\"title\":\"{title}\",\"body\":\"{body}\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    id_of(&r.body)
}

fn v(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|x| x.to_string()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn bob_finds_his_notes_and_never_mallorys() {
    let dir = fresh_dir("main");
    write_app(&dir, &format!("{BASE}{SEARCH}"));
    let s = serve(dir).await;
    let port = s.port;
    let (bob, bob_session) = account(port, "bob").await;
    let (mallory, mallory_session) = account(port, "mallory").await;
    let bb = id_of(&call(port, "POST", &bob, "/api/books", "{\"name\":\"B\"}").await.body);
    let mb = id_of(
        &call(port, "POST", &mallory, "/api/books", "{\"name\":\"M\"}")
            .await
            .body,
    );
    let n1 = note(port, &bob, bb, "Réunion d'été", "ordre du jour : budget").await;
    note(port, &bob, bb, "Budget", "budget annuel, budget de l'été").await;
    note(port, &bob, bb, "Courses", "pain, café").await;
    note(port, &mallory, mb, "Budget secret de Mallory", "été").await;

    // Bob : sans accents ni casse, le plus pertinent d'abord, deux par page.
    assert_eq!(
        search(port, &bob, bb, "BUDGET").await,
        (200, v(&["Budget", "Réunion d'été"]))
    );
    assert_eq!(
        search(port, &bob, bb, "ete").await,
        (200, v(&["Réunion d'été", "Budget"]))
    );
    // Tous les mots ; le dernier peut n'être qu'un début.
    assert_eq!(search(port, &bob, bb, "budget reu").await, (200, v(&["Réunion d'été"])));
    assert_eq!(search(port, &bob, bb, "caf").await, (200, v(&["Courses"])));
    assert_eq!(search(port, &bob, bb, "secret").await, (200, v(&[])));
    // Mallory ne cherche pas chez Bob, et ne trouve chez elle que les siennes.
    assert_eq!(search(port, &mallory, bb, "budget").await.0, 403);
    assert_eq!(
        search(port, &mallory, mb, "budget").await,
        (200, v(&["Budget secret de Mallory"]))
    );
    assert_eq!(search(port, &mallory, mb, "courses").await, (200, v(&[])));
    // Sans compte : la règle demande une session.
    let anon = send(port, "GET", &format!("/api/books/{bb}/search?q=budget"), &[], "").await;
    assert_eq!(anon.status, 401, "{}", anon.body);

    // Modification, puis suppression : la recherche suivante les voit.
    let r = call(
        port,
        "PUT",
        &bob,
        &format!("/api/notes/{n1}"),
        "{\"title\":\"Réunion d'hiver\",\"body\":\"ordre du jour\"}",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(search(port, &bob, bb, "ete").await, (200, v(&["Budget"])));
    assert_eq!(search(port, &bob, bb, "hiver").await, (200, v(&["Réunion d'hiver"])));
    // Mallory ne modifie pas la note de Bob.
    let r = call(
        port,
        "PUT",
        &mallory,
        &format!("/api/notes/{n1}"),
        "{\"title\":\"pirate\"}",
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    assert_eq!(search(port, &bob, bb, "pirate").await, (200, v(&[])));
    let r = call(port, "DELETE", &bob, &format!("/api/notes/{n1}"), "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(search(port, &bob, bb, "hiver").await, (200, v(&[])));

    // La page de recherche, et son direct : une écriture de Bob prévient
    // le flux de la page.
    let page = format!("/books/{bb}/search?q=pain");
    let r = send(port, "GET", &page, &[("cookie", &bob_session)], "").await;
    assert_eq!(r.status, 200, "{}", r.head);
    assert!(r.body.contains("<li>Courses</li>"), "{}", r.body);
    let r = send(port, "GET", &page, &[("cookie", &mallory_session)], "").await;
    assert_eq!(r.status, 403, "{}", r.head);
    assert!(!r.body.contains("Courses"), "{}", r.body);
    let mut stream = Stream::open(port, &format!("/books/{bb}/search"), &bob_session).await;
    note(port, &bob, bb, "Boulangerie", "pain complet").await;
    stream.wait(1).await;
    let r = send(port, "GET", &page, &[("cookie", &bob_session)], "").await;
    assert!(r.body.contains("<li>Boulangerie</li><li>Courses</li>"), "{}", r.body);

    // Une recherche publique, sans borne : seulement sous `public`.
    let r = send(port, "GET", "/api/ads?q=velo", &[], "").await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"rows\":[],\"next_cursor\":null}"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_filled_table_gets_its_search_index_from_migrate() {
    let dir = fresh_dir("migrate");
    // Une base écrite par la source sans recherche.
    write_app(&dir, BASE);
    let (bob, book) = {
        let s = serve(dir.clone()).await;
        let (bob, _) = account(s.port, "bob").await;
        let book = id_of(&call(s.port, "POST", &bob, "/api/books", "{\"name\":\"B\"}").await.body);
        note(s.port, &bob, book, "Ancienne note", "écrite avant la recherche").await;
        note(s.port, &bob, book, "Autre", "rien").await;
        s.stop().await;
        (bob, book)
    };
    // Le serveur est arrêté ; la source ajoute une recherche.
    write_app(&dir, &format!("{BASE}{SEARCH}"));
    let program = lingot_web::load_program(&dir).unwrap();
    {
        let store = Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap();
        // `serve` refuse et montre le plan ; `migrate` construit l'index.
        let refused = lingot_web::sync_schema(&store, &program, false).unwrap_err();
        assert!(refused.contains("rebuild indexes of notes"), "{refused}");
        lingot_web::sync_schema(&store, &program, true).unwrap();
    }
    let s = serve(dir).await;
    assert_eq!(
        search(s.port, &bob, book, "recherche avant").await,
        (200, v(&["Ancienne note"]))
    );
    assert_eq!(search(s.port, &bob, book, "ecrite").await, (200, v(&["Ancienne note"])));
}

/// Un flux du direct ouvert pour une page.
struct Stream {
    tcp: tokio::net::TcpStream,
    seen: String,
}

impl Stream {
    async fn open(port: u16, path: &str, cookie: &str) -> Stream {
        let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let req = format!(
            "GET /_lingot/live?page={} HTTP/1.1\r\nhost: localhost:{port}\r\ncookie: {cookie}\r\n\r\n",
            path.replace('/', "%2F")
        );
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

    async fn wait(&mut self, n: usize) {
        let began = Instant::now();
        while self.seen.matches("data: 1").count() < n {
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "signal {n} never came: {:?}",
                self.seen
            );
            self.read(Duration::from_millis(100)).await;
        }
    }
}

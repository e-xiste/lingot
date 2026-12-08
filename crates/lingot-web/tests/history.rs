//! Historique par ligne (8 décembre 2026), de bout en bout avec de vrais
//! comptes (inscription par formulaire, session, jeton d'API), sur un port
//! éphémère.
//!
//! Bob tient un carnet partagé avec Alice. Bob lit l'historique de sa note,
//! chaque entrée avec son auteur ; Mallory, étrangère, reçoit 403 en lecture
//! comme en écriture, et une écriture refusée ou défaite ne laisse aucune
//! entrée. La page d'historique est tenue à jour en direct.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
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

const SECRET: &str = "s3cret-de-test";
const JSON: (&str, &str) = ("content-type", "application/json");
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

const TOML: &str = "name = \"history\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table books (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table members (
  id id primary key,
  book_id id not null references books(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  unique (book_id, user_id)
);
table notes (
  id id primary key,
  book_id id not null references books(id) on delete cascade,
  title text not null
) with history;
predicate owns(b id) as exists (select 1 from books x where x.id = :b and x.owner = session.user_id);
predicate is_member(b id) as exists (select 1 from members m where m.book_id = :b and m.user_id = session.user_id);
predicate can_note(n id) as
  exists (select 1 from notes x join members m on m.book_id = x.book_id
          where x.id = :n and m.user_id = session.user_id);

action new_book(name text) as
begin
  let b = insert into books (name) values (:name) returning id;
  insert into members (book_id, user_id) values (:b, session.user_id);
  return :b as id;
end;
policy new_book: authenticated;
expose action new_book as post \"/api/books\";

action share(book_id id, who id) as
begin
  insert into members (book_id, user_id) values (:book_id, :who) on conflict do nothing;
end;
policy share: owns(:book_id);
expose action share as post \"/api/share\";

action add_note(book_id id, title text) as
begin
  let n = insert into notes (book_id, title) values (:book_id, :title) returning id;
  return :n as id;
end;
policy add_note: is_member(:book_id);
expose action add_note as post \"/api/notes\";

action rename(id id, title text) as
begin
  update notes set title = :title where id = :id;
  check length(:title) <= 20 else 'title_length';
end;
policy rename: can_note(:id);
expose action rename as put \"/api/notes/{id}\";

view note_history(id id) as
  select h.id, h.at, h.kind, h.action, u.email as author, h.title
  from history(notes) h
  left join auth_user u on u.id = h.author
  where h.row_id = :id
  order by h.id desc
  page 20;
policy note_history: can_note(:id);
expose view note_history as get \"/api/notes/{id}/history\";

page \"/notes/{id}/history\" (id id, cursor text = null)
  load changes = note_history(id => :id, cursor => :cursor)
  render \"history.html\";

view me() returns one as
  select u.id from auth_user u where u.id = session.user_id;
policy me: authenticated;
expose view me as get \"/api/me\";

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/settings\" () render \"settings.html\";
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
        "history.html",
        "<html><body><ul lingot-live>{{#each changes.rows as c}}<li>{{c.kind}} {{c.action}} {{c.author}} {{c.title}}</li>{{/each}}</ul></body></html>",
    ),
];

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

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-history-{}-{name}", std::process::id()));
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
    let app = App::with_operator(store, program, None, false, Some(SECRET.to_string())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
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
/// d'un jeton d'API, identifiant, cookie de session).
async fn account(port: u16, name: &str) -> (String, u64, String) {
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
    (bearer, id_of(&me.body), session)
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

async fn history(port: u16, bearer: &str, note: u64) -> Resp {
    send(
        port,
        "GET",
        &format!("/api/notes/{note}/history"),
        &[("authorization", bearer)],
        "",
    )
    .await
}

/// (sorte, action, auteur, titre) de chaque entrée, la plus récente d'abord.
fn entries(body: &str) -> Vec<(String, String, String, String)> {
    let field = |row: &str, k: &str| -> String {
        let key = format!("\"{k}\":");
        let at = row.find(&key).unwrap_or_else(|| panic!("{k}: {row}")) + key.len();
        let rest = &row[at..];
        match rest.strip_prefix('"') {
            Some(s) => s.split('"').next().unwrap().to_string(),
            None => rest.split([',', '}']).next().unwrap().to_string(),
        }
    };
    body.split("{\"id\":")
        .skip(1)
        .map(|row| {
            (
                field(row, "kind"),
                field(row, "action"),
                field(row, "author"),
                field(row, "title"),
            )
        })
        .collect()
}

fn e(kind: &str, action: &str, author: &str, title: &str) -> (String, String, String, String) {
    (kind.into(), action.into(), author.into(), title.into())
}

#[tokio::test(flavor = "multi_thread")]
async fn bob_reads_the_history_of_his_note_and_mallory_gets_nothing() {
    let s = start("main").await;
    let port = s.port;
    let (bob, _, bob_session) = account(port, "bob").await;
    let (alice, alice_id, _) = account(port, "alice").await;
    let (mallory, _, mallory_session) = account(port, "mallory").await;
    let book = id_of(&call(port, "POST", &bob, "/api/books", "{\"name\":\"B\"}").await.body);
    let r = call(
        port,
        "POST",
        &bob,
        "/api/share",
        &format!("{{\"book_id\":{book},\"who\":{alice_id}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = call(
        port,
        "POST",
        &bob,
        "/api/notes",
        &format!("{{\"book_id\":{book},\"title\":\"draft\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let note = id_of(&r.body);
    let rename = |who: String, title: &'static str| async move {
        call(
            port,
            "PUT",
            &who,
            &format!("/api/notes/{note}"),
            &format!("{{\"title\":\"{title}\"}}"),
        )
        .await
    };
    assert_eq!(rename(alice.clone(), "by alice").await.status, 200);
    assert_eq!(rename(bob.clone(), "by bob").await.status, 200);

    let want = vec![
        e("update", "rename", "bob@example.org", "by bob"),
        e("update", "rename", "alice@example.org", "by alice"),
        e("insert", "add_note", "bob@example.org", "draft"),
    ];
    let r = history(port, &bob, note).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(entries(&r.body), want, "{}", r.body);
    // Alice, membre, la lit aussi.
    assert_eq!(entries(&history(port, &alice, note).await.body), want);

    // Mallory : 403 en lecture (API et page), 403 en écriture.
    let r = history(port, &mallory, note).await;
    assert_eq!(r.status, 403, "{}", r.body);
    let page = format!("/notes/{note}/history");
    let r = send(port, "GET", &page, &[("cookie", &mallory_session)], "").await;
    assert_eq!(r.status, 403, "{}", r.head);
    assert!(!r.body.contains("draft"), "{}", r.body);
    let r = rename(mallory.clone(), "mallory").await;
    assert_eq!(r.status, 403, "{}", r.body);
    // Une écriture défaite (le `check` après l'`update`) non plus.
    let r = rename(bob.clone(), "a title far too long to keep").await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("title_length"), "{}", r.body);
    // Aucune entrée de plus.
    assert_eq!(entries(&history(port, &bob, note).await.body), want);

    // La page, et son direct : une écriture d'Alice prévient le flux de Bob.
    let r = send(port, "GET", &page, &[("cookie", &bob_session)], "").await;
    assert_eq!(r.status, 200, "{}", r.head);
    assert!(
        r.body.contains("update rename alice@example.org by alice"),
        "{}",
        r.body
    );
    let mut stream = Stream::open(port, &page, &bob_session).await;
    assert_eq!(rename(alice.clone(), "live").await.status, 200);
    stream.wait(1).await;
    let r = send(port, "GET", &page, &[("cookie", &bob_session)], "").await;
    assert!(r.body.contains("update rename alice@example.org live"), "{}", r.body);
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

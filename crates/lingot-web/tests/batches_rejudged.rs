//! Rapport n° 35 du testeur (7 décembre 2026), M1 : `in batches` rejuge la
//! règle d'accès de l'action à chaque lot, dans la transaction du lot, pour
//! le compte d'origine. Mallory, retirée de la liste de Bob pendant son
//! travail, n'écrit plus une ligne et ne copie plus rien de ce que Bob écrit
//! ensuite ; le travail finit `failed`, raison `forbidden`. De bout en bout,
//! avec de vrais comptes.

use lingot_exec::batches::{self, BatchJob, FORBIDDEN};
use lingot_exec::jobs::State;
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
const OP: (&str, &str) = ("x-test-token", SECRET);
const JSON: (&str, &str) = ("content-type", "application/json");
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

const TOML: &str = "name = \"m1\"\n[server]\nport = 8080\nmax_rows_read = 5000000\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SRC: &str = "
enum mrole ('reader', 'editor', 'owner');
table lists (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  name text not null
);
table members (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  role mrole not null,
  unique (list_id, user_id)
);
table entries (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  title text not null
);
table snap (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  title text not null
);
predicate is_member(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id);
predicate is_editor(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id and m.role in ('editor', 'owner'));
predicate owns(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id and m.role = 'owner');

action new_list(name text) as
begin
  let l = insert into lists (owner, name) values (session.user_id, :name) returning id;
  insert into members (list_id, user_id, role) values (:l, session.user_id, 'owner');
  return :l as id;
end;
policy new_list: authenticated;
expose action new_list as post \"/api/lists\";

action fill(list_id id) as
begin
  insert into entries (list_id, title) select :list_id, 'entry' from generate_series(1, 1000) g;
end;
policy fill: owns(:list_id);
expose action fill as post \"/api/fill\";

action share(list_id id, who id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  insert into members (list_id, user_id, role) values (:list_id, :who, :role) on conflict do nothing;
end;
policy share: owns(:list_id);
expose action share as post \"/api/share\";

action unshare(list_id id, who id) as
begin
  delete from members where list_id = :list_id and user_id = :who;
end;
policy unshare: owns(:list_id);
expose action unshare as post \"/api/unshare\";

action retitle_all(list_id id, title text) as
begin
  update entries set title = :title where list_id = :list_id in batches;
end;
policy retitle_all: is_editor(:list_id);
expose action retitle_all as post \"/api/retitle_all\";

action copy_out(src id) as
begin
  insert into snap (title) select e.title from entries e where e.list_id = :src in batches;
end;
policy copy_out: is_member(:src);
expose action copy_out as post \"/api/copy_out\";

action edit_entry(id id, title text) as
begin
  update entries set title = :title where id = :id;
end;
policy edit_entry: exists (select 1 from entries e join members m on m.list_id = e.list_id where e.id = :id and m.user_id = session.user_id and m.role = 'owner');
expose action edit_entry as post \"/api/edit_entry\";

view me() returns one as
  select u.id from auth_user u where u.id = session.user_id;
policy me: authenticated;
expose view me as get \"/api/me\";

view last_entry(l id) returns one as
  select max(e.id) as id from entries e where e.list_id = :l;
policy last_entry: operator;
expose view last_entry as get \"/_test/last/{l}\";

view titled(t text) returns one as
  select count(*) as n from entries e where e.title = :t;
policy titled: operator;
expose view titled as get \"/_test/entries/{t}\";

view copied(t text) returns one as
  select count(*) as n from snap s where s.title = :t;
policy copied: operator;
expose view copied as get \"/_test/snap/{t}\";

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/settings\" () render \"settings.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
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

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-m1-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SRC).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 64 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, Some(SECRET.to_string())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served { port, app, dir, server }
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
/// d'un jeton d'API, identifiant).
async fn account(port: u16, name: &str) -> (String, u64) {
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
    (bearer, id_of(&me.body))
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

async fn post(port: u16, bearer: &str, path: &str, body: &str) -> Resp {
    send(port, "POST", path, &[JSON, ("authorization", bearer)], body).await
}

async fn seen(port: u16, path: &str) -> String {
    let r = send(port, "GET", path, &[OP], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body
}

fn jobs_of(app: &App, action: &str) -> Vec<BatchJob> {
    batches::recent(&app.store.read().unwrap(), 1000)
        .unwrap()
        .into_iter()
        .filter(|j| j.action == action)
        .collect()
}

/// Attend que les travaux de l'action soient clos, et rend le premier.
async fn settled(app: &App, action: &str) -> BatchJob {
    let began = Instant::now();
    loop {
        let jobs = jobs_of(app, action);
        if !jobs.is_empty() && jobs.iter().all(|j| j.state != State::Pending) {
            return jobs[0].clone();
        }
        assert!(began.elapsed() < Duration::from_secs(60), "{jobs:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Nombre lu par une vue `operator` : `{"n":...}`.
async fn n_of(port: u16, path: &str) -> u64 {
    let body = seen(port, path).await;
    body.split("\"n\":")
        .nth(1)
        .unwrap_or_else(|| panic!("{body}"))
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap()
}

/// Bob, une liste de 40 000 entrées, Mallory membre (`role`).
async fn scene(port: u16, role: &str) -> (String, String, u64, u64) {
    let (bob, _) = account(port, "bob").await;
    let (mallory, mallory_id) = account(port, "mallory").await;
    let list = id_of(&post(port, &bob, "/api/lists", "{\"name\":\"B\"}").await.body);
    for _ in 0..40 {
        let r = post(port, &bob, "/api/fill", &format!("{{\"list_id\":{list}}}")).await;
        assert_eq!(r.status, 200, "{}", r.body);
    }
    let r = post(
        port,
        &bob,
        "/api/share",
        &format!("{{\"list_id\":{list},\"who\":{mallory_id},\"role\":\"{role}\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    (bob, mallory, list, mallory_id)
}

#[tokio::test]
async fn a_member_removed_during_a_job_writes_no_more_rows() {
    let s = start("write").await;
    let port = s.port;
    let (bob, mallory, list, mallory_id) = scene(port, "editor").await;
    let r = post(
        port,
        &mallory,
        "/api/retitle_all",
        &format!("{{\"list_id\":{list},\"title\":\"MALLORY\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = post(
        port,
        &bob,
        "/api/unshare",
        &format!("{{\"list_id\":{list},\"who\":{mallory_id}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    // Ce qui est écrit au retrait ne bouge plus : chaque lot suivant rejuge
    // la règle, qui ne tient plus.
    let at_removal = n_of(port, "/_test/entries/MALLORY").await;
    let job = settled(&s.app, "retitle_all").await;
    assert_eq!(job.state, State::Failed, "{job:?}");
    assert_eq!(job.error, FORBIDDEN, "{job:?}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    let after = n_of(port, "/_test/entries/MALLORY").await;
    assert_eq!(after, at_removal, "rows written after the removal");
    assert!(after < 40_000, "the job ended before the removal: {after}");
    // Mallory ne peut plus relancer.
    let r = post(
        port,
        &mallory,
        "/api/retitle_all",
        &format!("{{\"list_id\":{list},\"title\":\"MALLORY\"}}"),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
}

#[tokio::test]
async fn a_member_removed_during_a_copy_reads_nothing_written_after() {
    let s = start("read").await;
    let port = s.port;
    let (bob, mallory, list, mallory_id) = scene(port, "reader").await;
    let last = id_of(&seen(port, &format!("/_test/last/{list}")).await);
    let r = post(port, &mallory, "/api/copy_out", &format!("{{\"src\":{list}}}")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = post(
        port,
        &bob,
        "/api/unshare",
        &format!("{{\"list_id\":{list},\"who\":{mallory_id}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    // Bob écrit un secret dans la dernière entrée, après le retrait.
    let r = post(
        port,
        &bob,
        "/api/edit_entry",
        &format!("{{\"id\":{last},\"title\":\"SECRET\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let job = settled(&s.app, "copy_out").await;
    assert_eq!(job.state, State::Failed, "{job:?}");
    assert_eq!(job.error, FORBIDDEN, "{job:?}");
    assert_eq!(n_of(port, "/_test/snap/SECRET").await, 0);
    assert!(n_of(port, "/_test/snap/entry").await < 40_000);
}

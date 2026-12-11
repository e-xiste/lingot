//! Colonnes de rôle (7 décembre 2026), de bout en bout avec de vrais
//! comptes (inscription par formulaire, session, jeton d'API).
//!
//! Une lectrice qui s'écrit `owner` dans sa propre ligne de membre : la
//! forme d'attaque est refusée au chargement (`load_program`, le chemin de
//! `lingot serve`) ; la forme corrigée par la correction proposée, servie,
//! répond 403 à la lectrice sans rien écrire, et le propriétaire promeut.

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

const TOML: &str = "name = \"roles\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const BASE: &str = "
enum mrole ('reader', 'editor', 'owner');
table lists (
  id id primary key,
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
predicate is_member(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id);
predicate is_editor(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id and m.role in ('editor', 'owner'));
predicate owns(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id and m.role = 'owner');

action new_list(name text) as
begin
  let l = insert into lists (name) values (:name) returning id;
  insert into members (list_id, user_id, role) values (:l, session.user_id, 'owner');
  return :l as id;
end;
policy new_list: authenticated;
expose action new_list as post \"/api/lists\";

action share(list_id id, who id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  insert into members (list_id, user_id, role) values (:list_id, :who, :role) on conflict do nothing;
end;
policy share: owns(:list_id);
expose action share as post \"/api/share\";

action promote(list_id id, who id, role mrole) as
begin
  check :role in ('reader', 'editor') else 'invalid_role';
  update members set role = :role where list_id = :list_id and user_id = :who;
end;
policy promote: owns(:list_id);
expose action promote as post \"/api/promote\";

action unshare(list_id id, who id) as
begin
  delete from members where list_id = :list_id and user_id = :who;
end;
policy unshare: owns(:list_id);
expose action unshare as post \"/api/unshare\";

action add_entry(l id, t text) as
begin
  insert into entries (list_id, title) values (:l, :t);
end;
policy add_entry: is_editor(:l);
expose action add_entry as post \"/api/add\";

action set_my_role(list_id id, role mrole) as
begin
  update members set role = :role where list_id = :list_id and user_id = session.user_id;
end;
policy set_my_role: is_member(:list_id);
expose action set_my_role as post \"/api/my_role\";

view me() returns one as
  select u.id from auth_user u where u.id = session.user_id;
policy me: authenticated;
expose view me as get \"/api/me\";

view members_all() as select m.list_id, m.user_id, m.role from members m order by m.id limit 100;
policy members_all: operator;
expose view members_all as get \"/_test/members\";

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
    dir: PathBuf,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn start(name: &str, src: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-roles-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), src).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, Some(SECRET.to_string())).unwrap();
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

/// L'erreur de chargement de `src` (le chemin de `lingot serve`).
fn load_error(name: &str, src: &str) -> String {
    let dir = std::env::temp_dir().join(format!("lingot-web-roles-load-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), src).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let res = lingot_web::load_program(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    match res {
        Ok(_) => panic!("{name}: served\n{src}"),
        Err(e) => e,
    }
}

#[tokio::test]
async fn a_reader_cannot_make_herself_owner_and_the_owner_promotes() {
    // La forme d'attaque : tout membre s'écrit le rôle qu'il veut.
    let e = load_error("attack", BASE);
    assert!(
        e.contains("E0305")
            // Banc n° 3 (12 décembre 2026), changement délibéré : une erreur par
            // cause. Elle porte sur la première unité refusée et nomme les autres.
            && e.contains("the policy `owns(:list_id)` of action `share` tests the role in `members.role`")
            && e.contains("One cause, one correction: it also refuses the policy of")
            && e.contains("of action `unshare`")
            && e.contains("1 error(s)")
            && e.contains("action `set_my_role` (app.lingot:"),
        "{e}"
    );
    // La correction proposée, telle quelle.
    let rule = e
        .split('`')
        .find(|s| s.starts_with("policy set_my_role: is_member(:list_id) and "))
        .unwrap_or_else(|| panic!("{e}"))
        .to_string();
    let fixed = BASE.replace("policy set_my_role: is_member(:list_id);", &rule);
    let s = start("fixed", &fixed).await;
    let port = s.port;
    let (bob, bob_id) = account(port, "bob").await;
    let (alice, alice_id) = account(port, "alice").await;
    let (carol, _) = account(port, "carol").await;
    let list = id_of(&post(port, &bob, "/api/lists", "{\"name\":\"B\"}").await.body);
    let r = post(
        port,
        &bob,
        "/api/share",
        &format!("{{\"list_id\":{list},\"who\":{alice_id},\"role\":\"reader\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let before = seen(port, "/_test/members").await;
    // Alice, lectrice, se fait propriétaire : 403, rien n'est écrit.
    let r = post(
        port,
        &alice,
        "/api/my_role",
        &format!("{{\"list_id\":{list},\"role\":\"owner\"}}"),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    assert_eq!(seen(port, "/_test/members").await, before);
    // Elle ne retire pas Bob, n'écrit pas d'entrée.
    let r = post(
        port,
        &alice,
        "/api/unshare",
        &format!("{{\"list_id\":{list},\"who\":{bob_id}}}"),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    let r = post(port, &alice, "/api/add", &format!("{{\"l\":{list},\"t\":\"x\"}}")).await;
    assert_eq!(r.status, 403, "{}", r.body);
    // Carol, étrangère à la liste : 403 partout.
    let r = post(
        port,
        &carol,
        "/api/promote",
        &format!("{{\"list_id\":{list},\"who\":{alice_id},\"role\":\"owner\"}}"),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    assert_eq!(seen(port, "/_test/members").await, before);
    // Bob promeut Alice éditrice : elle écrit.
    let r = post(
        port,
        &bob,
        "/api/promote",
        &format!("{{\"list_id\":{list},\"who\":{alice_id},\"role\":\"editor\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = post(port, &alice, "/api/add", &format!("{{\"l\":{list},\"t\":\"x\"}}")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    // Éditrice, elle ne se fait toujours pas propriétaire.
    let r = post(
        port,
        &alice,
        "/api/my_role",
        &format!("{{\"list_id\":{list},\"role\":\"owner\"}}"),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    let all = seen(port, "/_test/members").await;
    assert!(
        all.contains(&format!("\"user_id\":{bob_id},\"role\":\"owner\""))
            && all.contains(&format!("\"user_id\":{alice_id},\"role\":\"editor\"")),
        "{all}"
    );
    // Le propriétaire, lui, change son propre rôle.
    let r = post(
        port,
        &bob,
        "/api/my_role",
        &format!("{{\"list_id\":{list},\"role\":\"editor\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
}

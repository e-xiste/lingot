//! Rapport n° 37 du testeur (7 décembre 2026), de bout en bout avec de vrais
//! comptes (inscription par formulaire, session, jeton d'API).
//!
//! Un `insert` qui dépose une ligne dans un conteneur gardé : Mallory ajoute
//! des entrées dans la liste privée de Bob. La forme d'attaque est refusée au
//! chargement (`load_program`, le chemin de `lingot serve`) ; la forme
//! corrigée par la correction proposée, servie, laisse Bob écrire dans sa
//! liste et répond 403 à Mallory.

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

const TOML: &str = "name = \"r37\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const BASE: &str = "
table lists (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table members (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  unique (list_id, user_id)
);
table entries (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  title text not null
);
predicate is_member(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id);

action new_list(name text) as
begin
  let l = insert into lists (name) values (:name) returning id;
  insert into members (list_id, user_id) values (:l, session.user_id);
  return :l as id;
end;
policy new_list: authenticated;
expose action new_list as post \"/api/lists\";

action invite(list_id id, who id) as
begin
  insert into members (list_id, user_id) values (:list_id, :who) on conflict do nothing;
end;
policy invite: exists (select 1 from lists x where x.id = :list_id and x.owner = session.user_id);
expose action invite as post \"/api/invite\";

view entries_of(list_id id) as
  select e.id, e.title from entries e where e.list_id = :list_id order by e.id limit 100;
policy entries_of: is_member(:list_id);
expose view entries_of as get \"/api/entries/{list_id}\";

view me() returns one as
  select u.id from auth_user u where u.id = session.user_id;
policy me: authenticated;
expose view me as get \"/api/me\";

view entries_all() as select e.list_id, e.title from entries e order by e.id limit 100;
policy entries_all: operator;
expose view entries_all as get \"/_test/entries\";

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
    let dir = std::env::temp_dir().join(format!("lingot-web-r37-{}-{name}", std::process::id()));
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

/// Charge l'application par le même chemin que `lingot serve` : refusée,
/// l'erreur contient `part`.
fn refused_at_load(name: &str, src: &str, part: &str) {
    let dir = std::env::temp_dir().join(format!("lingot-web-r37-load-{}-{name}", std::process::id()));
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
        Err(e) => assert!(e.contains("E0305") && e.contains(part), "{name}: {part}\n{e}"),
    }
}

// ---------------------------------------------------------------- dépôt

const ADD: &str = "action add_any(l id, t text) as
begin
  insert into entries (list_id, title) values (:l, :t);
end;
policy add_any: RULE;
expose action add_any as post \"/api/add\";";

/// La règle proposée par la correction d'E0305, lue dans le message.
fn proposed_rule(src: &str) -> String {
    let dir = std::env::temp_dir().join(format!("lingot-web-r37-fix-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), src).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let e = lingot_web::load_program(&dir).expect_err("refused");
    let _ = std::fs::remove_dir_all(&dir);
    e.split('`')
        .find(|s| s.starts_with("policy add_any: is_member"))
        .unwrap_or_else(|| panic!("{e}"))
        .to_string()
}

#[tokio::test]
async fn an_insert_into_another_users_list_is_refused_then_forbidden() {
    // La forme du testeur : tout compte écrit dans toute liste.
    let attack = format!("{BASE}\n{}", ADD.replace("RULE", "authenticated"));
    refused_at_load(
        "attack",
        &attack,
        "view `entries_of` keeps the rows of `entries` of a row of `lists` behind its policy `is_member(:list_id)`",
    );
    // La correction proposée, telle quelle.
    let rule = proposed_rule(&attack);
    let fixed = attack.replace("policy add_any: authenticated;", &rule);
    let s = start("fixed", &fixed).await;
    let port = s.port;
    let (bob, _) = account(port, "bob").await;
    let (mallory, _) = account(port, "mallory").await;
    let list = id_of(&post(port, &bob, "/api/lists", "{\"name\":\"B\"}").await.body);
    let own = id_of(&post(port, &mallory, "/api/lists", "{\"name\":\"M\"}").await.body);
    // Bob écrit dans sa liste.
    let r = post(port, &bob, "/api/add", &format!("{{\"l\":{list},\"t\":\"courses\"}}")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    // Mallory écrit chez Bob : 403, rien n'est écrit.
    let r = post(
        port,
        &mallory,
        "/api/add",
        &format!("{{\"l\":{list},\"t\":\"faux texte\"}}"),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    // Chez elle : admis.
    let r = post(port, &mallory, "/api/add", &format!("{{\"l\":{own},\"t\":\"a moi\"}}")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let all = seen(port, "/_test/entries").await;
    assert!(!all.contains("faux texte") && all.contains("a moi"), "{all}");
    let shown = send(
        port,
        "GET",
        &format!("/api/entries/{list}"),
        &[("authorization", &bob)],
        "",
    )
    .await;
    assert_eq!(shown.status, 200, "{}", shown.body);
    assert!(
        shown.body.contains("courses") && !shown.body.contains("faux texte"),
        "{}",
        shown.body
    );
    // Mallory ne lit pas la liste de Bob.
    let shown = send(
        port,
        "GET",
        &format!("/api/entries/{list}"),
        &[("authorization", &mallory)],
        "",
    )
    .await;
    assert_eq!(shown.status, 403, "{}", shown.body);
}

#[tokio::test]
async fn the_owner_still_invites_and_the_guest_writes() {
    let fixed = ADD.replace("RULE", "is_member(:l)");
    let s = start("invite", &format!("{BASE}\n{fixed}")).await;
    let port = s.port;
    let (bob, _) = account(port, "bob").await;
    let (alice, alice_id) = account(port, "alice").await;
    let list = id_of(&post(port, &bob, "/api/lists", "{\"name\":\"B\"}").await.body);
    let r = post(port, &alice, "/api/add", &format!("{{\"l\":{list},\"t\":\"avant\"}}")).await;
    assert_eq!(r.status, 403, "{}", r.body);
    let r = post(
        port,
        &bob,
        "/api/invite",
        &format!("{{\"list_id\":{list},\"who\":{alice_id}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = post(port, &alice, "/api/add", &format!("{{\"l\":{list},\"t\":\"apres\"}}")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let all = seen(port, "/_test/entries").await;
    assert!(all.contains("apres") && !all.contains("avant"), "{all}");
}

// ------------------------------------------------ déplacement (`update`)

const MOVE: &str = "action add_entry(l id, t text) as
begin
  let e = insert into entries (list_id, title) values (:l, :t) returning id;
  return :e as id;
end;
policy add_entry: is_member(:l);
expose action add_entry as post \"/api/add_entry\";

action move_entry(id id, other id) as
begin
  update entries set list_id = :other where id = :id;
end;
policy move_entry: exists (select 1 from entries e join members m on m.list_id = e.list_id where e.id = :id and m.user_id = session.user_id);
expose action move_entry as post \"/api/move\";";

#[tokio::test]
async fn moving_a_row_into_another_users_list_is_refused_then_forbidden() {
    // La forme d'attaque : Mallory déplace son entrée dans la liste de Bob.
    let attack = format!("{BASE}\n{MOVE}");
    refused_at_load(
        "move",
        &attack,
        "the row would move into a row of `lists` of another user",
    );
    // La correction proposée, telle quelle.
    let dir = std::env::temp_dir().join(format!("lingot-web-r37-movefix-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), &attack).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let e = lingot_web::load_program(&dir).expect_err("refused");
    let _ = std::fs::remove_dir_all(&dir);
    let rule = e
        .split('`')
        .find(|s| s.starts_with("policy move_entry:") && s.contains("is_member(:other)"))
        .unwrap_or_else(|| panic!("{e}"))
        .to_string();
    let old = MOVE.lines().find(|l| l.starts_with("policy move_entry:")).unwrap();
    let fixed = attack.replace(old, &rule);
    let s = start("move", &fixed).await;
    let port = s.port;
    let (bob, _) = account(port, "bob").await;
    let (mallory, _) = account(port, "mallory").await;
    let list = id_of(&post(port, &bob, "/api/lists", "{\"name\":\"B\"}").await.body);
    let own = id_of(&post(port, &mallory, "/api/lists", "{\"name\":\"M\"}").await.body);
    let own2 = id_of(&post(port, &mallory, "/api/lists", "{\"name\":\"M2\"}").await.body);
    let r = post(
        port,
        &bob,
        "/api/add_entry",
        &format!("{{\"l\":{list},\"t\":\"courses\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = post(
        port,
        &mallory,
        "/api/add_entry",
        &format!("{{\"l\":{own},\"t\":\"faux texte\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let entry = id_of(&r.body);
    let before = seen(port, "/_test/entries").await;
    // Chez Bob : 403, rien n'est écrit.
    let r = post(
        port,
        &mallory,
        "/api/move",
        &format!("{{\"id\":{entry},\"other\":{list}}}"),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    assert_eq!(seen(port, "/_test/entries").await, before);
    let shown = send(
        port,
        "GET",
        &format!("/api/entries/{list}"),
        &[("authorization", &bob)],
        "",
    )
    .await;
    assert_eq!(shown.status, 200, "{}", shown.body);
    assert!(
        shown.body.contains("courses") && !shown.body.contains("faux texte"),
        "{}",
        shown.body
    );
    // Dans une autre liste à elle : admis.
    let r = post(
        port,
        &mallory,
        "/api/move",
        &format!("{{\"id\":{entry},\"other\":{own2}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let shown = send(
        port,
        "GET",
        &format!("/api/entries/{own2}"),
        &[("authorization", &mallory)],
        "",
    )
    .await;
    assert!(shown.body.contains("faux texte"), "{}", shown.body);
}

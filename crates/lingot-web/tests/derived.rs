//! Droits dérivés (7 décembre 2026), de bout en bout avec de vrais comptes
//! (inscription par formulaire, session, jeton d'API), sur un port
//! éphémère.
//!
//! Une épingle posée par un membre donnait encore lecture et écriture
//! après son retrait. La forme d'attaque est refusée au chargement
//! (`load_program`, le chemin de `lingot serve`) ; les deux formes corrigées
//! (la règle lit la table des membres, ou l'épingle suit sa ligne de membre
//! par cascade), servies, ne donnent plus rien à l'ancienne membre.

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

const TOML: &str = "name = \"derived\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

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
table pins (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  list_id id not null references lists(id) on delete cascade,
  unique (owner, list_id)
);
predicate is_member(l id) as exists (select 1 from members m where m.list_id = :l and m.user_id = session.user_id);
predicate owns(l id) as exists (select 1 from lists x where x.id = :l and x.owner = session.user_id);
predicate pinned(l id) as exists (select 1 from pins p where p.list_id = :l and p.owner = session.user_id);

action new_list(name text) as
begin
  let l = insert into lists (name) values (:name) returning id;
  insert into members (list_id, user_id) values (:l, session.user_id);
  return :l as id;
end;
policy new_list: authenticated;
expose action new_list as post \"/api/lists\";

action share(list_id id, who id) as
begin
  insert into members (list_id, user_id) values (:list_id, :who) on conflict do nothing;
end;
policy share: owns(:list_id);
expose action share as post \"/api/share\";

action unshare(list_id id, who id) as
begin
  delete from members where list_id = :list_id and user_id = :who;
end;
policy unshare: owns(:list_id);
expose action unshare as post \"/api/unshare\";

action add_entry(list_id id, title text) as
begin
  insert into entries (list_id, title) values (:list_id, :title);
end;
policy add_entry: is_member(:list_id);
expose action add_entry as post \"/api/add\";

action pin(list_id id) as
begin
  insert into pins (list_id) values (:list_id) on conflict do nothing;
end;
policy pin: is_member(:list_id);
expose action pin as post \"/api/pin\";

view pinned_entries(list_id id) as
  select e.id, e.title from entries e where e.list_id = :list_id order by e.id limit 100;
policy pinned_entries: pinned(:list_id);
expose view pinned_entries as get \"/api/pinned/{list_id}\";

action retitle(list_id id, id id, title text) as
begin
  update entries set title = :title where id = :id and list_id = :list_id;
end;
policy retitle: pinned(:list_id);
expose action retitle as post \"/api/retitle\";

view me() returns one as
  select u.id from auth_user u where u.id = session.user_id;
policy me: authenticated;
expose view me as get \"/api/me\";

view pins_all() as select p.owner, p.list_id from pins p order by p.id limit 100;
policy pins_all: operator;
expose view pins_all as get \"/_test/pins\";

view entries_all() as select e.id, e.title from entries e order by e.id limit 100;
policy entries_all: operator;
expose view entries_all as get \"/_test/entries\";

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/settings\" () render \"settings.html\";
";

/// L'épingle tenue par la ligne de membre dont elle vient.
const PIN_CASCADE: (&str, &str) = (
    "  owner id not null default session.user_id references auth_user(id) on delete cascade,
  list_id id not null references lists(id) on delete cascade,
  unique (owner, list_id)",
    "  member_id id not null references members(id) on delete cascade,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  list_id id not null references lists(id) on delete cascade,
  unique (owner, list_id)",
);
const PIN_FROM_ROW: (&str, &str) = (
    "  insert into pins (list_id) values (:list_id) on conflict do nothing;",
    "  insert into pins (member_id, list_id)
    select m.id, m.list_id from members m where m.list_id = :list_id and m.user_id = session.user_id
    on conflict do nothing;",
);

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
    let dir = std::env::temp_dir().join(format!("lingot-web-derived-{}-{name}", std::process::id()));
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
    let dir = std::env::temp_dir().join(format!("lingot-web-derived-load-{}-{name}", std::process::id()));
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

/// Bob partage sa liste avec Alice, qui épingle, lit et écrit ; Bob la
/// retire : elle ne lit ni n'écrit plus rien. Carol, étrangère, n'épingle
/// pas. `cascade` : l'épingle disparaît avec la ligne de membre.
async fn scenario(s: &Served, cascade: bool) {
    let port = s.port;
    let (bob, _) = account(port, "bob").await;
    let (alice, alice_id) = account(port, "alice").await;
    let (carol, _) = account(port, "carol").await;
    let list = id_of(&post(port, &bob, "/api/lists", "{\"name\":\"B\"}").await.body);
    let r = post(
        port,
        &bob,
        "/api/add",
        &format!("{{\"list_id\":{list},\"title\":\"secret\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let entry = id_of(&seen(port, "/_test/entries").await);
    let r = post(
        port,
        &bob,
        "/api/share",
        &format!("{{\"list_id\":{list},\"who\":{alice_id}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    // Carol n'est pas membre : elle n'épingle pas, ne lit pas.
    let r = post(port, &carol, "/api/pin", &format!("{{\"list_id\":{list}}}")).await;
    assert_eq!(r.status, 403, "{}", r.body);
    let r = send(
        port,
        "GET",
        &format!("/api/pinned/{list}"),
        &[("authorization", &carol)],
        "",
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    // Alice, membre, épingle, lit et écrit.
    let r = post(port, &alice, "/api/pin", &format!("{{\"list_id\":{list}}}")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(
        seen(port, "/_test/pins")
            .await
            .contains(&format!("\"owner\":{alice_id}"))
    );
    let r = send(
        port,
        "GET",
        &format!("/api/pinned/{list}"),
        &[("authorization", &alice)],
        "",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains("secret"), "{}", r.body);
    let r = post(
        port,
        &alice,
        "/api/retitle",
        &format!("{{\"list_id\":{list},\"id\":{entry},\"title\":\"mine\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    // Bob retire Alice.
    let r = post(
        port,
        &bob,
        "/api/unshare",
        &format!("{{\"list_id\":{list},\"who\":{alice_id}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let pins = seen(port, "/_test/pins").await;
    if cascade {
        assert!(!pins.contains(&format!("\"owner\":{alice_id}")), "{pins}");
    }
    // Plus aucun accès ni écriture par l'épingle.
    let r = send(
        port,
        "GET",
        &format!("/api/pinned/{list}"),
        &[("authorization", &alice)],
        "",
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    let r = post(
        port,
        &alice,
        "/api/retitle",
        &format!("{{\"list_id\":{list},\"id\":{entry},\"title\":\"again\"}}"),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    let r = post(port, &alice, "/api/pin", &format!("{{\"list_id\":{list}}}")).await;
    assert_eq!(r.status, 403, "{}", r.body);
    let all = seen(port, "/_test/entries").await;
    assert!(all.contains("\"title\":\"mine\"") && !all.contains("again"), "{all}");
    // Bob, membre, lit toujours.
    let r = post(port, &bob, "/api/pin", &format!("{{\"list_id\":{list}}}")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = send(
        port,
        "GET",
        &format!("/api/pinned/{list}"),
        &[("authorization", &bob)],
        "",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
}

#[tokio::test]
async fn a_removed_member_keeps_nothing_through_her_pin() {
    // La forme d'attaque : refusée au chargement.
    let e = load_error("attack", BASE);
    assert!(
        e.contains("E0305")
            && e.contains("the policy `pinned(:list_id)` of view `pinned_entries` relies on `pins`")
            && e.contains("action `pin` (app.lingot:")
            && e.contains("which draws that right from `members`"),
        "{e}"
    );
    // La correction proposée, telle quelle : la règle lit les membres.
    let mut fixed = BASE.to_string();
    for name in ["pinned_entries", "retitle"] {
        let rule = e
            .split('`')
            .find(|s| s.starts_with(&format!("policy {name}: ")))
            .unwrap_or_else(|| panic!("{e}"))
            .to_string();
        fixed = fixed.replace(&format!("policy {name}: pinned(:list_id);"), &rule);
    }
    let s = start("fixed", &fixed).await;
    scenario(&s, false).await;
}

#[tokio::test]
async fn a_pin_that_follows_its_member_row_goes_with_it() {
    let src = BASE
        .replace(PIN_CASCADE.0, PIN_CASCADE.1)
        .replace(PIN_FROM_ROW.0, PIN_FROM_ROW.1);
    let s = start("cascade", &src).await;
    scenario(&s, true).await;
}

#[tokio::test]
async fn a_pin_under_an_or_inside_the_rule_is_refused_and_the_fix_holds() {
    // 8 décembre 2026 : l'épingle lue sous un `or` à l'intérieur de la
    // requête (le propriétaire, ou une épingle de la liste) était admise.
    let deep = BASE.replace(
        "predicate pinned(l id) as exists (select 1 from pins p where p.list_id = :l and p.owner = session.user_id);",
        "predicate pinned(l id) as exists (select 1 from lists x where x.id = :l and (x.owner = session.user_id or exists (select 1 from pins p where p.list_id = x.id and p.owner = session.user_id)));",
    );
    assert_ne!(deep, BASE);
    let e = load_error("deep", &deep);
    for unit in ["view `pinned_entries`", "action `retitle`"] {
        assert!(
            e.contains(&format!(
                "the policy `pinned(:list_id)` of {unit} relies on `pins` (through `pins.list_id`)"
            )),
            "{unit}\n{e}"
        );
    }
    assert!(
        e.contains("action `pin` (app.lingot:") && e.contains("which draws that right from `members`"),
        "{e}"
    );
    // La correction proposée, telle quelle.
    let mut fixed = deep.clone();
    for name in ["pinned_entries", "retitle"] {
        let key = format!("instead of `pins`: `policy {name}: ");
        let at = e.find(&key).unwrap_or_else(|| panic!("{key}\n{e}")) + "instead of `pins`: `".len();
        let rule = e[at..].split('`').next().unwrap().to_string();
        fixed = fixed.replace(&format!("policy {name}: pinned(:list_id);"), &rule);
    }
    let s = start("deep-fixed", &fixed).await;
    scenario(&s, false).await;
}

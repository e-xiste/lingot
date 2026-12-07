//! Tables d'autorité, de bout en bout, avec de vrais comptes (7 décembre
//! 2026, question ouverte du rapport n° 33) : une règle qui « contrôle » une
//! liste par une colonne que chacun écrit (`mine.parent`) ne compile plus ;
//! servie, la forme correcte ne laisse pas Ann écraser l'entrée de Bob, même
//! par une liste à elle dont `parent` désigne celle de Bob. Une table de
//! membres que seuls les membres remplissent reste une autorité : une
//! invitée écrit, une inconnue non.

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

const TOML: &str = "name = \"autorite\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SCHEMA: &str = "
table lists (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null,
  parent id references lists(id) on delete set null
);
table entries (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  list_id id not null references lists(id) on delete cascade,
  ref text not null,
  val text,
  unique (list_id, ref)
);
table boards (id id primary key, name text not null);
table board_members (
  id id primary key,
  board_id id not null references boards(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  unique (board_id, user_id)
);
table cards (
  id id primary key,
  board_id id not null references boards(id) on delete cascade,
  ref text not null,
  title text not null,
  unique (board_id, ref)
);

-- Chacun choisit librement le parent de sa liste.
action new_list(name text, parent id = null) as
begin
  let l = insert into lists (name, parent) values (:name, :parent) returning id;
  return :l as id;
end;
policy new_list: authenticated;
expose action new_list as post \"/api/lists\";

action put_entry(list_id id, ref text, val text) as
begin
  insert into entries (list_id, ref, val) values (:list_id, :ref, :val)
    on conflict (list_id, ref) do update set val = excluded.val;
end;
policy put_entry: exists (select 1 from lists x where x.id = :list_id and x.owner = session.user_id);
expose action put_entry as post \"/api/entries\";

action new_board(name text) as
begin
  let b = insert into boards (name) values (:name) returning id;
  insert into board_members (board_id, user_id) values (:b, session.user_id);
  return :b as id;
end;
policy new_board: authenticated;
expose action new_board as post \"/api/boards\";

action invite(board_id id, who id) as
begin
  insert into board_members (board_id, user_id) values (:board_id, :who) on conflict do nothing;
end;
policy invite: exists (select 1 from board_members m where m.board_id = :board_id and m.user_id = session.user_id);
expose action invite as post \"/api/invite\";

action put_card(board_id id, ref text, title text) as
begin
  insert into cards (board_id, ref, title) values (:board_id, :ref, :title)
    on conflict (board_id, ref) do update set title = excluded.title;
end;
policy put_card: exists (select 1 from board_members m where m.board_id = :board_id and m.user_id = session.user_id);
expose action put_card as post \"/api/cards\";

view me() returns one as
  select u.id from auth_user u where u.id = session.user_id;
policy me: authenticated;
expose view me as get \"/api/me\";

view entries_all() as select e.list_id, e.ref, e.val from entries e order by e.id limit 100;
policy entries_all: operator;
expose view entries_all as get \"/_test/entries\";
view cards_all() as select c.board_id, c.ref, c.title from cards c order by c.id limit 100;
policy cards_all: operator;
expose view cards_all as get \"/_test/cards\";

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/settings\" () render \"settings.html\";
";

/// Les voies du testeur : une règle qui s'appuie sur `lists.parent`, que
/// chacun écrit, ou sur `entries.list_id`, que l'action elle-même écrit.
const ATTACKS: [&str; 3] = [
    "action ups_parent(list_id id, ref text, val text) as
begin
  insert into entries (list_id, ref, val) values (:list_id, :ref, :val)
    on conflict (list_id, ref) do update set val = excluded.val;
end;
policy ups_parent: exists (select 1 from lists mine where mine.parent = :list_id and mine.owner = session.user_id);",
    "action upd_parent(list_id id, ref text, val text) as
begin
  update entries set val = :val where list_id = :list_id and ref = :ref;
end;
policy upd_parent: exists (select 1 from lists mine where mine.parent = :list_id and mine.owner = session.user_id);",
    "action del_parent(list_id id) as
begin
  delete from entries where list_id = :list_id;
end;
policy del_parent: exists (select 1 from lists mine where mine.parent = :list_id and mine.owner = session.user_id);",
];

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

fn source_set(src: &str) -> lingot_check::SourceSet {
    lingot_check::SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), src.to_string())],
        templates: TEMPLATES.iter().map(|(n, h)| (n.to_string(), h.to_string())).collect(),
        ..Default::default()
    }
}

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
    let dir = std::env::temp_dir().join(format!("lingot-web-authority-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SCHEMA).unwrap();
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

/// Crée un vrai compte par le formulaire et rend l'en-tête `Authorization`
/// d'un jeton d'API.
async fn account(port: u16, name: &str) -> String {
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
    let made = form(port, "/settings", Some(&session), "auth_create_token", "label=feed").await;
    assert_eq!(made.status, 303, "{}", made.head);
    let flash = format!("{session}; lingot_flash={}", made.cookie("lingot_flash").unwrap());
    let shown = send(port, "GET", "/settings", &[("cookie", &flash)], "").await;
    format!("Bearer {}", shown.text_of("t").expect("a token"))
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

async fn made(port: u16, bearer: &str, path: &str, body: &str) -> u64 {
    let r = post(port, bearer, path, body).await;
    assert_eq!(r.status, 200, "{path}: {}", r.body);
    id_of(&r.body)
}

async fn seen(port: u16, path: &str) -> String {
    let r = send(port, "GET", path, &[OP], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body
}

#[test]
fn a_policy_through_a_column_anyone_writes_does_not_compile() {
    let base = lingot_check::check(&source_set(SCHEMA));
    assert!(base.errors.is_empty(), "{:#?}", base.errors);
    for attack in ATTACKS {
        let res = lingot_check::check(&source_set(&format!("{SCHEMA}\n{attack}")));
        assert!(res.program.is_none(), "{attack}");
        let e = res
            .errors
            .iter()
            .find(|e| e.code == "E0305")
            .unwrap_or_else(|| panic!("{attack}\n{:#?}", res.errors));
        assert!(
            e.message.contains("`lists.parent`") && e.message.contains("action `new_list` (app.lingot:"),
            "{e:?}"
        );
    }
}

#[tokio::test]
async fn another_users_entry_is_not_overwritten() {
    let s = start("entries").await;
    let port = s.port;
    let ann = account(port, "ann").await;
    let bob = account(port, "bob").await;
    let carol = account(port, "carol").await;
    let b_list = made(port, &bob, "/api/lists", "{\"name\":\"B\"}").await;
    let r = post(
        port,
        &bob,
        "/api/entries",
        &format!("{{\"list_id\":{b_list},\"ref\":\"k\",\"val\":\"bob\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    // Ann pointe une liste à elle vers celle de Bob, puis écrit chez Bob.
    let via = made(
        port,
        &ann,
        "/api/lists",
        &format!("{{\"name\":\"via\",\"parent\":{b_list}}}"),
    )
    .await;
    assert_ne!(via, b_list);
    let r = post(
        port,
        &ann,
        "/api/entries",
        &format!("{{\"list_id\":{b_list},\"ref\":\"k\",\"val\":\"ann\"}}"),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    let entries = seen(port, "/_test/entries").await;
    assert!(entries.contains("\"val\":\"bob\""), "{entries}");
    assert!(!entries.contains("ann"), "{entries}");

    // La table de membres que seuls les membres remplissent : Carol, invitée
    // par Bob, écrit ; Ann, qui ne l'est pas, non.
    let board = made(port, &bob, "/api/boards", "{\"name\":\"T\"}").await;
    let card = format!("{{\"board_id\":{board},\"ref\":\"c\",\"title\":\"ann\"}}");
    let r = post(port, &ann, "/api/cards", &card).await;
    assert_eq!(r.status, 403, "{}", r.body);
    let r = post(
        port,
        &ann,
        "/api/invite",
        &format!(
            "{{\"board_id\":{board},\"who\":{}}}",
            id_of(&send(port, "GET", "/api/me", &[("authorization", &ann)], "").await.body)
        ),
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    let carol_id = id_of(
        &send(port, "GET", "/api/me", &[("authorization", &carol)], "")
            .await
            .body,
    );
    let r = post(
        port,
        &bob,
        "/api/invite",
        &format!("{{\"board_id\":{board},\"who\":{carol_id}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = post(port, &carol, "/api/cards", &card.replace("ann", "carol")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let cards = seen(port, "/_test/cards").await;
    assert!(cards.contains("\"title\":\"carol\""), "{cards}");
    assert!(!cards.contains("\"title\":\"ann\""), "{cards}");
}

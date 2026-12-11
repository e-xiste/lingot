//! Banc n° 3 (12 décembre 2026), de bout en bout avec de vrais comptes :
//!
//! - le rôle global prouvé couvre l'écriture à la compilation, et la règle
//!   reste jugée à l'exécution pour chaque appelant (403 sans le rôle) ;
//! - compter un échec : l'action écrit le compteur et répond sans `check`
//!   (recette `code-usage-unique`), `random_code(6)` tire le code ;
//! - `download ... from a() or b()` : la première vue dont la règle admet
//!   l'appelant répond ;
//! - `date_trunc`.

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

const TOML: &str = "name = \"banc3\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const APP: &str = "
enum role ('member', 'admin');
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  role role not null default 'member',
  unique (user_id)
);
table items (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table codes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  item_id id not null references items(id) on delete cascade,
  code text not null,
  tries int not null default 0,
  unique (owner, item_id)
);
predicate is_admin() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');
predicate owns(item_id id) as
  exists (select 1 from items i where i.id = :item_id and i.owner = session.user_id);
predicate can_manage(item_id id) as owns(:item_id) or is_admin();

action name_admin(user_id id) as
begin
  insert into profiles (user_id, role) values (:user_id, 'admin')
    on conflict (user_id) do update set role = 'admin';
end;
policy name_admin: operator;
expose action name_admin as post \"/_test/admin\";

action new_item(name text) as
begin
  let i = insert into items (name) values (:name) returning id;
  return :i as id;
end;
policy new_item: authenticated;
expose action new_item as post \"/api/items\";

-- Aucun `unscoped` : le rôle global prouvé couvre la branche d'administrateur.
action rename(item_id id, name text) as
begin
  update items set name = :name where id = :item_id;
end;
policy rename: can_manage(:item_id);
expose action rename as post \"/api/rename\";

-- Code à usage unique, trois essais : l'échec se compte sans `check`.
action ask(item_id id) as
begin
  let code = random_code(6);
  insert into codes (item_id, code) values (:item_id, :code)
    on conflict (owner, item_id) do update set code = excluded.code, tries = 0;
end;
policy ask: owns(:item_id);
expose action ask as post \"/api/ask\";

action confirm(item_id id, code text) as
begin
  let good = select count(*) from codes c
    where c.owner = session.user_id and c.item_id = :item_id and c.code = :code and c.tries < 3;
  update codes set tries = tries + 1
    where owner = session.user_id and item_id = :item_id and :good = 0;
  delete from items where id = :item_id and owner = session.user_id and :good = 1;
  return :good as deleted;
end;
policy confirm: authenticated;
expose action confirm as post \"/api/confirm\";

view codes_all() as select c.item_id, c.code, c.tries from codes c order by c.id limit 100;
policy codes_all: operator;
expose view codes_all as get \"/_test/codes\";

view item(item_id id) returns one as select i.name from items i where i.id = :item_id;
policy item: can_manage(:item_id);
expose view item as get \"/api/items/{item_id}\";

view all_items() as select i.id, i.name from items i order by i.id limit 100 scan (items);
policy all_items: is_admin();
view my_items() as select i.id, i.name from items i where i.owner = session.user_id order by i.id limit 100;
policy my_items: authenticated;
download \"/exports/items.csv\" () from all_items() or my_items() as csv;

view bounds(d date) returns one as
  select date_trunc('week', :d) as week, date_trunc('month', :d) as month, date_trunc('year', :d) as year,
         date_trunc('month', date_trunc('month', :d) + 31) as next_month
  from auth_user u where u.id = session.user_id;
policy bounds: authenticated;
expose view bounds as get \"/api/bounds\";

view me() returns one as
  select u.id from auth_user u where u.id = session.user_id;
policy me: authenticated;
expose view me as get \"/api/me\";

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
    let dir = std::env::temp_dir().join(format!("lingot-web-banc3-{}-{name}", std::process::id()));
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

/// La session d'un compte déjà inscrit : l'en-tête `Cookie` d'un navigateur.
async fn session(port: u16, name: &str) -> String {
    let r = form(
        port,
        "/login",
        None,
        "auth_login",
        &format!("email={name}%40example.org&password=motdepasse"),
    )
    .await;
    format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    )
}

/// La valeur de `key` dans la première ligne JSON qui porte `item_id`.
fn field(body: &str, item: u64, key: &str) -> String {
    let row = body
        .split('{')
        .find(|r| r.contains(&format!("\"item_id\":{item},")) || r.contains(&format!("\"item_id\":{item}}}")))
        .unwrap_or_else(|| panic!("no row of item {item}: {body}"));
    let at = row.find(&format!("\"{key}\":")).unwrap_or_else(|| panic!("{row}")) + key.len() + 3;
    row[at..]
        .trim_start_matches('"')
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect()
}

#[tokio::test]
async fn the_global_role_is_judged_at_run_time_for_each_caller() {
    let s = start("role", APP).await;
    let port = s.port;
    let (alice, _) = account(port, "alice").await;
    let (bob, _) = account(port, "bob").await;
    let (carol, carol_id) = account(port, "carol").await;
    let item = id_of(&post(port, &alice, "/api/items", "{\"name\":\"a\"}").await.body);
    let rename = |name: &str| format!("{{\"item_id\":{item},\"name\":\"{name}\"}}");
    // Bob n'a ni la ligne ni le rôle : 403, rien n'est écrit.
    let r = post(port, &bob, "/api/rename", &rename("bob")).await;
    assert_eq!(r.status, 403, "{}", r.body);
    // Carol non plus, tant que l'opérateur ne l'a pas nommée.
    let r = post(port, &carol, "/api/rename", &rename("carol")).await;
    assert_eq!(r.status, 403, "{}", r.body);
    let r = send(
        port,
        "GET",
        &format!("/api/items/{item}"),
        &[("authorization", &alice)],
        "",
    )
    .await;
    assert!(r.status == 200 && r.body.contains("\"name\":\"a\""), "{}", r.body);
    // La propriétaire écrit sa ligne.
    let r = post(port, &alice, "/api/rename", &rename("mine")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    // Nommée par l'opérateur, Carol écrit la ligne d'une autre.
    let r = send(
        port,
        "POST",
        "/_test/admin",
        &[JSON, OP],
        &format!("{{\"user_id\":{carol_id}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = post(port, &carol, "/api/rename", &rename("by-admin")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = send(
        port,
        "GET",
        &format!("/api/items/{item}"),
        &[("authorization", &carol)],
        "",
    )
    .await;
    assert!(r.body.contains("\"name\":\"by-admin\""), "{}", r.body);
    // Bob reste refusé.
    let r = post(port, &bob, "/api/rename", &rename("bob")).await;
    assert_eq!(r.status, 403, "{}", r.body);
}

#[tokio::test]
async fn a_failed_code_is_counted_and_the_code_dies_after_three_tries() {
    let s = start("code", APP).await;
    let port = s.port;
    let (alice, _) = account(port, "alice").await;
    let item = id_of(&post(port, &alice, "/api/items", "{\"name\":\"a\"}").await.body);
    let ask = format!("{{\"item_id\":{item}}}");
    assert_eq!(post(port, &alice, "/api/ask", &ask).await.status, 200);
    let code = field(&seen(port, "/_test/codes").await, item, "code");
    // `random_code(6)` : six chiffres.
    assert!(code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()), "{code}");
    let wrong = if code == "000000" { "111111" } else { "000000" };
    let confirm = |c: &str| format!("{{\"item_id\":{item},\"code\":\"{c}\"}}");
    // Trois mauvais codes : chacun est compté, l'action réussit (200) et
    // dit `deleted: 0`. L'écriture du compteur n'est pas défaite.
    for n in 1..=3 {
        let r = post(port, &alice, "/api/confirm", &confirm(wrong)).await;
        assert!(r.status == 200 && r.body.contains("\"deleted\":0"), "{}", r.body);
        assert_eq!(field(&seen(port, "/_test/codes").await, item, "tries"), n.to_string());
    }
    // Le bon code ne vaut plus rien.
    let r = post(port, &alice, "/api/confirm", &confirm(&code)).await;
    assert!(r.status == 200 && r.body.contains("\"deleted\":0"), "{}", r.body);
    let r = send(
        port,
        "GET",
        &format!("/api/items/{item}"),
        &[("authorization", &alice)],
        "",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    // Un nouveau code remet le compteur à zéro ; le bon code supprime.
    assert_eq!(post(port, &alice, "/api/ask", &ask).await.status, 200);
    let codes = seen(port, "/_test/codes").await;
    assert_eq!(field(&codes, item, "tries"), "0");
    let code = field(&codes, item, "code");
    let r = post(port, &alice, "/api/confirm", &confirm(&code)).await;
    assert!(r.status == 200 && r.body.contains("\"deleted\":1"), "{}", r.body);
    let r = send(
        port,
        "GET",
        &format!("/api/items/{item}"),
        &[("authorization", &alice)],
        "",
    )
    .await;
    assert_ne!(r.status, 200, "{}", r.body);
}

#[tokio::test]
async fn a_download_answers_with_the_first_view_that_admits_the_caller() {
    let s = start("dl", APP).await;
    let port = s.port;
    let (alice, _) = account(port, "alice").await;
    let (bob, bob_id) = account(port, "bob").await;
    post(port, &alice, "/api/items", "{\"name\":\"of-alice\"}").await;
    post(port, &bob, "/api/items", "{\"name\":\"of-bob\"}").await;
    // Sans le rôle : `my_items`, ses lignes seulement.
    let alice = session(port, "alice").await;
    let r = send(port, "GET", "/exports/items.csv", &[("cookie", &alice)], "").await;
    assert!(
        r.status == 200 && r.body.contains("of-alice") && !r.body.contains("of-bob"),
        "{} {}",
        r.head,
        r.body
    );
    // Avec le rôle : `all_items`, toutes.
    let r = send(
        port,
        "POST",
        "/_test/admin",
        &[JSON, OP],
        &format!("{{\"user_id\":{bob_id}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let bob = session(port, "bob").await;
    let r = send(port, "GET", "/exports/items.csv", &[("cookie", &bob)], "").await;
    assert!(
        r.status == 200 && r.body.contains("of-alice") && r.body.contains("of-bob"),
        "{} {}",
        r.head,
        r.body
    );
    // Anonyme : la connexion, comme toute page.
    let r = send(port, "GET", "/exports/items.csv", &[], "").await;
    assert!(r.status == 303 || r.status == 401, "{}", r.head);
}

#[tokio::test]
async fn date_trunc_gives_the_first_day_of_the_week_the_month_and_the_year() {
    let s = start("trunc", APP).await;
    let port = s.port;
    let (alice, _) = account(port, "alice").await;
    for (d, week, month, year, next) in [
        // Un vendredi, un dimanche, un lundi.
        ("2026-12-11", "2026-12-07", "2026-12-01", "2026-01-01", "2027-01-01"),
        ("2026-12-13", "2026-12-07", "2026-12-01", "2026-01-01", "2027-01-01"),
        ("2026-12-14", "2026-12-14", "2026-12-01", "2026-01-01", "2027-01-01"),
        // Année bissextile, semaine à cheval sur deux mois, avant 1970.
        ("2024-02-29", "2024-02-26", "2024-02-01", "2024-01-01", "2024-03-01"),
        ("2025-01-01", "2024-12-30", "2025-01-01", "2025-01-01", "2025-02-01"),
        ("1969-12-31", "1969-12-29", "1969-12-01", "1969-01-01", "1970-01-01"),
    ] {
        let r = send(
            port,
            "GET",
            &format!("/api/bounds?d={d}"),
            &[("authorization", &alice)],
            "",
        )
        .await;
        assert_eq!(r.status, 200, "{d}: {}", r.body);
        for (k, v) in [("week", week), ("month", month), ("year", year), ("next_month", next)] {
            assert!(r.body.contains(&format!("\"{k}\":\"{v}\"")), "{d} {k} {v}: {}", r.body);
        }
    }
}

//! Rapport n° 66 (13 décembre 2026), de bout en bout avec de vrais comptes.
//!
//! M2 : la recette `lingot://recettes/code`, prise telle quelle dans son
//! fichier, borne le total des essais par compte et par fenêtre. Avant, une
//! boucle « demander un code, essayer » remettait le compteur à zéro à
//! chaque tour : 2 000 essais en dix secondes. Ici la même boucle est
//! rejouée : la demande est refusée (409) tant que la fenêtre court, le
//! compteur ne redescend pas, et le bon code ne vaut plus rien.
//!
//! Aussi : un `timestamp` borné par une `date` (`>=`, `<`).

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

const TOML: &str = "name = \"r66\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

/// Les blocs `sql` de la recette, lus dans le fichier que sert le MCP.
fn recipe() -> String {
    let text = include_str!("../../lingot-mcp/resources/recettes/code.md");
    let blocks: Vec<&str> = text
        .split("```sql\n")
        .skip(1)
        .filter_map(|b| b.split_once("\n```").map(|x| x.0))
        .collect();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].matches("interval '10 minutes'").count(), 2, "{}", blocks[0]);
    blocks[0].to_string()
}

const BEFORE: &str = "
table orders (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
predicate owns_order(order_id id) as
  exists (select 1 from orders o where o.id = :order_id and o.owner = session.user_id);
";

const AFTER: &str = "
action new_order(name text) as
begin
  let o = insert into orders (name) values (:name) returning id;
  return :o as id;
end;
policy new_order: authenticated;
expose action new_order as post \"/api/orders\";
expose action ask_code as post \"/api/ask\";
expose action confirm as post \"/api/confirm\";

view codes_all() as select c.owner, c.order_id, c.code, c.tries from codes c order by c.id limit 100;
policy codes_all: operator;
expose view codes_all as get \"/_test/codes\";

view my_orders() as select o.id, o.name from orders o where o.owner = session.user_id order by o.id limit 100;
policy my_orders: authenticated;
expose view my_orders as get \"/api/orders\";

-- Un `timestamp` borné par une `date` : le jour entier, puis avant, puis après.
view sent_today() as
  select c.id from codes c where c.owner = session.user_id and c.sent_at >= today() and c.sent_at < today() + 1 limit 10;
policy sent_today: authenticated;
expose view sent_today as get \"/api/sent/today\";
view sent_before() as
  select c.id from codes c where c.owner = session.user_id and c.sent_at < today() limit 10;
policy sent_before: authenticated;
expose view sent_before as get \"/api/sent/before\";
view sent_after() as
  select c.id from codes c where c.owner = session.user_id and today() + 1 <= c.sent_at limit 10;
policy sent_after: authenticated;
expose view sent_after as get \"/api/sent/after\";

view me() returns one as
  select u.id from auth_user u where u.id = session.user_id;
policy me: authenticated;
expose view me as get \"/api/me\";

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/settings\" () render \"settings.html\";
";

/// L'application : la recette entre une table `orders` et ses routes.
/// `window` remplace les dix minutes de la recette.
fn app(window: &str) -> String {
    let sql = recipe().replace("interval '10 minutes'", &format!("interval '{window}'"));
    format!("{BEFORE}{sql}{AFTER}")
}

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
    let dir = std::env::temp_dir().join(format!("lingot-web-r66-{}-{name}", std::process::id()));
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

/// La ligne de code du compte (une seule : `unique (owner)`).
fn code_row(body: &str, owner: u64) -> Option<(String, u64)> {
    let row = body.split('{').find(|r| r.contains(&format!("\"owner\":{owner},")))?;
    let text = |key: &str| {
        let at = row.find(&format!("\"{key}\":")).unwrap() + key.len() + 3;
        row[at..]
            .trim_start_matches('"')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
    };
    Some((text("code"), text("tries").parse().unwrap()))
}

fn other(code: &str) -> &'static str {
    if code == "000000" { "111111" } else { "000000" }
}

#[tokio::test]
async fn asking_and_trying_in_a_loop_is_blocked_for_the_account() {
    let s = start("loop", &app("10 minutes")).await;
    let port = s.port;
    let (alice, uid) = account(port, "alice").await;
    let a = id_of(&post(port, &alice, "/api/orders", "{\"name\":\"a\"}").await.body);
    let b = id_of(&post(port, &alice, "/api/orders", "{\"name\":\"b\"}").await.body);
    let ask = |o: u64| format!("{{\"order_id\":{o}}}");
    let confirm = |o: u64, c: &str| format!("{{\"order_id\":{o},\"code\":\"{c}\"}}");
    assert_eq!(post(port, &alice, "/api/ask", &ask(a)).await.status, 200);
    let (code, tries) = code_row(&seen(port, "/_test/codes").await, uid).unwrap();
    assert!(code.len() == 6 && code.bytes().all(|x| x.is_ascii_digit()), "{code}");
    assert_eq!(tries, 0);
    // La boucle de l'attaque : demander un code (pour la même commande ou
    // pour une autre), puis essayer. Aucune demande ne passe, aucune ne
    // remet le compteur à zéro.
    let mut refused = 0;
    for n in 1..=40u64 {
        let r = post(port, &alice, "/api/ask", &ask(if n % 2 == 0 { a } else { b })).await;
        assert_eq!(r.status, 409, "ask {n}: {}", r.body);
        assert!(r.body.contains("code_already_sent"), "{}", r.body);
        refused += 1;
        let r = post(port, &alice, "/api/confirm", &confirm(a, other(&code))).await;
        assert_eq!(r.status, 200, "{}", r.body);
        let (same, tries) = code_row(&seen(port, "/_test/codes").await, uid).unwrap();
        assert_eq!(same, code, "the code did not change");
        assert_eq!(tries, n, "the counter only grows");
    }
    assert_eq!(refused, 40);
    // Cinq essais valaient ; le bon code ne vaut plus rien, la commande
    // est toujours là.
    let r = post(port, &alice, "/api/confirm", &confirm(a, &code)).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let orders = send(port, "GET", "/api/orders", &[("authorization", &alice)], "").await;
    assert!(orders.body.contains(&format!("\"id\":{a},")), "{}", orders.body);
    // Un seul code par compte : la seconde commande n'en a pas eu.
    let codes = seen(port, "/_test/codes").await;
    assert_eq!(codes.matches("\"owner\":").count(), 1, "{codes}");
    // Le plafond est par compte : un autre compte demande et confirme.
    let (bob, bid) = account(port, "bob").await;
    let c = id_of(&post(port, &bob, "/api/orders", "{\"name\":\"c\"}").await.body);
    assert_eq!(post(port, &bob, "/api/ask", &ask(c)).await.status, 200);
    let (bcode, _) = code_row(&seen(port, "/_test/codes").await, bid).unwrap();
    // Le code de Bob ne confirme pas la commande d'Alice.
    let r = post(port, &alice, "/api/confirm", &confirm(a, &bcode)).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let orders = send(port, "GET", "/api/orders", &[("authorization", &alice)], "").await;
    assert!(orders.body.contains(&format!("\"id\":{a},")), "{}", orders.body);
    let r = post(port, &bob, "/api/confirm", &confirm(c, &bcode)).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let orders = send(port, "GET", "/api/orders", &[("authorization", &bob)], "").await;
    assert!(!orders.body.contains(&format!("\"id\":{c},")), "{}", orders.body);

    // Un `timestamp` borné par une `date` : le code d'Alice est d'aujourd'hui.
    let got = |path: &'static str| {
        let alice = alice.clone();
        async move { send(port, "GET", path, &[("authorization", &alice)], "").await }
    };
    let today = got("/api/sent/today").await;
    assert!(today.status == 200 && today.body.contains("\"id\":"), "{}", today.body);
    for path in ["/api/sent/before", "/api/sent/after"] {
        let r = got(path).await;
        assert!(r.status == 200 && !r.body.contains("\"id\":"), "{path}: {}", r.body);
    }
}

#[tokio::test]
async fn the_window_passes_and_a_good_code_frees_the_next_one() {
    // La même recette, la fenêtre ramenée à deux secondes.
    let s = start("window", &app("2 seconds")).await;
    let port = s.port;
    let (alice, uid) = account(port, "alice").await;
    let a = id_of(&post(port, &alice, "/api/orders", "{\"name\":\"a\"}").await.body);
    let b = id_of(&post(port, &alice, "/api/orders", "{\"name\":\"b\"}").await.body);
    let ask = |o: u64| format!("{{\"order_id\":{o}}}");
    let confirm = |o: u64, c: &str| format!("{{\"order_id\":{o},\"code\":\"{c}\"}}");
    assert_eq!(post(port, &alice, "/api/ask", &ask(a)).await.status, 200);
    let (old, _) = code_row(&seen(port, "/_test/codes").await, uid).unwrap();
    for _ in 0..2 {
        post(port, &alice, "/api/confirm", &confirm(a, other(&old))).await;
    }
    // La fenêtre passée, l'ancien code est mort, même juste.
    tokio::time::sleep(std::time::Duration::from_millis(2_300)).await;
    post(port, &alice, "/api/confirm", &confirm(a, &old)).await;
    let orders = send(port, "GET", "/api/orders", &[("authorization", &alice)], "").await;
    assert!(orders.body.contains(&format!("\"id\":{a},")), "{}", orders.body);
    // Un nouveau code se demande, et le compteur repart avec lui.
    assert_eq!(post(port, &alice, "/api/ask", &ask(a)).await.status, 200);
    let (code, tries) = code_row(&seen(port, "/_test/codes").await, uid).unwrap();
    assert_eq!(tries, 0);
    // Le bon code agit, une fois : sa ligne disparaît.
    post(port, &alice, "/api/confirm", &confirm(a, &code)).await;
    let orders = send(port, "GET", "/api/orders", &[("authorization", &alice)], "").await;
    assert!(!orders.body.contains(&format!("\"id\":{a},")), "{}", orders.body);
    assert!(code_row(&seen(port, "/_test/codes").await, uid).is_none());
    // Le suivant se demande sans attendre.
    assert_eq!(post(port, &alice, "/api/ask", &ask(b)).await.status, 200);
}

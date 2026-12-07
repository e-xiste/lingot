//! `json_id` de bout en bout, par HTTP sur un vrai serveur (rapport n° 30,
//! M1) : une ingestion rattache des lignes aux listes existantes de
//! l'utilisateur. Un élément qui nomme la liste d'un autre compte ne rattache
//! rien (la jointure le filtre), un `id` absent ou invalide non plus.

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

const TOML: &str = "name = \"lists\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/l.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table lists (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  name text not null
);
table items (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  title text not null,
  pos int not null
);

action new_list(name text) as
begin
  let l = insert into lists (owner, name) values (session.user_id, :name) returning id;
  return :l as id;
end;
policy new_list: authenticated;
expose action new_list as post \"/api/lists\";

-- Chaque élément nomme sa liste ; seules celles de l'utilisateur sont jointes.
action attach(doc json) as
begin
  insert into items (list_id, title, pos)
    select x.id, coalesce(json_text(e.value, '/title'), ''), e.index
    from json_each(:doc, '/items') e
    join lists x on x.id = json_id(e.value, '/list_id')
    where x.owner = session.user_id;
end;
policy attach: authenticated;
expose action attach as post \"/api/attach\";

view items_all() as
  select i.list_id, i.title, i.pos from items i order by i.id limit 100;
policy items_all: operator;
expose view items_all as get \"/_test/items\";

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

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-json-id-{}-{name}", std::process::id()));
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
    let app = App::with_operator(store, program, None, true, Some(SECRET.to_string())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
}

/// Envoie le formulaire de `page` vers `action`.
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

/// Crée un compte et rend l'en-tête `Authorization` d'un jeton d'API.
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

async fn new_list(port: u16, bearer: &str, name: &str) -> u64 {
    let r = send(
        port,
        "POST",
        "/api/lists",
        &[JSON, ("authorization", bearer)],
        &format!("{{\"name\":\"{name}\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let digits: String = r
        .body
        .split("\"id\":")
        .nth(1)
        .unwrap()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().unwrap()
}

async fn items(port: u16) -> String {
    let r = send(port, "GET", "/_test/items", &[OP], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body
}

#[tokio::test]
async fn an_ingestion_attaches_rows_to_the_users_own_parents_only() {
    let s = start("attach").await;
    let port = s.port;
    let ann = account(port, "ann").await;
    let bob = account(port, "bob").await;
    let a1 = new_list(port, &ann, "courses").await;
    let a2 = new_list(port, &ann, "lectures").await;
    let b1 = new_list(port, &bob, "secret").await;

    // Deux éléments vers les listes d'Ann ; un vers celle de Bob ; puis des
    // identifiants absents, nuls, négatifs, décimaux, textuels, trop grands
    // ou d'une liste qui n'existe pas.
    let doc = format!(
        "{{\"doc\":{{\"items\":[\
         {{\"list_id\":{a1},\"title\":\"pain\"}},\
         {{\"list_id\":{a2},\"title\":\"livre\"}},\
         {{\"list_id\":{b1},\"title\":\"intrus\"}},\
         {{\"title\":\"sans liste\"}},\
         {{\"list_id\":null,\"title\":\"nul\"}},\
         {{\"list_id\":0,\"title\":\"zero\"}},\
         {{\"list_id\":-{a1},\"title\":\"negatif\"}},\
         {{\"list_id\":{a1}.0,\"title\":\"decimal\"}},\
         {{\"list_id\":{a1}e0,\"title\":\"exposant\"}},\
         {{\"list_id\":\"{a1}\",\"title\":\"texte\"}},\
         {{\"list_id\":18446744073709551616,\"title\":\"trop grand\"}},\
         {{\"list_id\":999999,\"title\":\"inconnue\"}}\
         ]}}}}"
    );
    let r = send(port, "POST", "/api/attach", &[JSON, ("authorization", &ann)], &doc).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let got = items(port).await;
    assert!(
        got.contains(&format!("\"list_id\":{a1},\"title\":\"pain\",\"pos\":0")),
        "{got}"
    );
    assert!(
        got.contains(&format!("\"list_id\":{a2},\"title\":\"livre\",\"pos\":1")),
        "{got}"
    );
    for absent in [
        "intrus",
        "sans liste",
        "nul",
        "zero",
        "negatif",
        "decimal",
        "exposant",
        "texte",
        "trop grand",
        "inconnue",
    ] {
        assert!(!got.contains(&format!("\"{absent}\"")), "{absent}: {got}");
    }
    assert_eq!(got.matches("\"title\"").count(), 2, "{got}");

    // Bob, lui, rattache à sa liste, et rien à celles d'Ann.
    let doc = format!(
        "{{\"doc\":{{\"items\":[{{\"list_id\":{b1},\"title\":\"a lui\"}},{{\"list_id\":{a1},\"title\":\"vol\"}}]}}}}"
    );
    let r = send(port, "POST", "/api/attach", &[JSON, ("authorization", &bob)], &doc).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let got = items(port).await;
    assert!(
        got.contains(&format!("\"list_id\":{b1},\"title\":\"a lui\",\"pos\":0")),
        "{got}"
    );
    assert!(!got.contains("\"vol\""), "{got}");
    assert_eq!(got.matches("\"title\"").count(), 3, "{got}");

    // Sans compte : la règle refuse avant tout.
    let r = send(port, "POST", "/api/attach", &[JSON], &doc).await;
    assert_eq!(r.status, 401, "{}", r.body);
}

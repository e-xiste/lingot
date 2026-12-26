//! `on conflict (k) do update` de bout en bout, par HTTP sur un vrai
//! serveur (7 décembre 2026) : une ingestion met à jour les lignes déjà
//! présentes de l'utilisateur au lieu de les ignorer. Deux comptes réels :
//! la clé `(owner, ref)` porte le compte, un flux de Bob ne touche jamais
//! la ligne d'Ann de même `ref`. Deux éléments de même clé dans un flux, ou
//! une mise à jour qui viole une autre contrainte `unique`, défont toute
//! l'action. Index et unicité suivent la mise à jour ; le fil d'écriture
//! dit la table écrite, comme pour un `update` (ce qui prévient les pages
//! en direct).

use lingot_exec::AuthInput;
use lingot_store::Store;
use lingot_store::value::Value;
use lingot_web::app::App;
use lingot_web::writer::Write;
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

const TOML: &str = "name = \"offers\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/o.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table offers (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  ref text not null,
  title text not null,
  slug text,
  price int,
  hits int not null default 0,
  unique (owner, ref),
  unique (owner, slug)
);

-- Le flux de l'utilisateur : une ligne de même `ref` est mise à jour.
action feed(doc json) as
begin
  insert into offers (ref, title, slug, price)
    select coalesce(json_text(e.value, '/ref'), ''), coalesce(json_text(e.value, '/title'), ''),
           json_text(e.value, '/slug'), json_int(e.value, '/price')
    from json_each(:doc, '/offers') e
    where json_text(e.value, '/ref') is not null
    on conflict (owner, ref) do update
      set title = excluded.title, slug = coalesce(excluded.slug, offers.slug),
          price = coalesce(excluded.price, offers.price), hits = offers.hits + 1;
end;
policy feed: authenticated;
expose action feed as post \"/api/feed\";

-- Une ligne, puis une erreur : rien ne reste.
action put(ref text, title text, fail bool = false) as
begin
  insert into offers (ref, title) values (:ref, :title)
    on conflict (owner, ref) do update set title = excluded.title, hits = offers.hits + 1;
  check not :fail else 'failed';
end;
policy put: authenticated;
expose action put as post \"/api/put\";

-- L'opérateur baisse un prix, jamais ne le monte.
action reprice(owner id, ref text, price int) as
begin
  insert into offers (owner, ref, title, price) values (:owner, :ref, '', :price)
    on conflict (owner, ref) do update set price = excluded.price
    where offers.price is null or excluded.price < offers.price;
end;
policy reprice: operator;

view offers_all() as
  select o.owner, o.ref, o.title, o.slug, o.price, o.hits from offers o order by o.id limit 100;
policy offers_all: operator;
expose view offers_all as get \"/_test/offers\";

view by_title(title text) as
  select o.ref from offers o where o.owner = session.user_id and o.title = :title limit 10;
policy by_title: authenticated;
expose view by_title as get \"/api/by-title\";

view by_slug(slug text) as
  select o.ref from offers o where o.owner = session.user_id and o.slug = :slug limit 10;
policy by_slug: authenticated;
expose view by_slug as get \"/api/by-slug\";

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
    let dir = std::env::temp_dir().join(format!("lingot-web-upsert-{}-{name}", std::process::id()));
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
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served { port, app, dir, server }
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

async fn offers(port: u16) -> String {
    let r = send(port, "GET", "/_test/offers", &[OP], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body
}

async fn feed(port: u16, bearer: &str, items: &str) -> Resp {
    let body = format!("{{\"doc\":{{\"offers\":[{items}]}}}}");
    send(port, "POST", "/api/feed", &[JSON, ("authorization", bearer)], &body).await
}

async fn get(port: u16, bearer: &str, path: &str) -> String {
    let r = send(port, "GET", path, &[("authorization", bearer)], "").await;
    assert_eq!(r.status, 200, "{path}: {}", r.body);
    r.body
}

#[tokio::test]
async fn a_feed_updates_the_users_own_rows_and_never_another_users() {
    let s = start("feed").await;
    let port = s.port;
    let ann = account(port, "ann").await;
    let bob = account(port, "bob").await;

    let r = feed(
        port,
        &ann,
        "{\"ref\":\"a\",\"title\":\"A\",\"slug\":\"s-a\",\"price\":10},{\"ref\":\"b\",\"title\":\"B\",\"slug\":\"s-b\"}",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let got = offers(port).await;
    assert!(
        got.contains("\"owner\":1,\"ref\":\"a\",\"title\":\"A\",\"slug\":\"s-a\",\"price\":10,\"hits\":0"),
        "{got}"
    );
    assert_eq!(got.matches("\"ref\"").count(), 2, "{got}");

    // Le même flux, revu : `a` est mise à jour (titre, prix gardé par
    // `coalesce`, compteur), `c` est créée.
    let r = feed(
        port,
        &ann,
        "{\"ref\":\"a\",\"title\":\"A2\"},{\"ref\":\"c\",\"title\":\"C\"}",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let got = offers(port).await;
    assert!(
        got.contains("\"owner\":1,\"ref\":\"a\",\"title\":\"A2\",\"slug\":\"s-a\",\"price\":10,\"hits\":1"),
        "{got}"
    );
    assert!(got.contains("\"ref\":\"c\",\"title\":\"C\""), "{got}");
    assert_eq!(got.matches("\"ref\"").count(), 3, "{got}");
    // L'index du titre suit la mise à jour : l'ancien titre ne trouve plus rien.
    assert!(
        get(port, &ann, "/api/by-title?title=A2")
            .await
            .contains("\"ref\":\"a\"")
    );
    assert!(!get(port, &ann, "/api/by-title?title=A").await.contains("\"ref\""));

    // Bob envoie la même `ref` : sa propre ligne, celle d'Ann ne bouge pas.
    let r = feed(port, &bob, "{\"ref\":\"a\",\"title\":\"vol\",\"price\":1}").await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = feed(port, &bob, "{\"ref\":\"a\",\"title\":\"vol2\"}").await;
    assert_eq!(r.status, 200, "{}", r.body);
    let got = offers(port).await;
    assert!(
        got.contains("\"owner\":1,\"ref\":\"a\",\"title\":\"A2\",\"slug\":\"s-a\",\"price\":10,\"hits\":1"),
        "{got}"
    );
    assert!(
        got.contains("\"owner\":2,\"ref\":\"a\",\"title\":\"vol2\",\"slug\":null,\"price\":1,\"hits\":1"),
        "{got}"
    );
    assert!(!get(port, &ann, "/api/by-title?title=vol2").await.contains("\"ref\""));

    // Deux éléments de même clé dans un flux : `unique_violation`, et
    // l'élément valide qui les précède est défait avec eux.
    let before = offers(port).await;
    let r = feed(
        port,
        &ann,
        "{\"ref\":\"d\",\"title\":\"D\"},{\"ref\":\"e\",\"title\":\"E1\"},{\"ref\":\"e\",\"title\":\"E2\"}",
    )
    .await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("unique_violation"), "{}", r.body);
    assert_eq!(offers(port).await, before);
    // Même chose quand la seconde occurrence vise une ligne déjà présente.
    let r = feed(
        port,
        &ann,
        "{\"ref\":\"a\",\"title\":\"X1\"},{\"ref\":\"a\",\"title\":\"X2\"}",
    )
    .await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert_eq!(offers(port).await, before);

    // Une autre contrainte `unique` reste une erreur, mise à jour comme
    // insertion : `a` ne prend pas le `slug` de `b`, `z` non plus.
    for items in [
        "{\"ref\":\"c\",\"title\":\"C2\"},{\"ref\":\"a\",\"title\":\"A3\",\"slug\":\"s-b\"}",
        "{\"ref\":\"z\",\"title\":\"Z\",\"slug\":\"s-b\"}",
    ] {
        let r = feed(port, &ann, items).await;
        assert_eq!(r.status, 400, "{items}: {}", r.body);
        assert!(r.body.contains("unique_violation"), "{}", r.body);
        assert_eq!(offers(port).await, before, "{items}");
    }
    // L'index unique du `slug` suit une mise à jour réussie : `s-a` se libère.
    let r = feed(port, &ann, "{\"ref\":\"a\",\"title\":\"A2\",\"slug\":\"s-new\"}").await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(
        get(port, &ann, "/api/by-slug?slug=s-new")
            .await
            .contains("\"ref\":\"a\"")
    );
    assert!(!get(port, &ann, "/api/by-slug?slug=s-a").await.contains("\"ref\""));
    let r = feed(port, &ann, "{\"ref\":\"c\",\"title\":\"C\",\"slug\":\"s-a\"}").await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(get(port, &ann, "/api/by-slug?slug=s-a").await.contains("\"ref\":\"c\""));

    // Sans compte : la règle refuse avant tout.
    let body = "{\"doc\":{\"offers\":[{\"ref\":\"a\",\"title\":\"anon\"}]}}";
    let r = send(port, "POST", "/api/feed", &[JSON], body).await;
    assert_eq!(r.status, 401, "{}", r.body);
}

#[tokio::test]
async fn an_insert_values_upsert_is_undone_with_its_action() {
    let s = start("values").await;
    let port = s.port;
    let ann = account(port, "ann").await;
    let put = |body: &'static str| {
        let ann = ann.clone();
        async move { send(port, "POST", "/api/put", &[JSON, ("authorization", &ann)], body).await }
    };
    let r = put("{\"ref\":\"a\",\"title\":\"A\"}").await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = put("{\"ref\":\"a\",\"title\":\"A2\"}").await;
    assert_eq!(r.status, 200, "{}", r.body);
    let got = offers(port).await;
    assert!(
        got.contains("\"ref\":\"a\",\"title\":\"A2\",\"slug\":null,\"price\":null,\"hits\":1"),
        "{got}"
    );
    assert_eq!(got.matches("\"ref\"").count(), 1, "{got}");
    // La mise à jour, puis un `check` qui échoue : défaite.
    let r = put("{\"ref\":\"a\",\"title\":\"A3\",\"fail\":true}").await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("failed"), "{}", r.body);
    assert_eq!(offers(port).await, got);
    assert!(
        get(port, &ann, "/api/by-title?title=A2")
            .await
            .contains("\"ref\":\"a\"")
    );
    assert!(!get(port, &ann, "/api/by-title?title=A3").await.contains("\"ref\""));
}

#[tokio::test]
async fn the_writer_reports_the_table_of_an_update_on_conflict() {
    let s = start("writer").await;
    let port = s.port;
    let _ann = account(port, "ann").await;
    let app = &s.app;
    let reprice = |price: i64| {
        let program = app.live().program.clone();
        let action = program.action("reprice").unwrap();
        let write = Write::Action {
            action,
            params: vec![Value::Id(1), Value::text("a"), Value::Int(price)],
            user: None,
            operator: true,
            auth: AuthInput::default(),
            then: None,
        };
        async move { app.writer.send(program, write).await.unwrap() }
    };
    let names = |w: &lingot_web::writer::Written| -> Vec<String> {
        let program = app.live().program.clone();
        w.tables
            .iter()
            .map(|&t| program.schema.tables[t].name.clone())
            .collect()
    };
    // Créée, puis baissée : la table est écrite.
    assert_eq!(names(&reprice(20).await), ["offers"]);
    assert_eq!(names(&reprice(15).await), ["offers"]);
    // Le `where` de la mise à jour refuse une hausse : rien n'est écrit, et
    // aucune page n'est prévenue.
    assert!(names(&reprice(30).await).is_empty());
    let got = offers(port).await;
    assert!(
        got.contains("\"owner\":1,\"ref\":\"a\",\"title\":\"\",\"slug\":null,\"price\":15,\"hits\":0"),
        "{got}"
    );
}

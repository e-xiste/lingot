//! Rapport du testeur n° 60 (10 décembre 2026), côté serveur : modules
//! client par HTTP. M3 (`Vary` et adresse de relecture), M5 (`viewport`),
//! m1 (`lingot-actions`), m2 (`form-action`, `base-uri`), m5 (refus en
//! JSON), m6 (chargement `returns one` sans ligne).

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
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
    }
    /// Toutes les valeurs d'un en-tête répété, jointes.
    fn all(&self, name: &str) -> String {
        self.head
            .lines()
            .filter_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
            .collect::<Vec<_>>()
            .join(", ")
    }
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

const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");
const CALL: (&str, &str) = ("x-lingot-module", "1");
const DATA: (&str, &str) = ("x-lingot-data", "sales");

const TOML: &str = "name = \"shop\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/s.redb\"\n";

const SOURCE: &str = "
table sales (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  label text not null,
  total int not null
);
view my_sales() as
  select s.id, s.label, s.total from sales s where s.owner = session.user_id order by s.id limit 100;
policy my_sales: authenticated;
view pub_sales() as select s.id, s.label from sales s order by s.id limit 100 scan (sales);
policy pub_sales: public;
view who() returns one as select u.id, u.email from auth_user u where u.id = session.user_id;
policy who: public;
action add_sale(label text, total int) as
begin
  check :total >= 0 else 'negative';
  insert into sales (owner, label, total) values (session.user_id, :label, :total);
end;
policy add_sale: authenticated;
action del_sale(id id) as
begin
  delete from sales where id = :id and owner = session.user_id;
end;
policy del_sale: authenticated;
action wipe() as
begin
  delete from sales where owner = session.user_id;
end;
policy wipe: authenticated;
layout \"base.html\" load me = who();
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () authenticated load sales = my_sales() render \"home.html\" layout \"base.html\";
page \"/manage\" () authenticated load sales = my_sales() render \"manage.html\" layout \"base.html\";
page \"/cached\" (q text = '') load sales = pub_sales() cache interval '1 hour' render \"cached.html\";
page \"/plain\" () render \"plain.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Shop</title></head><body>{{> content}}<aside lingot-module=\"badge\" lingot-data=\"me\">{{me.email}}</aside></body></html>";
const BARE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Shop</title></head><body>";
const LOGIN: &str = "<h1>Sign in</h1><form lingot-action=\"auth_signup\"><label>Email <input type=\"email\" name=\"email\"></label>\
<label>Password <input type=\"password\" name=\"password\"></label><button>Sign up</button></form>\
<form lingot-action=\"auth_login\"><label>Email <input type=\"email\" name=\"email\"></label>\
<label>Password <input type=\"password\" name=\"password\"></label><button>Sign in</button></form>";
const HOME: &str = "<h1>Sales</h1><div lingot-module=\"chart\" lingot-data=\"sales\" lingot-actions=\"add_sale\"><ul>{{#each sales.rows as s}}<li>{{s.label}}</li>{{/each}}</ul></div>";
const MANAGE: &str = "<h1>Manage</h1>{{#each sales.rows as s}}<form lingot-action=\"del_sale\"><input type=\"hidden\" name=\"id\" value=\"{{s.id}}\"><button>Delete {{s.label}}</button></form>{{/each}}\
<form method=\"get\" action=\"https://search.example.org/find\"><label>Q <input name=\"q\"></label><button>Search</button></form>";
const CHART: &str =
    "export default function (host, data, lingot) {\n  host.textContent = String(data.rows.length);\n}\n";
const BADGE: &str = "export default function (host, data) {\n  host.textContent = data ? data.email : \"\";\n}\n";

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
    let dir = std::env::temp_dir().join(format!("lingot-web-r60-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("client")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("client/chart.js"), CHART).unwrap();
    std::fs::write(dir.join("client/badge.js"), BADGE).unwrap();
    let cached = format!(
        "{BARE}<h1>Cached</h1><div lingot-module=\"chart\" lingot-data=\"sales\"><ul>{{{{#each sales.rows as s}}}}<li>{{{{s.label}}}}</li>{{{{/each}}}}</ul></div></body></html>"
    );
    let plain = format!("{BARE}<h1>Plain</h1></body></html>");
    for (file, html) in [
        ("base.html", BASE),
        ("login.html", LOGIN),
        ("home.html", HOME),
        ("manage.html", MANAGE),
        ("cached.html", cached.as_str()),
        ("plain.html", plain.as_str()),
    ] {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
}

/// Crée un compte : (cookie de session, jeton CSRF de l'hôte de `/`).
async fn account(port: u16, email: &str) -> (String, String) {
    let shown = send(port, "GET", "/login", &[], "").await;
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").expect("anonymous cookie"));
    let body = format!(
        "_csrf={}&_back=%2Flogin&email={email}&password=motdepasse",
        shown.hidden("_csrf")
    );
    let r = send(port, "POST", "/_action/auth_signup", &[FORM, ("cookie", &anon)], &body).await;
    let session = format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    );
    let home = send(port, "GET", "/", &[("cookie", &session)], "").await;
    assert_eq!(home.status, 200, "{}", home.body);
    let key = " data-lingot-csrf=\"";
    let at = home.body.find(key).expect("token of the host") + key.len();
    let csrf = home.body[at..].split('"').next().unwrap().to_string();
    (session, csrf)
}

/// M3 : la page `cache` et sa relecture en JSON ne se confondent pas dans un
/// cache. `Vary: X-Lingot-Data` sur les deux, la relecture jamais gardée,
/// et une adresse à elle (`_data`), que la page ignore.
#[tokio::test]
async fn m3_a_cached_page_and_its_data_are_told_apart() {
    let s = start("m3").await;
    for _ in 0..2 {
        // Rendue, puis servie depuis la réponse gardée : mêmes en-têtes.
        let page = send(s.port, "GET", "/cached?q=x", &[], "").await;
        assert_eq!(page.status, 200);
        assert!(page.header("content-type").unwrap().starts_with("text/html"));
        assert_eq!(
            page.header("cache-control"),
            Some("public, max-age=0, must-revalidate, s-maxage=3600")
        );
        let vary = page.all("vary");
        assert!(
            vary.contains("Accept-Encoding") && vary.contains("X-Lingot-Data"),
            "{vary}"
        );
    }
    // La relecture, à l'adresse que le chargeur demande.
    let data = send(s.port, "GET", "/cached?q=x&_data=1", &[DATA], "").await;
    assert_eq!(data.status, 200, "{}", data.body);
    assert_eq!(data.header("content-type"), Some("application/json"));
    assert_eq!(data.header("cache-control"), Some("no-store"));
    assert!(data.all("vary").contains("X-Lingot-Data"), "{}", data.head);
    assert!(data.header("etag").is_none());
    assert_eq!(data.body, "{\"rows\":[],\"next_cursor\":null}");
    // Sans l'en-tête, l'adresse du chargeur ne rend jamais la page (règle
    // changée le 11 décembre 2026, rapport n° 61, M3 : elle rendait le HTML
    // cachable une heure, qu'un cache qui ne suit pas `Vary` aurait servi
    // au chargeur à la place du JSON). Un refus, jamais gardé.
    for path in [
        "/cached?q=x&_data=1",
        "/cached?_data=2&_x=y",
        "/cached?_data",
        "/?_data=1",
    ] {
        let b = send(s.port, "GET", path, &[], "").await;
        assert_eq!(b.status, 400, "{path}: {}", b.head);
        assert_eq!(b.body, "{\"error\":{\"code\":\"data_header_missing\"}}", "{path}");
        assert_eq!(b.header("content-type"), Some("application/json"), "{path}");
        assert_eq!(b.header("cache-control"), Some("no-store"), "{path}");
        assert!(b.header("etag").is_none(), "{path}");
    }
    // Un paramètre qui lui ressemble n'est pas elle, et la page reste gardée.
    let near = send(s.port, "GET", "/cached?q=x&_database=1", &[], "").await;
    assert!(near.header("content-type").unwrap().starts_with("text/html"));
    // Une page sans hôte de données n'a pas d'adresse de chargeur.
    let plain = send(s.port, "GET", "/plain?_data=1", &[], "").await;
    assert!(plain.header("content-type").unwrap().starts_with("text/html"));
    // Une page sans hôte de données ne varie pas sur l'en-tête.
    let plain = send(s.port, "GET", "/plain", &[], "").await;
    assert!(!plain.all("vary").contains("X-Lingot-Data"), "{}", plain.head);
    // Une page ordinaire à hôte de données aussi dit qu'elle en dépend.
    let (session, _) = account(s.port, "a@example.org").await;
    let home = send(s.port, "GET", "/", &[("cookie", &session)], "").await;
    assert!(home.all("vary").contains("X-Lingot-Data"), "{}", home.head);
    // Le chargeur relit bien sous cette adresse.
    assert!(lingot_ui::scripts::CLIENT.contains("_data: 1"));
}

/// M5 : la page servie porte `<meta name="viewport">` sans que le gabarit
/// l'écrive.
#[tokio::test]
async fn m5_a_served_page_has_a_viewport() {
    let s = start("m5").await;
    for path in ["/login", "/plain", "/cached", "/nothing-here"] {
        let r = send(s.port, "GET", path, &[], "").await;
        assert!(
            r.body
                .contains("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"></head>"),
            "{path}: {}",
            r.body
        );
    }
}

/// m1 : `lingot.act` n'appelle que les actions qu'un hôte nomme ; les
/// autres, même postées par un formulaire ailleurs, lui sont refusées
/// avant toute écriture. m5 : chaque refus est du JSON, avec un code.
#[tokio::test]
async fn m1_m5_a_module_calls_declared_actions_and_is_refused_in_json() {
    let s = start("m1").await;
    let (session, csrf) = account(s.port, "a@example.org").await;
    let cookie = ("cookie", session.as_str());
    let call = |action: &'static str, fields: String| {
        let csrf = csrf.clone();
        async move {
            send(
                s.port,
                "POST",
                &format!("/_action/{action}"),
                &[FORM, CALL, cookie],
                &format!("_csrf={csrf}&{fields}"),
            )
            .await
        }
    };
    let made = call("add_sale", "label=one&total=3".into()).await;
    assert_eq!((made.status, made.body.as_str()), (200, "{}"), "{}", made.head);
    // `del_sale` n'est nommée par aucun hôte : refusée au module...
    let r = call("del_sale", "id=1".into()).await;
    assert_eq!(r.status, 403, "{}", r.body);
    assert_eq!(r.body, "{\"error\":{\"code\":\"not_declared\"}}");
    assert_eq!(r.header("content-type"), Some("application/json"));
    let left = send(s.port, "GET", "/?_data=1", &[DATA, cookie], "").await;
    assert!(left.body.contains("\"label\":\"one\""), "{}", left.body);
    // ... mais son formulaire la poste toujours.
    let page = send(s.port, "GET", "/manage", &[cookie], "").await;
    let body = format!("_csrf={}&_back=%2Fmanage&id=1", page.hidden("_csrf"));
    let r = send(s.port, "POST", "/_action/del_sale", &[FORM, cookie], &body).await;
    assert_eq!(r.status, 303, "{}", r.body);
    // Une action sans route, un chemin inconnu : du JSON, un code.
    let r = call("wipe", String::new()).await;
    assert_eq!(r.status, 404);
    assert_eq!(r.header("content-type"), Some("application/json"));
    assert!(r.body.starts_with("{\"error\":{\"code\":\"no"), "{}", r.body);
    let r = send(s.port, "GET", "/nowhere?_data=1", &[DATA, cookie], "").await;
    assert_eq!(r.status, 404);
    assert_eq!(r.header("content-type"), Some("application/json"));
    assert!(r.body.starts_with("{\"error\":{\"code\":\"no"), "{}", r.body);
    // Une action intégrée reste un formulaire : refusée au module, sans
    // ouvrir de session (le testeur recevait 401 après une connexion faite).
    let shown = send(s.port, "GET", "/login", &[], "").await;
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").unwrap());
    let body = format!(
        "_csrf={}&email=a@example.org&password=motdepasse",
        shown.hidden("_csrf")
    );
    let r = send(
        s.port,
        "POST",
        "/_action/auth_login",
        &[FORM, CALL, ("cookie", &anon)],
        &body,
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    assert_eq!(r.body, "{\"error\":{\"code\":\"not_declared\"}}");
    assert!(r.cookie("lingot_session").is_none(), "{}", r.head);
    // Sans l'en-tête du module, la même requête ouvre la session.
    let body = format!("{body}&_back=%2Flogin");
    let r = send(s.port, "POST", "/_action/auth_login", &[FORM, ("cookie", &anon)], &body).await;
    assert_eq!(r.status, 303);
    assert!(r.cookie("lingot_session").is_some(), "{}", r.head);
}

/// m2 : une page qui charge un module de l'application ferme `form-action`
/// (à l'application et aux cibles que ses gabarits nomment) et `base-uri` ;
/// une page sans module garde la politique de toujours.
#[tokio::test]
async fn m2_a_page_with_a_module_bounds_forms_and_base() {
    let s = start("m2").await;
    let (session, _) = account(s.port, "a@example.org").await;
    let home = send(s.port, "GET", "/", &[("cookie", &session)], "").await;
    assert_eq!(
        home.header("content-security-policy"),
        Some(
            "default-src 'self'; form-action 'self' https://search.example.org; base-uri 'none'; frame-ancestors 'none'"
        )
    );
    let cached = send(s.port, "GET", "/cached", &[], "").await;
    assert_eq!(
        home.header("content-security-policy"),
        cached.header("content-security-policy")
    );
    let again = send(s.port, "GET", "/cached", &[], "").await;
    assert_eq!(
        again.header("content-security-policy"),
        cached.header("content-security-policy")
    );
    let plain = send(s.port, "GET", "/plain", &[], "").await;
    assert_eq!(
        plain.header("content-security-policy"),
        Some("default-src 'self'; frame-ancestors 'none'")
    );
}

/// m6 : le chargement `returns one` d'une mise en page, sans ligne pour un
/// visiteur sans session, est `null` pour le module, pas une liste.
#[tokio::test]
async fn m6_a_missing_single_row_is_null() {
    let s = start("m6").await;
    let anon = send(s.port, "GET", "/login", &[], "").await;
    assert!(anon.body.contains(" data-lingot-json=\"null\""), "{}", anon.body);
    let read = send(s.port, "GET", "/login?_data=1", &[("x-lingot-data", "me")], "").await;
    assert_eq!((read.status, read.body.as_str()), (200, "null"));
    let (session, _) = account(s.port, "a@example.org").await;
    let read = send(
        s.port,
        "GET",
        "/?_data=1",
        &[("x-lingot-data", "me"), ("cookie", &session)],
        "",
    )
    .await;
    assert!(
        read.body.starts_with("{\"id\":") && read.body.contains("\"email\":\"a@example.org\""),
        "{}",
        read.body
    );
}

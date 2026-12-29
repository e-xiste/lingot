//! Le type `json` de bout en bout, par HTTP sur un vrai serveur : un portail
//! d'annonces. Écriture par l'API (objet imbriqué) et relecture identique,
//! sortie en JSON (pas en chaîne), rendu échappé dans un gabarit, entrées
//! refusées (formulaire, API, chaîne de requête, import CSV), relecture après
//! un redémarrage, puis un effet dont la réponse JSON du partenaire est lue
//! par l'action `then` avec `response.json`.

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use lingot_store::Store;
use lingot_web::app::App;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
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
    /// Ce qui suit `label=` jusqu'au prochain `<`.
    fn shown(&self, label: &str) -> String {
        let key = format!("{label}=");
        let at = self
            .body
            .find(&key)
            .unwrap_or_else(|| panic!("no {label} in {}", self.body))
            + key.len();
        self.body[at..].split('<').next().unwrap().to_string()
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

/// Encode une valeur de formulaire.
fn form_value(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

const SECRET: &str = "s3cret-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);
const JSON: (&str, &str) = ("content-type", "application/json");
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

const TOML: &str = "name = \"ads\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/ads.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

/// La source ; `port` est celui du partenaire (serveur local du test).
fn source(port: u16) -> String {
    format!(
        "
table ads (
  id id primary key,
  title text not null,
  data json,
  meta json not null default '{{\"v\": 1}}'
);
table offers (
  id id primary key,
  ref text not null,
  partner text,
  price decimal(2),
  has_doc bool not null,
  body text not null
);

action add_ad(title text, data json) as
begin
  let id = insert into ads (title, data) values (:title, :data) returning id;
  return :id as id, :data as data;
end;
policy add_ad: public;
expose action add_ad as post \"/api/ads\";

view ad(id id) returns one as
  select a.title, a.data, a.meta,
         json_text(a.data, '/status') as status,
         json_decimal(a.data, '/price/amount', 2) as price,
         json_get(a.data, '/tags') as tags
  from ads a where a.id = :id;
policy ad: public;
expose view ad as get \"/api/ads/{{id}}\";

view search(f json = null) as
  select a.id from ads a
  where json_text(a.data, '/status') = json_text(:f, '/status')
  order by a.id limit 50 scan (ads);
policy search: public;
expose view search as get \"/api/search\";

view all_ads() as select a.id, a.title, a.data from ads a order by a.id limit 100 scan (ads);
policy all_ads: public;

effect quote(ref text, payload json) as
  post \"http://127.0.0.1:{port}/quote\"
  json (ref => :ref, payload => :payload)
  retry 1
  then got(ref => :ref, doc => response.json, body => response.body)
  else lost(ref => :ref);

action got(ref text, doc json = null, body text) as
begin
  insert into offers (ref, partner, price, has_doc, body)
    values (:ref, json_text(:doc, '/partner_ref'), json_decimal(:doc, '/price', 2), :doc is not null, :body);
end;
policy got: operator;

action lost(ref text) as
begin
  insert into offers (ref, has_doc, body) values (:ref, false, 'lost');
end;
policy lost: operator;

action ask(ref text, payload json) as
begin
  perform quote(ref => :ref, payload => :payload);
end;
policy ask: public;
expose action ask as post \"/api/ask\";

view offers_all() as
  select o.ref, o.partner, o.price, o.has_doc, length(o.body) as size
  from offers o order by o.id limit 100;
policy offers_all: operator;
expose view offers_all as get \"/_test/offers\";

page \"/login\" () render \"login.html\";
page \"/\" () load list = all_ads() render \"home.html\";
"
    )
}

const TEMPLATES: [(&str, &str); 2] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "home.html",
        "<ul>{{#each list.rows as a}}<li>{{a.title}} {{a.data}}</li>{{/each}}</ul><form lingot-action=\"add_ad\"><input name=\"title\"><textarea name=\"data\"></textarea><button>ok</button></form><p>error={{request.error}}</p>",
    ),
];

struct Served {
    port: u16,
    app: Arc<App>,
    store: Arc<Store>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Served {
    /// Arrête le serveur et rend la base : le magasin est fermé au retour.
    async fn stop(self) {
        self.server.abort();
        let _ = self.server.await;
        drop(self.app);
        for _ in 0..500 {
            if Arc::strong_count(&self.store) == 1 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the store is still in use");
    }
}

fn case_dir(name: &str, port: u16) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-web-json-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), source(port)).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    dir
}

async fn serve(dir: &Path) -> Served {
    let program = lingot_web::load_program(dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store.clone(), program, None, true, Some(SECRET.to_string())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served {
        port,
        app,
        store,
        server,
    }
}

fn invalid(param: &str, expected: &str) -> String {
    format!("{{\"error\":{{\"code\":\"invalid_param\",\"param\":\"{param}\",\"expected\":\"{expected}\"}}}}")
}

const DATA: &str =
    "json: one JSON document (RFC 8259), without a key twice in one object, at most 65536 bytes once compact";

// ---- Le partenaire ----

/// Un serveur HTTP local : garde le corps de chaque requête, répond par la
/// suite de réponses prévue, puis par `200 ok`.
/// Réponses prévues : (statut, corps).
type Script = Arc<Mutex<VecDeque<(u16, Vec<u8>)>>>;

struct Partner {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
    script: Script,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Partner {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Partner {
    async fn start() -> Partner {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let script: Script = Arc::default();
        let (seen2, script2) = (seen.clone(), script.clone());
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let (seen, script) = (seen2.clone(), script2.clone());
                tokio::spawn(async move {
                    let service = service_fn(move |req: Request<Incoming>| {
                        let (seen, script) = (seen.clone(), script.clone());
                        async move {
                            let body = req
                                .into_body()
                                .collect()
                                .await
                                .map(|b| b.to_bytes())
                                .unwrap_or_default();
                            seen.lock().unwrap().push(String::from_utf8_lossy(&body).to_string());
                            let (status, body) = script.lock().unwrap().pop_front().unwrap_or((200, b"ok".to_vec()));
                            Ok::<_, std::convert::Infallible>(
                                Response::builder()
                                    .status(status)
                                    .header("content-type", "application/json")
                                    .body(Full::new(Bytes::from(body)))
                                    .unwrap(),
                            )
                        }
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        Partner {
            port,
            seen,
            script,
            task,
        }
    }

    fn plan(&self, status: u16, body: &[u8]) {
        self.script.lock().unwrap().push_back((status, body.to_vec()));
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}

/// Attend qu'une condition tienne ; échoue après cinq secondes.
macro_rules! eventually {
    ($cond:expr, $($why:tt)*) => {{
        let mut ok = false;
        for _ in 0..500 {
            if $cond {
                ok = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(ok, $($why)*);
    }};
}

async fn offers(port: u16) -> String {
    let r = send(port, "GET", "/_test/offers", &[OP], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body
}

// ---- Les tests ----

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_nested_object_written_by_the_api_is_read_back_identical() {
    let dir = case_dir("api", 9);
    let s = serve(&dir).await;
    let port = s.port;
    let data = r#"{"status": "ok", "price": {"amount": 12.5, "cur": "EUR"}, "tags": ["vélo", "<b>"], "n": null, "big": 123456789012345678901234567890, "deep": {"a": [{"b": [true, false]}]}}"#;
    let compact = r#"{"status":"ok","price":{"amount":12.5,"cur":"EUR"},"tags":["vélo","<b>"],"n":null,"big":123456789012345678901234567890,"deep":{"a":[{"b":[true,false]}]}}"#;
    let r = send(
        port,
        "POST",
        "/api/ads",
        &[JSON],
        &format!("{{\"title\":\"Vélo\",\"data\":{data}}}"),
    )
    .await;
    // L'action rend le document en JSON, pas en chaîne.
    assert_eq!(
        (r.status, r.body.as_str()),
        (200, format!("{{\"id\":1,\"data\":{compact}}}").as_str())
    );
    let r = send(port, "GET", "/api/ads/1", &[], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    // Décimaux : nombres JSON depuis le 29 décembre 2026 (#37), des chaînes avant.
    assert_eq!(
        r.body,
        format!(
            "{{\"title\":\"Vélo\",\"data\":{compact},\"meta\":{{\"v\":1}},\"status\":\"ok\",\"price\":12.50,\"tags\":[\"vélo\",\"<b>\"]}}"
        )
    );
    // Toute valeur racine : une chaîne reste une chaîne JSON.
    let r = send(
        port,
        "POST",
        "/api/ads",
        &[JSON],
        "{\"title\":\"s\",\"data\":\"{\\\"a\\\":1}\"}",
    )
    .await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (200, "{\"id\":2,\"data\":\"{\\\"a\\\":1}\"}")
    );
    let r = send(port, "GET", "/api/ads/2", &[], "").await;
    assert!(
        r.body.contains("\"status\":null,\"price\":null,\"tags\":null"),
        "{}",
        r.body
    );

    // Dans un gabarit : le texte compact, échappé comme tout texte (le
    // contenu d'un élément échappe `<`, `>` et `&`).
    let page = send(port, "GET", "/", &[], "").await;
    assert_eq!(page.status, 200, "{}", page.body);
    let shown = compact.replace('<', "&lt;").replace('>', "&gt;");
    assert!(page.body.contains(&format!("<li>Vélo {shown}</li>")), "{}", page.body);
    assert!(page.body.contains("<li>s \"{\\\"a\\\":1}\"</li>"), "{}", page.body);
    assert!(!page.body.contains("<b>"), "{}", page.body);

    // Une chaîne de requête est analysée : filtre par une lecture.
    let f = form_value(r#"{"status":"ok"}"#);
    let r = send(port, "GET", &format!("/api/search?f={f}"), &[], "").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (200, "{\"rows\":[{\"id\":1}],\"next_cursor\":null}")
    );
    let r = send(port, "GET", "/api/search?f=%7Bstatus", &[], "").await;
    assert_eq!((r.status, r.body.as_str()), (400, invalid("f", DATA).as_str()));

    // Après un redémarrage : le même document.
    s.stop().await;
    let s = serve(&dir).await;
    let r = send(s.port, "GET", "/api/ads/1", &[], "").await;
    assert!(r.body.contains(&format!("\"data\":{compact}")), "{}", r.body);
    s.stop().await;
}

/// Une chaîne JSON de `n` octets une fois compacte (`n` pair, 2 + 6k + m),
/// écrite en trois fois moins : chaque `\b` reçu devient `\u0008`.
fn sized(n: usize) -> String {
    let k = (n - 2) / 6;
    format!("\"{}{}\"", "\\b".repeat(k), "a".repeat(n - 2 - 6 * k))
}

/// Un octet de trop une fois compact.
fn too_long() -> String {
    sized(65_537)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn malformed_long_or_duplicated_documents_are_invalid_params() {
    let dir = case_dir("invalid", 9);
    let s = serve(&dir).await;
    let port = s.port;
    let required = format!("any JSON value: {DATA}, required");
    // Par l'API : clés en double (à toute profondeur), trop long, `null`.
    for data in [
        r#"{"a": 1, "a": 2}"#.to_string(),
        r#"[{"x": {"k": 1, "k": 1}}]"#.to_string(),
        // Le corps d'une requête tient en 64 Kio : un document trop long n'y
        // entre que par ses échappements, `\b` devenant `\u0008` une fois compact.
        too_long(),
        "null".to_string(),
    ] {
        let r = send(
            port,
            "POST",
            "/api/ads",
            &[JSON],
            &format!("{{\"title\":\"t\",\"data\":{data}}}"),
        )
        .await;
        assert_eq!(
            (r.status, r.body.as_str()),
            (400, invalid("data", &required).as_str()),
            "{}",
            &data[..data.len().min(40)]
        );
    }
    // La borne tient pile : 65 536 octets une fois compact.
    let fits = sized(65_536);
    let r = send(
        port,
        "POST",
        "/api/ads",
        &[JSON],
        &format!("{{\"title\":\"t\",\"data\":{fits}}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", &r.body[..r.body.len().min(80)]);

    // Par formulaire : renvoyé à la page avec le code, rien n'est écrit.
    let page = send(port, "GET", "/", &[], "").await;
    let anon = format!("lingot_anon={}", page.cookie("lingot_anon").unwrap());
    let long = too_long();
    for data in ["{\"a\":", "{a:1}", "{\"a\":1,\"a\":1}", "", long.as_str()] {
        let body = format!(
            "_csrf={}&_back=%2F&title=t&data={}",
            page.hidden("_csrf"),
            form_value(data)
        );
        let done = send(port, "POST", "/_action/add_ad", &[FORM, ("cookie", &anon)], &body).await;
        assert_eq!(done.status, 303, "{} {}", done.head, done.body);
        assert_eq!(done.header("location"), Some("/"));
        let flash = format!("{anon}; lingot_flash={}", done.cookie("lingot_flash").unwrap());
        let shown = send(port, "GET", "/", &[("cookie", &flash)], "").await;
        assert_eq!(shown.shown("error"), "invalid_param", "{}", shown.body);
    }
    // Un formulaire valide : le texte est analysé et rangé compact.
    let body = format!(
        "_csrf={}&_back=%2F&title=form&data={}",
        page.hidden("_csrf"),
        form_value(" { \"status\" : \"ok\" } ")
    );
    let done = send(port, "POST", "/_action/add_ad", &[FORM, ("cookie", &anon)], &body).await;
    assert_eq!(done.status, 303);
    let r = send(port, "GET", "/api/ads/2", &[], "").await;
    assert!(
        r.body.starts_with("{\"title\":\"form\",\"data\":{\"status\":\"ok\"},"),
        "{}",
        r.body
    );
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lingot_import_reads_json_columns() {
    let dir = case_dir("import", 9);
    let s = serve(&dir).await;
    let program = lingot_web::load_program(&dir).unwrap();
    let import = |name: &str, csv: &str| {
        let folder = dir.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("ads.csv"), csv).unwrap();
        lingot_store::import::import_dir(&s.store, &program.schema, &folder, &|p: &[String]| p.to_vec())
            .map(|_| ())
            .map_err(|e| e.0)
    };
    // Guillemets CSV doublés ; champ vide : `null`, ou le défaut.
    import(
        "ok",
        "id,title,data,meta\n1,a,\"{ \"\"status\"\": \"\"ok\"\" }\",\n2,b,,\"[1, 2]\"\n",
    )
    .unwrap();
    let r = send(s.port, "GET", "/api/ads/1", &[], "").await;
    assert!(
        r.body
            .starts_with("{\"title\":\"a\",\"data\":{\"status\":\"ok\"},\"meta\":{\"v\":1},\"status\":\"ok\""),
        "{}",
        r.body
    );
    let r = send(s.port, "GET", "/api/ads/2", &[], "").await;
    assert!(
        r.body.starts_with("{\"title\":\"b\",\"data\":null,\"meta\":[1,2],"),
        "{}",
        r.body
    );
    for (name, csv) in [
        ("bad", "id,title,data\n3,c,{oops}\n"),
        ("dup", "id,title,data\n3,c,\"{\"\"a\"\":1,\"\"a\"\":2}\"\n"),
    ] {
        let e = import(name, csv).unwrap_err();
        assert!(e.contains("invalid value") && e.contains("`data`"), "{e}");
    }
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_partner_json_answer_reaches_the_then_action() {
    let partner = Partner::start().await;
    let dir = case_dir("effect", partner.port);
    let s = serve(&dir).await;
    let port = s.port;

    // Réponse JSON : `then` en lit deux champs et les insère.
    partner.plan(
        200,
        br#"{"partner_ref": "P-9", "price": 12.5, "items": [{"id": 1}], "note": null}"#,
    );
    let r = send(
        port,
        "POST",
        "/api/ask",
        &[JSON],
        r#"{"ref":"r1","payload":{"km": 12, "where": {"lat": "45.1"}}}"#,
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    eventually!(offers(port).await.contains("r1"), "then did not run");
    // Le paramètre `json` part dans le corps comme JSON, pas comme chaîne.
    assert_eq!(
        partner.seen()[0],
        r#"{"ref":"r1","payload":{"km":12,"where":{"lat":"45.1"}}}"#
    );
    let got = offers(port).await;
    assert!(
        got.contains("{\"ref\":\"r1\",\"partner\":\"P-9\",\"price\":12.50,\"has_doc\":true,\"size\":73}"),
        "{got}"
    );

    // Réponse non JSON : `response.json` nul, `response.body` disponible ;
    // le travail suit son cours normal (`then`, pas `else`).
    partner.plan(200, b"merci, bien recu");
    let r = send(port, "POST", "/api/ask", &[JSON], r#"{"ref":"r2","payload":[]}"#).await;
    assert_eq!(r.status, 200, "{}", r.body);
    eventually!(offers(port).await.contains("r2"), "then did not run");
    let got = offers(port).await;
    assert!(
        got.contains("{\"ref\":\"r2\",\"partner\":null,\"price\":null,\"has_doc\":false,\"size\":16}"),
        "{got}"
    );

    // Un document valide mais plus long que 65 536 octets : nul, jamais lu
    // tronqué ; `response.body` en garde les 65 536 premiers octets.
    let mut big = br#"{"partner_ref": "P-10", "price": 1}"#.to_vec();
    big.extend(std::iter::repeat_n(b' ', 70_000));
    partner.plan(200, &big);
    let r = send(port, "POST", "/api/ask", &[JSON], r#"{"ref":"r3","payload":1}"#).await;
    assert_eq!(r.status, 200, "{}", r.body);
    eventually!(offers(port).await.contains("r3"), "then did not run");
    let got = offers(port).await;
    assert!(
        got.contains("{\"ref\":\"r3\",\"partner\":null,\"price\":null,\"has_doc\":false,\"size\":65536}"),
        "{got}"
    );

    // Clés en double dans la réponse : nul aussi.
    partner.plan(200, br#"{"partner_ref": "A", "partner_ref": "B"}"#);
    let r = send(port, "POST", "/api/ask", &[JSON], r#"{"ref":"r4","payload":{}}"#).await;
    assert_eq!(r.status, 200, "{}", r.body);
    eventually!(offers(port).await.contains("r4"), "then did not run");
    let got = offers(port).await;
    assert!(
        got.contains("{\"ref\":\"r4\",\"partner\":null,\"price\":null,\"has_doc\":false,"),
        "{got}"
    );
    s.stop().await;
}

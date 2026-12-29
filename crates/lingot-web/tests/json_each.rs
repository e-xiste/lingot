//! `json_each` de bout en bout, par HTTP sur un vrai serveur : un portail
//! d'annonces ingère le flux d'un partenaire. L'effet appelle un faux
//! partenaire local ; l'action `then` reçoit `response.json` et insère une
//! ligne par offre. Éléments sans `ref` filtrés, seconde ingestion sous
//! `on conflict do nothing`, pointeur vers un objet (aucune ligne), plus de
//! 10 000 éléments (`too_costly`, rien d'écrit), et 10 000 éléments mesurés.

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
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    body: String,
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
    Resp {
        status: head[9..12].parse().unwrap(),
        body: body.to_string(),
    }
}

const SECRET: &str = "s3cret-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);
const JSON: (&str, &str) = ("content-type", "application/json");

const TOML: &str = "name = \"ads\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/ads.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

/// La source ; `port` est celui du partenaire (serveur local du test).
fn source(port: u16) -> String {
    format!(
        "
table offers (
  id id primary key,
  ref text not null,
  title text,
  price decimal(2),
  pos int not null,
  unique (ref)
);
table runs (
  id id primary key,
  batch text not null,
  ok bool not null
);

effect pull(batch text) as
  get \"http://127.0.0.1:{port}/offers\"
  retry 1
  then ingest(batch => :batch, doc => response.json)
  else lost(batch => :batch);

action ingest(batch text, doc json = null) as
begin
  insert into offers (ref, title, price, pos)
    select coalesce(json_text(e.value, '/ref'), ''), json_text(e.value, '/title'),
           json_decimal(e.value, '/price', 2), e.index
    from json_each(:doc, '/offers') e
    where json_text(e.value, '/ref') is not null
    on conflict do nothing;
  insert into runs (batch, ok) values (:batch, true);
end;
policy ingest: operator;

action lost(batch text) as
begin
  insert into runs (batch, ok) values (:batch, false);
end;
policy lost: operator;

action ask(batch text) as
begin
  perform pull(batch => :batch);
end;
policy ask: public;
expose action ask as post \"/api/ask\";

action push(doc json) as
begin
  insert into offers (ref, pos)
    select 'n' || coalesce(json_int(e.value, ''), 0), e.index
    from json_each(:doc, '') e
    where json_int(e.value, '') is not null
    on conflict do nothing;
end;
policy push: public;
expose action push as post \"/api/push\";

action meta(doc json) as
begin
  insert into offers (ref, title, pos)
    select 'm' || e.index, coalesce(json_text(:doc, '/src'), '?'), e.index
    from json_each(:doc, '/items') e
    on conflict do nothing;
end;
policy meta: public;
expose action meta as post \"/api/meta\";

view offers_all() as
  select o.ref, o.title, o.price, o.pos from offers o order by o.id limit 100;
policy offers_all: operator;
expose view offers_all as get \"/_test/offers\";

view stats() returns one as select count(*) as n from offers o;
policy stats: operator;
expose view stats as get \"/_test/stats\";

view runs_all() as select r.batch, r.ok from runs r order by r.id limit 100;
policy runs_all: operator;
expose view runs_all as get \"/_test/runs\";

page \"/login\" () render \"login.html\";
"
    )
}

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

struct Served {
    port: u16,
    app: Arc<App>,
    store: Arc<Store>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Served {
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
    let dir = std::env::temp_dir().join(format!("lingot-web-json-each-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), source(port)).unwrap();
    std::fs::write(dir.join("templates").join("login.html"), LOGIN).unwrap();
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

// ---- Le partenaire ----

type Script = Arc<Mutex<VecDeque<(u16, Vec<u8>)>>>;

/// Un serveur HTTP local : répond par la suite de réponses prévue, puis par
/// `200 ok`.
struct Partner {
    port: u16,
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
        let script: Script = Arc::default();
        let script2 = script.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let script = script2.clone();
                tokio::spawn(async move {
                    let service = service_fn(move |req: Request<Incoming>| {
                        let script = script.clone();
                        async move {
                            let _ = req.into_body().collect().await;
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
        Partner { port, script, task }
    }

    fn plan(&self, status: u16, body: &[u8]) {
        self.script.lock().unwrap().push_back((status, body.to_vec()));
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

async fn get(port: u16, path: &str) -> String {
    let r = send(port, "GET", path, &[OP], "").await;
    assert_eq!(r.status, 200, "{path}: {}", r.body);
    r.body
}

async fn count(port: u16) -> String {
    get(port, "/_test/stats").await
}

/// Demande une ingestion au partenaire et attend la fin du travail.
async fn pull(port: u16, batch: &str) {
    let r = send(port, "POST", "/api/ask", &[JSON], &format!("{{\"batch\":\"{batch}\"}}")).await;
    assert_eq!(r.status, 200, "{}", r.body);
}

async fn jobs(port: u16) -> String {
    get(port, "/_lingot/jobs").await
}

/// `{"offers": [0, 0, ...]}` : `n` éléments sans `ref`.
fn zeros(n: usize) -> Vec<u8> {
    let mut body = b"{\"offers\":[".to_vec();
    for i in 0..n {
        if i > 0 {
            body.push(b',');
        }
        body.push(b'0');
    }
    body.extend_from_slice(b"]}");
    body
}

// ---- Les tests ----

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_partner_feed_becomes_one_row_per_offer() {
    let partner = Partner::start().await;
    let dir = case_dir("feed", partner.port);
    let s = serve(&dir).await;
    let port = s.port;

    // Trois offres, et deux éléments sans `ref` (un objet, un nombre) : filtrés.
    partner.plan(
        200,
        r#"{"offers": [
            {"ref": "A1", "title": "Vélo", "price": 12.5},
            {"title": "sans référence", "price": 3},
            {"ref": "A2", "title": "Lampe", "price": 40},
            7,
            {"ref": "A3", "title": null}
        ]}"#
        .as_bytes(),
    );
    pull(port, "b1").await;
    eventually!(get(port, "/_test/runs").await.contains("b1"), "then did not run");
    let got = get(port, "/_test/offers").await;
    // Décimaux : nombres JSON depuis le 29 décembre 2026 (#37), des chaînes avant.
    assert_eq!(
        got,
        r#"{"rows":[{"ref":"A1","title":"Vélo","price":12.50,"pos":0},{"ref":"A2","title":"Lampe","price":40.00,"pos":2},{"ref":"A3","title":null,"price":null,"pos":4}],"next_cursor":null}"#,
        "{got}"
    );

    // Seconde ingestion : les offres connues sont laissées telles quelles
    // (`on conflict do nothing`), la nouvelle s'ajoute.
    partner.plan(
        200,
        br#"{"offers": [{"ref": "A1", "title": "Autre titre"}, {"ref": "A4", "title": "Table", "price": 99.99}]}"#,
    );
    pull(port, "b2").await;
    eventually!(get(port, "/_test/runs").await.contains("b2"), "then did not run");
    let got = get(port, "/_test/offers").await;
    assert!(
        got.contains(r#"{"ref":"A1","title":"Vélo","price":12.50,"pos":0}"#),
        "{got}"
    );
    assert!(
        got.contains(r#"{"ref":"A4","title":"Table","price":99.99,"pos":1}"#),
        "{got}"
    );
    assert!(!got.contains("Autre titre"), "{got}");
    assert_eq!(count(port).await, r#"{"n":4}"#);

    // Le pointeur désigne un objet, un scalaire, `null`, ou rien : aucune
    // ligne, l'action réussit.
    for (i, body) in [
        r#"{"offers": {"ref": "Z1"}}"#,
        r#"{"offers": "Z2"}"#,
        r#"{"offers": null}"#,
        r#"{"other": [{"ref": "Z3"}]}"#,
        "pas du JSON",
    ]
    .iter()
    .enumerate()
    {
        partner.plan(200, body.as_bytes());
        let batch = format!("z{i}");
        pull(port, &batch).await;
        eventually!(
            get(port, "/_test/runs").await.contains(&batch),
            "then did not run for {body}"
        );
    }
    assert_eq!(count(port).await, r#"{"n":4}"#);
    assert!(jobs(port).await.contains("\"failed\":0"));

    // Plus de 10 000 éléments : l'action `then` échoue (`too_costly`), rien
    // n'est écrit, pas même la trace de l'exécution ; le travail est `failed`.
    partner.plan(200, &zeros(10_001));
    pull(port, "big").await;
    eventually!(jobs(port).await.contains("\"failed\":1"), "the job did not fail");
    assert!(!get(port, "/_test/runs").await.contains("big"));
    assert_eq!(count(port).await, r#"{"n":4}"#);

    // 10 000 éléments passent.
    partner.plan(200, &zeros(10_000));
    pull(port, "edge").await;
    eventually!(get(port, "/_test/runs").await.contains("edge"), "then did not run");
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_exposed_action_ingests_at_most_ten_thousand_elements() {
    let dir = case_dir("api", 9);
    let s = serve(&dir).await;
    let port = s.port;
    let list = |n: usize| {
        let items: Vec<String> = (0..n).map(|i| i.to_string()).collect();
        format!("{{\"doc\":[{}]}}", items.join(","))
    };

    // 10 001 éléments : 400 `too_costly`, aucune ligne écrite.
    let r = send(port, "POST", "/api/push", &[JSON], &list(10_001)).await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("\"too_costly\""), "{}", r.body);
    assert_eq!(count(port).await, r#"{"n":0}"#);

    // 10 000 éléments : 10 000 lignes, dans la transaction de l'action.
    let body = list(10_000);
    let started = Instant::now();
    let r = send(port, "POST", "/api/push", &[JSON], &body).await;
    let took = started.elapsed();
    assert_eq!(r.status, 200, "{}", r.body);
    eprintln!(
        "json_each: 10000 elements ({} bytes) ingested in {} ms",
        body.len(),
        took.as_millis()
    );
    assert_eq!(count(port).await, r#"{"n":10000}"#);

    // Rejouée : `on conflict do nothing`, rien ne change.
    let r = send(port, "POST", "/api/push", &[JSON], &body).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(count(port).await, r#"{"n":10000}"#);

    // Les éléments qui ne sont pas des entiers sont filtrés ; un document
    // qui n'est pas un tableau ne donne aucune ligne.
    let r = send(
        port,
        "POST",
        "/api/push",
        &[JSON],
        r#"{"doc":[10000, "x", null, {"a": 1}, 10001.5]}"#,
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(count(port).await, r#"{"n":10001}"#);
    let r = send(port, "POST", "/api/push", &[JSON], r#"{"doc":{"0": 1}}"#).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(count(port).await, r#"{"n":10001}"#);
    s.stop().await;
}

/// Rapport n° 30, H1 : une lecture de `:doc` dans la projection d'un
/// `json_each` ne relit pas le document à chaque élément. 10 000 éléments
/// dans un document de près de 64 Kio, le champ lu placé tout au bout :
/// 24,6 s avant la correction, bien moins d'une seconde après.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reading_the_envelope_in_the_projection_is_done_once() {
    let dir = case_dir("meta", 9);
    let s = serve(&dir).await;
    let port = s.port;
    let items = vec!["1"; 10_000].join(",");
    let head = format!("{{\"doc\":{{\"items\":[{items}],\"pad\":[");
    let tail = "],\"src\":\"feed\"}}";
    let pads = (65_536 - head.len() - tail.len()) / 2;
    let body = format!("{head}{}{tail}", vec!["1"; pads].join(","));
    assert!(body.len() > 65_000 && body.len() <= 65_536, "{}", body.len());

    let started = Instant::now();
    let r = send(port, "POST", "/api/meta", &[JSON], &body).await;
    let took = started.elapsed();
    assert_eq!(r.status, 200, "{}", r.body);
    eprintln!(
        "json_each: 10000 elements, envelope read per row ({} bytes) in {} ms",
        body.len(),
        took.as_millis()
    );
    assert_eq!(count(port).await, r#"{"n":10000}"#);
    let rows = get(port, "/_test/offers").await;
    assert!(rows.contains(r#""title":"feed""#), "{rows}");
    assert!(took < Duration::from_secs(1), "{took:?}");
    s.stop().await;
}

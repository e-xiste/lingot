//! Effets externes de bout en bout : un `perform` inscrit un appel dans la
//! transaction de l'action, le serveur le livre à un petit serveur HTTP local
//! qui enregistre ce qu'il reçoit, reprend en cas d'échec et lance `then` ou
//! `else`.
//!
//! Le calendrier des reprises se pilote par l'horloge de l'opérateur : figée,
//! une reprise n'arrive que quand le test l'avance. Aucun test n'attend dix
//! secondes, et aucun ne touche à l'environnement du processus (les secrets
//! arrivent par `App::with_secrets`).

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use lingot_store::Store;
use lingot_syntax::json::{self, Json};
use lingot_web::app::App;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// ---- Le serveur d'en face ----

#[derive(Clone, Debug)]
struct Seen {
    method: String,
    /// Chemin et chaîne de requête, tels que reçus.
    target: String,
    /// En-têtes, noms en minuscules, dans l'ordre reçu.
    headers: Vec<(String, String)>,
    body: String,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.0 == name).map(|h| h.1.as_str())
    }
}

#[derive(Clone)]
struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
    delay: Duration,
}

fn reply(status: u16, body: &str) -> Reply {
    Reply {
        status,
        headers: Vec::new(),
        body: body.as_bytes().to_vec(),
        delay: Duration::ZERO,
    }
}

/// Un serveur HTTP local : enregistre chaque requête, répond par la suite de
/// réponses prévue, puis par `200 ok`.
struct Stub {
    port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
    script: Arc<Mutex<VecDeque<Reply>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Stub {
    async fn start() -> Stub {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let script: Arc<Mutex<VecDeque<Reply>>> = Arc::default();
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
                            let (parts, body) = req.into_parts();
                            let body = body.collect().await.map(|b| b.to_bytes()).unwrap_or_default();
                            seen.lock().unwrap().push(Seen {
                                method: parts.method.to_string(),
                                target: parts.uri.to_string(),
                                headers: parts
                                    .headers
                                    .iter()
                                    .map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).to_string()))
                                    .collect(),
                                body: String::from_utf8_lossy(&body).to_string(),
                            });
                            let next = script.lock().unwrap().pop_front().unwrap_or_else(|| reply(200, "ok"));
                            tokio::time::sleep(next.delay).await;
                            let mut resp = Response::builder().status(next.status);
                            for (k, v) in &next.headers {
                                resp = resp.header(*k, v);
                            }
                            Ok::<_, std::convert::Infallible>(resp.body(Full::new(Bytes::from(next.body))).unwrap())
                        }
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        Stub {
            port,
            seen,
            script,
            task,
        }
    }

    fn plan(&self, replies: Vec<Reply>) {
        self.script.lock().unwrap().extend(replies);
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    fn count(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

// ---- L'application ----

struct Resp {
    status: u16,
    head: String,
    body: String,
}

impl Resp {
    /// Tout ce que voit le client, sauf la date.
    fn shown(&self) -> (u16, Vec<String>, String) {
        let head = self
            .head
            .lines()
            .filter(|l| !l.to_lowercase().starts_with("date: "))
            .map(str::to_string)
            .collect();
        (self.status, head, self.body.clone())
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
    Resp {
        status: head[9..12].parse().unwrap(),
        head: head.to_string(),
        body: body.to_string(),
    }
}

const OP_SECRET: &str = "jeton-operateur-de-test";
const OP: (&str, &str) = ("x-test-token", OP_SECRET);
const JSON: (&str, &str) = ("content-type", "application/json");
/// Le secret de l'effet : une suite d'octets qu'on cherchera partout.
const MAIL_KEY: &str = "cle-secrete-9f2c7a41-mail";

fn toml(extra: &str) -> String {
    format!(
        "name = \"shop\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/shop.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n{extra}"
    )
}

/// La source de l'application ; `port` est celui du serveur d'en face.
fn source(port: u16) -> String {
    format!(
        "
table users (id id primary key, email text not null);
table log (id id primary key, kind text not null, who text not null, status int not null, body text not null);

effect send_mail(to text, subject text, n int) as
  post \"http://127.0.0.1:{port}/v1/messages/{{to}}\"
  query (lang => 'fr', subject => :subject)
  header \"Authorization\" = 'Bearer ' || secret('MAIL_KEY')
  header \"X-To\" = :to
  json (to => :to, subject => :subject, n => :n)
  retry 3
  then mail_sent(who => :to, status => response.status, body => response.body)
  else mail_failed(who => :to, status => response.status);

action mail_sent(who text, status int, body text) as begin
  check :who <> 'refuse@x.io' else 'refused';
  insert into log (kind, who, status, body) values ('sent', :who, :status, :body);
end;
policy mail_sent: operator;

action mail_failed(who text, status int) as begin
  insert into log (kind, who, status, body) values ('failed', :who, :status, '');
end;
policy mail_failed: operator;

action signup(email text, subject text = 'Bienvenue') as begin
  insert into users (email) values (:email);
  perform send_mail(to => :email, subject => :subject, n => 1);
  check :email <> 'cancel@x.io' else 'cancelled';
end;
policy signup: public;
expose action signup as post \"/api/signup\";

view logs() as select l.kind, l.who, l.status, length(l.body) as size, l.body from log l order by l.id limit 100;
policy logs: operator;
expose view logs as get \"/_test/logs\";
view users_all() as select u.email from users u order by u.id limit 100;
policy users_all: operator;
expose view users_all as get \"/_test/users\";
expose action clock_set as put \"/_test/clock\";
"
    )
}

struct Served {
    port: u16,
    app: Arc<App>,
    dir: PathBuf,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn dir_of(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("lingot-web-effects-{}-{name}", std::process::id()))
}

/// Écrit la source dans un dossier neuf.
fn write_app(name: &str, source: &str, toml_extra: &str) -> PathBuf {
    let dir = dir_of(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lingot.toml"), toml(toml_extra)).unwrap();
    std::fs::write(dir.join("app.lingot"), source).unwrap();
    dir
}

/// Sert l'application du dossier. `key` : ce que `LINGOT_SECRET_MAIL_KEY`
/// aurait donné au démarrage.
async fn serve(dir: PathBuf, key: Option<&str>) -> Served {
    let program = lingot_web::load_program(&dir).unwrap();
    // La base peut être encore tenue par l'application précédente du test.
    let mut tries = 0;
    let store = loop {
        match Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20) {
            Ok(s) => break Arc::new(s),
            Err(e) if tries >= 200 => panic!("cannot reopen the database: {e}"),
            Err(_) => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        }
    };
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let secrets = key
        .map(|k| ("MAIL_KEY".to_string(), k.to_string()))
        .into_iter()
        .collect();
    let app = App::with_secrets(store, program, None, true, Some(OP_SECRET.to_string()), secrets).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served { port, app, dir, server }
}

async fn start(name: &str, stub: &Stub) -> Served {
    serve(write_app(name, &source(stub.port), ""), Some(MAIL_KEY)).await
}

async fn signup(port: u16, email: &str) -> Resp {
    let body = format!("{{\"email\":{}}}", lingot_syntax::diag::json_str(email));
    send(port, "POST", "/api/signup", &[JSON], &body).await
}

async fn set_clock(port: u16, now: &str) {
    let r = send(
        port,
        "PUT",
        "/_test/clock",
        &[OP, JSON],
        &format!("{{\"now\":\"{now}\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
}

async fn logs(port: u16) -> String {
    let r = send(port, "GET", "/_test/logs", &[OP], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body
}

/// La file vue par l'opérateur.
struct Queue {
    raw: String,
    pending: u64,
    done: u64,
    failed: u64,
    /// (id, effet, état, tentatives, dernier statut, prochaine tentative)
    jobs: Vec<(u64, String, String, u64, u64, Option<String>)>,
}

async fn queue(port: u16) -> Queue {
    let r = send(port, "GET", "/_lingot/jobs", &[OP], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    let j = json::parse(r.body.as_bytes()).unwrap_or_else(|| panic!("not JSON: {}", r.body));
    let num = |j: &Json, key: &str| match j.get(key) {
        Some(Json::Num(n)) => n.parse::<u64>().unwrap(),
        other => panic!("{key}: {other:?}"),
    };
    let Some(Json::Arr(items)) = j.get("jobs") else {
        panic!("{}", r.body)
    };
    let jobs = items
        .iter()
        .map(|i| {
            (
                num(i, "id"),
                i.get("effect").and_then(|e| e.as_str()).unwrap().to_string(),
                i.get("state").and_then(|e| e.as_str()).unwrap().to_string(),
                num(i, "attempts"),
                num(i, "last_status"),
                i.get("next_attempt_at").and_then(|e| e.as_str()).map(str::to_string),
            )
        })
        .collect();
    Queue {
        pending: num(&j, "pending"),
        done: num(&j, "done"),
        failed: num(&j, "failed"),
        jobs,
        raw: r.body,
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

/// Laisse au livreur le temps de faire ce qu'il ne doit pas faire.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(250)).await;
}

// ---- Les tests ----

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_committed_action_delivers_the_exact_request() {
    let stub = Stub::start().await;
    let s = start("deliver", &stub).await;
    let body = "{\"email\":\"ann@x.io\",\"subject\":\"Bienvenue & \\\"merci\\\"\"}";
    let r = send(s.port, "POST", "/api/signup", &[JSON], body).await;
    assert_eq!(r.status, 200, "{}", r.body);
    eventually!(stub.count() == 1, "no call received");
    let got = &stub.seen()[0];
    assert_eq!(got.method, "POST");
    // Le paramètre du chemin et ceux de la requête sont encodés.
    assert_eq!(
        got.target,
        "/v1/messages/ann%40x.io?lang=fr&subject=Bienvenue%20%26%20%22merci%22"
    );
    assert_eq!(got.header("host"), Some(format!("127.0.0.1:{}", stub.port).as_str()));
    assert_eq!(got.header("user-agent"), Some("lingot"));
    assert_eq!(got.header("idempotency-key"), Some("1"));
    assert_eq!(got.header("authorization"), Some(format!("Bearer {MAIL_KEY}").as_str()));
    assert_eq!(got.header("x-to"), Some("ann@x.io"));
    assert_eq!(got.header("content-type"), Some("application/json"));
    assert_eq!(got.header("connection"), Some("close"));
    assert_eq!(
        got.body,
        "{\"to\":\"ann@x.io\",\"subject\":\"Bienvenue & \\\"merci\\\"\",\"n\":1}"
    );
    assert_eq!(got.header("content-length"), Some(got.body.len().to_string().as_str()));
    // `then` a reçu le statut et le corps de la réponse.
    eventually!(logs(s.port).await.contains("\"sent\""), "then did not run");
    let seen = logs(s.port).await;
    assert!(
        seen.contains("\"kind\":\"sent\",\"who\":\"ann@x.io\",\"status\":200,\"size\":2,\"body\":\"ok\""),
        "{seen}"
    );
    let q = queue(s.port).await;
    assert_eq!((q.pending, q.done, q.failed), (0, 1, 0), "{}", q.raw);
    assert_eq!(q.jobs, [(1, "send_mail".to_string(), "done".to_string(), 1, 200, None)]);
    // Un seul appel : rien n'est renvoyé après le succès.
    settle().await;
    assert_eq!(stub.count(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancelled_action_leaves_no_job() {
    let stub = Stub::start().await;
    let s = start("cancel", &stub).await;
    // Le `check` échoue après le `perform` : l'action est défaite, travail compris.
    let r = signup(s.port, "cancel@x.io").await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("cancelled"), "{}", r.body);
    settle().await;
    assert_eq!(stub.count(), 0);
    let q = queue(s.port).await;
    assert_eq!((q.pending, q.done, q.failed, q.jobs.len()), (0, 0, 0, 0), "{}", q.raw);
    let users = send(s.port, "GET", "/_test/users", &[OP], "").await.body;
    assert!(!users.contains("cancel@x.io"), "{users}");
    // L'action suivante part normalement, avec le premier identifiant.
    assert_eq!(signup(s.port, "bob@x.io").await.status, 200);
    eventually!(stub.count() == 1, "no call received");
    assert_eq!(stub.seen()[0].header("idempotency-key"), Some("1"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_500_is_retried_on_schedule_then_then_runs() {
    let stub = Stub::start().await;
    stub.plan(vec![reply(500, "boom"), reply(201, "{\"id\":\"m-42\"}")]);
    let s = start("retry", &stub).await;
    set_clock(s.port, "2030-01-01T00:00:00Z").await;
    assert_eq!(signup(s.port, "ann@x.io").await.status, 200);
    eventually!(stub.count() == 1, "no first call");
    eventually!(queue(s.port).await.jobs[0].3 == 1, "attempt not recorded");
    let q = queue(s.port).await;
    assert_eq!(
        q.jobs,
        [(
            1,
            "send_mail".to_string(),
            "pending".to_string(),
            1,
            500,
            Some("2030-01-01T00:00:10Z".to_string())
        )]
    );
    assert_eq!((q.pending, q.done, q.failed), (1, 0, 0));
    // Une seconde avant l'échéance : rien ne part.
    set_clock(s.port, "2030-01-01T00:00:09Z").await;
    settle().await;
    assert_eq!(stub.count(), 1, "retried before its time");
    assert!(!logs(s.port).await.contains("ann@x.io"));
    // À l'échéance : seconde tentative, même clé d'idempotence.
    set_clock(s.port, "2030-01-01T00:00:10Z").await;
    eventually!(stub.count() == 2, "no retry");
    let calls = stub.seen();
    assert_eq!(calls[1].header("idempotency-key"), calls[0].header("idempotency-key"));
    assert_eq!(calls[1].body, calls[0].body);
    eventually!(logs(s.port).await.contains("\"sent\""), "then did not run");
    let seen = logs(s.port).await;
    assert!(
        seen.contains("\"who\":\"ann@x.io\",\"status\":201,\"size\":13,\"body\":\"{\\\"id\\\":\\\"m-42\\\"}\""),
        "{seen}"
    );
    assert!(!seen.contains("\"failed\""), "{seen}");
    let q = queue(s.port).await;
    assert_eq!(q.jobs, [(1, "send_mail".to_string(), "done".to_string(), 2, 201, None)]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retry_after_lengthens_the_wait() {
    let stub = Stub::start().await;
    let mut busy = reply(429, "slow down");
    busy.headers.push(("retry-after", "45".to_string()));
    stub.plan(vec![busy]);
    let s = start("retry-after", &stub).await;
    set_clock(s.port, "2030-01-01T00:00:00Z").await;
    assert_eq!(signup(s.port, "ann@x.io").await.status, 200);
    eventually!(
        queue(s.port).await.jobs.first().is_some_and(|j| j.3 == 1),
        "attempt not recorded"
    );
    let q = queue(s.port).await;
    assert_eq!(q.jobs[0].4, 429);
    assert_eq!(q.jobs[0].5.as_deref(), Some("2030-01-01T00:00:45Z"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_400_runs_else_without_retry() {
    let stub = Stub::start().await;
    stub.plan(vec![reply(400, "bad address")]);
    let s = start("permanent", &stub).await;
    assert_eq!(signup(s.port, "ann@x.io").await.status, 200);
    eventually!(logs(s.port).await.contains("\"failed\""), "else did not run");
    let seen = logs(s.port).await;
    assert!(
        seen.contains("\"kind\":\"failed\",\"who\":\"ann@x.io\",\"status\":400"),
        "{seen}"
    );
    assert!(!seen.contains("\"sent\""), "{seen}");
    let q = queue(s.port).await;
    assert_eq!(
        q.jobs,
        [(1, "send_mail".to_string(), "failed".to_string(), 1, 400, None)]
    );
    assert_eq!((q.pending, q.done, q.failed), (0, 0, 1));
    settle().await;
    assert_eq!(stub.count(), 1, "a 400 was retried");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_redirect_is_not_followed() {
    let stub = Stub::start().await;
    let mut moved = reply(302, "");
    moved
        .headers
        .push(("location", format!("http://127.0.0.1:{}/elsewhere", stub.port)));
    stub.plan(vec![moved]);
    let s = start("redirect", &stub).await;
    assert_eq!(signup(s.port, "ann@x.io").await.status, 200);
    eventually!(logs(s.port).await.contains("\"failed\""), "else did not run");
    assert!(logs(s.port).await.contains("\"status\":302"));
    settle().await;
    assert_eq!(stub.count(), 1, "the redirect was followed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exhausted_attempts_run_else() {
    let stub = Stub::start().await;
    stub.plan(vec![reply(503, ""), reply(502, ""), reply(500, "")]);
    let s = start("exhausted", &stub).await;
    set_clock(s.port, "2030-01-01T00:00:00Z").await;
    assert_eq!(signup(s.port, "ann@x.io").await.status, 200);
    eventually!(
        queue(s.port).await.jobs.first().is_some_and(|j| j.3 == 1),
        "first attempt"
    );
    // Dix secondes, puis une minute : le calendrier des reprises.
    set_clock(s.port, "2030-01-01T00:00:10Z").await;
    eventually!(queue(s.port).await.jobs[0].3 == 2, "second attempt");
    let q = queue(s.port).await;
    assert_eq!(q.jobs[0].5.as_deref(), Some("2030-01-01T00:01:10Z"));
    assert!(
        !logs(s.port).await.contains("ann@x.io"),
        "else ran before the last attempt"
    );
    set_clock(s.port, "2030-01-01T00:01:10Z").await;
    // `retry 3` : la troisième tentative est la dernière.
    eventually!(logs(s.port).await.contains("\"failed\""), "else did not run");
    let seen = logs(s.port).await;
    assert!(
        seen.contains("\"kind\":\"failed\",\"who\":\"ann@x.io\",\"status\":500"),
        "{seen}"
    );
    let q = queue(s.port).await;
    assert_eq!(
        q.jobs,
        [(1, "send_mail".to_string(), "failed".to_string(), 3, 500, None)]
    );
    set_clock(s.port, "2031-01-01T00:00:00Z").await;
    settle().await;
    assert_eq!(stub.count(), 3, "called after the last attempt");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pending_job_is_delivered_after_a_restart() {
    let stub = Stub::start().await;
    stub.plan(vec![reply(503, "")]);
    let dir = write_app("restart", &source(stub.port), "");
    let first = serve(dir.clone(), Some(MAIL_KEY)).await;
    // Horloge figée dans le passé : la reprise n'arrivera pas avant l'arrêt.
    set_clock(first.port, "2020-01-01T00:00:00Z").await;
    assert_eq!(signup(first.port, "ann@x.io").await.status, 200);
    eventually!(
        queue(first.port).await.jobs.first().is_some_and(|j| j.3 == 1),
        "first attempt"
    );
    assert_eq!(queue(first.port).await.pending, 1);
    assert_eq!(stub.count(), 1);
    // Arrêt : le serveur, le livreur et le fil d'écriture rendent la base.
    first.server.abort();
    let _ = (&mut { first }.server).await;
    // Redémarrage sur la même base, horloge réelle : le travail est dû.
    let second = serve(dir, Some(MAIL_KEY)).await;
    eventually!(stub.count() == 2, "the pending job was not delivered after the restart");
    let calls = stub.seen();
    assert_eq!(calls[1].header("idempotency-key"), Some("1"));
    assert_eq!(calls[1].body, calls[0].body);
    assert_eq!(
        calls[1].header("authorization"),
        Some(format!("Bearer {MAIL_KEY}").as_str())
    );
    eventually!(logs(second.port).await.contains("\"sent\""), "then did not run");
    let q = queue(second.port).await;
    assert_eq!(q.jobs, [(1, "send_mail".to_string(), "done".to_string(), 2, 200, None)]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_then_that_refuses_fails_the_job_without_a_second_call() {
    let stub = Stub::start().await;
    let s = start("then-refuses", &stub).await;
    assert_eq!(signup(s.port, "refuse@x.io").await.status, 200);
    eventually!(queue(s.port).await.failed == 1, "the job did not fail");
    let q = queue(s.port).await;
    // L'appel a réussi (200), l'action `then` a refusé : `failed`, pas `done`.
    assert_eq!(
        q.jobs,
        [(1, "send_mail".to_string(), "failed".to_string(), 1, 200, None)]
    );
    assert_eq!((q.pending, q.done), (0, 0));
    // Ni `then` ni `else` n'ont écrit.
    assert!(!logs(s.port).await.contains("refuse@x.io"));
    settle().await;
    assert_eq!(stub.count(), 1, "called again after `then` refused");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_action_performs_at_most_one_hundred_effects() {
    let stub = Stub::start().await;
    let performs = |n: usize| "perform ping(n => :n);\n".repeat(n);
    let src = format!(
        "{}
effect ping(n int) as get \"http://127.0.0.1:{}/ping\" query (n => :n) retry 1;
action flood(n int) as begin insert into users (email) values ('flood'); {} end;
policy flood: public;
expose action flood as post \"/api/flood\";
action full(n int) as begin {} end;
policy full: public;
expose action full as post \"/api/full\";
",
        source(stub.port),
        stub.port,
        performs(101),
        performs(100)
    );
    let s = serve(write_app("cap", &src, ""), Some(MAIL_KEY)).await;
    let r = send(s.port, "POST", "/api/flood", &[JSON], "{\"n\":7}").await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("too_many_effects"), "{}", r.body);
    settle().await;
    // Rien n'est resté : ni les cent premiers travaux, ni la ligne écrite.
    assert_eq!(stub.count(), 0);
    assert_eq!(queue(s.port).await.jobs.len(), 0);
    assert!(
        !send(s.port, "GET", "/_test/users", &[OP], "")
            .await
            .body
            .contains("flood")
    );
    // Cent tout rond passent, et tous sont livrés.
    let r = send(s.port, "POST", "/api/full", &[JSON], "{\"n\":7}").await;
    assert_eq!(r.status, 200, "{}", r.body);
    eventually!(stub.count() == 100, "{} of 100 calls", stub.count());
    eventually!(queue(s.port).await.done == 100, "not all jobs are done");
    let q = queue(s.port).await;
    assert_eq!((q.pending, q.failed, q.jobs.len()), (0, 0, 100));
    let mut keys: Vec<u64> = stub
        .seen()
        .iter()
        .map(|c| c.header("idempotency-key").unwrap().parse().unwrap())
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, (1..=100).collect::<Vec<u64>>());
    assert!(
        stub.seen()
            .iter()
            .all(|c| c.method == "GET" && c.target == "/ping?n=7" && c.body.is_empty())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_queue_is_shown_to_the_operator_only_and_hides_parameters_and_secrets() {
    let stub = Stub::start().await;
    stub.plan(vec![reply(200, "corps-de-reponse-a-ne-pas-montrer")]);
    let s = start("observe", &stub).await;
    let body = "{\"email\":\"very-private@x.io\",\"subject\":\"sujet-confidentiel\"}";
    assert_eq!(send(s.port, "POST", "/api/signup", &[JSON], body).await.status, 200);
    eventually!(queue(s.port).await.done == 1, "not delivered");
    // Sans l'en-tête, avec un mauvais secret ou une autre méthode : la
    // réponse d'une route qui n'existe pas, à l'octet près.
    let nothing = send(s.port, "GET", "/_lingot/nothing", &[], "").await;
    assert_eq!(nothing.status, 404);
    for headers in [vec![], vec![("x-test-token", "wrong")], vec![("x-test-token", "")]] {
        let r = send(s.port, "GET", "/_lingot/jobs", &headers, "").await;
        assert_eq!(r.shown(), nothing.shown(), "{headers:?}");
    }
    let posted = send(s.port, "POST", "/_lingot/jobs", &[], "").await;
    assert_eq!(
        posted.shown(),
        send(s.port, "POST", "/_lingot/nothing", &[], "").await.shown()
    );
    // Avec : compteurs et travaux, sans paramètre, en-tête, corps ni secret.
    let q = queue(s.port).await;
    assert_eq!((q.pending, q.done, q.failed), (0, 1, 0));
    assert!(
        q.raw.contains("\"effect\":\"send_mail\"") && q.raw.contains("\"created_at\":\""),
        "{}",
        q.raw
    );
    for hidden in [
        "very-private",
        "sujet-confidentiel",
        MAIL_KEY,
        "Bearer",
        "corps-de-reponse",
        OP_SECRET,
    ] {
        assert!(!q.raw.contains(hidden), "`{hidden}` in {}", q.raw);
    }
    // Le secret n'est écrit nulle part dans le fichier de données ; un
    // paramètre, lui, s'y trouve (la recherche voit donc bien les données).
    // Le journal d'écriture fait partie des données (19 décembre 2026) :
    // les dernières écritures y sont, et le secret ne doit pas y être non
    // plus.
    let mut data = std::fs::read(s.dir.join("db.redb")).unwrap();
    if let Ok(wal) = std::fs::read(s.dir.join("db.redb.wal")) {
        data.extend_from_slice(&wal);
    }
    let holds = |needle: &str| data.windows(needle.len()).any(|w| w == needle.as_bytes());
    assert!(holds("very-private@x.io"), "the search does not see the stored data");
    assert!(holds("send_mail"));
    assert!(!holds(MAIL_KEY), "the secret is in the data file");
    assert!(!holds("Bearer "), "a header is in the data file");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_call_that_takes_too_long_is_cut_and_retried() {
    let stub = Stub::start().await;
    let mut slow = reply(200, "too late");
    slow.delay = Duration::from_secs(4);
    stub.plan(vec![slow]);
    let s = serve(
        write_app("timeout", &source(stub.port), "[effects]\ntimeout_seconds = 1\n"),
        Some(MAIL_KEY),
    )
    .await;
    set_clock(s.port, "2030-01-01T00:00:00Z").await;
    let began = std::time::Instant::now();
    assert_eq!(signup(s.port, "ann@x.io").await.status, 200);
    eventually!(
        queue(s.port).await.jobs.first().is_some_and(|j| j.3 == 1),
        "the call was not cut"
    );
    let waited = began.elapsed();
    assert!(
        waited >= Duration::from_millis(900) && waited < Duration::from_secs(3),
        "{waited:?}"
    );
    // Pas de réponse : statut 0, et une nouvelle tentative est prévue.
    let q = queue(s.port).await;
    assert_eq!(
        q.jobs,
        [(
            1,
            "send_mail".to_string(),
            "pending".to_string(),
            1,
            0,
            Some("2030-01-01T00:00:10Z".to_string())
        )]
    );
    assert!(!logs(s.port).await.contains("ann@x.io"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_long_answer_is_cut_and_a_binary_one_is_empty() {
    let stub = Stub::start().await;
    let mut long = reply(200, "");
    long.body = vec![b'a'; 100_000];
    let mut binary = reply(200, "");
    binary.body = vec![0xff, 0xfe, 0x00, 0xc3];
    stub.plan(vec![long, binary]);
    let s = start("long", &stub).await;
    assert_eq!(signup(s.port, "long@x.io").await.status, 200);
    eventually!(logs(s.port).await.contains("long@x.io"), "then did not run");
    let seen = logs(s.port).await;
    assert!(
        seen.contains("\"who\":\"long@x.io\",\"status\":200,\"size\":65536,"),
        "{}",
        &seen[..200.min(seen.len())]
    );
    let cut = format!("\"body\":\"{}\"", "a".repeat(65_536));
    assert!(seen.contains(&cut), "body not cut at 65536 bytes");
    assert_eq!(signup(s.port, "bin@x.io").await.status, 200);
    eventually!(logs(s.port).await.contains("bin@x.io"), "then did not run");
    assert!(
        logs(s.port)
            .await
            .contains("\"who\":\"bin@x.io\",\"status\":200,\"size\":0,\"body\":\"\"")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_value_that_would_forge_the_request_fails_the_job_without_a_call() {
    let stub = Stub::start().await;
    let s = start("forge", &stub).await;
    // Un retour à la ligne dans un en-tête, un segment `..` dans le chemin.
    for email in ["a@x.io\r\nX-Evil: 1", "..", "a\nb"] {
        assert_eq!(signup(s.port, email).await.status, 200, "{email:?}");
    }
    eventually!(queue(s.port).await.failed == 3, "the jobs did not fail");
    assert_eq!(stub.count(), 0, "a forged request left");
    // Échec définitif : `else` s'exécute, avec le statut 0.
    let seen = logs(s.port).await;
    assert_eq!(seen.matches("\"kind\":\"failed\"").count(), 3, "{seen}");
    assert_eq!(seen.matches("\"status\":0").count(), 3, "{seen}");
    for j in queue(s.port).await.jobs {
        assert_eq!((j.2.as_str(), j.3, j.4), ("failed", 1, 0));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_its_secret_a_job_fails_and_no_call_leaves() {
    let stub = Stub::start().await;
    // Mode `dev` : l'application démarre sans `LINGOT_SECRET_MAIL_KEY`.
    let s = serve(write_app("no-secret", &source(stub.port), ""), None).await;
    assert_eq!(signup(s.port, "ann@x.io").await.status, 200);
    eventually!(queue(s.port).await.failed == 1, "the job did not fail");
    assert_eq!(stub.count(), 0, "a call left without its secret");
    assert!(
        logs(s.port)
            .await
            .contains("\"kind\":\"failed\",\"who\":\"ann@x.io\",\"status\":0")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_job_whose_effect_left_the_source_fails_without_else() {
    let stub = Stub::start().await;
    stub.plan(vec![reply(503, "")]);
    let s = start("removed", &stub).await;
    set_clock(s.port, "2030-01-01T00:00:00Z").await;
    assert_eq!(signup(s.port, "ann@x.io").await.status, 200);
    eventually!(
        queue(s.port).await.jobs.first().is_some_and(|j| j.3 == 1),
        "first attempt"
    );
    // La source perd l'effet (et le `perform`) : le travail en attente n'a
    // plus de déclaration.
    let src = source(stub.port);
    let (head, rest) = src.split_once("effect send_mail").unwrap();
    let (_, tail) = rest.split_once(";\n").unwrap();
    let without = format!("{head}{tail}").replace("perform send_mail(to => :email, subject => :subject, n => 1);", "");
    std::fs::write(s.dir.join("app.lingot"), without).unwrap();
    lingot_web::reload(&s.app, &s.dir).unwrap();
    set_clock(s.port, "2030-01-01T00:00:10Z").await;
    eventually!(queue(s.port).await.failed == 1, "the orphan job did not fail");
    settle().await;
    assert_eq!(stub.count(), 1, "an undeclared effect was called");
    // Ni `then` ni `else` : personne ne saurait lire ses paramètres.
    assert!(!logs(s.port).await.contains("ann@x.io"));
}

/// `lingot serve` refuse de démarrer sans le secret d'un effet ; `lingot dev`
/// démarre. La variable porte un nom propre à ce test, que rien ne définit.
#[test]
fn serve_refuses_to_start_without_a_secret() {
    let src = source(9).replace("MAIL_KEY", "KEY_THAT_NO_ONE_SETS_7C1E");
    let dir = write_app("serve-secret", &src, "");
    // `prepare` ouvre la base au chemin de `lingot.toml`, relatif au
    // répertoire courant : on le place dans le dossier du test.
    let toml = toml("").replace("data/shop.redb", &dir.join("db.redb").display().to_string());
    std::fs::write(dir.join("lingot.toml"), toml).unwrap();
    let err = lingot_web::prepare(&dir, lingot_web::Mode::Serve)
        .err()
        .expect("serve started without the secret");
    assert!(err.contains("LINGOT_SECRET_KEY_THAT_NO_ONE_SETS_7C1E"), "{err}");
    let program = lingot_web::load_program(&dir).unwrap();
    let (found, missing) = lingot_web::effect_secrets(&program);
    assert!(found.is_empty());
    assert_eq!(missing, ["KEY_THAT_NO_ONE_SETS_7C1E"]);
}

/// Rapport n° 21 : un effet engorgé (cible lente, file remplie par un
/// appelant) ne retarde pas les autres effets, et sa file a un plafond.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_flooded_effect_neither_starves_the_others_nor_grows_without_bound() {
    let stub = Stub::start().await;
    let mute = Stub::start().await;
    let mut slow = reply(200, "late");
    slow.delay = Duration::from_secs(30);
    mute.plan(vec![slow; 64]);
    let src = format!(
        "{}
effect stuck(n int) as get \"http://127.0.0.1:{}/stuck\" query (n => :n) retry 1;
action flood(n int) as begin {} end;
policy flood: public;
expose action flood as post \"/api/flood\";
",
        source(stub.port),
        mute.port,
        "perform stuck(n => :n);\n".repeat(100)
    );
    let s = serve(write_app("fair", &src, ""), Some(MAIL_KEY)).await;
    // Cent requêtes anonymes : dix mille travaux vers une cible qui ne répond pas.
    for _ in 0..100 {
        let r = send(s.port, "POST", "/api/flood", &[JSON], "{\"n\":1}").await;
        assert_eq!(r.status, 200, "{}", r.body);
    }
    // La file de cet effet est pleine : l'action suivante échoue en entier.
    let r = send(s.port, "POST", "/api/flood", &[JSON], "{\"n\":1}").await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("effects_backlog"), "{}", r.body);
    assert_eq!(queue(s.port).await.pending, 10_000);
    // Un autre effet passe tout de suite : la moitié des places lui reste.
    let began = std::time::Instant::now();
    assert_eq!(signup(s.port, "ann@x.io").await.status, 200);
    eventually!(stub.count() == 1, "the other effect waits behind the flooded one");
    assert!(began.elapsed() < Duration::from_secs(2), "{:?}", began.elapsed());
    eventually!(logs(s.port).await.contains("ann@x.io"), "`then` did not run");
    // L'effet engorgé n'a pris que la moitié des huit places.
    assert_eq!(mute.count(), 4);
}

//! Écritures par lots (`in batches`), de bout en bout sur une vraie base.
//!
//! Deux façons de conduire un travail :
//! - `serve` : le serveur entier, sa tâche d'exécution comprise ;
//! - `open` : l'application sans serveur ; le test envoie lui-même chaque lot
//!   au fil d'écriture (`Write::Batch`), ce qui rend exacts l'arrêt au milieu
//!   d'un travail, l'ordre des lots et le rechargement de la source.

use lingot_exec::batches::{self, BatchJob, NO_LONGER_DECLARED, Progress};
use lingot_exec::jobs::State;
use lingot_exec::{AuthInput, ExecError};
use lingot_store::Store;
use lingot_store::value::Value;
use lingot_web::app::App;
use lingot_web::writer::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// ---- Application ----

const TOML: &str = "name = \"fanout\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/fanout.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SECRET: &str = "s3cret-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);
const JSON: (&str, &str) = ("content-type", "application/json");

/// La diffusion : le `select` que le rechargement modifie dans un test.
const FAN_OUT: &str = "select f.follower, :post_id, now() from follows f where f.followee = :who";

const SOURCE: &str = "
table follows (id id primary key, follower int not null, followee id not null, unique (followee, follower));
table posts (id id primary key, author id not null, body text not null);
table feed (
  id id primary key,
  owner int not null,
  post_id id not null references posts(id) on delete cascade,
  created_at timestamp not null,
  tag text not null default '',
  unique (owner, post_id)
);
table likes (id id primary key, post_id id not null references posts(id) on delete cascade, n int not null);
table wishes (id id primary key, owner id not null, n int not null, post_ref id not null);
table strict (id id primary key, owner id not null, post_id id not null references posts(id) on delete cascade);
table pings (id id primary key, n int not null);

action seed_follows(who id, base int) as
begin
  insert into follows (follower, followee) select :base + g.value, :who from generate_series(1, 1000) g;
end;
policy seed_follows: operator;

action seed_few(who id, n int) as
begin
  insert into follows (follower, followee) select g.value, :who from generate_series(1, :n) g;
end;
policy seed_few: operator;

action seed_likes(post_id id, base int) as
begin
  insert into likes (post_id, n) select :post_id, :base + g.value from generate_series(1, 1000) g;
end;
policy seed_likes: operator;

action seed_wishes(owner id, base int, post_id id) as
begin
  insert into wishes (owner, n, post_ref) select :owner, :base + g.value, :post_id from generate_series(1, 1000) g;
end;
policy seed_wishes: operator;

action seed_some_wishes(owner id, post_id id) as
begin
  insert into wishes (owner, n, post_ref) select :owner, 1000 + g.value, :post_id from generate_series(1, 100) g;
end;
policy seed_some_wishes: operator;

action break_wish(owner id, n int, bad id) as
begin
  update wishes set post_ref = :bad where owner = :owner and n = :n;
end;
policy break_wish: operator;

action seed_pings(base int, sign int) as
begin
  insert into pings (n) select :sign * (:base + g.value) from generate_series(1, 1000) g;
end;
policy seed_pings: operator;

action add_post(who id) as
begin
  let post_id = insert into posts (author, body) values (:who, 'plain') returning id;
  return :post_id as id;
end;
policy add_post: operator;

action publish(who id, ok bool) as
begin
  let post_id = insert into posts (author, body) values (:who, 'hello') returning id;
  insert into feed (owner, post_id, created_at)
    select f.follower, :post_id, now() from follows f where f.followee = :who
    on conflict do nothing
    in batches;
  check :ok else 'cancelled';
  return :post_id as id;
end;
policy publish: operator;
expose action publish as post \"/_test/publish\";

action my_publish() as
begin
  let post_id = insert into posts (author, body) values (session.user_id, 'mine') returning id;
  insert into feed (owner, post_id, created_at)
    select f.follower, :post_id, now() from follows f where f.followee = session.user_id
    on conflict do nothing
    in batches;
  return :post_id as id;
end;
policy my_publish: authenticated;

action publish_tagged(who id) as
begin
  let post_id = insert into posts (author, body) values (:who, 'tagged') returning id;
  insert into feed (owner, post_id, created_at)
    select f.follower, :post_id, now() from follows f where f.followee = :who
    on conflict do nothing
    in batches;
  update feed set tag = 'seen' where post_id = :post_id in batches;
  return :post_id as id;
end;
policy publish_tagged: operator;

action clear_likes(post_id id) as
begin
  delete from likes where post_id = :post_id in batches;
end;
policy clear_likes: operator;

action delete_post(post_id id) as
begin
  delete from likes where post_id = :post_id in batches;
  delete from posts where id = :post_id in batches;
end;
policy delete_post: operator;

action grant(owner id) as
begin
  insert into strict (owner, post_id) select w.owner, w.post_ref from wishes w where w.owner = :owner in batches;
  delete from wishes where owner = :owner in batches;
end;
policy grant: operator;

action sweep() as
begin
  delete from pings where 0 - n > 0 in batches;
end;
policy sweep: operator;

action ping(n int) as
begin
  insert into pings (n) values (:n);
end;
policy ping: operator;
expose action ping as post \"/_test/ping\";

action counts(post_id id) as
begin
  let feed_n = select count(*) from feed f where f.post_id = :post_id;
  let tagged = select count(*) from feed f where f.post_id = :post_id and f.tag = 'seen';
  let likes_n = select count(*) from likes l where l.post_id = :post_id;
  let posts_n = select count(*) from posts p where p.id = :post_id;
  return :feed_n as feed, :tagged as tagged, :likes_n as likes, :posts_n as posts;
end;
policy counts: operator;

action count_at(post_id id, at timestamp) as
begin
  let n = select count(*) from feed f where f.post_id = :post_id and f.created_at = :at;
  return :n as n;
end;
policy count_at: operator;

action owner_counts(owner id) as
begin
  let w = select count(*) from wishes w where w.owner = :owner;
  let s = select count(*) from strict s where s.owner = :owner;
  return :w as wishes, :s as strict;
end;
policy owner_counts: operator;

action totals() as
begin
  let p = select count(*) from posts p;
  let g = select count(*) from pings g;
  return :p as posts, :g as pings;
end;
policy totals: operator;

page \"/login\" () render \"login.html\";
";

fn dir_of(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("lingot-web-batches-{}-{name}", std::process::id()))
}

fn write_app(name: &str, source: &str) -> PathBuf {
    let dir = dir_of(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), source).unwrap();
    std::fs::write(dir.join("templates/login.html"), "<p>login</p>").unwrap();
    dir
}

/// Ouvre l'application sans la servir : aucune tâche n'exécute les lots.
/// Attend que la base soit libre (un `App` précédent qui finit de s'arrêter).
async fn open(dir: &Path) -> Arc<App> {
    let program = lingot_web::load_program(dir).unwrap();
    let began = Instant::now();
    let store = loop {
        match Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20) {
            Ok(s) => break Arc::new(s),
            Err(e) => {
                assert!(
                    began.elapsed() < Duration::from_secs(10),
                    "the data file stays busy: {e}"
                );
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
    };
    lingot_web::sync_schema(&store, &program, false).unwrap();
    App::with_operator(store, program, None, true, Some(SECRET.to_string())).unwrap()
}

struct Served {
    port: u16,
    app: Arc<App>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn serve(app: Arc<App>) -> Served {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served { port, app, server }
}

// ---- Outils ----

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (u16, String) {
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
    (head[9..12].parse().unwrap(), body.to_string())
}

/// Exécute une action par le fil d'écriture, comme l'opérateur (ou comme
/// l'utilisateur `user`). Rend ses valeurs `return`.
async fn call_as(app: &Arc<App>, user: Option<u64>, name: &str, params: Vec<Value>) -> Result<Vec<Value>, ExecError> {
    let program = app.live().program.clone();
    let action = program.action(name).unwrap_or_else(|| panic!("no action {name}"));
    app.writer
        .send(
            program,
            Write::Action {
                action,
                params,
                user,
                operator: user.is_none(),
                auth: AuthInput::default(),
                then: None,
            },
        )
        .await
        .map(|w| w.values)
}

async fn call(app: &Arc<App>, name: &str, params: Vec<Value>) -> Vec<Value> {
    call_as(app, None, name, params)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn int(v: &Value) -> i64 {
    match v {
        Value::Int(n) => *n,
        Value::Id(n) => *n as i64,
        other => panic!("not a number: {other:?}"),
    }
}

/// `n` abonnés de `who`, par paquets de mille.
async fn follow(app: &Arc<App>, who: u64, n: i64) {
    assert_eq!(n % 1000, 0);
    for k in 0..n / 1000 {
        call(app, "seed_follows", vec![Value::Id(who), Value::Int(k * 1000)]).await;
    }
}

async fn publish(app: &Arc<App>, who: u64) -> u64 {
    int(&call(app, "publish", vec![Value::Id(who), Value::Bool(true)]).await[0]) as u64
}

/// (feed, tagged, likes, posts) du message.
async fn counts(app: &Arc<App>, post: u64) -> (i64, i64, i64, i64) {
    let v = call(app, "counts", vec![Value::Id(post)]).await;
    (int(&v[0]), int(&v[1]), int(&v[2]), int(&v[3]))
}

fn jobs(app: &App) -> Vec<BatchJob> {
    let mut all = batches::recent(&app.store.read().unwrap(), 100_000).unwrap();
    all.reverse();
    all
}

fn job(app: &App, id: u64) -> BatchJob {
    batches::load(&app.store.read().unwrap(), id).unwrap().unwrap()
}

fn pending(app: &App) -> u64 {
    batches::pending(&app.store.read().unwrap()).unwrap()
}

/// Un lot du travail `id`, comme la tâche du serveur l'envoie.
async fn step(app: &Arc<App>, id: u64) -> Progress {
    let program = app.live().program.clone();
    app.writer
        .send(program, Write::Batch { id })
        .await
        .unwrap()
        .batch
        .unwrap()
}

/// Exécute les travaux en attente dans l'ordre du serveur : à tour de rôle
/// entre les exécutions. Rend l'identifiant du travail de chaque lot.
async fn drain(app: &Arc<App>) -> Vec<u64> {
    let mut order = Vec::new();
    let mut turn = batches::Turn::default();
    loop {
        let next = batches::next(&app.store.read().unwrap(), &turn).unwrap();
        let Some((user, run, id)) = next else {
            return order;
        };
        turn.served(user, run);
        step(app, id).await;
        order.push(id);
        assert!(order.len() < 100_000, "the queue never empties");
    }
}

async fn settled(app: &App) {
    let began = Instant::now();
    while pending(app) > 0 {
        assert!(began.elapsed() < Duration::from_secs(120), "batch jobs still pending");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// La part `batches` de `GET /_lingot/jobs`.
async fn report(port: u16) -> String {
    let (status, body) = send(port, "GET", "/_lingot/jobs", &[OP], "").await;
    assert_eq!(status, 200, "{body}");
    let at = body.find("\"batches\":{").unwrap_or_else(|| panic!("{body}"));
    body[at..].to_string()
}

// ---- 1. Diffusion complète, écritures concurrentes ----

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_fan_out_of_50_000_rows_is_complete_and_lets_other_writes_through() {
    let s = serve(open(&write_app("fanout", SOURCE)).await).await;
    let app = &s.app;
    follow(app, 7, 50_000).await;
    // Des écritures ordinaires, sans pause, pendant toute la diffusion.
    let stop = Arc::new(AtomicBool::new(false));
    let port = s.port;
    let writers: Vec<_> = (0..4)
        .map(|_| {
            let stop = stop.clone();
            tokio::spawn(async move {
                let mut waits = Vec::new();
                while !stop.load(Ordering::Relaxed) {
                    let began = Instant::now();
                    let (status, body) = send(port, "POST", "/_test/ping", &[OP, JSON], "{\"n\":1}").await;
                    assert_eq!(status, 200, "{body}");
                    waits.push(began.elapsed());
                }
                waits
            })
        })
        .collect();
    let began = Instant::now();
    let (status, body) = send(port, "POST", "/_test/publish", &[OP, JSON], "{\"who\":7,\"ok\":true}").await;
    assert_eq!(status, 200, "{body}");
    // L'action rend avant la diffusion : elle n'a écrit que le message.
    let answered = began.elapsed();
    let post: u64 = body
        .trim_start_matches("{\"id\":")
        .trim_end_matches('}')
        .parse()
        .unwrap();
    settled(app).await;
    let total = began.elapsed();
    stop.store(true, Ordering::Relaxed);
    let mut waits = Vec::new();
    for w in writers {
        waits.extend(w.await.unwrap());
    }
    waits.sort();
    // Exact : une ligne par abonné (`unique (owner, post_id)` exclut les doubles).
    assert_eq!(counts(app, post).await.0, 50_000);
    let done = jobs(app);
    assert_eq!(done.len(), 1);
    let j = &done[0];
    assert_eq!((j.state, j.rows, j.action.as_str()), (State::Done, 50_000, "publish"));
    assert_eq!(j.label, "insert into feed");
    // Bornés en lignes : cinquante lots au moins (un de plus constate la fin).
    assert!(j.batches >= 50, "{} batches", j.batches);
    // `now()` : l'heure de l'action dans tous les lots.
    // (`now()` est rendue à la seconde entière.)
    let second = j.now.div_euclid(1_000_000) * 1_000_000;
    let at = call(app, "count_at", vec![Value::Id(post), Value::Ts(second)]).await;
    assert_eq!(int(&at[0]), 50_000);
    // Les autres écritures sont passées pendant la diffusion.
    let max = *waits.last().unwrap();
    let p99 = waits[waits.len() * 99 / 100];
    eprintln!(
        "fan-out of 50000 rows: action answered in {answered:?}, done in {total:?}, {} batches; {} concurrent writes, median {:?}, p99 {p99:?}, max {max:?}",
        j.batches,
        waits.len(),
        waits[waits.len() / 2],
    );
    assert!(waits.len() >= 20, "only {} writes went through", waits.len());
    assert!(max < Duration::from_secs(1), "a write waited {max:?}");
    assert!(
        answered < Duration::from_secs(1),
        "the action waited for its fan-out: {answered:?}"
    );
    // L'opérateur voit le travail.
    let r = report(port).await;
    assert!(
        r.starts_with("\"batches\":{\"pending\":0,\"done\":1,\"failed\":0,\"jobs\":[{"),
        "{r}"
    );
    assert!(
        r.contains("\"action\":\"publish\",\"statement\":\"insert into feed\",\"state\":\"done\",\"rows\":50000,"),
        "{r}"
    );
    assert!(r.contains("\"error\":null"), "{r}");
    // Sans le secret, la route n'existe pas.
    assert_eq!(send(port, "GET", "/_lingot/jobs", &[], "").await.0, 404);
}

// ---- 2. Arrêt au milieu d'un travail, reprise ----

#[tokio::test(flavor = "multi_thread")]
async fn a_job_stopped_midway_resumes_and_writes_each_row_once() {
    let dir = write_app("resume", SOURCE);
    let app = open(&dir).await;
    follow(&app, 7, 5000).await;
    let post = publish(&app, 7).await;
    let id = jobs(&app)[0].id;
    // L'action a exécuté le premier lot ; le travail part de son curseur.
    // Un lot est borné en lignes (mille) et en durée : il peut s'arrêter
    // avant mille sur une machine chargée, jamais après.
    let mut written = job(&app, id).rows;
    assert!(written > 0 && written <= 1000, "{written}");
    assert_eq!(counts(&app, post).await.0, written as i64);
    for _ in 0..2 {
        let p = step(&app, id).await;
        assert_eq!((p.state, p.changed), (Some(State::Pending), true));
        assert!(p.rows > 0 && p.rows <= 1000, "{} rows", p.rows);
        written += p.rows;
        // (Cette action est une écriture ordinaire : sa validation est
        // durable, et rend durable le lot d'avant.)
        assert_eq!(counts(&app, post).await.0, written as i64);
    }
    let before = job(&app, id);
    assert_eq!((before.rows, before.batches), (written, 3));
    assert!(!before.cursor.is_empty());
    // Arrêt : l'application et son fil d'écriture disparaissent.
    drop(app);
    let app = open(&dir).await;
    // Le curseur a été validé avec son lot.
    assert_eq!(job(&app, id), before);
    assert_eq!(counts(&app, post).await.0, written as i64);
    // Un lot de plus, puis l'arrêt sans aucune validation durable : que la
    // base l'ait gardé ou non, le curseur et les lignes vont ensemble.
    step(&app, id).await;
    drop(app);
    let app = open(&dir).await;
    let kept = job(&app, id);
    assert!(kept.batches == 3 || kept.batches == 4, "{kept:?}");
    assert_eq!(counts(&app, post).await.0, kept.rows as i64);
    // Le serveur reprend seul les travaux qu'il trouve au démarrage.
    let s = serve(app).await;
    settled(&s.app).await;
    let after = job(&s.app, id);
    assert_eq!((after.state, after.rows), (State::Done, 5000));
    assert_eq!(counts(&s.app, post).await.0, 5000);
    // Un lot de plus ne fait rien.
    assert_eq!(step(&s.app, id).await, Progress::default());
}

// ---- 3. Ordre des instructions d'une action ----

#[tokio::test(flavor = "multi_thread")]
async fn the_statements_of_one_action_run_in_order_one_after_the_other() {
    let app = open(&write_app("order", SOURCE)).await;
    follow(&app, 7, 3000).await;
    let post = int(&call(&app, "publish_tagged", vec![Value::Id(7)]).await[0]) as u64;
    let both = jobs(&app);
    assert_eq!(both.len(), 2);
    let (insert, update) = (&both[0], &both[1]);
    assert_eq!((insert.run, update.run), (insert.id, insert.id));
    assert_eq!(
        (insert.label.as_str(), update.label.as_str()),
        ("insert into feed", "update feed")
    );
    // Le premier lot de l'`insert` est fait ; l'`update`, qui le suit, est
    // inscrit entier et n'avance pas tant que l'`insert` n'a pas fini.
    assert_eq!(insert.batches, 1);
    assert_eq!((update.rows, update.batches, update.cursor.len()), (0, 0, 0));
    assert_eq!(counts(&app, post).await, (insert.rows as i64, 0, 0, 1));
    assert_eq!(step(&app, update.id).await, Progress::default());
    let first = step(&app, insert.id).await;
    assert!(first.rows > 0 && first.state == Some(State::Pending), "{first:?}");
    assert_eq!(step(&app, update.id).await, Progress::default());
    let order = drain(&app).await;
    let first_update = order.iter().position(|&id| id == update.id).unwrap();
    assert!(order[..first_update].iter().all(|&id| id == insert.id), "{order:?}");
    assert!(order[first_update..].iter().all(|&id| id == update.id), "{order:?}");
    // L'`update` a vu toutes les lignes de l'`insert`.
    assert_eq!(counts(&app, post).await, (3000, 3000, 0, 1));
    assert_eq!(job(&app, update.id).rows, 3000);
    assert_eq!(job(&app, update.id).state, State::Done);
}

// ---- 4. Action annulée après l'instruction ----

#[tokio::test(flavor = "multi_thread")]
async fn an_action_cancelled_after_the_statement_leaves_no_job() {
    let s = serve(open(&write_app("cancel", SOURCE)).await).await;
    follow(&s.app, 7, 1000).await;
    let (status, body) = send(
        s.port,
        "POST",
        "/_test/publish",
        &[OP, JSON],
        "{\"who\":7,\"ok\":false}",
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("cancelled"), "{body}");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(jobs(&s.app).is_empty());
    assert_eq!(int(&call(&s.app, "totals", vec![]).await[0]), 0);
    let r = report(s.port).await;
    assert_eq!(
        r,
        "\"batches\":{\"pending\":0,\"done\":0,\"failed\":0,\"jobs\":[],\"accounts\":[]}}"
    );
}

// ---- 5. Ligne refusée au milieu d'un travail ----

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_row_fails_the_job_and_keeps_the_committed_batches() {
    let s = serve(open(&write_app("refused", SOURCE)).await).await;
    let app = &s.app;
    let post = int(&call(app, "add_post", vec![Value::Id(1)]).await[0]) as u64;
    for k in 0..3 {
        call(
            app,
            "seed_wishes",
            vec![Value::Id(9), Value::Int(k * 1000), Value::Id(post)],
        )
        .await;
    }
    // La 1500e ligne désigne un message qui n'existe pas.
    call(
        app,
        "break_wish",
        vec![Value::Id(9), Value::Int(1500), Value::Id(999_999)],
    )
    .await;
    call(app, "grant", vec![Value::Id(9)]).await;
    settled(app).await;
    let both = jobs(app);
    assert_eq!(both.len(), 2);
    // Les lots validés restent ; celui de la ligne refusée est défait en
    // entier (mille lignes au plus par lot : un lot au moins a précédé).
    let kept = both[0].rows;
    assert!(both[0].batches >= 1 && kept > 0 && kept < 1500, "{:?}", both[0]);
    assert_eq!(
        (both[0].state, both[0].error.as_str()),
        (State::Failed, "foreign_key_violation")
    );
    // L'instruction suivante de la même action n'est pas exécutée.
    assert_eq!(
        (both[1].state, both[1].rows, both[1].batches, both[1].error.as_str()),
        (State::Failed, 0, 0, "foreign_key_violation")
    );
    let v = call(app, "owner_counts", vec![Value::Id(9)]).await;
    assert_eq!((int(&v[0]), int(&v[1])), (3000, kept as i64));
    let r = report(s.port).await;
    assert!(
        r.starts_with("\"batches\":{\"pending\":0,\"done\":0,\"failed\":2,"),
        "{r}"
    );
    assert!(
        r.contains(&format!(
            "\"action\":\"grant\",\"statement\":\"insert into strict\",\"state\":\"failed\",\"rows\":{kept},\"batches\":{},\"error\":\"foreign_key_violation\"",
            both[0].batches
        )),
        "{r}"
    );
    assert!(
        r.contains("\"statement\":\"delete from wishes\",\"state\":\"failed\",\"rows\":0,\"batches\":0,\"error\":\"foreign_key_violation\""),
        "{r}"
    );
    // Une autre exécution n'est pas touchée par cet échec.
    follow(app, 7, 1000).await;
    let other = publish(app, 7).await;
    settled(app).await;
    assert_eq!(counts(app, other).await.0, 1000);
}

// ---- 6. `update` et `delete` par lots ----

#[tokio::test(flavor = "multi_thread")]
async fn deletes_run_in_batches_and_touch_only_their_rows() {
    let app = open(&write_app("delete", SOURCE)).await;
    let a = int(&call(&app, "add_post", vec![Value::Id(1)]).await[0]) as u64;
    let b = int(&call(&app, "add_post", vec![Value::Id(1)]).await[0]) as u64;
    for k in 0..3 {
        call(&app, "seed_likes", vec![Value::Id(a), Value::Int(k * 1000)]).await;
    }
    call(&app, "seed_likes", vec![Value::Id(b), Value::Int(0)]).await;
    // Un `delete` seul : trois lots pleins, le dernier constate la fin.
    call(&app, "clear_likes", vec![Value::Id(a)]).await;
    let id = jobs(&app)[0].id;
    let in_action = job(&app, id).rows;
    assert!(in_action > 0 && in_action <= 1000, "{in_action}");
    assert_eq!(counts(&app, a).await.2, 3000 - in_action as i64);
    let first = step(&app, id).await.rows;
    assert!(first > 0 && first <= 1000, "{first}");
    assert_eq!(counts(&app, a).await.2, 3000 - (in_action + first) as i64);
    drain(&app).await;
    assert_eq!(counts(&app, a).await, (0, 0, 0, 1));
    assert_eq!((job(&app, id).state, job(&app, id).rows), (State::Done, 3000));
    assert_eq!(counts(&app, b).await.2, 1000);
    // Une ligne atteinte par sa clé : un seul lot, sans curseur. Ici le
    // `delete` des mentions laisse un travail (mille lignes lues : la fin du
    // parcours n'est pas encore constatée), donc celui du message attend.
    call(&app, "delete_post", vec![Value::Id(b)]).await;
    assert_eq!(counts(&app, b).await.3, 1);
    let order = drain(&app).await;
    let all = jobs(&app);
    let (likes, post) = (&all[1], &all[2]);
    assert_eq!(order.last(), Some(&post.id));
    assert_eq!((likes.rows, likes.state), (1000, State::Done));
    assert_eq!((post.rows, post.batches, post.state), (1, 1, State::Done));
    assert!(post.cursor.is_empty());
    assert_eq!(counts(&app, b).await, (0, 0, 0, 0));
    assert_eq!(counts(&app, a).await.3, 1);
}

/// Un `delete` dont le filtre écarte des lignes parcourues, sur un parcours
/// de la table entière : le curseur avance aussi sur les lignes écartées.
/// L'action est lancée comme le planificateur la lance.
#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_action_sweeps_in_batches_past_the_rows_it_skips() {
    let source = format!("{SOURCE}\nschedule sweep every interval '1 hour';\n");
    let app = open(&write_app("sweep", &source)).await;
    for (k, sign) in [(0, 1), (1, 1), (2, -1), (3, 1), (4, -1)] {
        call(&app, "seed_pings", vec![Value::Int(k * 1000), Value::Int(sign)]).await;
    }
    let program = app.live().program.clone();
    let action = program.action("sweep").unwrap();
    let w = app.writer.send(program, Write::Scheduled { action }).await.unwrap();
    assert!(w.batches && !w.skipped);
    let id = jobs(&app)[0].id;
    assert!(job(&app, id).operator);
    // Les deux mille premières lignes sont écartées : le premier lot, dans
    // l'action, ne supprime rien et son curseur avance quand même ; le
    // deuxième de même.
    assert_eq!((job(&app, id).rows, job(&app, id).batches), (0, 1));
    assert!(!job(&app, id).cursor.is_empty());
    let p = step(&app, id).await;
    assert_eq!((p.state, p.rows, p.changed), (Some(State::Pending), 0, false));
    assert!(!job(&app, id).cursor.is_empty());
    let order = drain(&app).await;
    assert!(order.len() >= 3 && order.len() < 1000, "{} batches", order.len());
    let j = job(&app, id);
    assert_eq!((j.state, j.rows), (State::Done, 2000));
    assert_eq!(int(&call(&app, "totals", vec![]).await[1]), 3000);
}

// ---- 7. Valeurs gardées : utilisateur, heure ----

#[tokio::test(flavor = "multi_thread")]
async fn a_job_keeps_the_user_and_the_time_of_its_action() {
    let app = open(&write_app("kept", SOURCE)).await;
    follow(&app, 42, 2000).await;
    follow(&app, 43, 1000).await;
    // L'horloge de la source est figée, puis avancée avant les lots.
    let t1 = 1_800_000_000_000_000i64;
    let set = |at: i64| {
        let program = app.live().program.clone();
        app.writer.send(program, Write::ClockSet { at: Some(at) })
    };
    set(t1).await.unwrap();
    let post = int(&call_as(&app, Some(42), "my_publish", vec![]).await.unwrap()[0]) as u64;
    set(t1 + 3_600_000_000).await.unwrap();
    let j = jobs(&app)[0].clone();
    assert_eq!((j.user, j.operator, j.now), (Some(42), false, t1));
    // La seule valeur gardée est celle que l'instruction lit, par son nom.
    assert_eq!(j.names, ["post_id"]);
    drain(&app).await;
    // Les abonnés de 42, pas ceux de 43 ; tous à l'heure de l'action.
    assert_eq!(counts(&app, post).await.0, 2000);
    let at = call(&app, "count_at", vec![Value::Id(post), Value::Ts(t1)]).await;
    assert_eq!(int(&at[0]), 2000);
}

// ---- 8. Plafond ----

#[tokio::test(flavor = "multi_thread")]
async fn the_queue_has_a_ceiling_and_the_action_beyond_it_is_undone() {
    // Cent instructions par action : cent appels remplissent la file.
    let flood = format!(
        "{SOURCE}\naction flood(n int) as\nbegin\n  insert into pings (n) values (:n);\n{}end;\npolicy flood: operator;\nexpose action flood as post \"/_test/flood\";\n",
        "  delete from pings where n = 0 - :n in batches;\n".repeat(100)
    );
    let flood = format!(
        "{flood}\naction seed_minus() as\nbegin\n  insert into pings (n) select 0 - 1 from generate_series(1, 1000) g;\nend;\npolicy seed_minus: operator;\n"
    );
    let app = open(&write_app("ceiling", &flood)).await;
    // Le premier `delete` de chaque appel trouve plus de mille lignes : il en
    // supprime mille dans l'action et laisse un travail ; les quatre-vingt-
    // dix-neuf suivants s'inscrivent entiers derrière lui.
    for _ in 0..102 {
        call(&app, "seed_minus", vec![]).await;
    }
    for _ in 0..100 {
        call(&app, "flood", vec![Value::Int(1)]).await;
    }
    assert_eq!(pending(&app), 10_000);
    // (Chaque appel a supprimé mille lignes au plus dans son action.)
    let before = int(&call(&app, "totals", vec![]).await[1]);
    assert!(before >= 100 + 2000, "{before}");
    // L'action suivante échoue en entier, même si une seule place manque.
    let refused = call_as(&app, None, "flood", vec![Value::Int(1)]).await;
    assert!(
        matches!(&refused, Err(ExecError::Failed(code)) if code == "batches_backlog"),
        "{refused:?}"
    );
    assert_eq!(pending(&app), 10_000);
    assert_eq!(int(&call(&app, "totals", vec![]).await[1]), before);
    // Une action sans `in batches` passe toujours.
    call(&app, "ping", vec![Value::Int(5)]).await;
    // Par HTTP : 400 et le code, que l'action déclare.
    let s = serve(app).await;
    let live = s.app.live();
    let a = &live.program.actions[live.program.action("flood").unwrap()];
    assert!(a.error_codes.iter().any(|c| c == "batches_backlog"));
    assert_eq!(a.status_of("batches_backlog"), 400);
    // La file se vide ; les places reviennent.
    let began = Instant::now();
    settled(&s.app).await;
    let drained = began.elapsed();
    eprintln!("10000 small jobs drained in {drained:?}");
    // Les lots de plusieurs exécutions partagent une transaction.
    assert!(drained < Duration::from_secs(5), "{drained:?}");
    assert_eq!(int(&call(&s.app, "totals", vec![]).await[1]), 101);
    // Les places sont revenues ; un appel qui ne trouve rien à supprimer
    // finit dans l'action et n'inscrit aucun travail.
    let (status, body) = send(s.port, "POST", "/_test/flood", &[OP, JSON], "{\"n\":2}").await;
    assert_eq!(status, 200, "{body}");
    let r = report(s.port).await;
    assert!(
        r.starts_with("\"batches\":{\"pending\":0,\"done\":10000,\"failed\":0,"),
        "{}",
        &r[..80]
    );
}

// ---- 9. Source rechargée ----

#[tokio::test(flavor = "multi_thread")]
async fn a_job_whose_statement_changed_is_closed_not_run() {
    let dir = write_app("reload", SOURCE);
    let app = open(&dir).await;
    follow(&app, 7, 3000).await;
    let first = publish(&app, 7).await;
    let id = jobs(&app)[0].id;
    let mut written = job(&app, id).rows + step(&app, id).await.rows;
    // Une modification ailleurs dans la source : l'instruction est la même,
    // le travail continue.
    let elsewhere = format!(
        "{SOURCE}\nview some_pings() as select g.n from pings g order by g.id limit 5;\npolicy some_pings: operator;\n"
    );
    std::fs::write(dir.join("app.lingot"), &elsewhere).unwrap();
    lingot_web::reload(&app, &dir).unwrap();
    let again = step(&app, id).await;
    assert!(again.rows > 0 && again.state == Some(State::Pending), "{again:?}");
    written += again.rows;
    // L'instruction change de sens : le travail est clos, jamais exécuté
    // avec le nouveau.
    assert!(SOURCE.contains(FAN_OUT));
    let changed = elsewhere.replace(FAN_OUT, &format!("{FAN_OUT} and f.follower > 10"));
    std::fs::write(dir.join("app.lingot"), &changed).unwrap();
    lingot_web::reload(&app, &dir).unwrap();
    let p = step(&app, id).await;
    assert_eq!((p.state, p.rows, p.changed), (Some(State::Failed), 0, false));
    assert_eq!(p.error.as_deref(), Some(NO_LONGER_DECLARED));
    let j = job(&app, id);
    assert_eq!(
        (j.state, j.rows, j.error.as_str()),
        (State::Failed, written, NO_LONGER_DECLARED)
    );
    assert_eq!(counts(&app, first).await.0, written as i64);
    assert_eq!(pending(&app), 0);
    // Un travail inscrit sous la nouvelle source s'exécute avec elle.
    let second = publish(&app, 7).await;
    drain(&app).await;
    assert_eq!(counts(&app, second).await.0, 2990);
    // Une action retirée : ses travaux sont clos de même.
    let third = publish(&app, 7).await;
    let pending_id = jobs(&app).last().unwrap().id;
    let without = changed.replace("action publish(", "action publish_v2(").replace(
        "policy publish: operator;\nexpose action publish as post \"/_test/publish\";",
        "policy publish_v2: operator;",
    );
    std::fs::write(dir.join("app.lingot"), &without).unwrap();
    lingot_web::reload(&app, &dir).unwrap();
    assert_eq!(step(&app, pending_id).await.error.as_deref(), Some(NO_LONGER_DECLARED));
    // Seul le premier lot, fait dans l'action, est écrit.
    assert_eq!(counts(&app, third).await.0, job(&app, pending_id).rows as i64);
    // L'opérateur lit la raison.
    let s = serve(app).await;
    let r = report(s.port).await;
    assert!(
        r.contains(&format!(
            "\"state\":\"failed\",\"rows\":{written},\"batches\":3,\"error\":\"no longer declared\""
        )),
        "{r}"
    );
}

// ---- 10. Tour de rôle ----

#[tokio::test(flavor = "multi_thread")]
async fn two_fan_outs_take_turns_one_batch_each() {
    let app = open(&write_app("turns", SOURCE)).await;
    follow(&app, 7, 9000).await;
    follow(&app, 8, 4000).await;
    let big = publish(&app, 7).await;
    let small = publish(&app, 8).await;
    let all = jobs(&app);
    let (b, s) = (all[0].id, all[1].id);
    let order = drain(&app).await;
    // Un lot chacun tant que les deux attendent ; le dernier lot de chaque
    // travail constate la fin de son parcours.
    // (Le premier lot de chacun est fait dans son action.)
    let last_small = order.iter().rposition(|&id| id == s).unwrap();
    for (i, &id) in order[..=last_small].iter().enumerate() {
        assert_eq!(id, if i % 2 == 0 { b } else { s }, "{order:?}");
    }
    assert!(order[last_small + 1..].iter().all(|&id| id == b), "{order:?}");
    assert!(last_small >= 5 && order.len() - last_small > 3, "{order:?}");
    assert_eq!(counts(&app, big).await.0, 9000);
    assert_eq!(counts(&app, small).await.0, 4000);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_small_fan_out_finishes_well_before_a_big_one_started_first() {
    let s = serve(open(&write_app("fair", SOURCE)).await).await;
    let app = &s.app;
    follow(app, 7, 30_000).await;
    follow(app, 8, 1000).await;
    let began = Instant::now();
    let big = publish(app, 7).await;
    let small = publish(app, 8).await;
    let (big_id, small_id) = {
        let all = jobs(app);
        (all[0].id, all[1].id)
    };
    // Le petit finit ; le grand, parti avant lui, est loin du bout.
    let mut waited = began.elapsed();
    while job(app, small_id).state == State::Pending {
        assert!(began.elapsed() < Duration::from_secs(60));
        tokio::task::yield_now().await;
        waited = began.elapsed();
    }
    let then = job(app, big_id);
    assert_eq!(then.state, State::Pending, "the big fan-out finished first");
    assert!(
        then.rows <= 15_000,
        "the big fan-out wrote {} rows before the small one ended",
        then.rows
    );
    settled(app).await;
    eprintln!(
        "small fan-out (1000 rows) done after {waited:?}, the big one then at {} of 30000 rows; both done after {:?}",
        then.rows,
        began.elapsed()
    );
    assert_eq!(counts(app, big).await.0, 30_000);
    assert_eq!(counts(app, small).await.0, 1000);
}

// ---- 11. Premier lot dans l'action ----

#[tokio::test(flavor = "multi_thread")]
async fn a_small_fan_out_is_done_when_the_action_answers_and_leaves_no_job() {
    let app = open(&write_app("small", SOURCE)).await;
    call(&app, "seed_few", vec![Value::Id(7), Value::Int(17)]).await;
    let post = publish(&app, 7).await;
    assert_eq!(counts(&app, post).await.0, 17);
    assert!(jobs(&app).is_empty());
    assert_eq!(pending(&app), 0);
    // Deux instructions : la première a fini, la seconde s'exécute aussi
    // dans l'action, après elle.
    let tagged = int(&call(&app, "publish_tagged", vec![Value::Id(7)]).await[0]) as u64;
    assert_eq!(counts(&app, tagged).await, (17, 17, 0, 1));
    assert!(jobs(&app).is_empty());
    // Annulée par un `check` après l'instruction : rien ne reste.
    let cancelled = call_as(&app, None, "publish", vec![Value::Id(7), Value::Bool(false)]).await;
    assert!(
        matches!(&cancelled, Err(ExecError::Failed(c)) if c == "cancelled"),
        "{cancelled:?}"
    );
    assert_eq!(int(&call(&app, "totals", vec![]).await[0]), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_big_fan_out_writes_its_first_batch_in_the_action_and_the_rest_in_batches() {
    let app = open(&write_app("first", SOURCE)).await;
    follow(&app, 7, 5000).await;
    let post = publish(&app, 7).await;
    let all = jobs(&app);
    assert_eq!(all.len(), 1);
    let j = &all[0];
    // Mille lignes au plus (moins si les 20 ms sont passées d'abord).
    assert!(j.rows > 0 && j.rows <= 1000, "{}", j.rows);
    assert_eq!((j.state, j.batches), (State::Pending, 1));
    assert!(!j.cursor.is_empty());
    assert_eq!(counts(&app, post).await.0, j.rows as i64);
    drain(&app).await;
    assert_eq!(counts(&app, post).await.0, 5000);
    assert_eq!((job(&app, j.id).state, job(&app, j.id).rows), (State::Done, 5000));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_row_refused_in_the_first_batch_fails_the_action() {
    let app = open(&write_app("firstfail", SOURCE)).await;
    let post = int(&call(&app, "add_post", vec![Value::Id(1)]).await[0]) as u64;
    for k in 0..2 {
        call(
            &app,
            "seed_wishes",
            vec![Value::Id(9), Value::Int(k * 1000), Value::Id(post)],
        )
        .await;
    }
    call(
        &app,
        "break_wish",
        vec![Value::Id(9), Value::Int(3), Value::Id(999_999)],
    )
    .await;
    let refused = call_as(&app, None, "grant", vec![Value::Id(9)]).await;
    assert!(
        matches!(&refused, Err(ExecError::Failed(c)) if c == "foreign_key_violation"),
        "{refused:?}"
    );
    assert!(jobs(&app).is_empty());
    let v = call(&app, "owner_counts", vec![Value::Id(9)]).await;
    assert_eq!((int(&v[0]), int(&v[1])), (2000, 0));
}

// ---- 12. Lots groupés ----

#[tokio::test(flavor = "multi_thread")]
async fn a_job_that_fails_in_a_group_undoes_only_its_own_batch() {
    let app = open(&write_app("group", SOURCE)).await;
    let post = int(&call(&app, "add_post", vec![Value::Id(1)]).await[0]) as u64;
    // Cinq exécutions ; il reste cent lignes à chacune après son action.
    // Celle du propriétaire 3 a une ligne refusée parmi ces cent.
    for owner in 1..=5u64 {
        call(
            &app,
            "seed_wishes",
            vec![Value::Id(owner), Value::Int(0), Value::Id(post)],
        )
        .await;
        call(&app, "seed_some_wishes", vec![Value::Id(owner), Value::Id(post)]).await;
    }
    call(
        &app,
        "break_wish",
        vec![Value::Id(3), Value::Int(1050), Value::Id(999_999)],
    )
    .await;
    for owner in 1..=5u64 {
        call(&app, "grant", vec![Value::Id(owner)]).await;
    }
    assert_eq!(pending(&app), 10);
    // Une seule transaction pour un lot de chaque exécution. Corrigé le
    // 8 décembre 2026 (docs/08, rapport n° 40) : le groupe du serveur est
    // borné à 20 ms d'horloge réelle, et le premier lot de chaque action
    // aussi ; sur une machine chargée, le groupe s'arrêtait avant le
    // travail qui échoue. Le groupe est donc mené ici par `run_group` sans
    // borne de temps ni de lignes : ce qu'on éprouve (un échec ne défait que
    // son lot) ne dépend plus de la vitesse de la machine.
    let program = app.live().program.clone();
    let unbounded = batches::Limits {
        rows: u64::MAX,
        time: Duration::from_secs(3600),
        chunk: lingot_check::ir::BATCH_CHUNK_ROWS,
    };
    let group = app
        .store
        .write(true, |w| {
            batches::run_group(
                w,
                &program,
                Default::default(),
                unbounded,
                lingot_store::value::now_micros(),
            )
        })
        .unwrap();
    let failed: Vec<&Progress> = group.done.iter().map(|d| &d.1).filter(|p| p.error.is_some()).collect();
    assert_eq!(failed.len(), 1, "{:?}", group.done);
    assert_eq!(failed[0].error.as_deref(), Some("foreign_key_violation"));
    let at = group.done.iter().position(|d| d.1.error.is_some()).unwrap();
    assert!(at > 0 && group.done.len() > at + 1, "{:?}", group.done);
    // Les travaux servis avant et après lui dans le groupe ont écrit.
    assert!(
        group.done[at - 1].1.rows > 0 && group.done[at + 1].1.rows > 0,
        "{:?}",
        group.done
    );
    // Jusqu'au bout, par groupes.
    let mut turn = group.turn;
    loop {
        let program = app.live().program.clone();
        let g = app
            .writer
            .send(program, Write::Batches { turn })
            .await
            .unwrap()
            .group
            .unwrap();
        if g.done.is_empty() {
            break;
        }
        turn = g.turn;
    }
    for owner in 1..=5u64 {
        let v = call(&app, "owner_counts", vec![Value::Id(owner)]).await;
        let got = (int(&v[0]), int(&v[1]));
        if owner == 3 {
            // Son lot est défait, son `delete` n'a pas eu lieu.
            assert_eq!(got.0, 1100);
            assert!(got.1 > 0 && got.1 < 1050, "{got:?}");
        } else {
            assert_eq!(got, (0, 1100), "owner {owner}");
        }
    }
    let [pending, done, failed] = batches::counts(&app.store.read().unwrap()).unwrap();
    assert_eq!((pending, done, failed), (0, 8, 2));
}

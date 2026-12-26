//! Écritures par lots (`in batches`) : à quel compte un travail est rattaché,
//! et qui la file pleine refuse (contre-essai du rapport n° 23, C.1, C.2 et
//! C.5), de bout en bout sur une vraie base.
//!
//! - les travaux par lots inscrits par la suite d'un effet (`then`, `else`)
//!   sont rattachés au compte de l'action qui a fait `perform` : plafond de
//!   cent, tour de rôle, champ `user`, clôture par compte ;
//! - la file pleine ne refuse que les comptes qui ont déjà des travaux en
//!   attente et les exécutions sans compte ;
//! - `?user=` répété est refusé.

use lingot_check::ir::{
    BATCHES_PENDING_HARD_MAX, BATCHES_PENDING_MAX, BATCHES_PENDING_PER_USER, BATCHES_RESERVED_PER_RUN,
};
use lingot_exec::batches::{self, BatchJob, CANCELLED, Turn};
use lingot_exec::jobs::{self, State};
use lingot_exec::{AuthInput, ExecError};
use lingot_store::Store;
use lingot_store::value::Value;
use lingot_web::app::App;
use lingot_web::writer::{Cancel, JobWrite, Write, Written};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TOML: &str = "name = \"accounts\"\n[server]\nport = 8080\nmax_rows_read = 5000000\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/accounts.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SECRET: &str = "s3cret-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);

/// Un parcours qui ne modifie rien : mille lignes dans l'action, le reste
/// dans un travail.
const WALK: &str = "delete from items where owner_id = :owner and 0 - n > 0 in batches;";

/// La source ; `port` est celui du serveur que les effets appellent.
fn source(port: u16) -> String {
    format!(
        "
table items (
  id id primary key,
  owner_id id not null references auth_user(id) on delete cascade,
  n int not null default 0,
  by_id id
);

action seed(owner id) as
begin
  insert into items (owner_id) select :owner from generate_series(1, 1000) g;
end;
policy seed: operator;

effect ping(owner id) as
  post \"http://127.0.0.1:{port}/ping\"
  json (owner => :owner)
  retry 1
  then fin(owner => :owner)
  else fin(owner => :owner);

effect mark(owner id) as
  post \"http://127.0.0.1:{port}/mark\"
  json (owner => :owner)
  retry 1
  then fin_mark(owner => :owner);

action fin(owner id) as
begin
  {WALK}
end;
policy fin: operator;

action fin_mark(owner id) as
begin
  update items set n = n + 1, by_id = session.user_id where owner_id = :owner in batches;
end;
policy fin_mark: operator;

action go() as
begin
  perform ping(owner => session.user_id);
end;
policy go: authenticated;

action go_mark() as
begin
  perform mark(owner => session.user_id);
end;
policy go_mark: authenticated;

action go_op(owner id) as
begin
  perform ping(owner => :owner);
end;
policy go_op: operator;

action walk() as
begin
  delete from items where owner_id = session.user_id and 0 - n > 0 in batches;
end;
policy walk: authenticated;

action walk_op(owner id) as
begin
  {WALK}
end;
policy walk_op: operator;

action bump_op(owner id) as
begin
  update items set n = n + 1 where owner_id = :owner in batches;
end;
policy bump_op: operator;

action fill(owner id) as
begin
  {fill}
end;
policy fill: operator;

action four() as
begin
  {four}
end;
policy four: authenticated;

action five() as
begin
  {five}
end;
policy five: authenticated;

action four_of(owner id) as
begin
  {four_of}
end;
policy four_of: authenticated unscoped (items);

action totals(owner id) as
begin
  let n = select sum(i.n) from items i where i.owner_id = :owner;
  let marked = select count(*) from items i where i.owner_id = :owner and i.by_id is not null;
  return :n as n, :marked as marked;
end;
policy totals: operator;

page \"/login\" () render \"login.html\";
",
        fill = format!("{WALK}\n  ").repeat(100),
        four_of = format!("{WALK}\n  ").repeat(4),
        four = "delete from items where owner_id = session.user_id and 0 - n > 0 in batches;\n  ".repeat(4),
        five = "delete from items where owner_id = session.user_id and 0 - n > 0 in batches;\n  ".repeat(5),
    )
}

fn write_app(name: &str, source: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-web-accounts-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), source).unwrap();
    std::fs::write(dir.join("templates/login.html"), "<p>login</p>").unwrap();
    dir
}

/// Ouvre l'application sans la servir : aucune tâche ne livre les effets ni
/// n'exécute les lots. Trois comptes, d'identifiants 1 à 3.
async fn open(dir: &Path) -> Arc<App> {
    let program = lingot_web::load_program(dir).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, Some(SECRET.to_string())).unwrap();
    for n in 1..=3 {
        signup(&app, n).await;
    }
    app
}

async fn signup(app: &Arc<App>, n: u64) {
    let program = app.live().program.clone();
    let signup = Write::Signup {
        email: format!("u{n}@example.org"),
        hash: "x".into(),
    };
    app.writer.send(program, signup).await.unwrap();
}

/// Exécute une action par le fil d'écriture : pour le compte `user`, ou
/// comme l'opérateur.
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

async fn call(app: &Arc<App>, user: Option<u64>, name: &str, params: Vec<Value>) -> Vec<Value> {
    call_as(app, user, name, params)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn backlog(res: &Result<Vec<Value>, ExecError>) -> bool {
    matches!(res, Err(ExecError::Failed(code)) if code == "batches_backlog")
}

async fn seed(app: &Arc<App>, owner: u64, thousands: u64) {
    for _ in 0..thousands {
        call(app, None, "seed", vec![Value::Id(owner)]).await;
    }
}

/// Tous les travaux par lots, du plus ancien au plus récent.
fn batch_jobs(app: &App) -> Vec<BatchJob> {
    let mut all = batches::recent(&app.store.read().unwrap(), 100_000).unwrap();
    all.reverse();
    all
}

fn pending(app: &App) -> u64 {
    batches::pending(&app.store.read().unwrap()).unwrap()
}

fn pending_of(app: &App, user: u64) -> u64 {
    batches::pending_of(&app.store.read().unwrap(), user).unwrap()
}

/// Le dernier travail d'effet inscrit.
fn last_effect_job(app: &App) -> jobs::Job {
    jobs::recent(&app.store.read().unwrap(), 1).unwrap().remove(0)
}

/// Ce que le livreur écrit après une réponse 200 au travail d'effet `id` :
/// l'action `then` s'exécute dans la même transaction.
async fn settle(app: &Arc<App>, id: u64) -> Written {
    let live = app.live();
    let program = live.program.clone();
    let job = jobs::load(&app.store.read().unwrap(), id).unwrap().unwrap();
    let ei = program.effects.iter().position(|e| e.name == job.effect).unwrap();
    let values = job
        .values(&program.effects[ei].params, &program.schema.enum_values())
        .unwrap();
    let write = JobWrite::Settle {
        id,
        effect: Some(ei),
        values,
        attempts: 1,
        status: 200,
        body: String::new(),
        json: None,
        ok: true,
    };
    app.writer.send(program, Write::Job(write)).await.unwrap()
}

/// `perform` par le compte `user` (ou l'opérateur), puis la suite de l'effet.
async fn perform_and_settle(app: &Arc<App>, user: Option<u64>) -> Written {
    match user {
        Some(_) => call(app, user, "go", vec![]).await,
        None => call(app, None, "go_op", vec![Value::Id(1)]).await,
    };
    let id = last_effect_job(app).id;
    settle(app, id).await
}

/// Exécute les travaux en attente jusqu'au dernier.
async fn drain(app: &Arc<App>) {
    let mut turn = Turn::default();
    for _ in 0..200_000 {
        let program = app.live().program.clone();
        let g = app
            .writer
            .send(program, Write::Batches { turn })
            .await
            .unwrap()
            .group
            .unwrap();
        if g.done.is_empty() {
            return;
        }
        turn = g.turn;
    }
    panic!("batch jobs never end: {} still pending", pending(app));
}

// ---- C.1 Suites d'effet ----

#[tokio::test(flavor = "multi_thread")]
async fn the_batch_jobs_of_an_effect_follow_up_belong_to_the_account_that_performed() {
    let app = open(&write_app("followup", &source(1))).await;
    seed(&app, 1, 3).await;
    seed(&app, 2, 3).await;
    // Le travail d'effet garde le compte de l'action.
    call(&app, Some(1), "go", vec![]).await;
    let first = last_effect_job(&app);
    assert_eq!((first.user, first.state), (Some(1), State::Pending));
    // Sa suite inscrit un travail par lots : il est rattaché à ce compte, et
    // s'exécute pour l'opérateur.
    let done = settle(&app, first.id).await;
    assert_eq!(done.job_error, None);
    let queued = batch_jobs(&app);
    assert_eq!(queued.len(), 1);
    assert_eq!(
        (queued[0].user, queued[0].operator, queued[0].action.as_str()),
        (Some(1), true, "fin")
    );
    assert_eq!((pending(&app), pending_of(&app, 1)), (1, 1));
    // Le compte atteint son plafond par les seules suites d'effet.
    for _ in 1..BATCHES_PENDING_PER_USER {
        assert_eq!(perform_and_settle(&app, Some(1)).await.job_error, None);
    }
    assert_eq!((pending(&app), pending_of(&app, 1)), (100, 100));
    // La cent unième suite échoue : `then` est défaite, le travail d'effet
    // est `failed`, rien n'est repris.
    let refused = perform_and_settle(&app, Some(1)).await;
    assert_eq!(
        refused.job_error.as_deref(),
        Some("action `fin` failed: batches_backlog")
    );
    let failed = last_effect_job(&app);
    assert_eq!(
        (failed.state, failed.attempts, failed.last_status),
        (State::Failed, 1, 200)
    );
    assert_eq!(jobs::counts(&app.store.read().unwrap()).unwrap(), [0, 100, 1]);
    assert_eq!((pending(&app), pending_of(&app, 1)), (100, 100));
    // Le plafond est celui du compte, d'où que viennent ses travaux.
    assert!(backlog(&call_as(&app, Some(1), "walk", vec![]).await));
    // Un autre compte passe, par une suite d'effet comme par une action.
    assert_eq!(perform_and_settle(&app, Some(2)).await.job_error, None);
    call(&app, Some(2), "walk", vec![]).await;
    assert_eq!((pending(&app), pending_of(&app, 2)), (102, 2));
    // Un `perform` fait sans compte (opérateur, action planifiée) laisse une
    // suite sans compte, comme une action de l'opérateur.
    call(&app, None, "go_op", vec![Value::Id(1)]).await;
    let by_operator = last_effect_job(&app);
    assert_eq!(by_operator.user, None);
    assert_eq!(settle(&app, by_operator.id).await.job_error, None);
    call(&app, None, "walk_op", vec![Value::Id(1)]).await;
    let all = batch_jobs(&app);
    assert_eq!(all.iter().filter(|j| j.user.is_none()).count(), 2);
    assert_eq!((pending(&app), pending_of(&app, 1)), (104, 100));
    // Le tour de rôle : trois groupes attendent (compte 1, compte 2, sans
    // compte). Les cent travaux du compte 1 n'ont qu'un lot sur trois.
    let program = app.live().program.clone();
    let mut turn = Turn::default();
    let mut served = Vec::new();
    while served.len() < 6 {
        let write = Write::Batches { turn: turn.clone() };
        let group = app.writer.send(program.clone(), write).await.unwrap().group.unwrap();
        turn = group.turn;
        for (id, _) in &group.done {
            served.push(all.iter().find(|j| j.id == *id).unwrap().user);
        }
    }
    assert_eq!(served[..6], [Some(1), Some(2), None, Some(1), Some(2), None]);
    // L'opérateur clôt les travaux du compte : ceux de ses suites d'effet, et
    // pas ceux des exécutions sans compte ni ceux d'un autre compte.
    let before = pending(&app);
    let mine = pending_of(&app, 1);
    assert!(mine >= 99, "{mine}");
    let cancelled = app
        .writer
        .send(program.clone(), Write::CancelBatches(Cancel::User(Some(1))))
        .await
        .unwrap()
        .cancelled;
    assert_eq!(cancelled, Some(mine));
    assert_eq!((pending(&app), pending_of(&app, 1)), (before - mine, 0));
    let all = batch_jobs(&app);
    for j in &all {
        match j.user {
            Some(1) if j.state != State::Done => assert_eq!(j.error, CANCELLED, "{j:?}"),
            _ => assert_ne!(j.error, CANCELLED, "{j:?}"),
        }
    }
    // Et `none` ne clôt plus que les exécutions vraiment sans compte.
    let none = all
        .iter()
        .filter(|j| j.user.is_none() && j.state == State::Pending)
        .count() as u64;
    let cancelled = app
        .writer
        .send(program, Write::CancelBatches(Cancel::User(None)))
        .await
        .unwrap()
        .cancelled;
    assert_eq!(cancelled, Some(none));
    assert_eq!(pending(&app), pending_of(&app, 2));
    // Le compte a retrouvé ses places.
    assert_eq!(perform_and_settle(&app, Some(1)).await.job_error, None);
    drain(&app).await;
    assert_eq!((pending(&app), pending_of(&app, 1), pending_of(&app, 2)), (0, 0, 0));
}

// ---- Le même chemin, livré par le serveur ----

/// Un serveur d'en face qui répond 200 à tout.
async fn stub() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut seen = Vec::new();
                let mut buf = [0u8; 4096];
                // En-têtes, puis le corps annoncé.
                loop {
                    let Ok(n) = s.read(&mut buf).await else { return };
                    if n == 0 {
                        return;
                    }
                    seen.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&seen).to_lowercase();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length: usize = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length: "))
                            .and_then(|v| v.trim().parse().ok())
                            .unwrap_or(0);
                        if body.len() >= length {
                            break;
                        }
                    }
                }
                let _ = s
                    .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok")
                    .await;
            });
        }
    });
    port
}

struct Served {
    app: Arc<App>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)]) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_server_delivers_an_effect_and_the_operator_closes_its_follow_up_by_account() {
    let target = stub().await;
    let app = open(&write_app("served", &source(target))).await;
    seed(&app, 1, 200).await;
    seed(&app, 2, 100).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    let s = Served { app, server };
    let app = &s.app;
    // Une exécution de l'opérateur (comme une action planifiée) : cent lots.
    call(app, None, "bump_op", vec![Value::Id(2)]).await;
    // Trois `perform` du compte 1 : le serveur appelle le service d'en face,
    // puis `then` inscrit un travail de deux cents lots.
    for _ in 0..3 {
        call(app, Some(1), "go_mark", vec![]).await;
    }
    let began = Instant::now();
    while jobs::counts(&app.store.read().unwrap()).unwrap()[1] < 3 {
        assert!(
            began.elapsed() < Duration::from_secs(30),
            "the effects were not delivered"
        );
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    // L'opérateur voit le compte sur ces travaux, et les clôt par ce compte.
    let (status, body) = send(port, "GET", "/_lingot/jobs?user=1", &[OP]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body.matches("\"user\":1,\"action\":\"fin_mark\"").count(), 3, "{body}");
    // Un paramètre répété ne dit pas quel compte clore : refusé.
    for path in [
        "/_lingot/jobs/batches?user=9&user=1",
        "/_lingot/jobs/batches?user=1&user=1",
        "/_lingot/jobs/batches?user=none&user=1",
    ] {
        let (status, body) = send(port, "DELETE", path, &[OP]).await;
        assert_eq!(status, 400, "{path}: {body}");
        assert!(body.contains("invalid_param"), "{body}");
    }
    assert_eq!(
        send(port, "GET", "/_lingot/jobs?state=done&state=failed", &[OP])
            .await
            .0,
        400
    );
    let (status, body) = send(port, "DELETE", "/_lingot/jobs/batches?user=1", &[OP]).await;
    assert_eq!(status, 200, "{body}");
    let all = batch_jobs(app);
    let closed = all.iter().filter(|j| j.error == CANCELLED).count();
    assert!(closed >= 1, "the jobs ended before the operator closed them: {all:?}");
    assert_eq!(body, format!("{{\"cancelled\":{closed}}}"));
    for j in &all {
        assert_eq!(j.user.is_some(), j.action == "fin_mark", "{j:?}");
        assert!(j.user.is_some() || j.error.is_empty(), "{j:?}");
    }
    assert_eq!(pending_of(app, 1), 0);
    // Le travail de l'opérateur va à son terme : chaque ligne une fois.
    let began = Instant::now();
    while pending(app) > 0 {
        assert!(began.elapsed() < Duration::from_secs(60), "still pending");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let of_two = call(app, None, "totals", vec![Value::Id(2)]).await;
    assert_eq!(of_two[0], Value::Int(100_000));
    // Ce que la source lit n'a pas changé : dans la suite d'un effet et dans
    // ses lots, `session.user_id` vaut `null`, même rattachés à un compte.
    let of_one = call(app, None, "totals", vec![Value::Id(1)]).await;
    assert!(matches!(of_one[0], Value::Int(n) if n >= 1000), "{of_one:?}");
    assert_eq!(of_one[1], Value::Int(0));
}

// ---- C.2 File pleine ----

#[tokio::test(flavor = "multi_thread")]
async fn a_full_queue_refuses_loaded_accounts_and_keeps_room_for_the_others() {
    let app = open(&write_app("full", &source(1))).await;
    for owner in 1..=3 {
        seed(&app, owner, 3).await;
    }
    // Un compte chargé : un seul travail en attente suffit.
    call(&app, Some(2), "walk", vec![]).await;
    // La file est remplie pour de bon, par des exécutions sans compte : cent
    // travaux par appel, puis un par un jusqu'au refus.
    while call_as(&app, None, "fill", vec![Value::Id(1)]).await.is_ok() {}
    while call_as(&app, None, "walk_op", vec![Value::Id(1)]).await.is_ok() {}
    assert_eq!(pending(&app), BATCHES_PENDING_MAX);
    // Refusés : une exécution sans compte, et le compte qui a déjà un travail.
    assert!(backlog(&call_as(&app, None, "walk_op", vec![Value::Id(1)]).await));
    assert!(backlog(&call_as(&app, Some(2), "walk", vec![]).await));
    assert_eq!((pending(&app), pending_of(&app, 2)), (BATCHES_PENDING_MAX, 1));
    // Un compte qui n'a rien en attente inscrit son travail.
    call(&app, Some(1), "walk", vec![]).await;
    assert_eq!((pending(&app), pending_of(&app, 1)), (BATCHES_PENDING_MAX + 1, 1));
    // Une seule fois : il est maintenant un compte chargé.
    assert!(backlog(&call_as(&app, Some(1), "walk", vec![]).await));
    // Une exécution de plusieurs instructions : quatre travaux au plus. Avec
    // cinq, l'action entière est défaite, son décompte avec elle.
    assert!(backlog(&call_as(&app, Some(3), "five", vec![]).await));
    assert_eq!((pending(&app), pending_of(&app, 3)), (BATCHES_PENDING_MAX + 1, 0));
    call(&app, Some(3), "four", vec![]).await;
    assert_eq!(pending_of(&app, 3), BATCHES_RESERVED_PER_RUN);
    assert!(backlog(&call_as(&app, Some(3), "walk", vec![]).await));
    // La suite d'un effet suit la même règle, par le compte qui a fait
    // `perform` : refusée pour un compte chargé.
    assert_eq!(
        perform_and_settle(&app, Some(2)).await.job_error.as_deref(),
        Some("action `fin` failed: batches_backlog")
    );
    // Le décompte est juste : par état, par compte, et dans la file.
    let total = BATCHES_PENDING_MAX + 1 + BATCHES_RESERVED_PER_RUN;
    let r = app.store.read().unwrap();
    assert_eq!(batches::counts(&r).unwrap(), [total, 0, 0]);
    assert_eq!(
        batches::pending_by_user(&r, 10).unwrap(),
        [(3, BATCHES_RESERVED_PER_RUN), (1, 1), (2, 1)]
    );
    let listed = |user| {
        let filter = batches::Filter {
            state: Some(State::Pending),
            user: Some(user),
        };
        batches::list(&r, filter, 100_000).unwrap().len() as u64
    };
    assert_eq!(
        (listed(None), listed(Some(1)), listed(Some(2)), listed(Some(3))),
        (BATCHES_PENDING_MAX - 1, 1, 1, BATCHES_RESERVED_PER_RUN)
    );
    drop(r);
    assert!(total < BATCHES_PENDING_HARD_MAX);
    // L'opérateur vide la part sans compte : tout le monde repasse, et les
    // travaux des comptes vont à leur terme.
    let program = app.live().program.clone();
    let cancelled = app
        .writer
        .send(program, Write::CancelBatches(Cancel::User(None)))
        .await
        .unwrap()
        .cancelled;
    assert_eq!(cancelled, Some(BATCHES_PENDING_MAX - 1));
    assert_eq!(pending(&app), 2 + BATCHES_RESERVED_PER_RUN);
    call(&app, Some(2), "walk", vec![]).await;
    call(&app, None, "walk_op", vec![Value::Id(1)]).await;
    drain(&app).await;
    let r = app.store.read().unwrap();
    assert_eq!(
        batches::counts(&r).unwrap(),
        [0, 4 + BATCHES_RESERVED_PER_RUN, BATCHES_PENDING_MAX - 1]
    );
    assert_eq!(batches::pending_by_user(&r, 10).unwrap(), []);
}

/// Le plafond dur : la part réservée aux comptes sans travail en attente
/// s'arrête à vingt mille travaux, pour tout le monde.
#[tokio::test(flavor = "multi_thread")]
async fn past_the_hard_cap_an_account_with_no_pending_job_is_refused_too() {
    let app = open(&write_app("hard", &source(1))).await;
    seed(&app, 1, 3).await;
    while call_as(&app, None, "fill", vec![Value::Id(1)]).await.is_ok() {}
    while call_as(&app, None, "walk_op", vec![Value::Id(1)]).await.is_ok() {}
    assert_eq!(pending(&app), BATCHES_PENDING_MAX);
    // Des comptes neufs, quatre travaux chacun, jusqu'au plafond dur.
    let accounts = (BATCHES_PENDING_HARD_MAX - BATCHES_PENDING_MAX) / BATCHES_RESERVED_PER_RUN;
    // De front : le fil d'écriture les regroupe dans quelques transactions.
    let mut tasks = tokio::task::JoinSet::new();
    for n in 4..4 + accounts {
        let app = app.clone();
        tasks.spawn(async move { signup(&app, n).await });
    }
    while let Some(done) = tasks.join_next().await {
        done.unwrap();
    }
    for n in 4..4 + accounts {
        let app = app.clone();
        tasks.spawn(async move {
            call(&app, Some(n), "four_of", vec![Value::Id(1)]).await;
        });
    }
    while let Some(done) = tasks.join_next().await {
        done.unwrap();
    }
    assert_eq!(pending(&app), BATCHES_PENDING_HARD_MAX);
    // Le compte suivant n'a rien en attente, et il est refusé.
    let next = 4 + accounts;
    signup(&app, next).await;
    assert!(backlog(&call_as(&app, Some(next), "four_of", vec![Value::Id(1)]).await));
    assert_eq!((pending(&app), pending_of(&app, next)), (BATCHES_PENDING_HARD_MAX, 0));
    // Une place rendue est une place prise : un compte servi laisse entrer
    // le suivant.
    let program = app.live().program.clone();
    let cancelled = app
        .writer
        .send(program, Write::CancelBatches(Cancel::User(Some(4))))
        .await
        .unwrap()
        .cancelled;
    assert_eq!(cancelled, Some(BATCHES_RESERVED_PER_RUN));
    call(&app, Some(next), "four_of", vec![Value::Id(1)]).await;
    assert_eq!((pending(&app), pending_of(&app, next)), (BATCHES_PENDING_HARD_MAX, 4));
}

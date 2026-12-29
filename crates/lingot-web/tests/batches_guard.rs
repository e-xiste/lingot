//! Écritures par lots (`in batches`) : les gardes de disponibilité, de bout en
//! bout sur une vraie base (rapport du testeur n° 23).
//!
//! - un travail ne traite que les lignes qui existaient à son début, et un
//!   travail que d'autres écritures relancent sans cesse est clos ;
//! - un compte n'a que cent travaux en attente ;
//! - le tour de rôle passe par compte avant de passer par exécution ;
//! - l'opérateur clôt un travail, ou ceux d'un compte ;
//! - une vue ajoutée ailleurs ne fait pas refuser un `update` par lots, et ne
//!   fausse pas un travail en cours ;
//! - le plan d'une migration annonce les travaux qu'elle fait clore.

use lingot_check::ir::BATCHES_PENDING_PER_USER;
use lingot_exec::batches::{self, BatchJob, CANCELLED, NO_LONGER_DECLARED, RUNAWAY, Turn};
use lingot_exec::jobs::State;
use lingot_exec::{AuthInput, ExecError};
use lingot_store::Store;
use lingot_store::schema::{TREE_BATCHES, TREE_BATCHES_QUEUE, TREE_META};
use lingot_store::value::Value;
use lingot_web::app::App;
use lingot_web::writer::{Cancel, JobWrite, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TOML: &str = "name = \"guard\"\n[server]\nport = 8080\nmax_rows_read = 5000000\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/guard.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SECRET: &str = "s3cret-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);

/// Les tables. Le test de migration y ajoute une colonne.
const ITEMS: &str = "table items (
  id id primary key,
  owner_id id not null references auth_user(id) on delete cascade,
  grp int not null,
  n int not null default 0,
  x int not null default 1,
  y int not null default 1,
  by_id id,
  at timestamp
);";

const REST: &str = "
table log (
  id id primary key,
  owner_id id not null references auth_user(id) on delete cascade,
  item_id int not null,
  note text not null
);

action seed(owner id, grp int) as
begin
  insert into items (owner_id, grp) select :owner, :grp from generate_series(1, 1000) g;
end;
policy seed: operator;

action seed_log(owner id) as
begin
  insert into log (owner_id, item_id, note) select :owner, g.value, 'seed' from generate_series(1, 1000) g;
end;
policy seed_log: operator;

action i2l(grp int, note text) as
begin
  insert into log (owner_id, item_id, note)
    select session.user_id, i.n, :note from items i
    where i.owner_id = session.user_id and i.grp = :grp
    in batches;
end;
policy i2l: authenticated;

action l2i(grp int, note text) as
begin
  insert into items (owner_id, grp, n)
    select session.user_id, :grp, 1 from log l
    where l.owner_id = session.user_id and l.note = :note
    in batches;
end;
policy l2i: authenticated;

action bump_x(grp int) as
begin
  update items set x = x + 1 where owner_id = session.user_id and grp = :grp and y > 0 in batches;
end;
policy bump_x: authenticated;

action bump_y(grp int) as
begin
  update items set y = y + 1 where owner_id = session.user_id and grp = :grp and x > 0 in batches;
end;
policy bump_y: authenticated;

action walk() as
begin
  delete from items where owner_id = session.user_id and 0 - n > 0 in batches;
end;
policy walk: authenticated;

action walk_op(owner id) as
begin
  delete from items where owner_id = :owner and 0 - n > 0 in batches;
end;
policy walk_op: operator;

action walk_log() as
begin
  delete from log where owner_id = session.user_id and length(note) > 100 in batches;
end;
policy walk_log: authenticated;

action bump(grp int) as
begin
  update items set n = n + 1 where owner_id = session.user_id and grp = :grp in batches;
end;
policy bump: authenticated;

action bump_twice(grp int) as
begin
  update items set n = n + 1 where owner_id = session.user_id and grp = :grp in batches;
  update items set x = x + 1 where owner_id = session.user_id and grp = :grp in batches;
end;
policy bump_twice: authenticated;

action stamp(grp int, by int) as
begin
  update items set n = n + :by, by_id = session.user_id, at = now()
    where owner_id = session.user_id and grp = :grp
    in batches;
end;
policy stamp: authenticated;

action totals(owner id) as
begin
  let i = select count(*) from items i where i.owner_id = :owner;
  let l = select count(*) from log l where l.owner_id = :owner;
  let n = select sum(i.n) from items i where i.owner_id = :owner;
  let x = select sum(i.x) from items i where i.owner_id = :owner;
  let top = select max(i.n) from items i where i.owner_id = :owner;
  return :i as items, :l as log, :n as n, :x as x, :top as top;
end;
policy totals: operator;

page \"/login\" () render \"login.html\";
";

/// La vue du testeur, triée : elle fait naître un index de `items` qui porte
/// `by_id` et `at` après `owner_id` et `grp`.
const VIEW: &str = "
view stamps(grp int) as
  select x.by_id, x.at, count(*) as c from items x
  where x.owner_id = session.user_id and x.grp = :grp
  group by x.by_id, x.at
  order by x.by_id, x.at
  limit 100;
policy stamps: authenticated;
";

fn source() -> String {
    format!("{ITEMS}\n{REST}")
}

fn write_app(name: &str, source: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-web-guard-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), source).unwrap();
    std::fs::write(dir.join("templates/login.html"), "<p>login</p>").unwrap();
    dir
}

/// Ouvre l'application sans la servir : aucune tâche n'exécute les lots.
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
    let app = App::with_operator(store, program, None, true, Some(SECRET.to_string())).unwrap();
    // Trois comptes, d'identifiants 1 à 3, à la première ouverture.
    for n in 1..=3 {
        let program = app.live().program.clone();
        let signup = Write::Signup {
            email: format!("u{n}@example.org"),
            hash: "x".into(),
        };
        // À la réouverture ils existent déjà : `email_taken`.
        let _ = app.writer.send(program, signup).await;
    }
    app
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

fn int(v: &Value) -> i64 {
    match v {
        Value::Int(n) => *n,
        Value::Null => 0,
        other => panic!("not a number: {other:?}"),
    }
}

/// `thousands` milliers de lignes de `items` pour `owner`, dans le groupe 1.
async fn seed(app: &Arc<App>, owner: u64, thousands: u64) {
    for _ in 0..thousands {
        call(app, None, "seed", vec![Value::Id(owner), Value::Int(1)]).await;
    }
}

/// (items, log, somme de n, somme de x, plus grand n) du compte.
async fn totals(app: &Arc<App>, owner: u64) -> (i64, i64, i64, i64, i64) {
    let v = call(app, None, "totals", vec![Value::Id(owner)]).await;
    (int(&v[0]), int(&v[1]), int(&v[2]), int(&v[3]), int(&v[4]))
}

/// Tous les travaux, du plus ancien au plus récent.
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

fn pending_of(app: &App, user: u64) -> u64 {
    batches::pending_of(&app.store.read().unwrap(), user).unwrap()
}

/// Une transaction de lots, comme la tâche du serveur l'envoie. Rend les
/// travaux servis.
async fn group(app: &Arc<App>, turn: &mut Turn) -> Vec<u64> {
    let program = app.live().program.clone();
    let g = app
        .writer
        .send(program, Write::Batches { turn: turn.clone() })
        .await
        .unwrap()
        .group
        .unwrap();
    *turn = g.turn;
    g.done.iter().map(|d| d.0).collect()
}

/// Exécute les travaux en attente jusqu'au dernier, en `max` transactions au
/// plus. Rend le nombre de lots servis.
async fn drain(app: &Arc<App>, max: usize) -> usize {
    let mut turn = Turn::default();
    let mut served = 0;
    for _ in 0..max {
        let done = group(app, &mut turn).await;
        if done.is_empty() {
            return served;
        }
        served += done.len();
    }
    panic!(
        "batch jobs never end: {} still pending after {max} transactions, {served} batches",
        pending(app)
    );
}

// ---- A. Travail sans fin ----

/// Le cas du testeur : deux actions, chacune écrit la table que l'autre lit.
#[tokio::test(flavor = "multi_thread")]
async fn two_jobs_that_feed_each_other_end_with_the_rows_of_their_start() {
    let app = open(&write_app("cross", &source())).await;
    seed(&app, 1, 3).await;
    // Un compte ordinaire appelle chaque action une fois.
    let args = || vec![Value::Int(1), Value::text("copy")];
    call(&app, Some(1), "i2l", args()).await;
    call(&app, Some(1), "l2i", args()).await;
    let queued = jobs(&app);
    // Défaut de l'essai corrigé le 29 décembre 2026 : il exigeait deux
    // travaux. Sur une machine chargée, le premier lot de `i2l` copie moins
    // de mille lignes, et `l2i` peut alors les recopier toutes dans son
    // action, qui n'inscrit un travail que s'il reste des lignes. Environ un
    // échec sur cinq sous la charge d'un autre agent.
    assert!(matches!(queued.len(), 1 | 2), "{queued:?}");
    // Ce que le premier lot de `i2l` a copié dans son action (mille lignes,
    // moins sur une machine chargée) : `log` ne comptait que cela quand
    // `l2i` a été validée.
    let first = queued[0].rows;
    assert!(first > 0 && first <= 1000, "{first}");
    // La borne de chaque travail : le prochain identifiant de la table qu'il
    // lit, à son action.
    assert_eq!(queued[0].bound, 3001);
    if let Some(l2i) = queued.get(1) {
        assert_eq!(l2i.bound, first + 1);
    }
    // Les deux finissent. Sans la borne, chacun lit devant son curseur les
    // lignes que l'autre vient d'écrire, sans fin.
    let batches = drain(&app, 2000).await;
    assert!(batches <= 200, "{batches} batches");
    let done = jobs(&app);
    assert!(done.iter().all(|j| j.state == State::Done), "{done:?}");
    // `i2l` a copié les 3000 lignes d'origine, pas celles que `l2i` a
    // ajoutées ; `l2i` a relu les copies qui existaient à son action.
    assert_eq!(done[0].rows, 3000);
    if let Some(l2i) = done.get(1) {
        assert_eq!(l2i.rows, first);
    }
    let t = totals(&app, 1).await;
    assert_eq!((t.0, t.1), (3000 + first as i64, 3000));
    assert_eq!(pending(&app), 0);
}

/// Les instructions d'une même exécution se suivent : la seconde voit ce que
/// la première a écrit, sa borne est fixée quand son tour vient.
#[tokio::test(flavor = "multi_thread")]
async fn a_statement_queued_behind_another_gets_its_bound_when_its_turn_comes() {
    let src = format!(
        "{}\naction copy_back(grp int) as\nbegin\n  insert into log (owner_id, item_id, note) select session.user_id, i.n, 'c' from items i where i.owner_id = session.user_id and i.grp = :grp in batches;\n  insert into items (owner_id, grp, n) select session.user_id, 2, 1 from log l where l.owner_id = session.user_id and l.note = 'c' in batches;\nend;\npolicy copy_back: authenticated;\n",
        source()
    );
    let app = open(&write_app("chain", &src)).await;
    seed(&app, 1, 3).await;
    call(&app, Some(1), "copy_back", vec![Value::Int(1)]).await;
    let queued = jobs(&app);
    assert_eq!((queued[0].bound, queued[1].bound), (3001, 0));
    drain(&app, 200).await;
    let done = jobs(&app);
    assert_eq!((done[0].state, done[0].rows), (State::Done, 3000));
    assert_eq!((done[1].state, done[1].rows, done[1].bound), (State::Done, 3000, 3001));
    assert_eq!(totals(&app, 1).await.0, 6000);
}

/// Sans aucune ligne nouvelle : deux `update` par lots qui modifient chacun
/// la colonne que l'autre suit se renvoient les mêmes lignes. La borne n'y
/// peut rien ; la garde du parcours les clôt.
#[tokio::test(flavor = "multi_thread")]
async fn two_updates_that_move_each_other_s_rows_are_closed() {
    let app = open(&write_app("pingpong", &source())).await;
    seed(&app, 1, 3).await;
    call(&app, Some(1), "bump_x", vec![Value::Int(1)]).await;
    call(&app, Some(1), "bump_y", vec![Value::Int(1)]).await;
    assert_eq!(pending(&app), 2);
    // Chacun s'arrête après deux fois les 3000 lignes de la table, plus un
    // lot : une vingtaine de lots à eux deux (plus sur une machine chargée,
    // où un lot s'arrête avant mille lignes).
    let batches = drain(&app, 5000).await;
    assert!(batches <= 500, "{batches} batches");
    // Ce qui est affirmé : ils finissent, en un nombre de lots borné. Sur
    // une machine lente, où un lot s'arrête au temps avant mille lignes,
    // l'entrelacement peut les laisser finir d'eux-mêmes : un travail clos
    // l'est donc soit par la garde, soit normalement.
    let closed = jobs(&app);
    assert!(
        closed
            .iter()
            .all(|j| j.state == State::Done || (j.state == State::Failed && j.error == RUNAWAY)),
        "{closed:?}"
    );
    assert_eq!(pending_of(&app, 1), 0);
    // Les lots validés restent : aucune ligne perdue.
    assert_eq!(totals(&app, 1).await.0, 3000);
}

// ---- B. Plafond par compte ----

#[tokio::test(flavor = "multi_thread")]
async fn an_account_holds_a_hundred_pending_jobs_and_the_count_survives_a_restart() {
    let dir = write_app("quota", &source());
    let app = open(&dir).await;
    seed(&app, 1, 3).await;
    seed(&app, 2, 3).await;
    // Chaque appel parcourt mille lignes dans l'action et laisse un travail.
    for _ in 0..BATCHES_PENDING_PER_USER {
        call(&app, Some(1), "walk", vec![]).await;
    }
    assert_eq!((pending(&app), pending_of(&app, 1)), (100, 100));
    let refused = call_as(&app, Some(1), "walk", vec![]).await;
    assert!(
        matches!(&refused, Err(ExecError::Failed(code)) if code == "batches_backlog"),
        "{refused:?}"
    );
    assert_eq!((pending(&app), pending_of(&app, 1)), (100, 100));
    // Un autre compte et l'opérateur ont leurs places ; une exécution sans
    // compte n'est bornée que par le plafond global.
    call(&app, Some(2), "walk", vec![]).await;
    for _ in 0..(BATCHES_PENDING_PER_USER + 5) {
        call(&app, None, "walk_op", vec![Value::Id(2)]).await;
    }
    assert_eq!((pending(&app), pending_of(&app, 1), pending_of(&app, 2)), (206, 100, 1));
    // Arrêt, reprise : le décompte est dans la base, avec les travaux.
    drop(app);
    let app = open(&dir).await;
    assert_eq!((pending(&app), pending_of(&app, 1), pending_of(&app, 2)), (206, 100, 1));
    let refused = call_as(&app, Some(1), "walk", vec![]).await;
    assert!(
        matches!(&refused, Err(ExecError::Failed(code)) if code == "batches_backlog"),
        "{refused:?}"
    );
    // Un travail qui finit rend sa place, pas plus.
    let first = jobs(&app)[0].id;
    let mut turn = Turn::default();
    while job(&app, first).state == State::Pending {
        group(&app, &mut turn).await;
    }
    let left = pending_of(&app, 1);
    assert!(left < 100, "{left}");
    for _ in left..100 {
        call(&app, Some(1), "walk", vec![]).await;
    }
    assert!(call_as(&app, Some(1), "walk", vec![]).await.is_err());
    // Tout finit ; la purge des travaux clos ne touche pas au décompte.
    drain(&app, 10_000).await;
    assert_eq!((pending(&app), pending_of(&app, 1), pending_of(&app, 2)), (0, 0, 0));
    let program = app.live().program.clone();
    let later = lingot_store::value::now_micros() + 8 * 86_400 * 1_000_000;
    app.writer
        .send(program.clone(), Write::ClockSet { at: Some(later) })
        .await
        .unwrap();
    app.writer.send(program, Write::Job(JobWrite::Purge)).await.unwrap();
    assert!(jobs(&app).len() < 206);
    assert_eq!((pending(&app), pending_of(&app, 1)), (0, 0));
    call(&app, Some(1), "walk", vec![]).await;
    assert_eq!((pending(&app), pending_of(&app, 1)), (1, 1));
}

// ---- C. Tour de rôle par compte ----

#[tokio::test(flavor = "multi_thread")]
async fn an_account_with_one_job_is_not_slowed_by_six_hundred_jobs_of_others() {
    let app = open(&write_app("turns", &source())).await;
    seed(&app, 1, 3).await;
    seed(&app, 2, 5).await;
    seed(&app, 3, 3).await;
    // Cinq cents exécutions sans compte, et les cent d'un compte : six cents
    // travaux, chacun avec deux lots à faire.
    for _ in 0..500 {
        call(&app, None, "walk_op", vec![Value::Id(3)]).await;
    }
    for _ in 0..BATCHES_PENDING_PER_USER {
        call(&app, Some(1), "walk", vec![]).await;
    }
    // Un autre compte met à jour 5000 lignes : mille dans l'action.
    call(&app, Some(2), "bump", vec![Value::Int(1)]).await;
    assert_eq!(pending(&app), 601);
    let mine = jobs(&app).last().unwrap().id;
    assert_eq!(job(&app, mine).user, Some(2));
    let began = Instant::now();
    let mut turn = Turn::default();
    let mut served = Vec::new();
    while job(&app, mine).state == State::Pending {
        served.extend(group(&app, &mut turn).await);
        assert!(served.len() < 10_000, "the job of account 2 never ends");
    }
    let took = began.elapsed();
    // Trois groupes attendent (sans compte, compte 1, compte 2) : le compte 2
    // a un lot sur trois. Par exécution, il en aurait un sur six cent un.
    let own = served.iter().filter(|id| **id == mine).count();
    assert!(own >= 4, "{own} batches of its own");
    assert!(served.len() <= 3 * own + 3, "{} batches for {own}", served.len());
    assert!(took < Duration::from_secs(5), "{took:?}");
    assert_eq!(totals(&app, 2).await.2, 5000);
    // Au sein d'un compte, le tour passe d'une exécution à la suivante :
    // aucune exécution du compte 1 n'a eu deux lots avant que les autres en
    // aient eu un.
    let of_one: Vec<u64> = served
        .iter()
        .copied()
        .filter(|id| job(&app, *id).user == Some(1))
        .collect();
    let mut distinct = of_one.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), of_one.len(), "{of_one:?}");
}

// ---- D. L'opérateur clôt un travail ----

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_operator_cancels_a_running_job_and_keeps_its_committed_batches() {
    let app = open(&write_app("cancel", &source())).await;
    seed(&app, 1, 100).await;
    seed(&app, 2, 3).await;
    let s = serve(app).await;
    let (app, port) = (&s.app, s.port);
    // Trois exécutions de deux instructions sur 100 000 lignes : trois cents
    // lots à faire, le serveur les exécute.
    for _ in 0..3 {
        call(app, Some(1), "bump_twice", vec![Value::Int(1)]).await;
    }
    let (status, body) = send(port, "GET", "/_lingot/jobs?state=pending&user=1", &[OP]).await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"accounts\":[{\"user\":1,\"pending\":6}]"), "{body}");
    assert_eq!(
        body.matches("\"user\":1,\"action\":\"bump_twice\"").count(),
        6,
        "{body}"
    );
    // Un travail et le suivant de son exécution.
    let first = jobs(app)[0].id;
    let path = format!("/_lingot/jobs/batches/{first}");
    let (status, body) = send(port, "DELETE", &path, &[OP]).await;
    assert_eq!((status, body.as_str()), (200, "{\"cancelled\":2}"));
    // Une seconde fois : déjà clos.
    let (status, body) = send(port, "DELETE", &path, &[OP]).await;
    assert_eq!((status, body.as_str()), (200, "{\"cancelled\":0}"));
    assert_eq!(pending_of(app, 1), 4);
    // Tous ceux du compte.
    let (status, body) = send(port, "DELETE", "/_lingot/jobs/batches?user=1", &[OP]).await;
    assert_eq!((status, body.as_str()), (200, "{\"cancelled\":4}"));
    let closed = jobs(app);
    assert_eq!(closed.len(), 6);
    for j in &closed {
        assert_eq!((j.state, j.error.as_str()), (State::Failed, CANCELLED), "{j:?}");
    }
    // Pendant l'exécution : le premier travail avait commencé, pas fini.
    assert!(closed[0].rows >= 1000 && closed[0].rows < 100_000, "{closed:?}");
    // Compteurs justes, et plus rien ne s'écrit.
    let counts = batches::counts(&app.store.read().unwrap()).unwrap();
    assert_eq!(counts, [0, 0, 6]);
    assert_eq!(pending_of(app, 1), 0);
    let before = totals(app, 1).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(totals(app, 1).await, before);
    assert_eq!(jobs(app), closed);
    // Les lots validés sont gardés : chaque ligne modifiée l'a été par un
    // lot compté, et les secondes instructions n'ont rien écrit.
    let written: u64 = closed.iter().filter(|j| j.stmt == 0).map(|j| j.rows).sum();
    assert_eq!((before.2, before.3), (written as i64, 100_000));
    // Le compte a retrouvé ses places, et les autres n'ont rien perdu.
    call(app, Some(2), "bump", vec![Value::Int(1)]).await;
    let began = Instant::now();
    while pending(app) > 0 {
        assert!(began.elapsed() < Duration::from_secs(30), "still pending");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(totals(app, 2).await.2, 3000);
    // L'opérateur lit la raison et le compte.
    let (_, body) = send(port, "GET", "/_lingot/jobs?state=failed&user=1", &[OP]).await;
    assert_eq!(body.matches("\"state\":\"failed\"").count(), 6, "{body}");
    assert!(body.contains("\"error\":\"cancelled by the operator\""), "{body}");
    assert!(!body.contains("\"user\":2"), "{body}");
    let (_, body) = send(port, "GET", "/_lingot/jobs?state=done", &[OP]).await;
    assert!(body.contains("\"user\":2,\"action\":\"bump\""), "{body}");
    // Travail inconnu, paramètre illisible, et sans le secret : rien.
    assert_eq!(send(port, "DELETE", "/_lingot/jobs/batches/999999", &[OP]).await.0, 404);
    assert_eq!(send(port, "DELETE", "/_lingot/jobs/batches/abc", &[OP]).await.0, 400);
    assert_eq!(send(port, "DELETE", "/_lingot/jobs/batches", &[OP]).await.0, 400);
    assert_eq!(send(port, "DELETE", "/_lingot/jobs/batches?user=x", &[OP]).await.0, 400);
    assert_eq!(send(port, "GET", "/_lingot/jobs?state=nope", &[OP]).await.0, 400);
    assert_eq!(send(port, "DELETE", &path, &[]).await.0, 404);
    assert_eq!(send(port, "DELETE", "/_lingot/jobs/batches?user=1", &[]).await.0, 404);
}

/// Les travaux des exécutions sans compte se closent d'un coup, sans toucher
/// à ceux des comptes.
#[tokio::test(flavor = "multi_thread")]
async fn the_operator_cancels_the_jobs_that_have_no_account() {
    let app = open(&write_app("cancel-none", &source())).await;
    seed(&app, 1, 3).await;
    for _ in 0..3 {
        call(&app, None, "walk_op", vec![Value::Id(1)]).await;
    }
    call(&app, Some(1), "walk", vec![]).await;
    let program = app.live().program.clone();
    let done = app
        .writer
        .send(program, Write::CancelBatches(Cancel::User(None)))
        .await
        .unwrap();
    assert_eq!(done.cancelled, Some(3));
    let all = jobs(&app);
    assert_eq!(all.iter().filter(|j| j.error == CANCELLED).count(), 3);
    assert_eq!((pending(&app), pending_of(&app, 1)), (1, 1));
    // Celui du compte va à son terme.
    drain(&app, 200).await;
    let mine = jobs(&app).into_iter().find(|j| j.user == Some(1)).unwrap();
    assert_eq!((mine.state, mine.error.as_str()), (State::Done, ""));
    assert_eq!(batches::counts(&app.store.read().unwrap()).unwrap(), [0, 1, 3]);
}

// ---- E. Index suivi ----

#[tokio::test(flavor = "multi_thread")]
async fn a_view_elsewhere_does_not_change_what_a_batched_update_does() {
    // Avec la vue du testeur, l'instruction compile (elle était refusée en
    // E0903) et modifie chaque ligne une fois.
    let with_view = format!("{}{VIEW}", source());
    let dir = write_app("index", &with_view);
    let app = open(&dir).await;
    seed(&app, 1, 3).await;
    call(&app, Some(1), "stamp", vec![Value::Int(1), Value::Int(1)]).await;
    assert_eq!(pending(&app), 1);
    drain(&app, 200).await;
    let done = jobs(&app);
    assert_eq!((done[0].state, done[0].rows), (State::Done, 3000));
    let t = totals(&app, 1).await;
    assert_eq!((t.0, t.2, t.4), (3000, 3000, 1));
    drop(app);

    // Le cas inverse : un travail en cours, puis la vue arrive et fait
    // naître un index de la table. Le travail est clos, pas exécuté avec un
    // curseur d'un autre index.
    let dir = write_app("index-late", &source());
    let app = open(&dir).await;
    seed(&app, 1, 3).await;
    call(&app, Some(1), "stamp", vec![Value::Int(1), Value::Int(1)]).await;
    let id = jobs(&app)[0].id;
    std::fs::write(dir.join("app.lingot"), &with_view).unwrap();
    assert_eq!(
        batches::stale(&app.store.read().unwrap(), &lingot_web::load_program(&dir).unwrap()).unwrap(),
        1
    );
    lingot_web::reload(&app, &dir).unwrap();
    drain(&app, 200).await;
    let j = job(&app, id);
    assert_eq!((j.state, j.error.as_str()), (State::Failed, NO_LONGER_DECLARED));
    // Seul le premier lot, fait dans l'action, a écrit ; aucune ligne deux
    // fois.
    let t = totals(&app, 1).await;
    assert_eq!((t.2, t.4), (j.rows as i64, 1));
}

// ---- F. Migration ----

#[tokio::test(flavor = "multi_thread")]
async fn the_migration_plan_says_how_many_pending_jobs_it_closes() {
    let dir = write_app("migrate", &source());
    let app = open(&dir).await;
    seed(&app, 1, 3).await;
    for _ in 0..2 {
        call(&app, None, "seed_log", vec![Value::Id(1)]).await;
    }
    // Trois exécutions de deux instructions sur `items`, une sur `log`.
    for _ in 0..3 {
        call(&app, Some(1), "bump_twice", vec![Value::Int(1)]).await;
    }
    call(&app, Some(1), "walk_log", vec![]).await;
    assert_eq!(pending(&app), 7);
    // Sans changement : rien à annoncer.
    let same = lingot_web::load_program(&dir).unwrap();
    assert_eq!(batches::stale(&app.store.read().unwrap(), &same).unwrap(), 0);
    // Une colonne ajoutée à `items` : les six travaux qui la touchent seront
    // clos, celui de `log` continue.
    assert!(ITEMS.contains("  at timestamp\n"));
    let wider = source().replace("  at timestamp\n", "  at timestamp,\n  note text not null default ''\n");
    std::fs::write(dir.join("app.lingot"), &wider).unwrap();
    let program = lingot_web::load_program(&dir).unwrap();
    let line = "6 pending batch job(s) will be closed (`failed: no longer declared`)";
    let dry = lingot_web::migrate_schema(&app.store, &program, lingot_web::SchemaMode::DryRun).unwrap();
    assert!(!dry.applied);
    assert!(dry.plan.iter().any(|l| l.starts_with(line)), "{:?}", dry.plan);
    // Le plan appliqué le dit aussi (ici par le rechargement de `dev`, qui
    // migre) ; le serveur clôt alors exactement ces travaux.
    assert_eq!(batches::stale(&app.store.read().unwrap(), &program).unwrap(), 6);
    lingot_web::reload(&app, &dir).unwrap();
    drain(&app, 200).await;
    let all = jobs(&app);
    let closed: Vec<&BatchJob> = all.iter().filter(|j| j.error == NO_LONGER_DECLARED).collect();
    assert_eq!(closed.len(), 6, "{all:?}");
    assert!(closed.iter().all(|j| j.action == "bump_twice"));
    let kept = all.iter().find(|j| j.action == "walk_log").unwrap();
    assert_eq!(kept.state, State::Done);
    // Une fois la base migrée, le plan est vide : plus rien à annoncer.
    let again = lingot_web::migrate_schema(&app.store, &program, lingot_web::SchemaMode::DryRun).unwrap();
    assert!(again.plan.is_empty(), "{:?}", again.plan);
}

// ---- Travaux enregistrés par la version précédente ----

/// Remet la file et les travaux dans la forme de la version précédente :
/// clé de file (exécution, travail), travail sans borne ni compte de lignes,
/// aucun compteur par compte, aucune marque de forme.
fn downgrade(app: &App) {
    let all = jobs(app);
    app.store
        .write(true, |w| -> Result<(), lingot_store::StoreError> {
            for j in &all {
                let mut new = [0u8; 24];
                new[..8].copy_from_slice(&j.user.unwrap_or(0).to_be_bytes());
                new[8..16].copy_from_slice(&j.run.to_be_bytes());
                new[16..].copy_from_slice(&j.id.to_be_bytes());
                assert!(w.del(TREE_BATCHES_QUEUE, &new)?);
                w.put(TREE_BATCHES_QUEUE, &new[8..], &[])?;
                let mut v1 = j.encode();
                v1[0] = 1;
                v1.drain(67..83);
                w.put(TREE_BATCHES, &j.id.to_be_bytes(), &v1)?;
                if let Some(u) = j.user {
                    let mut key = b"batches:pending:".to_vec();
                    key.extend_from_slice(&u.to_be_bytes());
                    w.del(TREE_META, &key)?;
                }
            }
            w.del(TREE_META, b"batches:format")?;
            Ok(())
        })
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn jobs_queued_by_the_previous_version_resume_bounded_and_counted() {
    let app = open(&write_app("legacy", &source())).await;
    seed(&app, 1, 3).await;
    seed(&app, 2, 3).await;
    call(&app, Some(1), "bump", vec![Value::Int(1)]).await;
    call(&app, Some(1), "bump", vec![Value::Int(1)]).await;
    call(&app, Some(2), "bump", vec![Value::Int(1)]).await;
    call(&app, None, "walk_op", vec![Value::Id(1)]).await;
    downgrade(&app);
    assert_eq!((pending_of(&app, 1), pending_of(&app, 2)), (0, 0));
    let old = jobs(&app);
    assert!(old.iter().all(|j| j.bound == 0 && j.state == State::Pending), "{old:?}");
    // Le plan d'une migration les compte aussi dans cette forme.
    let program = app.live().program.clone();
    assert_eq!(batches::stale(&app.store.read().unwrap(), &program).unwrap(), 0);
    // Premier lot sous la nouvelle version : la file est récrite, les comptes
    // recomptés, la borne fixée.
    let mut turn = Turn::default();
    let first = group(&app, &mut turn).await;
    assert!(!first.is_empty());
    let now: u64 = jobs(&app)
        .iter()
        .filter(|j| j.state == State::Pending && j.user == Some(1))
        .count() as u64;
    assert_eq!(pending_of(&app, 1), now);
    assert!(job(&app, first[0]).bound > 0);
    drain(&app, 200).await;
    let done = jobs(&app);
    assert!(done.iter().all(|j| j.state == State::Done), "{done:?}");
    assert_eq!((pending(&app), pending_of(&app, 1), pending_of(&app, 2)), (0, 0, 0));
    // Chaque ligne une fois par travail.
    assert_eq!((totals(&app, 1).await.2, totals(&app, 2).await.2), (6000, 3000));
}

/// Contre-essai n° 25, C.1 : un binaire d'avant les lots vide leurs arbres en
/// ouvrant la base et laisse les compteurs dans `meta`. À l'ouverture
/// suivante ils sont recomptés depuis la file : aucune place n'est retenue
/// par un travail disparu.
#[tokio::test(flavor = "multi_thread")]
async fn counters_follow_the_queue_after_an_older_binary_emptied_it() {
    let dir = write_app("phantoms", &source());
    let app = open(&dir).await;
    seed(&app, 1, 3).await;
    seed(&app, 2, 3).await;
    for _ in 0..5 {
        call(&app, Some(1), "walk", vec![]).await;
    }
    call(&app, Some(2), "walk", vec![]).await;
    assert_eq!((pending(&app), pending_of(&app, 1), pending_of(&app, 2)), (6, 5, 1));
    // Le passage de l'ancien binaire : les deux arbres vidés, `meta` intact.
    app.store
        .write(true, |w| -> Result<(), lingot_store::StoreError> {
            w.clear(TREE_BATCHES)?;
            w.clear(TREE_BATCHES_QUEUE)
        })
        .unwrap();
    assert_eq!((pending(&app), pending_of(&app, 1)), (6, 5));
    drop(app);
    let app = open(&dir).await;
    assert_eq!((pending(&app), pending_of(&app, 1), pending_of(&app, 2)), (0, 0, 0));
    // Et une file intacte garde ses comptes à l'ouverture.
    call(&app, Some(1), "walk", vec![]).await;
    drop(app);
    let app = open(&dir).await;
    assert_eq!((pending(&app), pending_of(&app, 1)), (1, 1));
}

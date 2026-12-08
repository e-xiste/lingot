//! Exécution des écritures par lots (`in batches`).
//!
//! Une tâche tokio par serveur. Tant que la file a un travail, elle demande
//! au fil d'écriture une transaction de lots (un lot par exécution en
//! attente, dans les bornes d'un lot), attend sa validation, et recommence.
//! Règles :
//! - un lot se valide sans `fsync` (voir `writer`) ; quand la file se vide,
//!   une validation durable fixe ce qui a été fait ;
//! - un lot à la fois, jamais d'attente entre deux lots : le lot suivant
//!   n'entre dans la file du fil d'écriture qu'après la validation du
//!   précédent, donc derrière les écritures arrivées entre-temps ;
//! - à tour de rôle entre les comptes, puis entre les exécutions d'un
//!   compte, un lot chacune ;
//! - au démarrage, les travaux laissés par un arrêt reprennent à leur
//!   curseur ;
//! - le lot s'exécute avec le programme servi : un travail dont
//!   l'instruction n'y est plus à l'identique est clos sans être exécuté ;
//! - un échec est écrit sur la sortie d'erreur avec son code, sans valeur.

use crate::app::App;
use crate::writer::Write;
use lingot_exec::batches::{self, BatchJob};
use lingot_exec::jobs::State;
use lingot_store::value::{ColType, Value, write_text};
use lingot_syntax::diag::json_str;
use std::sync::Arc;
use std::time::Duration;

/// Arrête l'exécution quand `serve_on` se termine ou est abandonné. Un lot
/// déjà remis au fil d'écriture va à son terme.
pub(crate) struct Guard(tokio::task::AbortHandle);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(crate) fn start(app: Arc<App>) -> Guard {
    Guard(tokio::spawn(run(app)).abort_handle())
}

/// Attente la plus longue sans regarder la file : un filet, les inscriptions
/// réveillent la tâche.
const TICK: Duration = Duration::from_secs(60);
/// Pause après une erreur de la base, avant de réessayer.
const RETRY: Duration = Duration::from_secs(1);

async fn run(app: Arc<App>) {
    // Où en est le tour de rôle.
    let mut turn = batches::Turn::default();
    // Le programme dont on a déjà dit ce qu'il clôt.
    let mut announced: Option<Arc<lingot_check::ir::Program>> = None;
    // Des lots ont été validés depuis la dernière validation durable connue.
    let mut unsynced = false;
    loop {
        let program = app.live().program.clone();
        // Au démarrage et après chaque rechargement : les travaux en attente
        // que cette source clôt sans les exécuter.
        if !announced.as_ref().is_some_and(|p| Arc::ptr_eq(p, &program)) {
            if let Some(line) = stale_notice(&app.store, &program, "are") {
                eprintln!("lingot: batches: {line}");
            }
            announced = Some(program.clone());
        }
        match app.writer.send(program, Write::Batches { turn: turn.clone() }).await {
            Ok(w) => {
                let group = w.group.unwrap_or_default();
                turn = group.turn;
                for (id, done) in &group.done {
                    if let Some(code) = &done.error {
                        eprintln!("lingot: batches: {} (job {id}) failed: {code}", done.label);
                    }
                    journal(&app, done);
                }
                if !group.done.is_empty() {
                    unsynced = true;
                    continue;
                }
                // La file est vide : ce qui a été fait devient durable.
                if unsynced {
                    let program = app.live().program.clone();
                    match app.writer.send(program, Write::Sync).await {
                        Ok(_) => unsynced = false,
                        Err(_) => tokio::time::sleep(RETRY).await,
                    }
                    // Un travail a pu s'inscrire entre-temps.
                    continue;
                }
                tokio::select! {
                    _ = app.batches_wake.notified() => {}
                    _ = tokio::time::sleep(TICK) => {}
                }
            }
            // Rien n'est écrit : les travaux restent en attente et repartiront
            // (source rechargée pendant l'envoi, ou base en défaut).
            Err(e) => {
                let reloaded = matches!(&e, lingot_exec::ExecError::Store(s) if s.0 == crate::writer::RELOADED);
                if !reloaded {
                    eprintln!("lingot: batches: not run: {}", crate::app::exec_code(&e));
                    tokio::time::sleep(RETRY).await;
                }
            }
        }
    }
}

/// Écrit au journal la fin d'un travail par lots (action et instruction,
/// lignes écrites, code d'échec ; aucune valeur). Un lot qui ne finit pas
/// le travail n'écrit rien : le journal ne grossit pas d'une ligne par lot.
fn journal(app: &App, done: &batches::Progress) {
    use crate::monitor::journal::{Entry, EntryKind, Level};
    let finished = !matches!(done.state, None | Some(State::Pending));
    if !app.monitor.journal.active() || !(finished || done.error.is_some()) {
        return;
    }
    let (level, code) = match &done.error {
        Some(c) => (Level::Error, c.as_str()),
        None => (Level::Info, "done"),
    };
    let mut e = Entry::event(level, EntryKind::Job, &format!("batch {}", done.label), code, "");
    e.msg = format!("{} row(s) written by the last batch", done.rows);
    app.monitor.journal.send(e);
}

/// La ligne qui annonce les travaux en attente que `program` clôt sans les
/// exécuter ; `None` s'il n'y en a pas. `verb` : `are` quand le serveur les
/// clôt, `will be` dans un plan de migration.
pub(crate) fn stale_notice(
    store: &lingot_store::Store,
    program: &lingot_check::ir::Program,
    verb: &str,
) -> Option<String> {
    let n = store.read().and_then(|r| batches::stale(&r, program)).unwrap_or(0);
    (n > 0).then(|| {
        format!(
            "{n} pending batch job(s) {verb} closed (`failed: {}`): their statement, or a table or an index it uses, is not what it was when they were queued; the rows they already wrote stay",
            batches::NO_LONGER_DECLARED
        )
    })
}

fn timestamp(micros: i64) -> String {
    let mut s = String::new();
    write_text(&Value::Ts(micros), ColType::Timestamp, &[], &mut s);
    json_str(&s)
}

fn job_json(j: &BatchJob, out: &mut String) {
    out.push_str(&format!(
        "{{\"id\":{},\"run\":{},\"user\":{},\"action\":{},\"statement\":{},\"state\":\"{}\",\"rows\":{},\"batches\":{},\"error\":{},\"created_at\":{},\"finished_at\":{}}}",
        j.id,
        j.run,
        j.user.map_or("null".to_string(), |u| u.to_string()),
        json_str(&j.action),
        json_str(&j.label),
        j.state.name(),
        j.rows,
        j.batches,
        if j.error.is_empty() {
            "null".to_string()
        } else {
            json_str(&j.error)
        },
        timestamp(j.now),
        if j.state == State::Pending {
            "null".to_string()
        } else {
            timestamp(j.finished_at)
        }
    ));
}

/// Travaux listés au plus par `GET /_lingot/jobs`.
const LISTED: usize = 100;

/// Lit `?state=pending|done|failed&user=<id>|none`. `None` : un paramètre
/// inconnu, répété, ou une valeur qui ne se lit pas.
pub(crate) fn filter(query: &str) -> Option<batches::Filter> {
    let mut f = batches::Filter::default();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (name, value) = pair.split_once('=')?;
        // Un paramètre donné deux fois ne dit pas lequel compte : refusé,
        // plutôt que de clore les travaux d'un autre compte que celui lu.
        let twice = match name {
            "state" => f.state.is_some(),
            "user" => f.user.is_some(),
            _ => false,
        };
        if twice {
            return None;
        }
        match (name, value) {
            ("state", "pending") => f.state = Some(State::Pending),
            ("state", "done") => f.state = Some(State::Done),
            ("state", "failed") => f.state = Some(State::Failed),
            ("user", "none") => f.user = Some(None),
            ("user", id) => f.user = Some(Some(id.parse().ok().filter(|u| *u != 0)?)),
            _ => return None,
        }
    }
    Some(f)
}

/// La part des travaux par lots dans `GET /_lingot/jobs` : compteurs par
/// état, les comptes qui ont le plus de travaux en attente, et les cent
/// travaux les plus récents que `filter` retient. Aucune valeur gardée n'y
/// figure.
pub(crate) fn report(app: &App, filter: batches::Filter) -> Result<String, lingot_store::StoreError> {
    let r = app.store.read()?;
    let [pending, done, failed] = batches::counts(&r)?;
    let mut out = format!("{{\"pending\":{pending},\"done\":{done},\"failed\":{failed},\"jobs\":[");
    for (i, j) in batches::list(&r, filter, LISTED)?.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        job_json(j, &mut out);
    }
    out.push_str("],\"accounts\":[");
    for (i, (user, n)) in batches::pending_by_user(&r, LISTED)?.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!("{{\"user\":{user},\"pending\":{n}}}"));
    }
    out.push_str("]}");
    Ok(out)
}

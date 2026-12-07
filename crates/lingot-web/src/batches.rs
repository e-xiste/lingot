//! Exécution des écritures par lots (`in batches`).
//!
//! Une tâche tokio par serveur. Tant que la file a un travail, elle envoie un
//! lot au fil d'écriture, attend sa validation, et recommence. Règles :
//! - un lot se valide sans `fsync` (voir `writer`) ; quand la file se vide,
//!   une validation durable fixe ce qui a été fait ;
//! - un lot à la fois, jamais d'attente entre deux lots : le lot suivant
//!   n'entre dans la file du fil d'écriture qu'après la validation du
//!   précédent, donc derrière les écritures arrivées entre-temps ;
//! - à tour de rôle entre les exécutions d'action, un lot chacune ;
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
    // Dernière exécution servie : la suivante est prise après elle.
    let mut last_run = 0u64;
    // Des lots ont été validés depuis la dernière validation durable connue.
    let mut unsynced = false;
    loop {
        let next = app.store.read().and_then(|r| batches::next(&r, last_run));
        let (run, id) = match next {
            Ok(Some(found)) => found,
            Ok(None) => {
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
                continue;
            }
            Err(e) => {
                eprintln!("lingot: batches: cannot read the queue: {e}");
                tokio::time::sleep(RETRY).await;
                continue;
            }
        };
        last_run = run;
        let program = app.live().program.clone();
        match app.writer.send(program, Write::Batch { id }).await {
            Ok(w) => {
                unsynced = true;
                if let Some(done) = w.batch
                    && let Some(code) = done.error
                {
                    eprintln!("lingot: batches: {} (job {id}) failed: {code}", done.label);
                }
            }
            // Rien n'est écrit : le travail reste en attente et repartira
            // (source rechargée pendant l'envoi, ou base en défaut).
            Err(e) => {
                let reloaded = matches!(&e, lingot_exec::ExecError::Store(s) if s.0 == crate::writer::RELOADED);
                if !reloaded {
                    eprintln!("lingot: batches: job {id} not run: {}", crate::app::exec_code(&e));
                    tokio::time::sleep(RETRY).await;
                }
            }
        }
    }
}

fn timestamp(micros: i64) -> String {
    let mut s = String::new();
    write_text(&Value::Ts(micros), ColType::Timestamp, &[], &mut s);
    json_str(&s)
}

fn job_json(j: &BatchJob, out: &mut String) {
    out.push_str(&format!(
        "{{\"id\":{},\"run\":{},\"action\":{},\"statement\":{},\"state\":\"{}\",\"rows\":{},\"batches\":{},\"error\":{},\"created_at\":{},\"finished_at\":{}}}",
        j.id,
        j.run,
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

/// La part des travaux par lots dans `GET /_lingot/jobs` : compteurs par état
/// et les cent derniers travaux. Aucune valeur gardée n'y figure.
pub(crate) fn report(app: &App) -> Result<String, lingot_store::StoreError> {
    let r = app.store.read()?;
    let [pending, done, failed] = batches::counts(&r)?;
    let mut out = format!("{{\"pending\":{pending},\"done\":{done},\"failed\":{failed},\"jobs\":[");
    for (i, j) in batches::recent(&r, 100)?.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        job_json(j, &mut out);
    }
    out.push_str("]}");
    Ok(out)
}

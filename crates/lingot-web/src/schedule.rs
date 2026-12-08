//! Travaux planifiés (`schedule <action> every interval '...'`).
//!
//! Une seule tâche tokio par serveur tient la table des échéances. Chaque
//! exécution passe par le fil d'écriture, comme une requête : un seul
//! écrivain. Règles :
//! - première exécution un intervalle après le démarrage ;
//! - une exécution encore en cours à l'échéance suivante : on saute, on
//!   n'empile pas ;
//! - horloge figée : aucune exécution automatique (le fil d'écriture le
//!   revérifie, pour s'ordonner avec `clock_set`) ;
//! - un échec est écrit sur la sortie d'erreur avec son code, et n'arrête rien ;
//! - un rechargement (`dev`) remplace la table par celle du nouveau programme ;
//! - la tâche et ses exécutions en attente s'arrêtent avec `serve_on`.

use crate::app::App;
use crate::writer::Write;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::task::JoinSet;
use tokio::time::Instant;

/// Arrête le planificateur quand `serve_on` se termine ou est abandonné.
pub(crate) struct Guard(tokio::task::AbortHandle);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct Job {
    name: String,
    action: usize,
    every: Duration,
    due: Instant,
    /// Une exécution est en cours. Partagé par nom d'un programme au suivant :
    /// un rechargement ne lance pas un second exemplaire.
    busy: Arc<AtomicBool>,
}

pub(crate) fn start(app: Arc<App>) -> Guard {
    Guard(tokio::spawn(run(app)).abort_handle())
}

/// La table des travaux du programme servi, tous dus dans un intervalle.
fn table(app: &App, busy: &mut HashMap<String, Arc<AtomicBool>>) -> (Arc<crate::app::Live>, Vec<Job>) {
    let live = app.live();
    let now = Instant::now();
    let jobs: Vec<Job> = live
        .program
        .schedules
        .iter()
        .map(|s| {
            let name = live.program.actions[s.action].name.clone();
            let every = Duration::from_micros(s.every_micros.max(1) as u64);
            Job {
                busy: busy.entry(name.clone()).or_default().clone(),
                name,
                action: s.action,
                every,
                due: now + every,
            }
        })
        .collect();
    // Les travaux disparus de la source ne laissent rien derrière eux.
    busy.retain(|name, _| jobs.iter().any(|j| j.name == *name));
    (live, jobs)
}

async fn run(app: Arc<App>) {
    let mut busy = HashMap::new();
    // Abandonné avec cette tâche : les exécutions en attente le sont aussi.
    let mut running: JoinSet<()> = JoinSet::new();
    let (mut live, mut jobs) = table(&app, &mut busy);
    loop {
        let next = jobs.iter().map(|j| j.due).min();
        tokio::select! {
            _ = app.live_changed.notified() => {
                (live, jobs) = table(&app, &mut busy);
                continue;
            }
            Some(_) = running.join_next(), if !running.is_empty() => continue,
            _ = async {
                match next {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            } => {}
        }
        let now = Instant::now();
        for job in jobs.iter_mut().filter(|j| j.due <= now) {
            // Les échéances manquées ne se rattrapent pas.
            while job.due <= now {
                job.due += job.every;
            }
            if app.clock.fixed().is_some() || job.busy.swap(true, Ordering::AcqRel) {
                continue;
            }
            let (app, program) = (app.clone(), live.program.clone());
            let (name, action, flag) = (job.name.clone(), job.action, job.busy.clone());
            running.spawn(async move {
                let res = app.writer.send(program, Write::Scheduled { action }).await;
                flag.store(false, Ordering::Release);
                use crate::monitor::journal::{EntryKind, Level};
                let route = format!("schedule {name}");
                match res {
                    Ok(w) if w.skipped => {}
                    Ok(_) => {
                        app.schedule_runs.fetch_add(1, Ordering::Relaxed);
                        app.monitor
                            .journal
                            .event(Level::Info, EntryKind::Job, &route, "ran", "");
                    }
                    Err(e) => {
                        app.schedule_failures.fetch_add(1, Ordering::Relaxed);
                        let code = crate::app::exec_code(&e);
                        eprintln!("lingot: schedule `{name}` failed: {code}");
                        app.monitor
                            .journal
                            .event(Level::Error, EntryKind::Job, &route, code, "");
                    }
                }
            });
        }
    }
}

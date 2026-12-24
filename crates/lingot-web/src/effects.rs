//! Livraison des appels sortants (`effect`, `perform`).
//!
//! Une tâche tokio par serveur lit l'échéancier de la file et lance les
//! appels dus. Règles :
//! - réveil après chaque validation qui inscrit un travail ou change
//!   l'horloge, à la fin de chaque appel, et par minuterie ;
//! - au plus `[effects] concurrency` appels en cours, chacun borné par
//!   `[effects] timeout_seconds` ;
//! - les instants (inscription, reprise, purge) suivent l'horloge de la
//!   source : figée par l'opérateur, une reprise n'arrive que quand il
//!   l'avance ;
//! - la suite d'un appel (reprise, `then`, `else`) passe par le fil
//!   d'écriture, dans une seule transaction avec l'état du travail ;
//! - la sémantique est « au moins une fois » : un appel interrompu par
//!   l'arrêt du serveur repart au démarrage, avec le même `Idempotency-Key` ;
//! - un échec est écrit sur la sortie d'erreur, sans paramètre ni en-tête.

use crate::app::{App, Live};
use crate::client::Client;
use crate::writer::{JobWrite, Write};
use lingot_exec::effects::{Verdict, body_json, body_text, build, classify, retry_delay_every, wants_json};
use lingot_exec::jobs::{self, Job, State};
use lingot_store::value::{ColType, Value, write_text};
use lingot_syntax::diag::json_str;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinSet;
use tokio::time::Instant;

/// Arrête le livreur quand `serve_on` se termine ou est abandonné.
pub(crate) struct Guard(tokio::task::AbortHandle);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(crate) fn start(app: Arc<App>) -> Guard {
    Guard(tokio::spawn(run(app)).abort_handle())
}

/// Attente la plus longue entre deux lectures de l'échéancier.
const TICK: Duration = Duration::from_secs(60);
/// Intervalle entre deux purges des travaux terminés (et balayages des
/// sessions expirées).
const PURGE_EVERY: Duration = Duration::from_secs(600);

async fn run(app: Arc<App>) {
    let client = Arc::new(Client::new());
    // Abandonné avec cette tâche : les appels en cours le sont aussi, et
    // leurs travaux restent en attente.
    let mut running: JoinSet<u64> = JoinSet::new();
    let mut in_flight: HashMap<u64, String> = HashMap::new();
    let mut purge_at = Instant::now();
    loop {
        let live = app.live();
        if Instant::now() >= purge_at {
            purge_at = Instant::now() + PURGE_EVERY;
            if let Err(e) = app.writer.send(live.program.clone(), Write::Job(JobWrite::Purge)).await {
                eprintln!("lingot: effects: purge failed: {}", crate::app::exec_code(&e));
            }
        }
        let limit = live.program.config.effects_concurrency;
        let now = app.clock.now();
        let mut later = None;
        if in_flight.len() < limit {
            // Un effet ne prend pas plus de la moitié des places dès que la
            // source en déclare plusieurs : un service en panne, ou une file
            // remplie, ne retarde pas les autres effets.
            let cap_each = match live.program.effects.len() {
                0 | 1 => limit,
                _ => limit.div_ceil(2),
            };
            let due = app.store.read().and_then(|r| {
                jobs::due_fair(
                    &r,
                    now,
                    limit - in_flight.len(),
                    usize::from(cap_each < limit),
                    cap_each,
                    &|effect| in_flight.values().filter(|e| e.as_str() == effect).count(),
                    &|id| in_flight.contains_key(&id),
                )
            });
            match due {
                Ok((ids, next)) => {
                    later = next;
                    for (id, at, effect) in ids {
                        in_flight.insert(id, effect.clone());
                        running.spawn(deliver(app.clone(), live.clone(), client.clone(), id, at, effect));
                    }
                }
                Err(e) => eprintln!("lingot: effects: cannot read the queue: {e}"),
            }
        }
        // Horloge figée : le temps n'avance que par `clock_set`, qui réveille.
        let wait = match later {
            Some(at) if app.clock.fixed().is_none() => Duration::from_micros((at - now).max(0) as u64).min(TICK),
            _ => TICK,
        };
        tokio::select! {
            _ = app.effects_wake.notified() => {}
            Some(done) = running.join_next(), if !running.is_empty() => {
                match done {
                    Ok(id) => {
                        in_flight.remove(&id);
                    }
                    // Tâche interrompue : son travail reste dû.
                    Err(_) if running.is_empty() => in_flight.clear(),
                    Err(_) => {}
                }
            }
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

fn log(effect: &str, id: u64, what: &str) {
    eprintln!("lingot: effect `{effect}` job {id}: {what}");
}

/// Une tentative du travail `id`, et son écriture. Rend `id`.
async fn deliver(app: Arc<App>, live: Arc<Live>, client: Arc<Client>, id: u64, at: i64, queued_as: String) -> u64 {
    let program = live.program.clone();
    let write = |w: JobWrite| app.writer.send(program.clone(), Write::Job(w));
    let job = match app.store.read().and_then(|r| jobs::load(&r, id)) {
        Ok(Some(job)) if job.state == State::Pending => job,
        Ok(_) => {
            let _ = write(JobWrite::Forget {
                id,
                at,
                effect: queued_as,
            })
            .await;
            return id;
        }
        Err(e) => {
            eprintln!("lingot: effects: cannot read job {id}: {e}");
            tokio::time::sleep(Duration::from_secs(1)).await;
            return id;
        }
    };
    let attempts = job.attempts + 1;
    let settle =
        |effect: Option<usize>, values: Vec<Value>, status: u16, body: String, json: Option<String>, ok: bool| {
            JobWrite::Settle {
                id,
                effect,
                values,
                attempts,
                status,
                body,
                json,
                ok,
            }
        };
    // Effet retiré de la source, ou déclaré autrement : rien n'est envoyé, et
    // aucune action ne reçoit des paramètres qu'elle ne saurait pas lire.
    let Some(ei) = program.effects.iter().position(|e| e.name == job.effect) else {
        log(&job.effect, id, "failed: the effect is no longer declared");
        let done = settle(None, Vec::new(), 0, String::new(), None, false);
        note(&app, &job.effect, &done);
        let _ = write(done).await;
        return id;
    };
    let effect = &program.effects[ei];
    let Some(values) = job.values(&effect.params, &live.enums) else {
        log(&job.effect, id, "failed: its parameters no longer match the effect");
        let done = settle(None, Vec::new(), 0, String::new(), None, false);
        note(&app, &job.effect, &done);
        let _ = write(done).await;
        return id;
    };
    let timeout = Duration::from_secs(program.config.effects_timeout_seconds);
    let (status, body, json, retry_after) = match build(effect, &values, &live.enums, &|name| live.secret(name)) {
        // Requête impossible à écrire : aucune tentative n'y changera rien.
        Err(why) => {
            log(&job.effect, id, &format!("failed: {why}"));
            let done = settle(Some(ei), values, 0, String::new(), None, false);
            note(&app, &job.effect, &done);
            let _ = write(done).await;
            return id;
        }
        Ok(out) => match client.call(&out, id, timeout).await {
            // `response.json` : le corps entier analysé, seulement si `then` ou
            // `else` le reçoit.
            Ok(answer) => (
                answer.status,
                body_text(&answer.body),
                wants_json(effect).then(|| body_json(&answer.body)).flatten(),
                answer.retry_after,
            ),
            Err(why) => {
                log(&job.effect, id, &format!("attempt {attempts}: no answer ({why})"));
                (0, String::new(), None, None)
            }
        },
    };
    app.monitor
        .effect_attempts
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let verdict = classify(status);
    let next = match verdict {
        Verdict::Success => settle(Some(ei), values, status, body, json, true),
        Verdict::Retry if attempts < effect.retry => {
            if status != 0 {
                log(
                    &job.effect,
                    id,
                    &format!("attempt {attempts}: status {status}, will retry"),
                );
            }
            JobWrite::Retry {
                id,
                attempts,
                status,
                delay_micros: (retry_delay_every(attempts, retry_after, effect.retry_every) * 1_000_000) as i64,
            }
        }
        _ => {
            log(
                &job.effect,
                id,
                &format!("failed after {attempts} attempt(s), last status {status}"),
            );
            settle(Some(ei), values, status, body, json, false)
        }
    };
    note(&app, &job.effect, &next);
    match write(next).await {
        Ok(w) => {
            if let Some(why) = w.job_error {
                log(&job.effect, id, &format!("failed: {why}"));
            }
        }
        // Rien n'est écrit : le travail reste dû et repartira.
        Err(e) => log(&job.effect, id, &format!("not recorded: {}", crate::app::exec_code(&e))),
    }
    id
}

/// Compte l'issue d'une tentative et l'écrit au journal (nom de l'effet,
/// statut ; ni paramètre, ni en-tête, ni corps).
fn note(app: &App, effect: &str, next: &JobWrite) {
    use crate::monitor::journal::{Entry, EntryKind, Level};
    use std::sync::atomic::Ordering;
    let m = &app.monitor;
    let (level, code, status) = match next {
        JobWrite::Retry { status, .. } => {
            m.effect_retries.fetch_add(1, Ordering::Relaxed);
            (Level::Warn, "retry", *status)
        }
        JobWrite::Settle { ok: true, status, .. } => (Level::Info, "delivered", *status),
        JobWrite::Settle { status, .. } => {
            m.effect_failures.fetch_add(1, Ordering::Relaxed);
            (Level::Error, "failed", *status)
        }
        _ => return,
    };
    if m.journal.active() {
        let mut e = Entry::event(level, EntryKind::Job, &format!("effect {effect}"), code, "");
        e.status = status;
        m.journal.send(e);
    }
}

fn timestamp(micros: i64) -> String {
    let mut s = String::new();
    write_text(&Value::Ts(micros), ColType::Timestamp, &[], &mut s);
    json_str(&s)
}

fn job_json(j: &Job, out: &mut String) {
    out.push_str(&format!(
        "{{\"id\":{},\"effect\":{},\"state\":\"{}\",\"attempts\":{},\"last_status\":{},\"created_at\":{},\"next_attempt_at\":{}}}",
        j.id,
        json_str(&j.effect),
        j.state.name(),
        j.attempts,
        j.last_status,
        timestamp(j.created_at),
        if j.state == State::Pending {
            timestamp(j.next_at)
        } else {
            "null".to_string()
        }
    ));
}

/// Corps de `GET /_lingot/jobs` : compteurs par état et les cent derniers
/// travaux. Ni paramètre, ni en-tête, ni corps de réponse n'y figurent.
pub(crate) fn report(app: &App) -> Result<String, lingot_store::StoreError> {
    let r = app.store.read()?;
    let [pending, done, failed] = jobs::counts(&r)?;
    let mut out = format!("{{\"pending\":{pending},\"done\":{done},\"failed\":{failed},\"jobs\":[");
    for (i, j) in jobs::recent(&r, 100)?.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        job_json(j, &mut out);
    }
    out.push_str("]}");
    Ok(out)
}

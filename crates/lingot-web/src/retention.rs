//! Rétention des historiques (`table t (...) with history keep <n> days`).
//!
//! Une tâche tokio par serveur retire les entrées plus vieilles que la
//! rétention de chaque historique. Règles :
//! - un passage au démarrage, puis toutes les `PURGE_EVERY` ;
//! - un passage envoie au fil d'écriture des tranches de
//!   `rows::PURGE_SLICE` entrées au plus, chacune seule dans sa transaction,
//!   l'une après l'autre : les écritures en attente passent entre deux
//!   tranches, et aucune n'attend plus qu'une tranche ;
//! - horloge figée : aucune purge (le fil d'écriture le vérifie, pour
//!   s'ordonner avec `clock_set`), comme `schedule` ;
//! - chaque tranche relit le programme servi : un rechargement (`dev`) qui
//!   retire ou change `keep` vaut dès la tranche suivante ;
//! - un échec est écrit sur la sortie d'erreur et n'arrête rien ; le passage
//!   suivant reprend.

use crate::app::App;
use crate::writer::Write;
use std::sync::Arc;
use std::time::Duration;

/// Intervalle entre deux passages.
pub const PURGE_EVERY: Duration = Duration::from_secs(600);

/// Arrête la purge quand `serve_on` se termine ou est abandonné.
pub(crate) struct Guard(tokio::task::AbortHandle);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(crate) fn start(app: Arc<App>) -> Guard {
    Guard(tokio::spawn(run(app)).abort_handle())
}

async fn run(app: Arc<App>) {
    loop {
        pass(&app).await;
        tokio::time::sleep(PURGE_EVERY).await;
    }
}

/// Un passage : chaque historique à rétention, tranche après tranche,
/// jusqu'à ce qu'il ne reste rien d'assez vieux. Rend le nombre d'entrées
/// retirées.
pub async fn pass(app: &App) -> usize {
    pass_by(app, lingot_store::rows::PURGE_SLICE).await
}

/// Comme `pass`, par tranches de `budget` entrées (mesures). Un budget nul
/// vaut 1 : une tranche vide n'avancerait jamais (rapport n° 38).
pub async fn pass_by(app: &App, budget: usize) -> usize {
    let budget = budget.max(1);
    let mut removed = 0;
    let names: Vec<String> = {
        let live = app.live();
        live.program
            .schema
            .tables
            .iter()
            .filter(|t| t.keep_days.is_some())
            .map(|t| t.name.clone())
            .collect()
    };
    for name in names {
        loop {
            // Relu à chaque tranche : la table est désignée par son nom dans
            // le programme servi à cet instant.
            let program = app.live().program.clone();
            let Some(table) = program.schema.table(&name) else {
                break;
            };
            match app.writer.send(program, Write::HistoryPurge { table, budget }).await {
                Ok(w) => match w.purged {
                    Some(p) => {
                        removed += p.removed;
                        if p.done {
                            break;
                        }
                    }
                    // Horloge figée, ou rétention retirée.
                    None => break,
                },
                Err(e) => {
                    eprintln!(
                        "lingot: history purge of `{name}` failed: {}",
                        crate::app::exec_code(&e)
                    );
                    break;
                }
            }
        }
    }
    removed
}

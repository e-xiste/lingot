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
//!
//! La même tâche range le magasin d'objets (10 décembre 2026) : toutes les
//! `COLLECT_EVERY`, hors des fils du serveur, le ramasse-miettes retire les
//! objets qu'aucune ligne ne référence depuis plus de `GC_GRACE`
//! (`objects::collect`, sûr face aux envois en cours).

use crate::app::App;
use crate::writer::Write;
use std::sync::Arc;
use std::time::Duration;

/// Intervalle entre deux passages.
pub const PURGE_EVERY: Duration = Duration::from_secs(600);

/// Intervalle entre deux passages du ramasse-miettes du magasin d'objets ;
/// le premier vient après cet intervalle aussi (un démarrage n'en déclenche
/// pas, ni une passation).
pub const COLLECT_EVERY: Duration = Duration::from_secs(3600);

/// Arrête la purge quand `serve_on` se termine ou est abandonné.
pub(crate) struct Guard(
    tokio::task::AbortHandle,
    tokio::task::AbortHandle,
    tokio::task::AbortHandle,
);

/// Intervalle entre deux retraits des objets d'attente dont l'adresse
/// d'envoi vient d'expirer (rapport n° 61, G1) : une lecture de la table en
/// mémoire, un appel au seau seulement s'il y a quelque chose à retirer.
pub const REAP_EVERY: Duration = Duration::from_secs(5);

/// Intervalle entre deux balayages du préfixe d'attente du seau : retire
/// tout objet que la table ne suit plus (envoi lent fini après la fin de
/// son adresse, reste d'un redémarrage). Une requête de liste par passage.
pub const SWEEP_EVERY: Duration = Duration::from_secs(300);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.abort();
        self.1.abort();
        self.2.abort();
    }
}

pub(crate) fn start(app: Arc<App>) -> Guard {
    // Rapport n° 60, G1 : un objet qui perd sa dernière référence est
    // retiré dès la validation. Le fil d'écriture ne fait que le signaler ;
    // le retrait se fait ici, sur un fil bloquant du serveur. Posé au
    // démarrage du service (l'application peut être construite avant que
    // le serveur ne tourne), puis un premier passage pour ce qui attendait.
    let rt = tokio::runtime::Handle::current();
    let weak = Arc::downgrade(&app.store);
    let reap = move || {
        let Some(store) = weak.upgrade() else { return };
        rt.spawn_blocking(move || {
            let objects = store.objects();
            if let Err(e) = lingot_store::objects::reap(&store, &*objects) {
                eprintln!("lingot: cannot remove an unreferenced object: {e}");
            }
        });
    };
    reap();
    app.store.inflight().on_orphans(Box::new(reap));
    Guard(
        tokio::spawn(run(app.clone())).abort_handle(),
        tokio::spawn(collect_loop(app.clone())).abort_handle(),
        tokio::spawn(pending_loop(app)).abort_handle(),
    )
}

/// Rapport n° 61, G1. Sans seau à adresses signées, la tâche s'arrête.
async fn pending_loop(app: Arc<App>) {
    if app.store.objects().direct().is_none() {
        return;
    }
    let mut last_sweep = tokio::time::Instant::now();
    loop {
        tokio::time::sleep(REAP_EVERY).await;
        reap_pending(&app).await;
        if last_sweep.elapsed() >= SWEEP_EVERY {
            last_sweep = tokio::time::Instant::now();
            sweep_pending(&app).await;
        }
    }
}

/// Retire de nouveau les objets d'attente des envois clos dont l'adresse a
/// expiré ; rend leur nombre.
pub async fn reap_pending(app: &App) -> usize {
    let ids = app.pending.reap();
    let n = ids.len();
    if n > 0 {
        let store = app.store.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let objects = store.objects();
            if let Some(direct) = objects.direct() {
                for id in ids {
                    let _ = direct.drop_pending(&id);
                }
            }
        })
        .await;
    }
    n
}

/// Balaye le préfixe d'attente : tout objet que la table ne suit pas est
/// retiré. `None` : pas de seau, ou il n'a pas répondu.
pub async fn sweep_pending(app: &Arc<App>) -> Option<u64> {
    let app = app.clone();
    let done = tokio::task::spawn_blocking(move || {
        let objects = app.store.objects();
        objects.direct().map(|d| d.sweep_pending(&|id| app.pending.holds(id)))
    })
    .await;
    match done {
        Ok(Some(Ok(n))) => Some(n),
        Ok(Some(Err(e))) => {
            eprintln!("lingot: cannot sweep the pending uploads of the bucket: {e}");
            None
        }
        _ => None,
    }
}

async fn collect_loop(app: Arc<App>) {
    loop {
        tokio::time::sleep(COLLECT_EVERY).await;
        collect(&app).await;
    }
}

/// Un passage du ramasse-miettes du magasin d'objets.
pub async fn collect(app: &App) -> Option<lingot_store::objects::Collected> {
    let store = app.store.clone();
    let done = tokio::task::spawn_blocking(move || {
        let objects = store.objects();
        let inflight = store.inflight();
        // Retraits remis (objet tenu par un envoi, sauvegarde en cours).
        if let Err(e) = lingot_store::objects::reap(&store, &*objects) {
            eprintln!("lingot: cannot remove an unreferenced object: {e}");
        }
        lingot_store::objects::collect(
            &store,
            &*objects,
            &inflight,
            lingot_store::objects::GC_GRACE,
            std::time::SystemTime::now(),
        )
    })
    .await;
    match done {
        Ok(Ok(c)) => Some(c),
        Ok(Err(e)) => {
            eprintln!("lingot: object store collection failed: {e}");
            None
        }
        Err(_) => None,
    }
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

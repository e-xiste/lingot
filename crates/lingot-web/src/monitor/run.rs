//! L'échantillonneur : une tâche tokio par serveur, réveillée toutes les
//! 10 s (alignées sur l'horloge). Elle relève les compteurs, la mémoire et
//! le CPU du processus, la taille de la base, les sessions et les files ;
//! ferme les cases des séries ; juge les alertes à chaque minute ; écrit le
//! fichier des séries toutes les cinq minutes. Rien de cela ne passe par le
//! fil d'écriture ni par une transaction des requêtes : deux lectures
//! immédiates (compteurs des files, taille d'un arbre) et des fichiers de
//! `/proc`.

use super::series::{self, Now, Snap};
use super::{alerts, persist, sys};
use crate::app::App;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

/// Pas de l'échantillonneur, en secondes.
pub const TICK_SECS: u64 = 10;
/// Écriture du fichier des séries, en secondes.
pub const SAVE_EVERY_SECS: u64 = 300;
/// Repos après lequel le cache de lecture du stockage est rendu (issue #31) :
/// aucune requête pendant ce temps.
pub const RELEASE_AFTER_SECS: u64 = 300;
/// En deçà, le cache est gardé : le rendre ne vaut pas la relecture.
const RELEASE_FLOOR: usize = 32 << 20;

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
    tick(&app);
    let mut saved = now_secs();
    let mut quiet = Quiet::default();
    loop {
        let now = lingot_store::value::now_micros();
        let step = TICK_SECS as i64 * 1_000_000;
        let wait = step - now.rem_euclid(step);
        tokio::time::sleep(Duration::from_micros(wait as u64 + 1_000)).await;
        tick(&app);
        if quiet.due(activity(&app), now_secs()) {
            let app = app.clone();
            let _ = tokio::task::spawn_blocking(move || release(&app)).await;
        }
        if now_secs() >= saved + SAVE_EVERY_SECS {
            saved = now_secs();
            let app = app.clone();
            let _ = tokio::task::spawn_blocking(move || save(&app)).await;
        }
    }
}

/// Suivi du repos : le dernier compte d'activité vu, depuis quand il n'a
/// pas bougé, et si le cache a déjà été rendu pendant ce repos.
#[derive(Default)]
struct Quiet {
    seen: u64,
    since: u64,
    released: bool,
}

impl Quiet {
    /// Vrai une seule fois par repos, quand il atteint `RELEASE_AFTER_SECS`.
    fn due(&mut self, activity: u64, now: u64) -> bool {
        if activity != self.seen || self.since == 0 {
            *self = Quiet {
                seen: activity,
                since: now,
                released: false,
            };
            return false;
        }
        if self.released || now < self.since + RELEASE_AFTER_SECS {
            return false;
        }
        self.released = true;
        true
    }
}

/// Requêtes servies depuis le démarrage. Les validations n'y entrent pas :
/// l'entretien du serveur en fait d'elles-mêmes, à peu près chaque minute,
/// et un travail de fond qui a besoin du cache le remplit de nouveau.
/// Les routes du serveur (santé, supervision, travaux) et les requêtes sans
/// route n'y entrent pas non plus : un tableau de bord qui interroge
/// `/_lingot/monitor`, ou un robot qui cherche des pages absentes, ne lit
/// rien dans le stockage et ne doit pas retenir le cache pour toujours.
fn activity(app: &App) -> u64 {
    let live = app.live();
    live.routes
        .list
        .iter()
        .filter(|r| super::alerts::judged(r.kind, &r.name))
        .map(|r| r.snap().requests())
        .sum()
}

/// Rend le cache de lecture du stockage s'il dépasse `RELEASE_FLOOR`.
fn release(app: &App) {
    if app.store.cache_bytes() < RELEASE_FLOOR {
        return;
    }
    let (before, after) = app.store.release_cache();
    eprintln!(
        "lingot: no request for {} min; the storage cache gave back {} MiB",
        RELEASE_AFTER_SECS / 60,
        before.saturating_sub(after) >> 20
    );
    app.monitor.journal.event(
        super::journal::Level::Info,
        super::journal::EntryKind::Server,
        "server",
        "storage_cache_released",
        &format!(
            "no request for {} min: the storage cache gave back {} MiB ({} MiB kept)",
            RELEASE_AFTER_SECS / 60,
            before.saturating_sub(after) >> 20,
            after >> 20
        ),
    );
}

fn now_secs() -> u64 {
    (lingot_store::value::now_micros() / 1_000_000) as u64
}

/// Relève les valeurs instantanées.
fn gauges(app: &App) -> Now {
    let m = &app.monitor;
    let g = &m.gauges;
    let (rss, _, threads) = sys::process();
    g.rss_bytes.store(rss, Ordering::Relaxed);
    g.threads.store(threads, Ordering::Relaxed);
    let data = m.data_path.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if let Some(len) = data.and_then(|p| p.metadata().ok()).map(|md| md.len()) {
        g.db_bytes.store(len, Ordering::Relaxed);
    }
    if let Ok(r) = app.store.read() {
        if let Ok(n) = r.len(lingot_store::schema::TREE_AUTH_SESSIONS) {
            g.sessions.store(n, Ordering::Relaxed);
        }
        if let Ok([p, d, f]) = lingot_exec::jobs::counts(&r) {
            g.effects_pending.store(p, Ordering::Relaxed);
            g.effects_done.store(d, Ordering::Relaxed);
            g.effects_failed.store(f, Ordering::Relaxed);
        }
        if let Ok([p, d, f]) = lingot_exec::batches::counts(&r) {
            g.batches_pending.store(p, Ordering::Relaxed);
            g.batches_done.store(d, Ordering::Relaxed);
            g.batches_failed.store(f, Ordering::Relaxed);
        }
    }
    let file = m.file.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if let Some(len) = file.and_then(|p| p.metadata().ok()).map(|md| md.len()) {
        g.monitor_file_bytes.store(len, Ordering::Relaxed);
    }
    Now {
        live_streams: app.live_streams.load(Ordering::Relaxed) as u64,
        sessions: g.sessions.load(Ordering::Relaxed),
        db_bytes: g.db_bytes.load(Ordering::Relaxed),
        rss_bytes: rss,
        effects_pending: g.effects_pending.load(Ordering::Relaxed),
        batches_pending: g.batches_pending.load(Ordering::Relaxed),
        batches_failed: g.batches_failed.load(Ordering::Relaxed),
    }
}

/// Une copie des compteurs cumulés.
pub fn snap(app: &App, routes: &super::Routes) -> Snap {
    let m = &app.monitor;
    let w = &m.writes;
    let (_, cpu_us, _) = sys::process();
    let rest = [
        w.commits.load(Ordering::Relaxed),
        w.writes.load(Ordering::Relaxed),
        w.commit_us.load(Ordering::Relaxed),
        m.effect_failures.load(Ordering::Relaxed),
        m.effect_retries.load(Ordering::Relaxed),
        cpu_us,
    ];
    Snap::from_routes(
        routes.list.iter().map(|r| r.snap()).collect(),
        rest,
        w.commit_hist.counts(),
        lingot_store::value::now_micros(),
    )
}

/// Un relevé : valeurs instantanées, cases closes, alertes.
pub fn tick(app: &Arc<App>) {
    app.monitor.rebase();
    let live = app.live();
    let routes = &live.routes;
    let now = gauges(app);
    let s = snap(app, routes);
    // Le CPU de la dernière période, pour l'affichage instantané.
    let secs = (s.at / 1_000_000) as u64;
    let mut series = app.monitor.series.lock().unwrap_or_else(|p| p.into_inner());
    let minute_before = series.cur[1];
    series.tick(routes, Arc::as_ptr(routes) as usize, s, now, secs);
    let last = series.last_closed(0, secs);
    if let Some(p) = series.global[0].get(last) {
        app.monitor.gauges.cpu_permille.store(p[series::CPU], Ordering::Relaxed);
    }
    let minute_closed = minute_before != 0 && series.cur[1] != minute_before;
    if minute_closed && let Some(cfg) = &live.program.config.monitor_alerts {
        let jobs = now.effects_pending + now.batches_pending;
        let mut state = app.monitor.alerts.lock().unwrap_or_else(|p| p.into_inner());
        let changes = alerts::evaluate(cfg, &series, minute_before, jobs, &mut state);
        drop(state);
        drop(series);
        for c in changes {
            alerts::notify(app, cfg, c);
        }
    }
}

/// Écrit le fichier des séries, s'il y en a un.
pub fn save(app: &App) {
    let Some(path) = app.monitor.file.lock().unwrap_or_else(|p| p.into_inner()).clone() else {
        return;
    };
    let bytes = {
        let series = app.monitor.series.lock().unwrap_or_else(|p| p.into_inner());
        persist::encode(&series, &app.monitor.errors(), &app.monitor.slow(), now_secs())
    };
    if let Err(e) = persist::write(&path, &bytes) {
        eprintln!("lingot: cannot write the monitor file `{}`: {e}", path.display());
    }
}

/// Lit le fichier des séries au démarrage. Absent : la supervision part
/// vide. Abîmé : ignoré, la supervision repart vide (il sera réécrit).
/// Illisible pour une autre raison (droits, disque) : il n'est **pas**
/// réécrit (rapport n° 42 : 30 jours de séries y sont peut-être) ; rien de
/// cette marche n'est persisté, et la console comme le journal le disent.
pub fn load(app: &App, path: std::path::PathBuf) {
    match std::fs::read(&path) {
        Ok(bytes) => match persist::decode(&bytes) {
            Some(saved) => {
                *app.monitor.series.lock().unwrap_or_else(|p| p.into_inner()) = saved.series;
                app.monitor.restore(saved.errors, saved.slow);
            }
            None => eprintln!(
                "lingot: the monitor file `{}` is unreadable; starting with empty series",
                path.display()
            ),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            *app.monitor.series.lock().unwrap_or_else(|p| p.into_inner()) = series::Series::empty();
        }
        Err(e) => {
            eprintln!(
                "lingot: warning: cannot read the monitor file `{}` ({e}); it is left as is and this run's series will not be saved\n  fix: give the file back to the account that runs the server (`chown`, `chmod 600`), then restart",
                path.display()
            );
            app.monitor.journal.event(
                super::journal::Level::Warn,
                super::journal::EntryKind::Server,
                "server",
                "monitor_file_unreadable",
                "the monitor file cannot be read; it is kept and this run's series are not saved",
            );
            *app.monitor.series.lock().unwrap_or_else(|p| p.into_inner()) = series::Series::empty();
            *app.monitor.file.lock().unwrap_or_else(|p| p.into_inner()) = None;
            return;
        }
    }
    *app.monitor.file.lock().unwrap_or_else(|p| p.into_inner()) = Some(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_is_released_once_per_rest_and_only_after_it() {
        let mut q = Quiet::default();
        let t0 = 1_000;
        assert!(!q.due(5, t0), "the first look only notes the activity");
        assert!(!q.due(5, t0 + RELEASE_AFTER_SECS - 1));
        assert!(q.due(5, t0 + RELEASE_AFTER_SECS));
        assert!(!q.due(5, t0 + 10 * RELEASE_AFTER_SECS), "once per rest");
        // Une requête ouvre un nouveau repos.
        let t1 = t0 + 11 * RELEASE_AFTER_SECS;
        assert!(!q.due(6, t1));
        assert!(!q.due(6, t1 + RELEASE_AFTER_SECS / 2));
        assert!(!q.due(7, t1 + RELEASE_AFTER_SECS), "activity restarts the count");
        assert!(q.due(7, t1 + 2 * RELEASE_AFTER_SECS));
    }

    #[test]
    fn supervision_and_unknown_paths_do_not_hold_the_cache() {
        use crate::monitor::Kind;
        use crate::monitor::alerts::judged;
        assert!(!judged(Kind::Lingot, "/_lingot/monitor"));
        assert!(!judged(Kind::Lingot, "GET /_lingot/health"));
        assert!(!judged(Kind::Unmatched, "(no route)"));
        assert!(judged(Kind::Lingot, "GET /_lingot/oidc/idp/callback"));
        assert!(judged(Kind::Page, "GET /lists/{list_id}"));
    }
}

//! Écriture d'avance des pages de la base (31 décembre 2026, #42).
//!
//! Une écriture confirmée est dans le journal ; ses pages, elles, attendent
//! en mémoire le prochain point de reprise, qui les écrivait toutes d'un coup
//! pendant que les écritures suivantes attendaient. Ce fil les écrit au fil
//! de l'eau : le point de reprise n'a plus que les dernières à écrire.

use crate::app::App;
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;

/// Intervalle entre deux passages.
const TICK: Duration = Duration::from_millis(100);

/// Octets gardés en mémoire : les pages les plus récentes, dont celles que
/// chaque écriture remplace (racines, branches). Les écrire d'avance les
/// écrirait plusieurs fois.
const KEEP: usize = 8 << 20;

/// Octets écrits au-delà desquels le fil attend le disque. Sans cette
/// attente, le système les garde et le point de reprise les paierait encore.
/// Trop petit, le disque ne fait plus que cela (mesuré : 2 Mio et 50 ms
/// doublent les octets écrits).
const SYNC: usize = 4 << 20;

/// Arrête le fil quand il est lâché.
pub(crate) struct Guard {
    stop: Option<Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Guard {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

pub(crate) fn start(app: Arc<App>) -> Guard {
    let (stop, stopped) = channel::<()>();
    let thread = std::thread::Builder::new()
        .name("lingot-writeback".into())
        .spawn(move || {
            let mut unsynced = 0;
            while let Err(RecvTimeoutError::Timeout) = stopped.recv_timeout(TICK) {
                // En échec, les pages restent en mémoire : le point de reprise
                // les écrira, et dira l'erreur si elle dure.
                unsynced += app.store.write_back(KEEP).unwrap_or(0);
                if unsynced > SYNC {
                    if let Err(e) = app.store.sync_written() {
                        // L'état du fichier n'est plus connu : redb se ferme,
                        // comme après l'échec d'un point de reprise.
                        eprintln!("lingot: the data file failed to sync: {}", e.0);
                        return;
                    }
                    unsynced = 0;
                }
            }
        })
        .ok();
    Guard {
        stop: Some(stop),
        thread,
    }
}

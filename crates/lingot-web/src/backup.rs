//! Sauvegarde à chaud demandée par l'opérateur : `POST /_lingot/backup`.
//!
//! Le serveur tient le fichier de données (redb n'admet qu'un processus) :
//! c'est donc lui qui copie un instantané, hors du fil d'écriture et sans le
//! bloquer. Le fichier est écrit dans le dossier `[data] backup_dir` de la
//! configuration, sous un nom que le serveur choisit ; la requête ne donne
//! aucun chemin. Une sauvegarde à la fois par dossier : une seconde demande
//! pendant la première reçoit 409.

use crate::app::App;
use hyper::StatusCode;
use lingot_store::Store;
use lingot_syntax::diag::json_str;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Dossiers où une sauvegarde est en cours.
static BUSY: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Place d'une sauvegarde dans un dossier ; rendue à la fin.
struct Busy(PathBuf);

impl Busy {
    fn take(dir: &Path) -> Option<Busy> {
        let mut busy = BUSY.lock().unwrap_or_else(|p| p.into_inner());
        if busy.iter().any(|d| d == dir) {
            return None;
        }
        busy.push(dir.to_path_buf());
        Some(Busy(dir.to_path_buf()))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        let mut busy = BUSY.lock().unwrap_or_else(|p| p.into_inner());
        busy.retain(|d| d != &self.0);
    }
}

pub(crate) type Failure = (StatusCode, &'static str);

/// Fait la sauvegarde et rend le corps JSON de la réponse.
pub(crate) async fn take(app: &Arc<App>, dir: &str, name: &str) -> Result<String, Failure> {
    let store = app.store.clone();
    let (dir, name) = (PathBuf::from(dir), name.to_string());
    tokio::task::spawn_blocking(move || run(&store, &dir, &name))
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "internal"))?
}

fn run(store: &Store, dir: &Path, name: &str) -> Result<String, Failure> {
    let _busy = Busy::take(dir).ok_or((StatusCode::CONFLICT, "backup_in_progress"))?;
    let failed = |e: &dyn std::fmt::Display| {
        eprintln!("lingot: backup failed: {e}");
        (StatusCode::INTERNAL_SERVER_ERROR, "backup_failed")
    };
    std::fs::create_dir_all(dir).map_err(|e| failed(&e))?;
    let started = Instant::now();
    let stamp = lingot_store::backup::stamp(lingot_store::value::now_micros());
    // Un nom libre ; seul ce serveur écrit dans ce dossier pendant qu'il
    // tient sa place.
    let mut dest = dir.join(format!("{name}-{stamp}.redb"));
    let mut n = 1;
    while dest.exists() {
        n += 1;
        dest = dir.join(format!("{name}-{stamp}-{n}.redb"));
    }
    let s = store.backup(&dest).map_err(|e| failed(&e))?;
    let seconds = started.elapsed().as_secs_f64();
    let path = std::fs::canonicalize(&dest).unwrap_or(dest.clone());
    let file = dest
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tables: Vec<String> = s.table_rows().map(|(t, n)| format!("{}:{n}", json_str(t))).collect();
    eprintln!("lingot: backup written to {} in {seconds:.2} s", path.display());
    Ok(format!(
        "{{\"file\":{},\"path\":{},\"bytes\":{},\"format\":{},\"seconds\":{seconds:.3},\"tables\":{{{}}}}}",
        json_str(&file),
        json_str(&path.to_string_lossy()),
        s.bytes,
        s.format,
        tables.join(",")
    ))
}

//! Verrou de service d'une base (rapport n° 55, G1, 10 décembre 2026).
//!
//! redb n'admet qu'un ouvreur, mais il le juge à l'instant de l'ouverture :
//! pendant une mise à jour sans coupure, l'ancien processus ferme la base et
//! le nouveau l'ouvre quelques millisecondes plus tard. Une commande qui
//! l'ouvrait dans cet intervalle (`lingot backup` planifié, `export`,
//! `import`, un second `serve`) faisait échouer les deux processus.
//!
//! Le serveur tient donc, toute sa vie, un verrou consultatif exclusif
//! (`flock`, par `File::try_lock`) sur `<dossier>/.<fichier>.lock`, à côté
//! de la base. À la passation, l'ancien passe le descripteur du verrou au
//! nouveau avec ses ports (`SCM_RIGHTS`) : les deux tiennent la même
//! description de fichier, donc le même verrou, et il n'est jamais lâché
//! entre eux. Le noyau le rend à la mort du dernier détenteur : jamais de
//! verrou orphelin. Les commandes qui ouvrent la base le prennent d'abord ;
//! tenu, elles passent par la socket du serveur (`backup`, `export`) ou
//! refusent (`data_file_in_use`).

use crate::backup::{BackupError, IN_USE};
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};

/// Le fichier de verrou d'une base : `<dossier>/.<fichier>.lock`.
pub fn lock_path(data: &Path) -> PathBuf {
    let name = data
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    data.with_file_name(format!(".{name}.lock"))
}

/// Le verrou tenu ; lâché à sa destruction (ou à la mort du processus).
/// `None` : la base n'a pas encore de dossier, aucun serveur ne la sert.
#[derive(Debug)]
pub struct ServeLock(Option<File>);

impl ServeLock {
    /// Le fichier qui porte le verrou, à passer au processus qui prend la
    /// main.
    pub fn file(&self) -> Option<&File> {
        self.0.as_ref()
    }

    /// Un verrou reçu d'un autre processus (passation) : il le tient déjà.
    pub fn received(file: File) -> ServeLock {
        ServeLock(Some(file))
    }
}

/// Prend le verrou de la base `data` sans attendre. `Ok(None)` : un autre
/// processus le tient (un serveur, ou une passation en cours). `create` :
/// crée le dossier de la base s'il manque (`0700`, comme la base) ; sinon un
/// dossier absent rend un verrou vide.
pub fn take(data: &Path, create: bool) -> std::io::Result<Option<ServeLock>> {
    let path = lock_path(data);
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    if !dir.is_dir() {
        if !create {
            return Ok(Some(ServeLock(None)));
        }
        crate::backup::create_private_dir(&dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(ServeLock(Some(file)))),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// Le refus d'une commande quand le verrou est tenu. `answering` : la socket
/// du serveur répond (il sert) ; sinon il démarre ou passe la main.
pub fn busy(data: &Path, answering: bool) -> BackupError {
    if answering {
        BackupError::new(
            IN_USE,
            format!(
                "`{}` is served by a running `lingot serve` or `lingot dev`",
                data.display()
            ),
            "stop the server first (SIGTERM), then retry",
        )
    } else {
        BackupError::new(
            IN_USE,
            format!(
                "`{}` is held by a lingot server that is starting, stopping or handing over to a new process (upgrade in progress)",
                data.display()
            ),
            "retry in a few seconds; if it lasts, stop the server (SIGTERM), then retry",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_holder_at_a_time_and_released_on_drop() {
        let dir = std::env::temp_dir().join(format!("lingot-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let data = dir.join("data").join("x.redb");
        // Sans dossier et sans création : rien à protéger.
        let empty = take(&data, false).unwrap().unwrap();
        assert!(empty.file().is_none());
        assert!(!dir.exists());
        let held = take(&data, true).unwrap().unwrap();
        assert!(held.file().is_some());
        assert_eq!(lock_path(&data), dir.join("data").join(".x.redb.lock"));
        // Tenu : un second preneur, même dans ce processus, est refusé.
        assert!(take(&data, false).unwrap().is_none());
        // Un descripteur dupliqué (ce que reçoit le nouveau processus)
        // tient le même verrou, même après la fin du premier.
        let copy = ServeLock::received(held.file().unwrap().try_clone().unwrap());
        drop(held);
        assert!(take(&data, false).unwrap().is_none());
        drop(copy);
        assert!(take(&data, false).unwrap().is_some());
        let e = busy(&data, false);
        assert_eq!(e.code, IN_USE);
        assert!(e.message.contains("upgrade in progress"), "{e}");
        assert!(e.fix.contains("retry in a few seconds"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

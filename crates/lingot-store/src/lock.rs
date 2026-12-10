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
//!
//! Rapport n° 56, M2 : un verrou tient à un nom de fichier. Trois règles le
//! lient à la base elle-même :
//! - son nom vient du chemin **résolu** de la base : un lien symbolique vers
//!   la base désigne le même verrou ;
//! - une base qui a plusieurs noms (liens durs) est refusée : un second nom
//!   dans un autre dossier aurait un autre verrou ;
//! - le verrou pris est celui du chemin (même périphérique, même inode,
//!   relus après la prise : le motif classique d'un fichier de verrou), il
//!   n'est jamais un lien ni autre chose qu'un fichier ordinaire, et le
//!   serveur le contrôle de nouveau toutes les 10 s (`ServeLock::check`).
//!
//! Écartés : verrouiller le fichier de base lui-même. Sous Linux, redb 5
//! essaie un `flock` sur la base avant de la prendre en écriture
//! (`whole_file_locked_elsewhere`, pour NFS) : notre verrou, sur une autre
//! description du même fichier, lui ferait refuser sa propre ouverture ; lui
//! passer notre description ne va pas mieux, car il rend ce `flock` aussitôt
//! (`unlock`) et le verrou tomberait. Un nom tiré de l'inode de la base
//! change à chaque `restore` (renommage d'un fichier neuf) : deux verrous
//! pour une même base pendant l'échange.

use crate::backup::{BackupError, IN_USE};
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};

/// La base désignée par `data`, liens symboliques suivis : un lien vers la
/// base a le même verrou et la même socket qu'elle. Une base absente garde
/// son chemin ; un lien dont la cible manque est refusé.
pub fn resolve(data: &Path) -> Result<PathBuf, BackupError> {
    match data.symlink_metadata() {
        Ok(m) if m.file_type().is_symlink() => std::fs::canonicalize(data).map_err(|e| {
            BackupError::new(
                "data_file_is_link",
                format!(
                    "`{}` is a symbolic link whose target cannot be reached ({e})",
                    data.display()
                ),
                "point the link at the data file (or remove the link and set `[data] path` to the data file), then retry",
            )
        }),
        _ => Ok(data.to_path_buf()),
    }
}

/// Le fichier de verrou d'une base : `<dossier>/.<fichier>.lock`, à côté de
/// la base résolue.
pub fn lock_path(data: &Path) -> PathBuf {
    let data = resolve(data).unwrap_or_else(|_| data.to_path_buf());
    beside(&data, "lock")
}

/// `<dossier>/.<fichier>.<ext>`.
pub fn beside(data: &Path, ext: &str) -> PathBuf {
    let name = data
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    data.with_file_name(format!(".{name}.{ext}"))
}

/// Identité d'un fichier : périphérique et inode.
type Id = (u64, u64);

#[cfg(unix)]
fn id_of(m: &std::fs::Metadata) -> Id {
    use std::os::unix::fs::MetadataExt;
    (m.dev(), m.ino())
}

#[cfg(not(unix))]
fn id_of(_m: &std::fs::Metadata) -> Id {
    (0, 0)
}

/// Le verrou tenu ; lâché à sa destruction (ou à la mort du processus).
/// `file` vide : la base n'a pas encore de dossier, aucun serveur ne la sert.
#[derive(Debug)]
pub struct ServeLock {
    file: Option<File>,
    /// Le chemin du verrou, et l'identité du fichier tenu.
    path: PathBuf,
    id: Id,
    /// La base, pour reprendre le verrou s'il a été remplacé.
    data: PathBuf,
}

/// L'état du verrou tenu, relu à son chemin (`ServeLock::check`).
#[derive(Debug, PartialEq, Eq)]
pub enum LockState {
    /// Le fichier tenu est bien celui du chemin.
    Held,
    /// Le fichier avait été supprimé ou remplacé ; celui du chemin est
    /// maintenant tenu aussi. La phrase dit ce qui s'est passé.
    Repaired(String),
    /// Le fichier du chemin n'est pas le fichier tenu, et il ne peut pas
    /// être pris : la protection manque. Les passations sont refusées.
    Lost(String),
}

impl ServeLock {
    /// Le fichier qui porte le verrou, à passer au processus qui prend la
    /// main.
    pub fn file(&self) -> Option<&File> {
        self.file.as_ref()
    }

    /// Le chemin du fichier de verrou.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Un verrou reçu d'un autre processus (passation) : il le tient déjà.
    /// `data` : la base, pour le contrôler (`check`).
    pub fn received(file: File, data: &Path) -> ServeLock {
        let data = resolve(data).unwrap_or_else(|_| data.to_path_buf());
        let id = file.metadata().map(|m| id_of(&m)).unwrap_or_default();
        ServeLock {
            file: Some(file),
            path: beside(&data, "lock"),
            id,
            data,
        }
    }

    /// Contrôle que le fichier tenu est toujours celui du chemin (rapport
    /// n° 56, M2). Supprimé ou remplacé (un exploitant qui efface « un
    /// fichier de verrou qui bloque »), le fichier du chemin est pris à son
    /// tour s'il est libre : la protection revient. Sinon, `Lost`.
    pub fn check(&mut self) -> LockState {
        let Some(_) = &self.file else {
            return LockState::Held;
        };
        let now = self.path.symlink_metadata();
        if let Ok(m) = &now
            && m.is_file()
            && id_of(m) == self.id
        {
            return LockState::Held;
        }
        let what = match &now {
            Err(_) => "was removed",
            Ok(m) if m.file_type().is_symlink() => "was replaced by a symbolic link",
            Ok(m) if !m.is_file() => "was replaced by something that is not a regular file",
            Ok(_) => "was replaced by another file",
        };
        let said = format!(
            "the lock file `{}` {what} while this server held it",
            self.path.display()
        );
        match take(&self.data, false) {
            Ok(Some(new)) if new.file.is_some() => {
                *self = new;
                LockState::Repaired(format!("{said}; the file now at that path is locked instead"))
            }
            Ok(_) => LockState::Lost(format!(
                "{said}, and another process holds the file now at that path: a command could open the data file while this server hands over"
            )),
            Err(e) => LockState::Lost(format!("{said}, and it cannot be locked again: {}", e.message)),
        }
    }
}

/// Le refus d'un fichier de verrou qui n'en est pas un.
fn bad_lock(path: &Path, what: &str) -> BackupError {
    BackupError::new(
        "data_lock",
        format!(
            "the lock file `{}` is {what}, not a regular file: the data file cannot be locked",
            path.display()
        ),
        format!(
            "remove it while no lingot server runs, `rm {}`: lingot creates it again",
            path.display()
        ),
    )
}

/// Une erreur d'entrée-sortie sur le fichier de verrou, avec la correction
/// qui le nomme (rapport n° 56, m6).
fn lock_io(path: &Path, e: &std::io::Error) -> BackupError {
    let fix = if e.kind() == std::io::ErrorKind::PermissionDenied {
        format!(
            "the lock file must be readable and writable by this account: `chmod 600 {}` as its owner, or remove it while no lingot server runs",
            path.display()
        )
    } else {
        "check that the folder of `[data] path` is readable and writable by this account".to_string()
    };
    BackupError::new("data_lock", format!("cannot lock `{}`: {e}", path.display()), fix)
}

/// Une base qui a plusieurs noms (liens durs) : un nom dans un autre dossier
/// aurait un autre verrou (rapport n° 56, M2).
#[cfg(unix)]
fn one_name(data: &Path) -> Result<(), BackupError> {
    use std::os::unix::fs::MetadataExt;
    match std::fs::metadata(data) {
        Ok(m) if m.is_file() && m.nlink() > 1 => Err(BackupError::new(
            "data_file_has_links",
            format!(
                "`{}` has {} names (hard links): a lingot command that opened it under another name would not see the lock of the server that serves it",
                data.display(),
                m.nlink()
            ),
            format!(
                "keep one name: list the others with `find / -xdev -samefile {}`, remove them (the data stays under this name), then retry; to copy the data, use `lingot backup`",
                data.display()
            ),
        )),
        _ => Ok(()),
    }
}

#[cfg(not(unix))]
fn one_name(_data: &Path) -> Result<(), BackupError> {
    Ok(())
}

/// Prend le verrou de la base `data` sans attendre. `Ok(None)` : un autre
/// processus le tient (un serveur, ou une passation en cours). `create` :
/// crée le dossier de la base s'il manque (`0700`, comme la base) ; sinon un
/// dossier absent rend un verrou vide.
pub fn take(data: &Path, create: bool) -> Result<Option<ServeLock>, BackupError> {
    let data = resolve(data)?;
    one_name(&data)?;
    let path = beside(&data, "lock");
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    if !dir.is_dir() {
        if !create {
            return Ok(Some(ServeLock {
                file: None,
                path,
                id: (0, 0),
                data,
            }));
        }
        crate::backup::create_private_dir(&dir).map_err(|e| lock_io(&path, &e))?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    // Le fichier peut être remplacé entre son ouverture et la prise du
    // verrou : on recommence alors avec le nouveau, quelques fois.
    for _ in 0..8 {
        match path.symlink_metadata() {
            Ok(m) if m.file_type().is_symlink() => return Err(bad_lock(&path, "a symbolic link")),
            Ok(m) if !m.is_file() => return Err(bad_lock(&path, "a folder, a FIFO or a device")),
            _ => {}
        }
        let file = options.open(&path).map_err(|e| lock_io(&path, &e))?;
        let meta = file.metadata().map_err(|e| lock_io(&path, &e))?;
        if !meta.is_file() {
            return Err(bad_lock(&path, "a folder, a FIFO or a device"));
        }
        let id = id_of(&meta);
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(e)) => return Err(lock_io(&path, &e)),
        }
        // Tenu : est-ce encore le fichier du chemin ?
        match path.symlink_metadata() {
            Ok(m) if m.is_file() && id_of(&m) == id => {
                return Ok(Some(ServeLock {
                    file: Some(file),
                    path,
                    id,
                    data,
                }));
            }
            _ => continue,
        }
    }
    Err(BackupError::new(
        "data_lock",
        format!(
            "the lock file `{}` was replaced each time it was locked",
            path.display()
        ),
        "find the process that removes or replaces it and stop it, then retry",
    ))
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

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lingot-lock-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn one_holder_at_a_time_and_released_on_drop() {
        let dir = dir("one");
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
        let copy = ServeLock::received(held.file().unwrap().try_clone().unwrap(), &data);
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

    /// Rapport n° 56, M2 : un lien symbolique vers la base a le même verrou ;
    /// une base à deux noms, un verrou qui est un lien ou un dossier sont
    /// refusés.
    #[cfg(unix)]
    #[test]
    fn a_second_name_of_the_data_file_does_not_bypass_the_lock() {
        let dir = dir("names");
        std::fs::create_dir_all(&dir).unwrap();
        let data = dir.join("x.redb");
        std::fs::write(&data, b"").unwrap();
        let alias = dir.join("alias.redb");
        std::os::unix::fs::symlink("x.redb", &alias).unwrap();
        let held = take(&data, false).unwrap().unwrap();
        assert!(
            take(&alias, false).unwrap().is_none(),
            "the link has the lock of the file"
        );
        assert_eq!(lock_path(&alias), lock_path(&data).canonicalize().unwrap());
        drop(held);
        // Lien dur : refusé, sous l'un ou l'autre nom.
        let hard = dir.join("hard.redb");
        std::fs::hard_link(&data, &hard).unwrap();
        for name in [&data, &hard] {
            let e = take(name, false).unwrap_err();
            assert_eq!(e.code, "data_file_has_links", "{e}");
            assert!(e.fix.contains("-samefile"), "{e}");
        }
        std::fs::remove_file(&hard).unwrap();
        // Un verrou qui est un lien, ou un dossier.
        let lock = lock_path(&data);
        std::fs::remove_file(&lock).unwrap();
        std::os::unix::fs::symlink("/dev/null", &lock).unwrap();
        let e = take(&data, false).unwrap_err();
        assert_eq!(e.code, "data_lock");
        assert!(e.message.contains("a symbolic link"), "{e}");
        assert!(e.fix.contains(&format!("rm {}", lock.display())), "{e}");
        std::fs::remove_file(&lock).unwrap();
        std::fs::create_dir(&lock).unwrap();
        let e = take(&data, false).unwrap_err();
        assert!(e.message.contains("not a regular file"), "{e}");
        std::fs::remove_dir(&lock).unwrap();
        // Un lien dont la cible manque.
        std::fs::remove_file(&data).unwrap();
        let e = take(&alias, false).unwrap_err();
        assert_eq!(e.code, "data_file_is_link", "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Rapport n° 56, M2 : un verrou supprimé ou remplacé pendant qu'il est
    /// tenu est vu, et repris si le nouveau fichier est libre ; sinon la
    /// protection est dite perdue.
    #[cfg(unix)]
    #[test]
    fn a_removed_or_replaced_lock_file_is_seen_and_taken_again() {
        let dir = dir("check");
        let data = dir.join("x.redb");
        let mut held = take(&data, true).unwrap().unwrap();
        assert_eq!(held.check(), LockState::Held);
        let lock = lock_path(&data);
        std::fs::remove_file(&lock).unwrap();
        // Sans reprise, un autre processus prendrait un verrou neuf.
        match held.check() {
            LockState::Repaired(s) => assert!(s.contains("was removed"), "{s}"),
            other => panic!("{other:?}"),
        }
        assert!(take(&data, false).unwrap().is_none(), "the new file is held");
        assert_eq!(held.check(), LockState::Held);
        // Remplacé, et le nouveau fichier pris par un autre : perdu.
        std::fs::remove_file(&lock).unwrap();
        let other = take(&data, false).unwrap().unwrap();
        match held.check() {
            LockState::Lost(s) => assert!(s.contains("another process holds"), "{s}"),
            other => panic!("{other:?}"),
        }
        drop(other);
        assert!(matches!(held.check(), LockState::Repaired(_)));
        let mode = std::fs::metadata(&lock).unwrap();
        assert!(mode.is_file());
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

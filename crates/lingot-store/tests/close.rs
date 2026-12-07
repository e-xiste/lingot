//! Fermeture de la base : ce que `Store::close` garantit, et ce que
//! l'ouverture suivante dit d'un fichier qui n'a pas été fermé.

use lingot_store::{Reader, Store, StoreError};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-store-close-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn trees() -> Vec<String> {
    vec!["t".to_string()]
}

/// Ouvre la base ; le second élément dit si elle a dû être réparée.
fn open(path: &Path) -> (Store, bool) {
    let repaired = Rc::new(Cell::new(0));
    let seen = repaired.clone();
    let store = Store::open_reporting(path, &trees(), 16 << 20, move || seen.set(seen.get() + 1)).unwrap();
    assert!(repaired.get() <= 1, "the repair is reported once");
    (store, repaired.get() == 1)
}

fn put(store: &Store, durable: bool, key: u32) {
    store.write(durable, |w| w.put(0, &key.to_be_bytes(), b"v")).unwrap();
}

fn has(store: &Store, key: u32) -> bool {
    store.read().unwrap().contains(0, &key.to_be_bytes()).unwrap()
}

#[test]
fn close_makes_non_durable_commits_durable_and_the_next_open_repairs_nothing() {
    let path = tmp("durable").join("db.redb");
    let (store, repaired) = open(&path);
    assert!(!repaired, "a new file has nothing to repair");
    put(&store, true, 1);
    // Validés sans `fsync`, comme quinze lots `in batches` sur seize.
    for key in 2..40 {
        put(&store, false, key);
    }
    // Partagée, comme entre les tâches du serveur : la fermeture n'attend
    // pas que les autres détenteurs lâchent la base.
    let shared = Arc::new(store);
    let other = shared.clone();
    shared.close().unwrap();
    // Le fichier est déjà dans son état final : sa copie, prise alors que la
    // base est encore détenue, s'ouvre sans réparation et a tout.
    let copy = path.with_file_name("copy.redb");
    std::fs::copy(&path, &copy).unwrap();
    let (reopened, repaired) = open(&copy);
    assert!(!repaired, "the closed file was repaired");
    for key in 1..40 {
        assert!(has(&reopened, key), "key {key} was lost");
    }
    // Fermée : plus aucune transaction ne s'ouvre, et le dire deux fois ne
    // fait rien.
    let closed = |e: StoreError| e.0 == lingot_store::db::CLOSED;
    assert!(other.read().map(|_| ()).is_err_and(closed));
    assert!(other.write(true, |w| w.put(0, b"k", b"v")).is_err_and(closed));
    assert!(other.set_trees(&trees()).is_err_and(closed));
    other.close().unwrap();
}

#[test]
fn a_read_still_open_does_not_prevent_the_close() {
    let path = tmp("reader").join("db.redb");
    let (store, _) = open(&path);
    put(&store, true, 1);
    let reading = store.read().unwrap();
    assert!(reading.contains(0, &1u32.to_be_bytes()).unwrap());
    store.close().unwrap();
    // La lecture restée ouverte ne voit plus le fichier, sans panique.
    let _ = reading.contains(0, &1u32.to_be_bytes());
    drop(reading);
    drop(store);
    let (store, repaired) = open(&path);
    assert!(!repaired, "the closed file was repaired");
    assert!(has(&store, 1));
}

#[test]
fn a_file_that_was_not_closed_is_reported_then_repaired() {
    let dir = tmp("crash");
    let path = dir.join("db.redb");
    let (store, _) = open(&path);
    put(&store, true, 1);
    put(&store, false, 2);
    // Arrêt brutal : le fichier tel qu'il est pendant que le serveur tourne.
    let copy = dir.join("copy.redb");
    std::fs::copy(&path, &copy).unwrap();
    let (crashed, repaired) = open(&copy);
    assert!(repaired, "the unclosed file was not reported");
    // L'écriture durable est là ; celle sans `fsync` peut manquer.
    assert!(has(&crashed, 1));
    // Abandonner la base la ferme aussi : la réparation n'a lieu qu'une fois.
    drop(crashed);
    let (again, repaired) = open(&copy);
    assert!(!repaired);
    assert!(has(&again, 1));
}

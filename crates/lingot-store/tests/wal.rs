//! Journal d'écriture en tête (19 décembre 2026, issue #28) : une écriture
//! rendue durable par le journal survit à un arrêt brutal, rejouée à
//! l'ouverture suivante.
//!
//! L'arrêt brutal est la copie des fichiers (base et journal) prise pendant
//! que la base est ouverte : redb n'a pas fait durer les validations sans
//! `fsync`, le journal si.

use lingot_store::schema::{SYS_TREES, TREE_META};
use lingot_store::{Reader, Store};
use std::path::{Path, PathBuf};

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-store-wal-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Les arbres système, puis l'arbre `t` de l'essai.
fn trees() -> Vec<String> {
    let mut t: Vec<String> = SYS_TREES.iter().map(|s| s.to_string()).collect();
    t.push("t".into());
    t
}

fn t() -> usize {
    SYS_TREES.len()
}

fn open(path: &Path) -> Store {
    Store::open(path, &trees(), 16 << 20).unwrap()
}

fn key(k: u32) -> [u8; 4] {
    k.to_be_bytes()
}

fn get(store: &Store, k: u32) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    store
        .read()
        .unwrap()
        .get(t(), &key(k), &mut buf)
        .unwrap()
        .then_some(buf)
}

/// Copie la base et son journal comme un arrêt brutal les laisserait.
fn crash_copy(path: &Path, name: &str) -> PathBuf {
    let copy = path.with_file_name(name);
    std::fs::copy(path, &copy).unwrap();
    let wal = lingot_store::wal::path_of(path);
    if wal.exists() {
        std::fs::copy(&wal, lingot_store::wal::path_of(&copy)).unwrap();
    }
    copy
}

#[test]
fn every_durable_write_survives_a_crash() {
    let dir = tmp("crash");
    let path = dir.join("db.redb");
    let store = open(&path);
    assert_eq!(
        store.wal_records(),
        Some(0),
        "a base with `meta` writes through the log"
    );
    for k in 0..200u32 {
        store
            .write(true, |w| w.put(t(), &key(k), format!("v{k}").as_bytes()))
            .unwrap();
    }
    // Une clé récrite, une clé retirée : la dernière écriture l'emporte.
    store.write(true, |w| w.put(t(), &key(5), b"again")).unwrap();
    store.write(true, |w| w.del(t(), &key(6)).map(|_| ())).unwrap();
    assert!(store.wal_records().unwrap() > 0);
    let copy = crash_copy(&path, "copy.redb");
    let reopened = open(&copy);
    assert_eq!(reopened.wal_records(), Some(0), "the log is replayed then checkpointed");
    for k in 0..200u32 {
        let want = match k {
            5 => Some(b"again".to_vec()),
            6 => None,
            _ => Some(format!("v{k}").into_bytes()),
        };
        assert_eq!(get(&reopened, k), want, "key {k}");
    }
    // Rejoué une fois : une deuxième ouverture du même état ne refait rien
    // de faux.
    drop(reopened);
    let again = open(&copy);
    assert_eq!(get(&again, 5), Some(b"again".to_vec()));
    assert_eq!(get(&again, 6), None);
}

#[test]
fn an_action_rolled_back_inside_a_shared_transaction_stays_rolled_back() {
    let dir = tmp("rollback");
    let path = dir.join("db.redb");
    let store = open(&path);
    store
        .write(true, |w| {
            w.put(t(), &key(1), b"kept")?;
            let mark = w.mark();
            w.put(t(), &key(1), b"undone")?;
            w.put(t(), &key(2), b"undone")?;
            w.rollback_to(mark)
        })
        .unwrap();
    let reopened = open(&crash_copy(&path, "copy.redb"));
    assert_eq!(get(&reopened, 1), Some(b"kept".to_vec()));
    assert_eq!(get(&reopened, 2), None);
}

#[test]
fn a_cleared_tree_and_writes_after_a_checkpoint_are_replayed() {
    let dir = tmp("clear");
    let path = dir.join("db.redb");
    let store = open(&path);
    for k in 0..10u32 {
        store.write(true, |w| w.put(t(), &key(k), b"old")).unwrap();
    }
    // Un point de reprise (la compaction en pose un), puis la suite.
    store.compact().unwrap();
    assert_eq!(store.wal_records(), Some(0));
    store.write(true, |w| w.clear(t())).unwrap();
    store.write(true, |w| w.put(t(), &key(3), b"new")).unwrap();
    let reopened = open(&crash_copy(&path, "copy.redb"));
    for k in 0..10u32 {
        let want = (k == 3).then(|| b"new".to_vec());
        assert_eq!(get(&reopened, k), want, "key {k}");
    }
}

#[test]
fn a_transaction_too_big_for_the_log_is_made_durable_by_redb() {
    let dir = tmp("big");
    let path = dir.join("db.redb");
    let store = open(&path);
    store.write(true, |w| w.put(t(), &key(1), b"small")).unwrap();
    let big = vec![7u8; 1 << 20];
    store
        .write(true, |w| {
            for k in 10..16u32 {
                w.put(t(), &key(k), &big)?;
            }
            Ok::<_, lingot_store::StoreError>(())
        })
        .unwrap();
    assert_eq!(store.wal_records(), Some(0), "the big write is a checkpoint");
    store.write(true, |w| w.put(t(), &key(2), b"after")).unwrap();
    let reopened = open(&crash_copy(&path, "copy.redb"));
    assert_eq!(get(&reopened, 1), Some(b"small".to_vec()));
    assert_eq!(get(&reopened, 15).map(|v| v.len()), Some(1 << 20));
    assert_eq!(get(&reopened, 2), Some(b"after".to_vec()));
}

#[test]
fn writes_not_yet_synced_are_made_durable_by_the_next_durable_one() {
    let dir = tmp("unsynced");
    let path = dir.join("db.redb");
    let store = open(&path);
    // Comme les lots `in batches` : ajoutés au journal sans `fsync`…
    for k in 0..5u32 {
        store.write(false, |w| w.put(t(), &key(k), b"batch")).unwrap();
    }
    // … puis une écriture durable qui n'écrit rien : elle les fait durer.
    store.write(true, |_| Ok::<_, lingot_store::StoreError>(())).unwrap();
    let reopened = open(&crash_copy(&path, "copy.redb"));
    for k in 0..5u32 {
        assert_eq!(get(&reopened, k), Some(b"batch".to_vec()), "key {k}");
    }
}

#[test]
fn a_log_left_beside_another_base_is_never_replayed_into_it() {
    let dir = tmp("foreign");
    let a = dir.join("a.redb");
    let store = open(&a);
    store.write(true, |w| w.put(t(), &key(1), b"from a")).unwrap();
    let crashed = crash_copy(&a, "crashed.redb");
    // Une autre base, neuve, à qui l'on donne le journal de la première.
    let b = dir.join("b.redb");
    drop(open(&b));
    std::fs::copy(lingot_store::wal::path_of(&crashed), lingot_store::wal::path_of(&b)).unwrap();
    let other = open(&b);
    assert_eq!(get(&other, 1), None);
}

#[test]
fn close_leaves_nothing_to_replay_and_the_format_is_current() {
    let dir = tmp("close");
    let path = dir.join("db.redb");
    let store = open(&path);
    store.write(true, |w| w.put(t(), &key(1), b"v")).unwrap();
    store.close().unwrap();
    drop(store);
    let reopened = open(&path);
    assert_eq!(get(&reopened, 1), Some(b"v".to_vec()));
    let r = reopened.read().unwrap();
    // 7 depuis les petites listes de trigrammes (31 décembre 2026, délibéré).
    assert_eq!(lingot_store::format::recorded(&r).unwrap(), 7);
    let mut buf = Vec::new();
    assert!(r.get(TREE_META, lingot_store::wal::KEY_WAL, &mut buf).unwrap());
}

#[test]
fn a_base_without_meta_writes_without_the_log() {
    let dir = tmp("nometa");
    let path = dir.join("db.redb");
    let store = Store::open(&path, &["t".to_string()], 1 << 20).unwrap();
    assert_eq!(store.wal_records(), None);
    store.write(true, |w| w.put(0, b"k", b"v")).unwrap();
    assert!(!lingot_store::wal::path_of(&path).exists());
}

/// Un journal impossible à créer (ici, un dossier occupe son nom ; en
/// production, un volume plein) n'empêche pas d'ouvrir la base : elle écrit
/// sans journal, chaque validation synchronisée, et rien ne se perd.
#[test]
fn a_log_that_cannot_be_created_leaves_durable_writes_without_it() {
    let dir = tmp("nolog");
    let path = dir.join("db.redb");
    std::fs::create_dir_all(lingot_store::wal::path_of(&path)).unwrap();
    let store = open(&path);
    assert_eq!(store.wal_records(), None);
    for k in 0..50u32 {
        store.write(true, |w| w.put(t(), &key(k), b"v")).unwrap();
    }
    let copy = path.with_file_name("copy.redb");
    std::fs::copy(&path, &copy).unwrap();
    let reopened = open(&copy);
    assert!((0..50u32).all(|k| get(&reopened, k).is_some()));
}

/// Témoin : sans son journal, la copie n'a pas ces écritures. Les essais
/// ci-dessus mesurent donc bien le rejeu.
#[test]
fn the_crashed_base_alone_lacks_the_last_writes() {
    let dir = tmp("witness");
    let path = dir.join("db.redb");
    let store = open(&path);
    for k in 0..200u32 {
        store.write(true, |w| w.put(t(), &key(k), b"v")).unwrap();
    }
    let copy = path.with_file_name("copy.redb");
    std::fs::copy(&path, &copy).unwrap();
    let reopened = open(&copy);
    let n = (0..200u32).filter(|&k| get(&reopened, k).is_some()).count();
    assert!(
        n < 200,
        "redb alone kept every write: the crash copy does not test the log"
    );
}

/// Hors serveur, la sauvegarde d'une base arrêtée brutalement rejoue
/// d'abord son journal ; la sauvegarde, elle, n'en garde pas l'identifiant.
#[test]
fn a_cold_backup_of_a_crashed_base_holds_the_replayed_writes_and_no_log_id() {
    let dir = tmp("coldbackup");
    let path = dir.join("db.redb");
    let store = open(&path);
    for k in 0..50u32 {
        store.write(true, |w| w.put(t(), &key(k), b"v")).unwrap();
    }
    let crashed = crash_copy(&path, "crashed.redb");
    let dest = dir.join("backup.redb");
    lingot_store::backup::backup_closed(&crashed, &dest).unwrap();
    let restored = dir.join("restored.redb");
    std::fs::copy(&dest, &restored).unwrap();
    let r = open(&restored);
    for k in 0..50u32 {
        assert_eq!(get(&r, k), Some(b"v".to_vec()), "key {k}");
    }
    drop(r);
    let db = redb::Database::open(&dest).unwrap();
    let txn = redb::ReadableDatabase::begin_read(&db).unwrap();
    let meta = txn
        .open_table(redb::TableDefinition::<&[u8], &[u8]>::new("meta"))
        .unwrap();
    use redb::ReadableTable;
    assert!(
        meta.get(lingot_store::wal::KEY_WAL).unwrap().is_none(),
        "the backup kept the log id"
    );
}

/// L'écriture d'avance (#42) : un autre fil écrit sans cesse dans le fichier
/// les pages des validations sans `fsync`, celles de la transaction en cours
/// comprises. Un arrêt brutal à n'importe quel moment rend chaque écriture
/// confirmée, et rien d'autre.
#[test]
fn pages_written_ahead_never_change_what_a_crash_leaves() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    const KEYS: u32 = 3000;
    let dir = tmp("ahead");
    let path = dir.join("db.redb");
    let store = open(&path);
    let value = |k: u32, n: u32| format!("{k}:{n}:{}", "x".repeat((k % 700) as usize)).into_bytes();
    let mut want: Vec<Option<Vec<u8>>> = vec![None; KEYS as usize];
    let (done, written) = (AtomicBool::new(false), AtomicUsize::new(0));
    std::thread::scope(|s| {
        s.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                written.fetch_add(store.write_back(0).unwrap(), Ordering::Relaxed);
                store.sync_written().unwrap();
            }
        });
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        for n in 0..4000u32 {
            let mut ops = Vec::new();
            for _ in 0..4 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let k = (seed % u64::from(KEYS)) as u32;
                ops.push((k, !(seed >> 40).is_multiple_of(8)));
            }
            let apply = |w: &lingot_store::WriteTx, n: u32| -> Result<(), lingot_store::StoreError> {
                for &(k, put) in &ops {
                    if put {
                        w.put(t(), &key(k), &value(k, n))?;
                    } else {
                        w.del(t(), &key(k))?;
                    }
                }
                Ok(())
            };
            // Une transaction sur sept échoue après avoir écrit : rien n'en reste.
            if n % 7 == 3 {
                let r: Result<(), lingot_store::StoreError> = store.write(true, |w| {
                    apply(w, n + 1_000_000)?;
                    Err(lingot_store::StoreError("undone".into()))
                });
                assert!(r.is_err());
            } else {
                store.write(true, |w| apply(w, n)).unwrap();
                for &(k, put) in &ops {
                    want[k as usize] = put.then(|| value(k, n));
                }
            }
            if n % 400 == 399 {
                let copy = crash_copy(&path, &format!("copy{n}.redb"));
                let reopened = open(&copy);
                for k in 0..KEYS {
                    assert_eq!(get(&reopened, k), want[k as usize], "key {k} after write {n}");
                    assert_eq!(get(&store, k), want[k as usize], "key {k}, live, after write {n}");
                }
            }
        }
        done.store(true, Ordering::Relaxed);
    });
    assert!(written.load(Ordering::Relaxed) > 0, "pages were written ahead");
}

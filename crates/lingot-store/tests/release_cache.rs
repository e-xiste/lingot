//! Issue #31 (29 décembre 2026) : le cache de lecture de redb se rend sans
//! rien changer de ce que la base contient ni de ce qu'une lecture en cours
//! voit.

use lingot_store::{Reader, Store};

fn tmp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-store-release-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn value(k: u32) -> Vec<u8> {
    let mut v = k.to_be_bytes().repeat(64);
    v.push((k % 251) as u8);
    v
}

#[test]
fn the_read_cache_is_given_back_and_every_row_reads_the_same() {
    let dir = tmp("rows");
    let store = Store::open(&dir.join("db.redb"), &["t".to_string()], 64 << 20).unwrap();
    const N: u32 = 20_000;
    for chunk in 0..(N / 1_000) {
        store
            .write(true, |w| {
                for k in chunk * 1_000..(chunk + 1) * 1_000 {
                    w.put(0, &k.to_be_bytes(), &value(k))?;
                }
                Ok::<(), lingot_store::StoreError>(())
            })
            .unwrap();
    }
    let read_all = |store: &Store| {
        let r = store.read().unwrap();
        let mut buf = Vec::new();
        for k in 0..N {
            assert!(r.get(0, &k.to_be_bytes(), &mut buf).unwrap(), "row {k}");
            assert_eq!(buf, value(k), "row {k}");
        }
    };
    read_all(&store);
    let warm = store.cache_bytes();
    assert!(warm > 1 << 20, "the reads filled the cache: {warm}");

    // Une lecture ouverte avant le vidage garde ce qu'elle voit.
    let before = store.read().unwrap();
    let (was, now) = store.release_cache();
    assert!(was >= warm, "{was} >= {warm}");
    assert!(now < warm / 4, "the cache is given back: {now} of {warm}");
    let mut buf = Vec::new();
    assert!(before.get(0, &7u32.to_be_bytes(), &mut buf).unwrap());
    assert_eq!(buf, value(7));
    drop(before);

    // Tout se relit à l'identique, et une écriture suit son cours.
    read_all(&store);
    store.write(true, |w| w.put(0, &N.to_be_bytes(), b"last")).unwrap();
    assert!(store.read().unwrap().get(0, &N.to_be_bytes(), &mut buf).unwrap());
    assert_eq!(buf, b"last");
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

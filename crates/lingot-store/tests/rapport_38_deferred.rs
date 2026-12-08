//! Rapport n° 38 : écritures différées (`WriteTx::modify_deferred`) comparées
//! à un modèle naïf sous des opérations aléatoires mêlées (écritures
//! différées et directes sur le même arbre, parcours, `mark` /
//! `rollback_to` imbriqués, `forget_undo`, transaction défaite).
//!
//! Ce test passe : il garde la non-régression de la piste vérifiée.

use lingot_store::db::{Reader, Store, StoreError};
use std::collections::BTreeMap;
use std::ops::Bound;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

type Map = BTreeMap<Vec<u8>, Vec<u8>>;

fn dump(r: &impl Reader, tree: usize) -> Map {
    let mut m = Map::new();
    r.scan(tree, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        m.insert(k.to_vec(), v.to_vec());
        Ok(true)
    })
    .unwrap();
    m
}

fn key(rng: &mut Rng) -> Vec<u8> {
    vec![b'k', rng.below(24) as u8]
}

fn val(rng: &mut Rng) -> Vec<u8> {
    let n = rng.below(3) as usize;
    (0..n).map(|_| rng.below(4) as u8).collect()
}

#[test]
fn deferred_writes_match_a_naive_model() {
    let dir = std::env::temp_dir().join(format!("lingot-r38-deferred-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("db.redb");
    let _ = std::fs::remove_file(&path);
    let store = Store::open(&path, &["zero".into(), "d".into()], 1 << 20).unwrap();
    const T: usize = 1;
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut committed = Map::new();
    for round in 0..300 {
        let abort = rng.below(5) == 0;
        let res: Result<Map, StoreError> = store.write(false, |w| {
            let mut model = committed.clone();
            // Journal du modèle : (clé, ancienne valeur).
            let mut undo: Vec<(Vec<u8>, Option<Vec<u8>>)> = Vec::new();
            let mut marks: Vec<usize> = Vec::new();
            for _ in 0..rng.below(60) {
                match rng.below(10) {
                    0..=3 => {
                        let k = key(&mut rng);
                        let nv = val(&mut rng);
                        let mut buf = Vec::new();
                        w.modify_deferred(T, &k, &mut buf, |v| {
                            if *v == nv {
                                return false;
                            }
                            *v = nv.clone();
                            true
                        })?;
                        let old = model.get(&k).cloned();
                        let new = (!nv.is_empty()).then(|| nv.clone());
                        if old != new {
                            undo.push((k.clone(), old));
                            match new {
                                Some(v) => model.insert(k, v),
                                None => model.remove(&k),
                            };
                        }
                    }
                    4 => {
                        let k = key(&mut rng);
                        let mut v = val(&mut rng);
                        v.push(9);
                        w.put(T, &k, &v)?;
                        undo.push((k.clone(), model.insert(k, v)));
                    }
                    5 => {
                        let k = key(&mut rng);
                        let existed = w.del(T, &k)?;
                        let old = model.remove(&k);
                        assert_eq!(existed, old.is_some(), "round {round}: del");
                        if old.is_some() {
                            undo.push((k, old));
                        }
                    }
                    6 => {
                        assert_eq!(dump(w, T), model, "round {round}: scan");
                    }
                    7 => {
                        let k = key(&mut rng);
                        let mut buf = Vec::new();
                        let found = w.get(T, &k, &mut buf)?;
                        assert_eq!(found.then_some(buf), model.get(&k).cloned(), "round {round}: get");
                        assert_eq!(w.contains(T, &k)?, model.contains_key(&k));
                    }
                    8 => {
                        assert_eq!(w.mark(), undo.len());
                        marks.push(undo.len());
                    }
                    _ => {
                        if rng.below(4) == 0 {
                            w.forget_undo();
                            undo.clear();
                            marks.clear();
                        } else if let Some(m) = marks.pop() {
                            w.rollback_to(m)?;
                            while undo.len() > m {
                                let (k, old) = undo.pop().unwrap();
                                match old {
                                    Some(v) => model.insert(k, v),
                                    None => model.remove(&k),
                                };
                            }
                        }
                    }
                }
            }
            assert_eq!(dump(w, T), model, "round {round}: end");
            if abort {
                return Err(StoreError("abort".into()));
            }
            Ok(model)
        });
        match res {
            Ok(m) => committed = m,
            Err(e) => assert!(abort, "{e}"),
        }
        let r = store.read().unwrap();
        assert_eq!(dump(&r, T), committed, "round {round}: after commit");
    }
    drop(store);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
}

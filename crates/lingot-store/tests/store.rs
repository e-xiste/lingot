//! Tests du stockage sur une vraie base redb : aller-retour, contraintes,
//! cascade, annulation par action, arrêt brutal, import CSV, et comparaison à
//! un modèle naïf sous des opérations aléatoires (critère du jalon 4).

use lingot_store::import::{ImportError, import_dir, parse_csv, rebuild_indexes};
use lingot_store::rows::{id_key, index_key};
use lingot_store::schema::SYS_TREES;
use lingot_store::*;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::path::PathBuf;

fn kc(col: usize, ty: ColType, nullable: bool) -> KeyCol {
    KeyCol {
        col,
        ty,
        nullable,
        desc: false,
        nulls_first: false,
    }
}

fn col(name: &str, ty: ColType, not_null: bool, references: Option<(usize, bool)>) -> ColumnDef {
    ColumnDef {
        name: name.into(),
        ty,
        not_null,
        default: DefaultKind::None,
        references: references.map(|(t, cascade)| (t, if cascade { OnDelete::Cascade } else { OnDelete::Restrict })),
        max_bytes: None,
    }
}

/// auth_user(id, email, created_at) ; lists(id, owner -> auth_user cascade, name) ;
/// items(id, list -> lists cascade, title, due, done) unique (list, title) ;
/// notes(id, item -> items restrict, body).
fn schema() -> Schema {
    let mut trees: Vec<String> = SYS_TREES.iter().map(|s| s.to_string()).collect();
    let mut tree = |name: &str| {
        trees.push(name.to_string());
        trees.len() - 1
    };
    let table =
        |name: &str, cols: Vec<ColumnDef>, idx: Vec<(&str, Vec<KeyCol>, bool)>, tree: &mut dyn FnMut(&str) -> usize| {
            let t = tree(&format!("t/{name}"));
            let types: Vec<ColType> = cols.iter().map(|c| c.ty).collect();
            let indexes = idx
                .into_iter()
                .map(|(n, cols, unique)| IndexDef {
                    name: n.to_string(),
                    tree: tree(&format!("{}/{name}/{n}", if unique { "u" } else { "i" })),
                    cols,
                    unique,
                })
                .collect();
            TableDef {
                name: name.into(),
                tree: t,
                layout: RowLayout::new(&types),
                cols,
                indexes,
                children: Vec::new(),
                history: None,
                searches: Vec::new(),
                counts: Vec::new(),
                keep_days: None,
            }
        };
    let users = table(
        "auth_user",
        vec![
            col("id", ColType::Id, true, None),
            col("email", ColType::Text, true, None),
            col("created_at", ColType::Timestamp, true, None),
        ],
        vec![("email", vec![kc(1, ColType::Text, false)], true)],
        &mut tree,
    );
    let lists = table(
        "lists",
        vec![
            col("id", ColType::Id, true, None),
            col("owner", ColType::Id, true, Some((0, true))),
            col("name", ColType::Text, true, None),
        ],
        vec![("owner", vec![kc(1, ColType::Id, false)], false)],
        &mut tree,
    );
    let mut done = col("done", ColType::Bool, true, None);
    done.default = DefaultKind::Const(Value::Bool(false));
    let items = table(
        "items",
        vec![
            col("id", ColType::Id, true, None),
            col("list", ColType::Id, true, Some((1, true))),
            col("title", ColType::Text, true, None),
            col("due", ColType::Date, false, None),
            done,
        ],
        vec![
            (
                "list+title",
                vec![kc(1, ColType::Id, false), kc(2, ColType::Text, false)],
                true,
            ),
            (
                "list+due",
                vec![kc(1, ColType::Id, false), kc(3, ColType::Date, true)],
                false,
            ),
        ],
        &mut tree,
    );
    let notes = table(
        "notes",
        vec![
            col("id", ColType::Id, true, None),
            col("item", ColType::Id, true, Some((2, false))),
            col("body", ColType::Text, false, None),
        ],
        vec![("item", vec![kc(1, ColType::Id, false)], false)],
        &mut tree,
    );
    let mut tables = vec![users, lists, items, notes];
    tables[0].children.push(ChildRef {
        table: 1,
        col: 1,
        index: 0,
        on_delete: OnDelete::Cascade,
    });
    tables[1].children.push(ChildRef {
        table: 2,
        col: 1,
        index: 0,
        on_delete: OnDelete::Cascade,
    });
    tables[2].children.push(ChildRef {
        table: 3,
        col: 1,
        index: 0,
        on_delete: OnDelete::Restrict,
    });
    Schema {
        enums: Vec::new(),
        tables,
        trees,
    }
}

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-store-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn open(dir: &std::path::Path, s: &Schema) -> Store {
    Store::open(&dir.join("db.redb"), &s.trees, 16 << 20).unwrap()
}

fn user(w: &WriteTx, s: &Schema, email: &str) -> Result<Option<u64>, WriteError> {
    insert_row(w, s, 0, &mut [Value::Null, Value::text(email), Value::Ts(1)], false)
}
fn list(w: &WriteTx, s: &Schema, owner: u64, name: &str) -> Result<Option<u64>, WriteError> {
    insert_row(w, s, 1, &mut [Value::Null, Value::Id(owner), Value::text(name)], false)
}
fn item(w: &WriteTx, s: &Schema, list: u64, title: &str, due: Option<i32>) -> Result<Option<u64>, WriteError> {
    let due = due.map_or(Value::Null, Value::Date);
    insert_row(
        w,
        s,
        2,
        &mut [
            Value::Null,
            Value::Id(list),
            Value::text(title),
            due,
            Value::Bool(false),
        ],
        false,
    )
}

fn count(r: &impl Reader, tree: usize) -> usize {
    let mut n = 0;
    r.scan(tree, Bound::Unbounded, Bound::Unbounded, &mut |_, _| {
        n += 1;
        Ok(true)
    })
    .unwrap();
    n
}

fn row(r: &impl Reader, s: &Schema, ti: usize, id: u64) -> Option<Vec<Value>> {
    let mut buf = Vec::new();
    r.get(s.tables[ti].tree, &id_key(id), &mut buf)
        .unwrap()
        .then(|| s.tables[ti].layout.decode(&buf, id))
}

/// Les index d'une table contiennent exactement les clés déduites des lignes.
fn assert_indexes_consistent(r: &impl Reader, s: &Schema) {
    for t in &s.tables {
        let mut rows = Vec::new();
        r.scan(t.tree, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
            let id = u64::from_be_bytes(k.try_into().unwrap());
            rows.push((id, t.layout.decode(v, id)));
            Ok(true)
        })
        .unwrap();
        for idx in &t.indexes {
            let mut want = BTreeSet::new();
            let mut key = Vec::new();
            for (id, vals) in &rows {
                if index_key(idx, vals, *id, &mut key) {
                    want.insert((key.clone(), if idx.unique { id_key(*id).to_vec() } else { Vec::new() }));
                }
            }
            let mut got = BTreeSet::new();
            r.scan(idx.tree, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
                got.insert((k.to_vec(), v.to_vec()));
                Ok(true)
            })
            .unwrap();
            assert_eq!(got, want, "index {} of {}", idx.name, t.name);
        }
    }
}

#[test]
fn insert_read_update_delete() {
    let (s, dir) = (schema(), tmp("crud"));
    let store = open(&dir, &s);
    let (u, l, i) = store
        .write(true, |w| -> Result<_, WriteError> {
            let u = user(w, &s, "a@x.io")?.unwrap();
            let l = list(w, &s, u, "courses")?.unwrap();
            let i = item(w, &s, l, "pain", Some(20000))?.unwrap();
            Ok((u, l, i))
        })
        .unwrap();
    assert_eq!((u, l, i), (1, 1, 1));
    let r = store.read().unwrap();
    assert_eq!(
        row(&r, &s, 2, i).unwrap(),
        [
            Value::Id(1),
            Value::Id(1),
            Value::text("pain"),
            Value::Date(20000),
            Value::Bool(false)
        ]
    );
    assert_indexes_consistent(&r, &s);
    drop(r);

    store
        .write(true, |w| -> Result<_, WriteError> {
            let old = row(w, &s, 2, i).unwrap();
            let mut new = old.clone();
            new[2] = Value::text("lait");
            new[3] = Value::Null;
            update_row(w, &s, 2, i, &old, &new)
        })
        .unwrap();
    let r = store.read().unwrap();
    assert_eq!(row(&r, &s, 2, i).unwrap()[2], Value::text("lait"));
    assert_indexes_consistent(&r, &s);
    drop(r);

    assert!(store.write(true, |w| delete_row(w, &s, 2, i)).unwrap());
    assert!(!store.write(true, |w| delete_row(w, &s, 2, i)).unwrap());
    let r = store.read().unwrap();
    assert!(row(&r, &s, 2, i).is_none());
    assert_indexes_consistent(&r, &s);
}

#[test]
fn constraints() {
    let (s, dir) = (schema(), tmp("constraints"));
    let store = open(&dir, &s);
    store
        .write(true, |w| -> Result<(), WriteError> {
            let u = user(w, &s, "a@x.io")?.unwrap();
            let l = list(w, &s, u, "l")?.unwrap();
            let l2 = list(w, &s, u, "l2")?.unwrap();
            let a = item(w, &s, l, "a", None)?.unwrap();
            let b = item(w, &s, l, "b", None)?.unwrap();
            // unique
            assert_eq!(item(w, &s, l, "a", None), Err(WriteError::Unique(2, 0)));
            assert_eq!(user(w, &s, "a@x.io"), Err(WriteError::Unique(0, 0)));
            // même titre dans une autre liste : admis
            item(w, &s, l2, "a", None)?.unwrap();
            // on conflict do nothing
            let mut v = [
                Value::Null,
                Value::Id(l),
                Value::text("a"),
                Value::Null,
                Value::Bool(true),
            ];
            assert_eq!(insert_row(w, &s, 2, &mut v, true), Ok(None));
            // clé étrangère
            assert_eq!(item(w, &s, 999, "z", None), Err(WriteError::ForeignKey(2, 1)));
            // not null
            let mut v = [Value::Null, Value::Id(l), Value::Null, Value::Null, Value::Bool(true)];
            assert_eq!(insert_row(w, &s, 2, &mut v, false), Err(WriteError::NotNull(2, 2)));
            // unique à la mise à jour ; se réécrire soi-même est admis
            let old = row(w, &s, 2, b).unwrap();
            let mut new = old.clone();
            new[2] = Value::text("a");
            assert_eq!(update_row(w, &s, 2, b, &old, &new), Err(WriteError::Unique(2, 0)));
            new[2] = Value::text("b");
            new[4] = Value::Bool(true);
            update_row(w, &s, 2, b, &old, &new)?;
            // clé étrangère à la mise à jour
            let old = row(w, &s, 2, a).unwrap();
            let mut new = old.clone();
            new[1] = Value::Id(999);
            assert_eq!(update_row(w, &s, 2, a, &old, &new), Err(WriteError::ForeignKey(2, 1)));
            // identifiant fourni, puis le compteur le dépasse
            let mut v = [
                Value::Id(50),
                Value::Id(l),
                Value::text("c"),
                Value::Null,
                Value::Bool(false),
            ];
            assert_eq!(insert_row(w, &s, 2, &mut v, false), Ok(Some(50)));
            assert_eq!(
                insert_row(w, &s, 2, &mut v.clone(), false),
                Err(WriteError::Unique(2, 0))
            );
            assert_eq!(item(w, &s, l, "d", None), Ok(Some(51)));
            assert_indexes_consistent(w, &s);
            Ok(())
        })
        .unwrap();
}

#[test]
fn cascade_and_restrict() {
    let (s, dir) = (schema(), tmp("cascade"));
    let store = open(&dir, &s);
    store
        .write(true, |w| -> Result<(), WriteError> {
            let u = user(w, &s, "a@x.io")?.unwrap();
            let u2 = user(w, &s, "b@x.io")?.unwrap();
            let l = list(w, &s, u, "l")?.unwrap();
            let keep = list(w, &s, u2, "keep")?.unwrap();
            let mut first = 0;
            for n in 0..100 {
                let i = item(w, &s, l, &format!("t{n}"), Some(n))?.unwrap();
                if n == 0 {
                    first = i;
                }
            }
            item(w, &s, keep, "kept", None)?.unwrap();
            let note = insert_row(w, &s, 3, &mut [Value::Null, Value::Id(first), Value::text("n")], false)?.unwrap();
            // restrict : la note bloque l'élément, donc la liste, donc l'utilisateur
            let m = w.mark();
            assert_eq!(delete_row(w, &s, 0, u), Err(WriteError::ForeignKey(3, 1)));
            w.rollback_to(m)?;
            assert_eq!(count(w, s.tables[2].tree), 101);
            assert_indexes_consistent(w, &s);
            assert!(delete_row(w, &s, 3, note)?);
            assert!(delete_row(w, &s, 0, u)?);
            assert_eq!(count(w, s.tables[0].tree), 1);
            assert_eq!(count(w, s.tables[1].tree), 1);
            assert_eq!(count(w, s.tables[2].tree), 1);
            assert_indexes_consistent(w, &s);
            Ok(())
        })
        .unwrap();
}

#[test]
fn rollback_one_action_keeps_the_others() {
    let (s, dir) = (schema(), tmp("rollback"));
    let store = open(&dir, &s);
    store
        .write(true, |w| -> Result<(), WriteError> {
            // action 1 : réussit
            let u = user(w, &s, "a@x.io")?.unwrap();
            let l = list(w, &s, u, "l")?.unwrap();
            let a = item(w, &s, l, "a", Some(1))?.unwrap();
            // action 2 : écrit, modifie, supprime, puis échoue
            let m = w.mark();
            item(w, &s, l, "b", None)?;
            let old = row(w, &s, 2, a).unwrap();
            let mut new = old.clone();
            new[2] = Value::text("changed");
            update_row(w, &s, 2, a, &old, &new)?;
            delete_row(w, &s, 2, a)?;
            assert!(item(w, &s, l, "b", None).is_err());
            w.rollback_to(m)?;
            // action 3 : réussit, et l'identifiant 2 est réutilisé (compteur défait)
            assert_eq!(item(w, &s, l, "c", None)?, Some(2));
            Ok(())
        })
        .unwrap();
    let r = store.read().unwrap();
    assert_eq!(row(&r, &s, 2, 1).unwrap()[2], Value::text("a"));
    assert_eq!(row(&r, &s, 2, 2).unwrap()[2], Value::text("c"));
    assert_eq!(count(&r, s.tables[2].tree), 2);
    assert_indexes_consistent(&r, &s);
}

#[test]
fn failed_transaction_and_crash_leave_committed_state() {
    let (s, dir) = (schema(), tmp("crash"));
    let store = open(&dir, &s);
    store.write(true, |w| user(w, &s, "a@x.io")).unwrap();
    // Transaction en échec : rien n'est écrit.
    let res: Result<(), WriteError> = store.write(true, |w| {
        user(w, &s, "b@x.io")?;
        Err(WriteError::NotNull(0, 0))
    });
    assert!(res.is_err());
    // Arrêt brutal : le fichier est copié au milieu d'une transaction, comme
    // si le processus mourait là. La copie rouvre sur le dernier état validé.
    let copy = dir.join("copy.redb");
    store
        .write(true, |w| -> Result<(), WriteError> {
            for n in 0..2000 {
                user(w, &s, &format!("u{n}@x.io"))?;
            }
            std::fs::copy(dir.join("db.redb"), &copy).unwrap();
            // Le journal d'écriture fait partie des données (19 décembre
            // 2026) : l'arrêt brutal le laisse aussi.
            let wal = lingot_store::wal::path_of(&dir.join("db.redb"));
            if wal.exists() {
                std::fs::copy(&wal, lingot_store::wal::path_of(&copy)).unwrap();
            }
            Ok(())
        })
        .unwrap();
    let crashed = Store::open(&copy, &s.trees, 16 << 20).unwrap();
    let r = crashed.read().unwrap();
    assert_eq!(count(&r, s.tables[0].tree), 1);
    assert_indexes_consistent(&r, &s);
    // L'original, lui, a tout, et le garde à la réouverture.
    drop(store);
    let store = open(&dir, &s);
    let r = store.read().unwrap();
    assert_eq!(count(&r, s.tables[0].tree), 2001);
    assert_indexes_consistent(&r, &s);
}

#[test]
fn snapshot_isolation() {
    let (s, dir) = (schema(), tmp("snapshot"));
    let store = open(&dir, &s);
    store.write(true, |w| user(w, &s, "a@x.io")).unwrap();
    let before = store.read().unwrap();
    store.write(true, |w| user(w, &s, "b@x.io")).unwrap();
    assert_eq!(count(&before, s.tables[0].tree), 1);
    assert_eq!(count(&store.read().unwrap(), s.tables[0].tree), 2);
}

#[test]
fn csv_parser() {
    let mut out = Vec::new();
    parse_csv("a,b,c\r\n1,\"x, \"\"y\"\"\nz\",\n,,\nlast,1,2", |line, rec| {
        out.push((line, rec.to_vec()));
        Ok(())
    })
    .unwrap();
    assert_eq!(out.len(), 4);
    assert_eq!(
        out[1],
        // La ligne signalée est celle où l'enregistrement se termine.
        (3, vec!["1".to_string(), "x, \"y\"\nz".to_string(), String::new()])
    );
    assert_eq!(out[2].1, ["", "", ""]);
    assert_eq!(out[3], (5, vec!["last".to_string(), "1".to_string(), "2".to_string()]));
    assert!(parse_csv("a\n\"open", |_, _| Ok(())).is_err());
}

fn fake_hash(pw: &[String]) -> Vec<String> {
    pw.iter().map(|p| format!("hash({p})")).collect()
}

fn write_csv(dir: &std::path::Path, files: &[(&str, &str)]) -> PathBuf {
    let d = dir.join("csv");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    for (n, c) in files {
        std::fs::write(d.join(n), c).unwrap();
    }
    d
}

#[test]
fn import_csv() {
    let (s, dir) = (schema(), tmp("import"));
    let store = open(&dir, &s);
    let csv = write_csv(
        &dir,
        &[
            (
                "auth_user.csv",
                "id,email,password\n1,A@x.io,secret-1\n7,b@x.io,secret-7\n",
            ),
            (
                "lists.csv",
                "id,owner,name\n1,1,\"Courses, \"\"bio\"\"\"\n2,7,Travail\n",
            ),
            (
                "items.csv",
                "id,list,title,due,done\n10,1,pain,2026-12-04,true\n11,1,lait,,false\n12,2,pain,,\n",
            ),
        ],
    );
    let stats = import_dir(&store, &s, &csv, &fake_hash).unwrap();
    assert_eq!(
        stats,
        [
            ("auth_user".to_string(), 2),
            ("lists".to_string(), 2),
            ("items".to_string(), 3)
        ]
    );
    let r = store.read().unwrap();
    assert_indexes_consistent(&r, &s);
    assert_eq!(
        row(&r, &s, 0, 1).unwrap()[1],
        Value::text("a@x.io"),
        "e-mail en minuscules"
    );
    assert_eq!(row(&r, &s, 1, 1).unwrap()[2], Value::text("Courses, \"bio\""));
    assert_eq!(
        row(&r, &s, 2, 10).unwrap()[3..],
        [
            Value::Date(lingot_store::value::parse_date("2026-12-04").unwrap()),
            Value::Bool(true)
        ]
    );
    assert_eq!(
        row(&r, &s, 2, 12).unwrap()[3..],
        [Value::Null, Value::Bool(false)],
        "valeur par défaut"
    );
    let mut buf = Vec::new();
    assert!(r.get(lingot_store::schema::TREE_AUTH_PW, &id_key(7), &mut buf).unwrap());
    assert_eq!(buf, b"hash(secret-7)");
    drop(r);
    // Les compteurs dépassent les identifiants importés.
    let ids = store
        .write(true, |w| -> Result<_, WriteError> {
            Ok((user(w, &s, "c@x.io")?, item(w, &s, 1, "x", None)?))
        })
        .unwrap();
    assert_eq!(ids, (Some(8), Some(13)));
    // Reconstruction des index : même contenu.
    store.write(true, |w| rebuild_indexes(w, &s)).unwrap();
    assert_indexes_consistent(&store.read().unwrap(), &s);
}

#[test]
fn import_rejects_bad_data() {
    let s = schema();
    let cases: [(&[(&str, &str)], &str); 7] = [
        (
            &[("lists.csv", "id,owner,name\n1,9,x\n")],
            "references missing auth_user id 9",
        ),
        (
            &[("auth_user.csv", "id,email,password\n1,a@x.io,p\n2,A@X.io,p\n")],
            "violate unique (email)",
        ),
        (
            &[("auth_user.csv", "id,email,password\n1,a@x.io,p\n1,b@x.io,p\n")],
            "duplicate id 1",
        ),
        (
            &[("auth_user.csv", "id,email,nope\n1,a@x.io,p\n")],
            "unknown column `nope`",
        ),
        (
            &[("auth_user.csv", "id,email\n1\n")],
            "auth_user.csv:2: expected 2 fields, found 1",
        ),
        (
            &[("auth_user.csv", "id,email\nx,a@x.io\n")],
            "invalid value `x` for column `id`",
        ),
        (&[("auth_user.csv", "email\na@x.io\n")], "column `id` is missing"),
    ];
    for (n, (files, want)) in cases.iter().enumerate() {
        let dir = tmp(&format!("badimport{n}"));
        let store = open(&dir, &s);
        let csv = write_csv(&dir, files);
        let ImportError(msg) = import_dir(&store, &s, &csv, &fake_hash).unwrap_err();
        assert!(msg.contains(want), "{msg} / {want}");
    }
}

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

/// Opérations aléatoires comparées à un modèle naïf en mémoire. Une action sur
/// trois est défaite par le journal d'annulation.
#[test]
fn random_operations_match_a_naive_model() {
    let (s, dir) = (schema(), tmp("model"));
    let store = open(&dir, &s);
    let mut rng = Rng(0x9E3779B97F4A7C15);
    // Modèle : items par id -> (list, title, due, done)
    let mut model: BTreeMap<u64, (u64, String, Option<i32>, bool)> = BTreeMap::new();
    let lists: Vec<u64> = store
        .write(true, |w| -> Result<_, WriteError> {
            let u = user(w, &s, "a@x.io")?.unwrap();
            (0..4).map(|n| Ok(list(w, &s, u, &format!("l{n}"))?.unwrap())).collect()
        })
        .unwrap();
    for _batch in 0..40 {
        store
            .write(false, |w| -> Result<(), WriteError> {
                for _ in 0..25 {
                    let mark = w.mark();
                    let saved = model.clone();
                    for _ in 0..1 + rng.below(3) {
                        let l = lists[rng.below(4) as usize];
                        let title = format!("t{}", rng.below(30));
                        let due = (rng.below(3) > 0).then(|| rng.below(10) as i32 - 5);
                        match rng.below(4) {
                            0 | 1 => {
                                let dup = model.values().any(|m| m.0 == l && m.1 == title);
                                match item(w, &s, l, &title, due) {
                                    Ok(Some(id)) => {
                                        assert!(!dup);
                                        model.insert(id, (l, title, due, false));
                                    }
                                    Err(WriteError::Unique(2, 0)) => assert!(dup),
                                    other => panic!("{other:?}"),
                                }
                            }
                            2 => {
                                let Some((&id, m)) = model.iter().nth(rng.below(model.len().max(1) as u64) as usize)
                                else {
                                    continue;
                                };
                                let dup = model.iter().any(|(i, o)| *i != id && o.0 == l && o.1 == title);
                                let old = row(w, &s, 2, id).unwrap();
                                assert_eq!(old[2], Value::text(&m.1));
                                let new = vec![
                                    Value::Id(id),
                                    Value::Id(l),
                                    Value::text(&title),
                                    due.map_or(Value::Null, Value::Date),
                                    Value::Bool(true),
                                ];
                                match update_row(w, &s, 2, id, &old, &new) {
                                    Ok(()) => {
                                        assert!(!dup);
                                        model.insert(id, (l, title, due, true));
                                    }
                                    Err(WriteError::Unique(2, 0)) => assert!(dup),
                                    other => panic!("{other:?}"),
                                }
                            }
                            _ => {
                                let Some(&id) = model.keys().nth(rng.below(model.len().max(1) as u64) as usize) else {
                                    continue;
                                };
                                assert!(delete_row(w, &s, 2, id)?);
                                model.remove(&id);
                            }
                        }
                    }
                    if rng.below(3) == 0 {
                        w.rollback_to(mark)?;
                        model = saved;
                    }
                }
                Ok(())
            })
            .unwrap();
        let r = store.read().unwrap();
        assert_indexes_consistent(&r, &s);
        let t = &s.tables[2];
        let mut got = BTreeMap::new();
        r.scan(t.tree, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
            let id = u64::from_be_bytes(k.try_into().unwrap());
            let v = t.layout.decode(v, id);
            let (Value::Id(l), Value::Text(title), Value::Bool(done)) = (&v[1], &v[2], &v[4]) else {
                panic!()
            };
            let due = if let Value::Date(d) = v[3] { Some(d) } else { None };
            got.insert(id, (*l, title.to_string(), due, *done));
            Ok(true)
        })
        .unwrap();
        assert_eq!(got, model);
        // L'index (list, due) rend les lignes d'une liste triées par échéance, nuls à la fin.
        for &l in &lists {
            let idx = &t.indexes[1];
            let mut prefix = Vec::new();
            encode_key_part(&mut prefix, &idx.cols[0], &Value::Id(l));
            let end = prefix_end(&prefix).unwrap();
            let mut ids = Vec::new();
            r.scan(
                idx.tree,
                Bound::Included(&prefix),
                Bound::Excluded(&end),
                &mut |k, _| {
                    ids.push(u64::from_be_bytes(k[k.len() - 8..].try_into().unwrap()));
                    Ok(true)
                },
            )
            .unwrap();
            let mut want: Vec<(bool, Option<i32>, u64)> = model
                .iter()
                .filter(|(_, m)| m.0 == l)
                .map(|(id, m)| (m.2.is_none(), m.2, *id))
                .collect();
            want.sort();
            assert_eq!(ids, want.iter().map(|w| w.2).collect::<Vec<_>>());
        }
    }
    assert!(!model.is_empty());
}

/// Les tables écrites se lisent dans la transaction elle-même : ce qui a
/// vraiment reçu une écriture, cascade comprise, et rien de ce qui a été
/// défait ou ignoré.
#[test]
fn the_transaction_tells_which_tables_were_written() {
    use lingot_store::rows::take_written;
    const NONE: [usize; 0] = [];
    let (s, dir) = (schema(), tmp("written"));
    let store = open(&dir, &s);
    store
        .write(true, |w| -> Result<(), WriteError> {
            assert_eq!(take_written(w, &s), NONE);
            let u = user(w, &s, "a@x.io")?.unwrap();
            assert_eq!(take_written(w, &s), [0]);
            // Relevé une fois : le compte repart de zéro.
            w.forget_undo();
            assert_eq!(take_written(w, &s), NONE);
            // Conflit `unique` ignoré, suppression d'une ligne absente : rien.
            let mut dup = [Value::Null, Value::text("a@x.io"), Value::Ts(1)];
            assert_eq!(insert_row(w, &s, 0, &mut dup, true)?, None);
            assert!(!delete_row(w, &s, 2, 999)?);
            assert_eq!(take_written(w, &s), NONE);
            // Écriture défaite : rien.
            let m = w.mark();
            list(w, &s, u, "undone")?.unwrap();
            w.rollback_to(m)?;
            assert_eq!(take_written(w, &s), NONE);
            // Journal oublié avant le relevé : l'écriture compte encore.
            let l = list(w, &s, u, "l")?.unwrap();
            w.forget_undo();
            assert_eq!(take_written(w, &s), [1]);
            let i = item(w, &s, l, "t", None)?.unwrap();
            w.forget_undo();
            assert_eq!(take_written(w, &s), [2]);
            // Une ligne modifiée.
            let old = row(w, &s, 2, i).unwrap();
            let mut new = old.clone();
            new[2] = Value::text("changed");
            update_row(w, &s, 2, i, &old, &new)?;
            w.forget_undo();
            assert_eq!(take_written(w, &s), [2]);
            // Cascade : le compte emporte ses listes et leurs éléments.
            assert!(delete_row(w, &s, 0, u)?);
            assert_eq!(take_written(w, &s), [0, 1, 2]);
            Ok(())
        })
        .unwrap();
}

/// Rapport n° 40 : un compteur en retard sur les lignes (fichier abîmé) ne
/// fait pas écraser une ligne : l'insertion échoue et la ligne reste.
#[test]
fn a_lagging_counter_never_overwrites_a_row() {
    let (s, dir) = (schema(), tmp("lagging-counter"));
    let store = open(&dir, &s);
    let (u, l) = store
        .write(true, |w| -> Result<(u64, u64), WriteError> {
            let u = user(w, &s, "a@x.io")?.unwrap();
            let l = list(w, &s, u, "first")?.unwrap();
            list(w, &s, u, "second")?.unwrap();
            Ok((u, l))
        })
        .unwrap();
    let key = format!("seq:{}", s.tables[1].name);
    store
        .write(true, |w| {
            w.put(lingot_store::schema::TREE_META, key.as_bytes(), &l.to_le_bytes())
        })
        .unwrap();
    let res = store.write(true, |w| list(w, &s, u, "third"));
    assert!(matches!(res, Err(WriteError::Store(_))), "{res:?}");
    let r = store.read().unwrap();
    assert_eq!(row(&r, &s, 1, l).unwrap()[2], Value::text("first"));
}

/// 13 décembre 2026 : la limite d'une colonne `text` se relève par
/// `max_bytes` ; baissée, elle ne rejuge pas une valeur qui ne change pas.
#[test]
fn a_text_column_keeps_what_its_limit_says() {
    use lingot_store::rows::{TEXT_LIMIT_BYTES, TEXT_MAX_BYTES};
    assert_eq!((TEXT_MAX_BYTES, TEXT_LIMIT_BYTES), (1 << 20, 16 << 20));
    let (mut s, dir) = (schema(), tmp("text-limit"));
    let store = open(&dir, &s);
    let note = |w: &WriteTx, s: &Schema, item: u64, n: usize| {
        insert_row(
            w,
            s,
            3,
            &mut [Value::Null, Value::Id(item), Value::text(&"x".repeat(n))],
            false,
        )
    };
    let i = store
        .write(true, |w| -> Result<_, WriteError> {
            let u = user(w, &s, "a@x.io")?.unwrap();
            let l = list(w, &s, u, "courses")?.unwrap();
            Ok(item(w, &s, l, "pain", None)?.unwrap())
        })
        .unwrap();
    // Sans déclaration : 1 Mio, pas un octet de plus.
    assert_eq!(s.tables[3].cols[2].text_limit(), TEXT_MAX_BYTES);
    store
        .write(true, |w| note(w, &s, i, TEXT_MAX_BYTES).map(|_| ()))
        .unwrap();
    let e = store
        .write(true, |w| note(w, &s, i, TEXT_MAX_BYTES + 1).map(|_| ()))
        .unwrap_err();
    assert!(
        matches!(&e, WriteError::TooLarge(c, got, max, true)
            if &**c == "notes.body" && *got == TEXT_MAX_BYTES + 1 && *max == TEXT_MAX_BYTES),
        "{e:?}"
    );
    // Relevée à 3 Mio : la même écriture passe, la suivante non.
    s.tables[3].cols[2].max_bytes = Some(3 << 20);
    let big = store.write(true, |w| note(w, &s, i, 3 << 20)).unwrap().unwrap();
    let e = store
        .write(true, |w| note(w, &s, i, (3 << 20) + 1).map(|_| ()))
        .unwrap_err();
    assert!(
        matches!(&e, WriteError::TooLarge(_, _, max, true) if *max == 3 << 20),
        "{e:?}"
    );
    // Baissée à 2 Mio : la ligne de 3 Mio se lit, une autre colonne
    // s'écrit, la valeur elle-même ne se remplace que par une plus courte.
    s.tables[3].cols[2].max_bytes = Some(2 << 20);
    let r = store.read().unwrap();
    let old = row(&r, &s, 3, big).unwrap();
    drop(r);
    assert!(matches!(&old[2], Value::Text(t) if t.len() == 3 << 20));
    store
        .write(true, |w| update_row(w, &s, 3, big, &old, &old.clone()))
        .unwrap();
    let mut longer = old.clone();
    longer[2] = Value::text(&"y".repeat(3 << 20));
    let e = store
        .write(true, |w| update_row(w, &s, 3, big, &old, &longer))
        .unwrap_err();
    assert!(
        matches!(&e, WriteError::TooLarge(_, _, max, true) if *max == 2 << 20),
        "{e:?}"
    );
    let mut shorter = old.clone();
    shorter[2] = Value::text(&"y".repeat(2 << 20));
    store
        .write(true, |w| update_row(w, &s, 3, big, &old, &shorter))
        .unwrap();
}

#[test]
fn import_refuses_a_text_over_the_limit_of_its_column() {
    let mut s = schema();
    let body = "z".repeat((1 << 20) + 1);
    let files = [
        ("auth_user.csv", "id,email,password\n1,a@x.io,p\n".to_string()),
        ("lists.csv", "id,owner,name\n1,1,x\n".to_string()),
        ("items.csv", "id,list,title,due,done\n1,1,t,,false\n".to_string()),
        ("notes.csv", format!("id,item,body\n1,1,{body}\n")),
    ];
    let files: Vec<(&str, &str)> = files.iter().map(|f| (f.0, f.1.as_str())).collect();
    let dir = tmp("import-text-limit");
    let csv = write_csv(&dir, &files);
    let store = open(&dir, &s);
    let err = match import_dir(&store, &s, &csv, &fake_hash) {
        Err(ImportError(m)) => m,
        other => panic!("{:?}", other.map(|_| ())),
    };
    for part in [
        "notes.csv:2",
        "1048577 bytes",
        "column `body`",
        "1048576 bytes at most",
        "`body text max_bytes <n>` (at most 16777216)",
        "`file`",
        "nothing was imported",
    ] {
        assert!(err.contains(part), "`{part}` is missing: {err}");
    }
    // La limite relevée dans le schéma : le même dossier s'importe.
    s.tables[3].cols[2].max_bytes = Some(2 << 20);
    let dir = tmp("import-text-limit-raised");
    let csv = write_csv(&dir, &files);
    let store = open(&dir, &s);
    assert!(import_dir(&store, &s, &csv, &fake_hash).is_ok());
}

//! Rapport n° 39 (8 décembre 2026, testeur) : contre-essai de l'import en
//! une seule transaction (rapport n° 38). Un refus tardif ne doit rien
//! laisser, un ré-import après refus doit réussir, et aucune valeur du
//! dossier importé ne doit faire paniquer l'import ni l'application.

#![cfg(unix)]

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::run_action_operator;
use lingot_store::import::import_dir;
use lingot_store::migrate::{Mode, sync};
use lingot_store::rows::peek_id;
use lingot_store::schema::{TREE_AUTH_PW, TREE_META};
use lingot_store::{Reader, Store};
use std::ops::Bound;
use std::path::{Path, PathBuf};

const TOML: &str = "name = \"imp\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/i.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table parents (id id primary key, name text not null, unique (name));
table links (
  id id primary key,
  a id not null references parents(id) on delete cascade,
  b id not null references parents(id) on delete cascade,
  unique (a, b)
);
action add_parent(name text) as
begin insert into parents (name) values (:name); end;
policy add_parent: operator;
page \"/login\" () render \"login.html\";
";

fn program() -> Program {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.to_string())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lingot-rapport39-import-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("csv")).unwrap();
    d
}

fn open(path: &Path, p: &Program) -> Store {
    let store = Store::open(path, &p.schema.trees, 16 << 20).unwrap();
    sync(&store, &p.schema, &p.migrations, Mode::Refuse).unwrap();
    store
}

fn hash(pw: &[String]) -> Vec<String> {
    pw.to_vec()
}

fn count(store: &Store, tree: usize) -> usize {
    let r = store.read().unwrap();
    let mut n = 0;
    r.scan(tree, Bound::Unbounded, Bound::Unbounded, &mut |_, _| {
        n += 1;
        Ok(true)
    })
    .unwrap();
    n
}

fn table<'a>(p: &'a Program, name: &str) -> &'a lingot_store::TableDef {
    &p.schema.tables[p.schema.table(name).unwrap()]
}

/// Tout ce qu'un import peut écrire : lignes et index des deux tables,
/// mots de passe, compteurs, date d'import.
fn snapshot(store: &Store, p: &Program) -> Vec<String> {
    let mut out = Vec::new();
    for name in ["parents", "links", "auth_user"] {
        let t = table(p, name);
        out.push(format!("{name}: rows {}", count(store, t.tree)));
        for (i, ix) in t.indexes.iter().enumerate() {
            out.push(format!("{name}: index {i} {}", count(store, ix.tree)));
        }
        out.push(format!(
            "{name}: next id {}",
            peek_id(&store.read().unwrap(), t).unwrap()
        ));
    }
    out.push(format!("passwords {}", count(store, TREE_AUTH_PW)));
    let r = store.read().unwrap();
    let mut buf = Vec::new();
    out.push(format!(
        "imported_at {}",
        r.get(TREE_META, b"imported_at", &mut buf).unwrap()
    ));
    out
}

fn write(d: &Path, file: &str, text: &str) {
    std::fs::write(d.join("csv").join(file), text).unwrap();
}

/// Piste sans défaut : une clé étrangère manquante, relevée après que les
/// deux tables (et les comptes, mots de passe compris) sont écrits, ne
/// laisse rien ; le dossier corrigé s'importe ensuite dans la même base.
#[test]
fn a_late_foreign_key_refusal_leaves_nothing_and_a_corrected_import_succeeds() {
    let p = program();
    let d = dir("fk");
    let store = open(&d.join("a.redb"), &p);
    let before = snapshot(&store, &p);
    write(&d, "auth_user.csv", "id,email,password\n7,a@example.test,secret-1234\n");
    write(&d, "parents.csv", "id,name\n1,one\n2,two\n");
    write(&d, "links.csv", "id,a,b\n1,1,2\n2,1,99\n");
    let e = import_dir(&store, &p.schema, &d.join("csv"), &hash).unwrap_err().0;
    assert!(e.contains("references missing parents id 99"), "{e}");
    assert_eq!(snapshot(&store, &p), before, "a refused import left something");
    write(&d, "links.csv", "id,a,b\n1,1,2\n2,2,1\n");
    let stats = import_dir(&store, &p.schema, &d.join("csv"), &hash).unwrap();
    assert!(stats.contains(&("links".to_string(), 2)), "{stats:?}");
    assert_eq!(count(&store, table(&p, "parents").tree), 2);
    assert_eq!(count(&store, TREE_AUTH_PW), 1);
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

/// Piste sans défaut : un doublon `unique` dans la dernière table, après
/// des tables déjà écrites, ne laisse rien.
#[test]
fn a_late_unique_refusal_leaves_nothing() {
    let p = program();
    let d = dir("unique");
    let store = open(&d.join("a.redb"), &p);
    let before = snapshot(&store, &p);
    write(&d, "parents.csv", "id,name\n1,one\n2,two\n");
    write(&d, "links.csv", "id,a,b\n1,1,2\n2,1,2\n");
    let e = import_dir(&store, &p.schema, &d.join("csv"), &hash).unwrap_err().0;
    assert!(e.contains("unique"), "{e}");
    assert_eq!(snapshot(&store, &p), before);
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

/// Piste sans défaut : la deuxième colonne `references` (`b`), qui n'ouvre
/// aucun index déclaré (`unique (a, b)` commence par `a`), est contrôlée
/// elle aussi.
#[test]
fn a_dangling_reference_in_a_second_column_is_refused() {
    let p = program();
    let d = dir("second");
    let store = open(&d.join("a.redb"), &p);
    write(&d, "parents.csv", "id,name\n1,one\n");
    write(&d, "links.csv", "id,a,b\n1,1,42\n");
    let e = import_dir(&store, &p.schema, &d.join("csv"), &hash).unwrap_err().0;
    assert!(e.contains("references missing parents id 42"), "{e}");
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

/// Piste sans défaut : un refus dans une base qui a déjà des lignes ne
/// touche pas ces lignes.
#[test]
fn a_refused_import_into_a_filled_store_keeps_its_rows() {
    let p = program();
    let d = dir("filled");
    let store = open(&d.join("a.redb"), &p);
    let act = &p.actions[p.action("add_parent").unwrap()];
    store
        .write(true, |w| {
            run_action_operator(&p.schema, w, act, vec![Value::text("first")], 0, 0)
        })
        .unwrap();
    let before = snapshot(&store, &p);
    write(&d, "parents.csv", "id,name\n5,five\n");
    write(&d, "links.csv", "id,a,b\n1,5,77\n");
    assert!(import_dir(&store, &p.schema, &d.join("csv"), &hash).is_err());
    assert_eq!(snapshot(&store, &p), before);
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

/// Gravité : moyenne (robustesse ; l'import est un outil d'opérateur, mais
/// son dossier peut venir d'ailleurs). Le rapport n° 38 a borné la
/// référence de fichier `u64::MAX` ; l'identifiant de ligne `u64::MAX`
/// (`18446744073709551615`, accepté par `parse_text` : vingt chiffres)
/// fait toujours déborder `bump_counter` (`max_id + 1`, rows.rs) :
/// panique « attempt to add with overflow » en construction de mise au
/// point, et en release (`panic = "abort"` mais sans contrôle de
/// débordement) le compteur `seq:<table>` revient à 0 : la ligne suivante
/// prend l'identifiant 0, puis 1, 2... déjà pris par les lignes importées.
///
/// Correction proposée : refuser à l'import un identifiant supérieur à
/// `u64::MAX - 1` (ou à une borne raisonnable, 2^53 pour rester exact en
/// JSON), avec une erreur `{file}:{line}: invalid value` ; et calculer
/// `max_id.saturating_add(1)` dans `bump_counter`, `next.checked_add(1)`
/// dans `next_id` (erreur plutôt que repli).
#[test]
#[ignore = "rapport 39 : défaut à corriger"]
fn the_largest_row_id_is_refused_without_overflow() {
    let p = program();
    let d = dir("maxid");
    let store = open(&d.join("a.redb"), &p);
    write(&d, "parents.csv", &format!("id,name\n{},max\n", u64::MAX));
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        import_dir(&store, &p.schema, &d.join("csv"), &hash).map_err(|e| e.0)
    }));
    let out = res.expect("import panicked on id u64::MAX");
    assert!(out.is_err(), "id u64::MAX accepted");
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

/// Même cause, un cran plus bas : l'identifiant `u64::MAX - 1` s'importe
/// (compteur à `u64::MAX`) ; dès la première insertion, `next_id` déborde
/// en relevant le compteur (`next + 1`, rows.rs:93) : panique dans une
/// action ordinaire (le fil d'écriture du serveur) en mise au point ; en
/// release, la ligne prend `u64::MAX`, le compteur revient à 0, et les
/// insertions suivantes prennent 0, 1, 2... (relevé en mise au point
/// seulement ; le comportement release est déduit du code). Attendu : une
/// erreur, pas une panique.
#[test]
#[ignore = "rapport 39 : défaut à corriger"]
fn inserting_past_the_largest_id_fails_without_panic() {
    let p = program();
    let d = dir("nearmax");
    let store = open(&d.join("a.redb"), &p);
    write(&d, "parents.csv", &format!("id,name\n{},near\n", u64::MAX - 1));
    if import_dir(&store, &p.schema, &d.join("csv"), &hash).is_err() {
        // Refusé à l'import : le défaut est corrigé à la source.
        return;
    }
    let act = &p.actions[p.action("add_parent").unwrap()];
    let mut results = Vec::new();
    for name in ["x", "y"] {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            store
                .write(true, |w| {
                    run_action_operator(&p.schema, w, act, vec![Value::text(name)], 0, 0)
                })
                .map(|_| ())
                .map_err(|e| format!("{e:?}"))
        }));
        results.push(r.is_ok());
    }
    assert!(results.iter().all(|ok| *ok), "an insertion panicked: {results:?}");
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

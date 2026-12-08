//! Rapport n° 40 (8 décembre 2026, testeur) : contre-essai de la borne des
//! identifiants (`MAX_ID`, rapport n° 39) sur les autres chemins qui posent
//! un identifiant ou un compteur : écriture par une action d'une colonne
//! `id` sans `references`, aller-retour export / import, identifiant nul,
//! restauration d'une sauvegarde.

#![cfg(unix)]

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::run_action_operator;
use lingot_store::Store;
use lingot_store::backup::restore;
use lingot_store::export::export_closed;
use lingot_store::import::import_dir;
use lingot_store::migrate::{Mode, sync};
use lingot_store::rows::{MAX_ID, peek_id};
use lingot_store::schema::TREE_META;
use std::path::{Path, PathBuf};

const TOML: &str = "name = \"ids40\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/i.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table parents (id id primary key, name text not null, ext id, unique (name));
action add_parent(name text, ext id = null) as
begin insert into parents (name, ext) values (:name, :ext); end;
policy add_parent: operator;
view parent_count() returns one as select count(*) as n from parents p where p.id = 1;
policy parent_count: public;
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
    let d = std::env::temp_dir().join(format!("lingot-rapport40-ids-{}-{name}", std::process::id()));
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

fn add(store: &Store, p: &Program, name: &str, ext: Value) -> Result<Vec<Value>, lingot_exec::ExecError> {
    let act = &p.actions[p.action("add_parent").unwrap()];
    store.write(true, |w| {
        run_action_operator(&p.schema, w, act, vec![Value::text(name), ext], 0, 0)
    })
}

/// Défaut : une colonne `id` sans `references` reçoit d'une action une
/// valeur au-delà de `MAX_ID` (l'API lit un `id` sur 64 bits). L'export la
/// recopie, et `lingot import` de cet export la refuse : l'application a
/// écrit une donnée qui rend son propre export inimportable. L'un ou
/// l'autre doit céder : l'écriture refusée, ou l'aller-retour réussi.
#[test]
#[ignore = "rapport 40 : défaut à corriger"]
fn an_id_value_past_the_bound_written_by_an_action_survives_export_and_import() {
    let p = program();
    let d = dir("roundtrip");
    let data = d.join("a.redb");
    let store = open(&data, &p);
    let wrote = add(&store, &p, "far", Value::Id(MAX_ID + 1));
    drop(store);
    if wrote.is_err() {
        // L'écriture est refusée : la borne tient.
        let _ = std::fs::remove_dir_all(&d);
        return;
    }
    let out = d.join("export");
    export_closed(&data, &p.schema, &out).unwrap();
    let store2 = open(&d.join("b.redb"), &p);
    let back = import_dir(&store2, &p.schema, &out, &hash);
    drop(store2);
    let _ = std::fs::remove_dir_all(&d);
    assert!(
        back.is_ok(),
        "the export of the application's own data is refused: {}",
        back.unwrap_err().0
    );
}

/// Défaut : `lingot import` admet l'identifiant `0`. Le code tient
/// pourtant `0` pour « aucun identifiant » (travaux par lots et d'effets :
/// « un identifiant de ligne n'est jamais nul », `json_id` rend `null`
/// pour `0`) : un compte `0` y perd son identité.
#[test]
#[ignore = "rapport 40 : défaut à corriger"]
fn the_id_zero_is_refused_at_import() {
    let p = program();
    let d = dir("zero");
    let store = open(&d.join("a.redb"), &p);
    std::fs::write(d.join("csv/parents.csv"), "id,name\n0,zero\n").unwrap();
    let res = import_dir(&store, &p.schema, &d.join("csv"), &hash);
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
    assert!(res.is_err(), "the id 0 was imported");
}

/// Même chose pour le compte : `auth_user` d'identifiant `0`.
#[test]
#[ignore = "rapport 40 : défaut à corriger"]
fn the_account_zero_is_refused_at_import() {
    let p = program();
    let d = dir("zero-account");
    let store = open(&d.join("a.redb"), &p);
    std::fs::write(d.join("csv/auth_user.csv"), "id,email\n0,zero@example.com\n").unwrap();
    let res = import_dir(&store, &p.schema, &d.join("csv"), &hash);
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
    assert!(res.is_err(), "the account 0 was imported");
}

/// Un compteur de manifeste à `0` (« rien n'a jamais été attribué ») ne
/// fait pas reculer le compteur sous les lignes importées.
#[test]
fn a_manifest_counter_of_zero_keeps_the_counter_past_the_rows() {
    let p = program();
    let d = dir("manifest-zero");
    let store = open(&d.join("a.redb"), &p);
    std::fs::write(d.join("csv/parents.csv"), "id,name,ext\n5,five,\n").unwrap();
    std::fs::write(d.join("csv/lingot-export.csv"), "table,rows,next_id\nparents,1,0\n").unwrap();
    let res = import_dir(&store, &p.schema, &d.join("csv"), &hash);
    if res.is_ok() {
        let t = &p.schema.tables[p.schema.table("parents").unwrap()];
        assert!(peek_id(&store.read().unwrap(), t).unwrap() > 5);
        add(&store, &p, "six", Value::Null).unwrap();
    }
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

/// Défaut : `lingot restore` contrôle chaque ligne d'une sauvegarde, mais
/// pas le compteur d'une table. Une sauvegarde dont le compteur est en
/// retard sur ses lignes (fichier abîmé ou fabriqué) est restaurée ; le
/// premier `insert` reprend alors l'identifiant d'une ligne existante et
/// l'écrase (sans contrôle d'existence pour un identifiant attribué).
#[test]
#[ignore = "rapport 40 : défaut à corriger"]
fn a_backup_whose_counter_lags_its_rows_is_refused_or_repaired() {
    let p = program();
    let d = dir("restore-lag");
    let src = d.join("src.redb");
    let store = open(&src, &p);
    add(&store, &p, "one", Value::Null).unwrap();
    add(&store, &p, "two", Value::Null).unwrap();
    // Le compteur recule à 1 (fichier abîmé).
    store
        .write(true, |w| w.put(TREE_META, b"seq:parents", &1u64.to_le_bytes()))
        .unwrap();
    drop(store);
    let data = d.join("data.redb");
    let restored = restore(&src, &data, &p.schema);
    if restored.is_err() {
        let _ = std::fs::remove_dir_all(&d);
        return;
    }
    let store = open(&data, &p);
    let third = add(&store, &p, "three", Value::Null);
    let t = &p.schema.tables[p.schema.table("parents").unwrap()];
    let rows: Result<u64, lingot_store::StoreError> = store.write(false, |w| w.len(t.tree));
    let rows = rows.ok();
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
    assert!(
        third.is_err() || rows == Some(3),
        "the insertion after the restore overwrote a row (rows: {rows:?})"
    );
}

/// Défaut : `lingot restore` admet un compteur au-delà de `MAX_ID + 1`,
/// que `lingot import` refuse dans un manifeste. La table restaurée
/// n'accepte plus aucune ligne.
#[test]
#[ignore = "rapport 40 : défaut à corriger"]
fn a_backup_whose_counter_is_past_the_bound_is_refused() {
    let p = program();
    let d = dir("restore-far");
    let src = d.join("src.redb");
    let store = open(&src, &p);
    add(&store, &p, "one", Value::Null).unwrap();
    store
        .write(true, |w| w.put(TREE_META, b"seq:parents", &u64::MAX.to_le_bytes()))
        .unwrap();
    drop(store);
    let res = restore(&src, &d.join("data.redb"), &p.schema);
    let _ = std::fs::remove_dir_all(&d);
    assert!(res.is_err(), "a counter past the largest identifier was restored");
}

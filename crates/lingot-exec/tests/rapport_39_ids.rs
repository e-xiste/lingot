//! Rapport n° 39 (8 décembre 2026) : la borne des identifiants de ligne.
//! L'import refuse tout identifiant au-delà de `MAX_ID` (2^53 - 1) ; une
//! table dont le compteur atteint la borne refuse l'insertion suivante par
//! une erreur, sans panique ni débordement.

#![cfg(unix)]

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::run_action_operator;
use lingot_store::Store;
use lingot_store::import::import_dir;
use lingot_store::migrate::{Mode, sync};
use lingot_store::rows::{MAX_ID, peek_id};
use std::path::PathBuf;

const TOML: &str = "name = \"ids\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/i.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table parents (id id primary key, name text not null, unique (name));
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
    let d = std::env::temp_dir().join(format!("lingot-rapport39-ids-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("csv")).unwrap();
    d
}

fn hash(pw: &[String]) -> Vec<String> {
    pw.to_vec()
}

#[test]
fn an_id_past_the_bound_is_refused_at_import() {
    let p = program();
    let d = dir("past");
    let store = Store::open(&d.join("a.redb"), &p.schema.trees, 16 << 20).unwrap();
    sync(&store, &p.schema, &p.migrations, Mode::Refuse).unwrap();
    std::fs::write(d.join("csv/parents.csv"), format!("id,name\n{},past\n", MAX_ID + 1)).unwrap();
    let err = import_dir(&store, &p.schema, &d.join("csv"), &hash).unwrap_err();
    assert!(err.0.contains("an identifier is at most"), "{}", err.0);
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_insertion_after_the_largest_id_fails_without_panic() {
    let p = program();
    let d = dir("last");
    let store = Store::open(&d.join("a.redb"), &p.schema.trees, 16 << 20).unwrap();
    sync(&store, &p.schema, &p.migrations, Mode::Refuse).unwrap();
    std::fs::write(d.join("csv/parents.csv"), format!("id,name\n{MAX_ID},last\n")).unwrap();
    import_dir(&store, &p.schema, &d.join("csv"), &hash).unwrap();
    let act = &p.actions[p.action("add_parent").unwrap()];
    let t = &p.schema.tables[p.schema.table("parents").unwrap()];
    for name in ["x", "y"] {
        let r = store.write(true, |w| {
            run_action_operator(&p.schema, w, act, vec![Value::text(name)], 0, 0)
        });
        assert!(r.is_err(), "an insertion past the bound succeeded");
    }
    // Le compteur n'a pas bougé : la borne tient.
    assert_eq!(peek_id(&store.read().unwrap(), t).unwrap(), MAX_ID + 1);
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_manifest_counter_past_the_bound_is_refused() {
    let p = program();
    let d = dir("manifest");
    let store = Store::open(&d.join("a.redb"), &p.schema.trees, 16 << 20).unwrap();
    sync(&store, &p.schema, &p.migrations, Mode::Refuse).unwrap();
    std::fs::write(d.join("csv/parents.csv"), "id,name\n1,one\n").unwrap();
    std::fs::write(
        d.join("csv/lingot-export.csv"),
        format!("table,rows,next_id\nparents,1,{}\n", u64::MAX),
    )
    .unwrap();
    let err = import_dir(&store, &p.schema, &d.join("csv"), &hash).unwrap_err();
    assert!(err.0.contains("past the largest identifier"), "{}", err.0);
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

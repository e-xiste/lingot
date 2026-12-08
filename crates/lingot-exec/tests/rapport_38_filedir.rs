//! Rapport 38 (8 décembre 2026) : import et export des fichiers téléversés.
//!
//! Défauts relevés par relecture, démontrés ici (tests ignorés tant qu'ils
//! ne sont pas corrigés).

#![cfg(unix)]

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::run_action_operator;
use lingot_store::export::export_closed;
use lingot_store::import::import_dir_limited;
use lingot_store::migrate::{Mode, sync};
use lingot_store::schema::TREE_FILES;
use lingot_store::value::FileValue;
use lingot_store::{Reader, Store};
use std::ops::Bound;
use std::path::{Path, PathBuf};

const TOML: &str = "name = \"pics\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/p.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table profiles (id id primary key, handle text not null, avatar file);
action add_profile(handle text, avatar file = null) as
begin insert into profiles (handle, avatar) values (:handle, :avatar); end;
policy add_profile: operator;
page \"/login\" () render \"login.html\";
";

const MAX: usize = 1000;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really a png";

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
    let d = std::env::temp_dir().join(format!("lingot-rapport38-files-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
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

fn blobs(store: &Store) -> usize {
    let r = store.read().unwrap();
    let mut n = 0;
    r.scan(TREE_FILES, Bound::Unbounded, Bound::Unbounded, &mut |_, _| {
        n += 1;
        Ok(true)
    })
    .unwrap();
    n
}

fn rows(store: &Store, p: &Program) -> usize {
    let t = &p.schema.tables[p.schema.table("profiles").unwrap()];
    let r = store.read().unwrap();
    let mut n = 0;
    r.scan(t.tree, Bound::Unbounded, Bound::Unbounded, &mut |_, _| {
        n += 1;
        Ok(true)
    })
    .unwrap();
    n
}

/// Un export de deux profils, chacun avec son avatar.
fn exported(d: &Path, p: &Program) -> PathBuf {
    let a = d.join("a.redb");
    {
        let store = open(&a, p);
        let act = &p.actions[p.action("add_profile").unwrap()];
        for h in ["one", "two"] {
            let params = vec![Value::text(h), Value::File(Box::new(FileValue::received("a.png", PNG)))];
            store
                .write(true, |w| run_action_operator(&p.schema, w, act, params, 0, 0))
                .unwrap();
        }
    }
    let out = d.join("out");
    export_closed(&a, &p.schema, &out).unwrap();
    out
}

fn rewrite(path: &Path, from: &str, to: &str) {
    let s = std::fs::read_to_string(path).unwrap();
    assert!(s.contains(from), "{s}");
    std::fs::write(path, s.replace(from, to)).unwrap();
}

/// Défaut : `import_file_count` (contrôle global, après toutes les tables)
/// refuse l'import, mais chaque table a déjà été validée dans sa propre
/// transaction : les lignes et les contenus restent dans la base. Le message
/// dit « export again », et un nouvel import du bon export échoue alors sur
/// `import_file_ref` (référence déjà prise). Cas minimal : un export de deux
/// avatars dont une ligne du CSV a été vidée.
#[test]
#[ignore = "rapport 38 : défaut à corriger"]
fn a_refused_file_count_leaves_nothing_written() {
    let p = program();
    let d = dir("count");
    let out = exported(&d, &p);
    rewrite(&out.join("profiles.csv"), "two,files/2/a.png", "two,");
    let store = open(&d.join("b.redb"), &p);
    let e = import_dir_limited(&store, &p.schema, &out, &hash, MAX).unwrap_err().0;
    assert!(e.contains("import_file_count"), "{e}");
    assert_eq!(
        (rows(&store, &p), blobs(&store)),
        (0, 0),
        "a refused import left rows and file contents behind"
    );
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

/// Défaut : une référence `u64::MAX` dans le chemin d'un export
/// (`files/18446744073709551615/a.png`) passe `segments` et fait déborder
/// `reference + 1` dans `load_file` : panique en construction de mise au
/// point (`attempt to add with overflow`), compteur `seq.files` revenu à
/// `max(next, 0)` en release. Attendu : `import_file_path` (référence hors
/// bornes), comme pour `99999999999999999999`.
#[test]
#[ignore = "rapport 38 : défaut à corriger"]
fn the_largest_reference_is_refused_without_overflow() {
    let p = program();
    let d = dir("overflow");
    let out = exported(&d, &p);
    let max = u64::MAX.to_string();
    std::fs::create_dir_all(out.join(format!("files/{max}"))).unwrap();
    std::fs::write(out.join(format!("files/{max}/a.png")), PNG).unwrap();
    rewrite(
        &out.join("profiles.csv"),
        "files/2/a.png",
        &format!("files/{max}/a.png"),
    );
    let store = open(&d.join("b.redb"), &p);
    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        import_dir_limited(&store, &p.schema, &out, &hash, MAX)
    }));
    let e = got.expect("import panicked").unwrap_err().0;
    assert!(e.contains("import_file_path"), "{e}");
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

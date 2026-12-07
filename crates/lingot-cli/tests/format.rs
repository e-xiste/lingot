//! Format de données de la base, sur le vrai binaire : une base d'un format
//! plus récent est refusée par toute commande qui ouvre la base, avant toute
//! écriture ; une base sans format s'ouvre et le reçoit ; un arbre système
//! inconnu du modèle enregistré fait refuser.

#![cfg(unix)]

use lingot_store::format::{DATA_FORMAT, KEY_FORMAT};
use lingot_store::schema::{TREE_AUTH_TOKENS, TREE_AUTH_TOKENS_BY_USER, TREE_BATCHES, TREE_META};
use lingot_store::{Reader, Store, StoreError};
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const SOURCE: &str = "table notes (id id primary key, n int not null);\n";

struct AppDir(PathBuf);

impl Drop for AppDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl AppDir {
    fn new(name: &str) -> AppDir {
        let dir = std::env::temp_dir().join(format!("lingot-cli-format-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("app")).unwrap();
        // Port 8112 : celui réservé à ces essais, si un serveur démarrait à
        // tort (il est alors arrêté par son PID).
        std::fs::write(
            dir.join("app/lingot.toml"),
            "name = \"format\"\n[server]\nport = 8112\n[data]\npath = \"data/format.redb\"\n",
        )
        .unwrap();
        std::fs::write(dir.join("app/app.lingot"), SOURCE).unwrap();
        std::fs::create_dir_all(dir.join("rows")).unwrap();
        AppDir(dir)
    }

    fn data(&self) -> PathBuf {
        self.0.join("data/format.redb")
    }

    fn trees(&self) -> Vec<String> {
        lingot_web::load_program(&self.0.join("app")).unwrap().schema.trees
    }

    fn open(&self) -> Store {
        Store::open(&self.data(), &self.trees(), 16 << 20).unwrap()
    }
}

/// Lance `lingot <args>` dans le dossier de l'application. Une commande qui
/// ne rend pas la main en dix secondes (un serveur démarré à tort) reçoit
/// SIGTERM par son PID.
fn lingot(app: &AppDir, args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_lingot"))
        .args(args)
        .current_dir(&app.0)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > Duration::from_secs(10) {
            let _ = Command::new("kill").args(["-TERM", &child.id().to_string()]).status();
            let out = child.wait_with_output().unwrap();
            panic!(
                "`lingot {}` did not stop: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().unwrap()
}

/// Tout le contenu des arbres, dans l'ordre.
fn dump(store: &Store, trees: &[String]) -> Vec<(String, Vec<u8>, Vec<u8>)> {
    let r = store.read().unwrap();
    let mut out = Vec::new();
    for (i, name) in trees.iter().enumerate() {
        r.scan(i, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
            out.push((name.clone(), k.to_vec(), v.to_vec()));
            Ok(true)
        })
        .unwrap();
    }
    out
}

/// Écrit le format directement dans le fichier : `Store` refuserait de
/// l'ouvrir.
fn force_format(path: &Path, to: u64) {
    let db = redb::Database::create(path).unwrap();
    let w = db.begin_write().unwrap();
    {
        let mut t = w
            .open_table(redb::TableDefinition::<&[u8], &[u8]>::new("meta"))
            .unwrap();
        t.insert(KEY_FORMAT, to.to_le_bytes().as_slice()).unwrap();
    }
    w.commit().unwrap();
}

fn format_of(store: &Store) -> Option<u64> {
    let mut buf = Vec::new();
    let r = store.read().unwrap();
    r.get(TREE_META, KEY_FORMAT, &mut buf)
        .unwrap()
        .then(|| u64::from_le_bytes(buf.as_slice().try_into().unwrap()))
}

#[test]
fn a_data_file_of_a_newer_format_is_refused_by_every_command_and_left_as_it_was() {
    let app = AppDir::new("newer");
    let out = lingot(&app, &["migrate", "app"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    // Ce qu'un binaire plus récent aurait écrit : un jeton d'API et son
    // index, un travail par lots et son compteur, puis son format.
    let newer = DATA_FORMAT + 1;
    let trees = app.trees();
    let store = app.open();
    store
        .write(true, |w| -> Result<(), StoreError> {
            let user = 1u64.to_be_bytes();
            let hash = [7u8; 32];
            w.put(TREE_AUTH_TOKENS, &hash, &[&user[..], b"ci"].concat())?;
            w.put(TREE_AUTH_TOKENS_BY_USER, &[&user[..], &hash[..]].concat(), &[])?;
            w.put(TREE_BATCHES, &5u64.to_be_bytes(), b"a job of a newer binary")?;
            w.put(TREE_META, b"batches:pending", &1u64.to_le_bytes())?;
            w.put(TREE_META, KEY_FORMAT, &newer.to_le_bytes())
        })
        .unwrap();
    let before = dump(&store, &trees);
    store.close().unwrap();
    drop(store);

    for args in [
        &["serve", "app"][..],
        &["migrate", "app"],
        &["migrate", "app", "--dry-run"],
        &["dev", "app"],
        &["import", "app", "--dir", "rows"],
    ] {
        let out = lingot(&app, args);
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "lingot {}: {err}", args.join(" "));
        assert!(
            err.contains(&format!(
                "this data file has data format {newer}, newer than the data format of this lingot binary ({DATA_FORMAT})"
            )),
            "lingot {}: {err}",
            args.join(" ")
        );
        assert!(
            err.contains(&format!(
                "use a lingot binary of format {newer} or newer; no data was changed"
            )),
            "lingot {}: {err}",
            args.join(" ")
        );
    }

    // Remis au format de ce binaire par le test, le fichier n'a pas bougé :
    // ni arbre vidé, ni compteur recompté, ni arbre créé.
    force_format(&app.data(), DATA_FORMAT);
    let store = app.open();
    let mut after = dump(&store, &trees);
    for e in after.iter_mut() {
        if e.0 == "meta" && e.1 == KEY_FORMAT {
            e.2 = newer.to_le_bytes().to_vec();
        }
    }
    assert_eq!(after, before);
    store.close().unwrap();
}

#[test]
fn a_data_file_without_format_opens_and_receives_the_current_one() {
    let app = AppDir::new("unformatted");
    let out = lingot(&app, &["migrate", "app"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let store = app.open();
    assert_eq!(
        format_of(&store),
        Some(DATA_FORMAT),
        "a new data file is born at the current format"
    );
    // Comme une base écrite par un binaire d'avant le format.
    store.write(true, |w| w.del(TREE_META, KEY_FORMAT).map(|_| ())).unwrap();
    store.close().unwrap();
    drop(store);

    let out = lingot(&app, &["migrate", "app", "--dry-run"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let store = app.open();
    assert_eq!(format_of(&store), None, "--dry-run wrote the format");
    store.close().unwrap();
    drop(store);

    let out = lingot(&app, &["migrate", "app"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let store = app.open();
    assert_eq!(format_of(&store), Some(DATA_FORMAT));
    store.close().unwrap();
}

#[test]
fn an_unknown_system_tree_in_the_recorded_schema_is_refused_and_kept() {
    let app = AppDir::new("unknown");
    let out = lingot(&app, &["migrate", "app"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let trees = app.trees();
    let store = app.open();
    // Un binaire plus récent du même format (par erreur) a inscrit un arbre
    // système de plus dans le modèle.
    let mut model = Vec::new();
    assert!(
        store
            .read()
            .unwrap()
            .get(TREE_META, b"schema:model", &mut model)
            .unwrap()
    );
    model.extend_from_slice(b"tree auth/future\n");
    store
        .write(true, |w| w.put(TREE_META, b"schema:model", &model))
        .unwrap();
    let before = dump(&store, &trees);
    store.close().unwrap();
    drop(store);

    for args in [&["serve", "app"][..], &["migrate", "app"]] {
        let out = lingot(&app, args);
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "lingot {}: {err}", args.join(" "));
        assert!(err.contains("system tree(s) `auth/future`"), "{err}");
        assert!(err.contains("no data was changed"), "{err}");
    }
    let store = app.open();
    assert_eq!(dump(&store, &trees), before);
    store.close().unwrap();
}

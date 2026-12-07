//! Sauvegarde, contrôle et restauration d'une base.
//!
//! Une sauvegarde est une base redb neuve qui porte tous les arbres d'un
//! instantané : une transaction de lecture fige la base, et ses arbres sont
//! recopiés un à un. redb lit sans bloquer l'écrivain : pendant la copie, les
//! actions continuent d'écrire, et la copie ne voit aucune d'elles. Elle
//! emporte l'arbre `meta`, donc le format de données (`data:format`) et
//! l'empreinte du schéma (`schema:tables`, `schema:indexes`).
//!
//! La copie s'écrit dans un fichier temporaire du dossier de destination,
//! validée avec `fsync`, puis liée sous son nom (jamais par-dessus un fichier
//! existant) ; le dossier est synchronisé à son tour.
//!
//! La restauration ne se fait que base fermée : elle prend le verrou du
//! fichier de données (redb n'admet qu'un processus), contrôle la sauvegarde
//! (intégrité, format, schéma), garde l'ancienne base sous un autre nom et
//! met la sauvegarde à sa place d'un seul renommage.

use crate::db::{Store, StoreError};
use crate::format::{DATA_FORMAT, KEY_FORMAT, decode};
use crate::schema::{SYS_TREES, Schema, TREE_META};
use redb::{
    Database, DatabaseError, Durability, ReadTransaction, ReadableDatabase, ReadableTable, ReadableTableMetadata,
    TableDefinition, TableHandle,
};
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

type Bytes = &'static [u8];

fn def(name: &str) -> TableDefinition<'_, Bytes, Bytes> {
    TableDefinition::new(name)
}

/// Entrées recopiées par transaction de la copie. Les transactions
/// intermédiaires ne font pas de `fsync` ; la dernière le fait pour toutes.
const CHUNK: u64 = 100_000;

/// Cache de redb pour la base de la copie, et pour le contrôle d'une
/// sauvegarde : la copie écrit dans l'ordre des clés, un petit cache suffit.
const COPY_CACHE: usize = 64 << 20;

/// Un refus ou un échec de sauvegarde, de contrôle ou de restauration : un
/// code stable, ce qui s'est passé, quoi faire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupError {
    pub code: &'static str,
    pub message: String,
    pub fix: String,
}

impl BackupError {
    pub fn new(code: &'static str, message: impl Into<String>, fix: impl Into<String>) -> BackupError {
        BackupError {
            code,
            message: message.into(),
            fix: fix.into(),
        }
    }
}

impl std::fmt::Display for BackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "error[{}]: {}\n  fix: {}", self.code, self.message, self.fix)
    }
}

impl std::error::Error for BackupError {}

/// Code des échecs d'entrée-sortie ou de redb pendant une copie.
pub const STORAGE: &str = "backup_storage";

fn storage(e: impl std::fmt::Display) -> BackupError {
    BackupError::new(
        STORAGE,
        format!("storage error: {e}"),
        "check that the folders are readable and writable and that the disk is not full, then retry; no data was changed",
    )
}

impl From<StoreError> for BackupError {
    fn from(e: StoreError) -> Self {
        storage(e.0)
    }
}

macro_rules! from_redb {
    ($($t:ty),*) => {$(
        impl From<$t> for BackupError {
            fn from(e: $t) -> Self {
                storage(e)
            }
        }
    )*};
}
from_redb!(
    redb::TransactionError,
    redb::TableError,
    redb::StorageError,
    redb::CommitError,
    redb::SetDurabilityError,
    std::io::Error
);

/// Ce que contient une sauvegarde (ou une base).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Format de données inscrit ; 0 sans format.
    pub format: u64,
    /// Empreinte des tables (`schema:tables`), si la base en a une.
    pub tables_fp: Option<String>,
    /// Empreinte des index (`schema:indexes`).
    pub indexes_fp: Option<String>,
    /// Chaque arbre et son nombre d'entrées, dans l'ordre des noms.
    pub trees: Vec<(String, u64)>,
    /// Taille du fichier, en octets.
    pub bytes: u64,
}

impl Summary {
    /// Lignes des tables de l'application (`t/<table>`), par table.
    pub fn table_rows(&self) -> impl Iterator<Item = (&str, u64)> {
        self.trees
            .iter()
            .filter_map(|(name, n)| name.strip_prefix("t/").map(|t| (t, *n)))
    }

    /// Le schéma enregistré est-il celui de `schema` ?
    pub fn same_schema(&self, schema: &Schema) -> bool {
        let (tables, indexes) = schema.fingerprint();
        self.tables_fp.as_deref() == Some(tables.as_str()) && self.indexes_fp.as_deref() == Some(indexes.as_str())
    }
}

/// Une valeur texte de `meta`.
fn meta_text(t: &impl ReadableTable<Bytes, Bytes>, key: &[u8]) -> Result<Option<String>, BackupError> {
    Ok(t.get(key)?.map(|v| String::from_utf8_lossy(v.value()).into_owned()))
}

/// Relève format, empreintes et comptes d'un instantané.
fn summarize(txn: &ReadTransaction) -> Result<Summary, BackupError> {
    let meta = SYS_TREES[TREE_META];
    let mut s = Summary::default();
    match txn.open_table(def(meta)) {
        Ok(t) => {
            s.format = match t.get(KEY_FORMAT)? {
                None => 0,
                Some(v) => decode(v.value()).ok_or_else(|| {
                    BackupError::new(
                        "backup_format",
                        "the data format recorded in this file (`meta`, key `data:format`) is unreadable",
                        "use another backup; this file was not written by lingot or was changed since",
                    )
                })?,
            };
            s.tables_fp = meta_text(&t, b"schema:tables")?;
            s.indexes_fp = meta_text(&t, b"schema:indexes")?;
        }
        Err(redb::TableError::TableDoesNotExist(_)) => {
            return Err(BackupError::new(
                "backup_unreadable",
                "this file is a redb file without the `meta` tree: it is not a lingot data file",
                "give a file written by `lingot backup` or by the operator route `POST /_lingot/backup`",
            ));
        }
        Err(e) => return Err(e.into()),
    }
    for h in txn.list_tables()? {
        let name = h.name().to_string();
        let n = txn.open_table(def(&name))?.len()?;
        s.trees.push((name, n));
    }
    s.trees.sort();
    Ok(s)
}

/// Supprime le fichier temporaire d'une copie inachevée.
struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

static NONCE: AtomicU64 = AtomicU64::new(0);

/// Nom temporaire dans le dossier de `dest` : même système de fichiers, donc
/// un lien ou un renommage final sans recopie.
fn temp_beside(dest: &Path, what: &str) -> PathBuf {
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let n = NONCE.fetch_add(1, Ordering::Relaxed);
    dest.with_file_name(format!(".{name}.{what}-{}-{n}", std::process::id()))
}

/// Synchronise le dossier qui contient `path` : son entrée survit à une
/// coupure.
fn sync_dir(path: &Path) -> Result<(), BackupError> {
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    // Un dossier ne s'ouvre pas ainsi ailleurs qu'en Unix ; le renommage y
    // reste fait.
    if cfg!(unix) {
        std::fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

fn exists_refusal(dest: &Path) -> BackupError {
    BackupError::new(
        "backup_exists",
        format!("`{}` already exists; a backup never replaces a file", dest.display()),
        "give the name of a file that does not exist yet, or move the old one away first",
    )
}

/// Met `tmp`, complet et synchronisé, sous le nom `dest`, sans jamais
/// remplacer un fichier : un lien dur, qui échoue si `dest` existe, puis
/// la suppression du nom temporaire.
fn publish(tmp: &Path, dest: &Path) -> Result<(), BackupError> {
    match std::fs::hard_link(tmp, dest) {
        Ok(()) => {
            let _ = std::fs::remove_file(tmp);
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(exists_refusal(dest)),
        // Système de fichiers sans liens durs : renommage, après un dernier
        // contrôle.
        Err(_) => {
            if dest.exists() {
                return Err(exists_refusal(dest));
            }
            std::fs::rename(tmp, dest)?;
        }
    }
    sync_dir(dest)
}

/// Recopie l'instantané `src` dans une base neuve, au chemin `dest`, qui ne
/// doit pas exister.
pub fn copy_snapshot(src: &ReadTransaction, dest: &Path) -> Result<Summary, BackupError> {
    if dest.exists() {
        return Err(exists_refusal(dest));
    }
    if src.list_multimap_tables()?.next().is_some() {
        return Err(storage(
            "the data file holds a multimap table, which lingot never writes",
        ));
    }
    let mut summary = summarize(src)?;
    let tmp = TempFile(temp_beside(dest, "backup"));
    // Fichier neuf et vide : redb y crée une base.
    std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp.0)?;
    let mut builder = Database::builder();
    builder.set_cache_size(COPY_CACHE);
    let db = builder.create(&tmp.0).map_err(storage)?;
    for (name, _) in &summary.trees {
        let from = src.open_table(def(name))?;
        let mut after: Option<Vec<u8>> = None;
        loop {
            let mut txn = db.begin_write()?;
            txn.set_durability(Durability::None)?;
            let mut copied = 0;
            {
                let mut to = txn.open_table(def(name))?;
                let lo = match &after {
                    None => Bound::Unbounded,
                    Some(k) => Bound::Excluded(k.as_slice()),
                };
                for item in from.range((lo, Bound::<&[u8]>::Unbounded))? {
                    let (k, v) = item?;
                    to.insert(k.value(), v.value())?;
                    copied += 1;
                    if copied == CHUNK {
                        after = Some(k.value().to_vec());
                        break;
                    }
                }
            }
            txn.commit()?;
            if copied < CHUNK {
                break;
            }
        }
    }
    // Une validation durable rend durables toutes celles d'avant.
    let mut last = db.begin_write()?;
    last.set_durability(Durability::Immediate)?;
    last.commit()?;
    db.close().map_err(storage)?;
    std::fs::File::open(&tmp.0)?.sync_all()?;
    summary.bytes = std::fs::metadata(&tmp.0)?.len();
    publish(&tmp.0, dest)?;
    Ok(summary)
}

impl Store {
    /// Sauvegarde à chaud : un instantané de la base, recopié dans `dest`.
    /// Ne bloque ni les lectures ni l'écrivain ; tant que la copie dure,
    /// redb ne réutilise pas les pages libérées après l'instantané (le
    /// fichier de données peut grandir).
    pub fn backup(&self, dest: &Path) -> Result<Summary, BackupError> {
        let txn = self.begin_raw_read()?;
        copy_snapshot(&txn, dest)
    }
}

/// Le fichier de données est ouvert par un autre processus.
pub const IN_USE: &str = "data_file_in_use";

/// Une base tenue pour la sauvegarder ou la remplacer : son verrou exclut
/// tout serveur tant qu'elle est tenue.
enum Held {
    /// En lecture seule : rien n'est écrit dans le fichier, pas même son
    /// en-tête. Le cas d'une base fermée proprement.
    ReadOnly(redb::ReadOnlyDatabase),
    /// Base mal fermée (coupure, `kill -9`) : redb ne l'ouvre qu'en
    /// écriture, et la répare d'abord, comme `lingot serve` le ferait.
    Writer(Database),
}

impl Held {
    fn begin_read(&self) -> Result<ReadTransaction, redb::TransactionError> {
        match self {
            Held::ReadOnly(db) => db.begin_read(),
            Held::Writer(db) => db.begin_read(),
        }
    }

    fn close(self) -> Result<(), DatabaseError> {
        match self {
            Held::ReadOnly(db) => db.close(),
            Held::Writer(db) => db.close(),
        }
    }
}

fn in_use(data: &Path) -> BackupError {
    BackupError::new(
        IN_USE,
        format!(
            "`{}` is open in another process (a running `lingot serve` or `lingot dev`)",
            data.display()
        ),
        "stop the server first (SIGTERM), then retry",
    )
}

/// Tient la base `data`, en lecture seule si redb l'admet. `IN_USE` si un
/// autre processus l'a ouverte.
fn hold(data: &Path) -> Result<Held, BackupError> {
    let mut builder = Database::builder();
    builder.set_cache_size(COPY_CACHE);
    match builder.open_read_only(data) {
        Ok(db) => return Ok(Held::ReadOnly(db)),
        Err(DatabaseError::DatabaseAlreadyOpen) => return Err(in_use(data)),
        Err(_) => {}
    }
    match builder.open(data) {
        Ok(db) => Ok(Held::Writer(db)),
        Err(DatabaseError::DatabaseAlreadyOpen) => Err(in_use(data)),
        Err(e) => Err(storage(e)),
    }
}

/// Sauvegarde d'une base qu'aucun serveur n'a ouverte. `IN_USE` si un
/// processus la tient : la sauvegarde passe alors par ce serveur.
pub fn backup_closed(data: &Path, dest: &Path) -> Result<Summary, BackupError> {
    if !data.exists() {
        return Err(BackupError::new(
            "data_file_missing",
            format!("there is no data file at `{}`", data.display()),
            "run the command from the folder the server runs from: `[data] path` is relative to it",
        ));
    }
    let db = hold(data)?;
    let txn = db.begin_read()?;
    let found = summarize(&txn)?.format;
    if found > DATA_FORMAT {
        return Err(BackupError::new(
            "backup_format",
            crate::format::too_new(found),
            format!("back it up with a lingot binary of data format {found} or newer"),
        ));
    }
    copy_snapshot(&txn, dest)
}

/// Ouvre une sauvegarde sans l'écrire et contrôle tout le fichier (sommes
/// de contrôle de redb), puis relève son contenu.
pub fn inspect(path: &Path) -> Result<Summary, BackupError> {
    let unreadable = |e: &dyn std::fmt::Display| {
        BackupError::new(
            "backup_unreadable",
            format!("`{}` is not an intact backup: {e}", path.display()),
            "use another backup; keep this one aside for inspection",
        )
    };
    let len = std::fs::metadata(path).map_err(|e| unreadable(&e))?.len();
    let mut builder = Database::builder();
    builder.set_cache_size(COPY_CACHE).set_check_integrity_on_open(true);
    let db = builder.open_read_only(path).map_err(|e| unreadable(&e))?;
    let txn = db.begin_read().map_err(|e| unreadable(&e))?;
    let mut s = summarize(&txn)?;
    s.bytes = len;
    Ok(s)
}

/// Ce qu'a fait une restauration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restored {
    pub summary: Summary,
    /// Le nom sous lequel l'ancienne base est gardée ; `None` s'il n'y en
    /// avait pas.
    pub kept: Option<PathBuf>,
}

/// Une sauvegarde peut-elle remplacer la base d'une application de schéma
/// `schema` ? Contrôle le format et l'empreinte du schéma.
pub fn check_restorable(s: &Summary, schema: &Schema) -> Result<(), BackupError> {
    if s.format > DATA_FORMAT {
        return Err(BackupError::new(
            "backup_format",
            format!(
                "this backup has data format {}, newer than the data format of this lingot binary ({DATA_FORMAT}); no data was changed",
                s.format
            ),
            format!("restore it with a lingot binary of data format {} or newer", s.format),
        ));
    }
    if !s.same_schema(schema) {
        let why = if s.tables_fp.is_none() {
            "this backup records no schema (its data file was never served)"
        } else {
            "the tables or indexes recorded in this backup differ from those of the source"
        };
        return Err(BackupError::new(
            "backup_schema",
            format!("{why}; no data was changed"),
            "restore with the source the backup was taken with (the same `.lingot` files), then serve that source or run `lingot migrate <app>` with the new one",
        ));
    }
    Ok(())
}

/// `YYYYMMDDTHHMMSSZ` d'un instant, pour un nom de fichier.
pub fn stamp(micros: i64) -> String {
    let mut s = String::new();
    crate::value::format_timestamp(micros - micros.rem_euclid(1_000_000), &mut s);
    s.retain(|c| c != '-' && c != ':');
    s
}

/// Restaure `backup` à la place de la base `data`, qui doit être fermée.
/// L'ancienne base reste, sous `<data>.before-restore-<instant>`.
pub fn restore(backup: &Path, data: &Path, schema: &Schema) -> Result<Restored, BackupError> {
    let summary = inspect(backup)?;
    check_restorable(&summary, schema)?;
    // Le verrou de l'ancienne base est tenu jusqu'à la fin : aucun serveur
    // ne l'ouvre pendant l'échange.
    let lock = if data.exists() { Some(hold(data)?) } else { None };
    if let Some(dir) = data.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = TempFile(temp_beside(data, "restore"));
    std::fs::copy(backup, &tmp.0)?;
    std::fs::File::open(&tmp.0)?.sync_all()?;
    let kept = match &lock {
        None => None,
        Some(_) => {
            let base = format!(
                "{}.before-restore-{}",
                data.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                stamp(crate::value::now_micros())
            );
            let mut aside = data.with_file_name(&base);
            let mut n = 1;
            // L'ancienne base garde un second nom : le nom `data` ne manque
            // jamais, même un instant.
            loop {
                match std::fs::hard_link(data, &aside) {
                    Ok(()) => break,
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        n += 1;
                        aside = data.with_file_name(format!("{base}-{n}"));
                    }
                    Err(e) => return Err(storage(format!("cannot keep the old data file aside: {e}"))),
                }
            }
            Some(aside)
        }
    };
    std::fs::rename(&tmp.0, data)?;
    sync_dir(data)?;
    // L'ancienne base, fermée sous son nouveau nom.
    if let Some(db) = lock {
        db.close().map_err(storage)?;
    }
    Ok(Restored { summary, kept })
}

/// Déplace une sauvegarde déjà écrite (`src`) sous le nom `dest`, qui ne
/// doit pas exister : un lien dur sur le même système de fichiers, sinon
/// une copie synchronisée ; `src` est retiré ensuite.
pub fn move_into(src: &Path, dest: &Path) -> Result<(), BackupError> {
    match std::fs::hard_link(src, dest) {
        Ok(()) => sync_dir(dest)?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(exists_refusal(dest)),
        Err(_) => {
            if dest.exists() {
                return Err(exists_refusal(dest));
            }
            let tmp = TempFile(temp_beside(dest, "copy"));
            std::fs::copy(src, &tmp.0)?;
            std::fs::File::open(&tmp.0)?.sync_all()?;
            publish(&tmp.0, dest)?;
        }
    }
    std::fs::remove_file(src)?;
    sync_dir(src)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lingot-backup-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn trees() -> Vec<String> {
        let mut t: Vec<String> = SYS_TREES.iter().map(|s| s.to_string()).collect();
        t.push("t/a".into());
        t.push("t/b".into());
        t
    }

    const A: usize = SYS_TREES.len();
    const B: usize = SYS_TREES.len() + 1;

    fn put_pair(store: &Store, n: u64) {
        store
            .write(false, |w| {
                w.put(A, &n.to_be_bytes(), b"a")?;
                w.put(B, &n.to_be_bytes(), b"b")
            })
            .unwrap();
    }

    #[test]
    fn a_backup_is_the_snapshot_of_its_read_transaction() {
        let d = dir("snapshot");
        let store = Store::open(&d.join("data.redb"), &trees(), 8 << 20).unwrap();
        for n in 0..1000 {
            put_pair(&store, n);
        }
        let snapshot = store.begin_raw_read().unwrap();
        // Écrites après l'instantané : absentes de la copie.
        for n in 1000..1500 {
            put_pair(&store, n);
        }
        let s = copy_snapshot(&snapshot, &d.join("copy.redb")).unwrap();
        drop(snapshot);
        assert_eq!(s.format, DATA_FORMAT);
        let rows: Vec<(&str, u64)> = s.table_rows().collect();
        assert_eq!(rows, [("a", 1000), ("b", 1000)]);
        let again = inspect(&d.join("copy.redb")).unwrap();
        assert_eq!(again.trees, s.trees);
        assert_eq!(again.bytes, s.bytes);
        // Aucun fichier temporaire ne reste.
        let names: Vec<String> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        // Une sauvegarde ne remplace jamais un fichier.
        let e = store.backup(&d.join("copy.redb")).unwrap_err();
        assert_eq!(e.code, "backup_exists");
        assert_eq!(inspect(&d.join("copy.redb")).unwrap().trees, s.trees);
        // Plus d'une transaction de copie par arbre.
        store
            .write(false, |w| {
                for n in 0..CHUNK + 7 {
                    w.put(A, &(10_000 + n).to_be_bytes(), b"x")?;
                }
                Ok::<_, StoreError>(())
            })
            .unwrap();
        let big = store.backup(&d.join("big.redb")).unwrap();
        assert_eq!(big.table_rows().next(), Some(("a", 1500 + CHUNK + 7)));
        drop(store);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_closed_data_file_is_backed_up_and_a_held_one_is_refused() {
        let d = dir("closed");
        let data = d.join("data.redb");
        let store = Store::open(&data, &trees(), 8 << 20).unwrap();
        put_pair(&store, 1);
        let e = backup_closed(&data, &d.join("held.redb")).unwrap_err();
        assert_eq!(e.code, IN_USE);
        store.close().unwrap();
        drop(store);
        let s = backup_closed(&data, &d.join("ok.redb")).unwrap();
        assert_eq!(s.table_rows().collect::<Vec<_>>(), [("a", 1), ("b", 1)]);
        let e = backup_closed(&d.join("none.redb"), &d.join("x.redb")).unwrap_err();
        assert_eq!(e.code, "data_file_missing");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn restore_checks_format_and_schema_and_keeps_the_old_file() {
        let schema = Schema::default();
        let (tables, indexes) = schema.fingerprint();
        let good = Summary {
            format: DATA_FORMAT,
            tables_fp: Some(tables.clone()),
            indexes_fp: Some(indexes.clone()),
            ..Summary::default()
        };
        check_restorable(&good, &schema).unwrap();
        let older = Summary {
            format: 0,
            ..good.clone()
        };
        check_restorable(&older, &schema).unwrap();
        let newer = Summary {
            format: DATA_FORMAT + 1,
            ..good.clone()
        };
        assert_eq!(check_restorable(&newer, &schema).unwrap_err().code, "backup_format");
        let other = Summary {
            tables_fp: Some(format!("{tables}table extra\n")),
            ..good.clone()
        };
        assert_eq!(check_restorable(&other, &schema).unwrap_err().code, "backup_schema");
        let none = Summary {
            tables_fp: None,
            ..good.clone()
        };
        let e = check_restorable(&none, &schema).unwrap_err();
        assert_eq!(e.code, "backup_schema");
        assert!(!e.fix.is_empty());

        // Un faux fichier : refusé à l'ouverture.
        let d = dir("restore");
        std::fs::write(d.join("junk.redb"), b"not a database").unwrap();
        assert_eq!(inspect(&d.join("junk.redb")).unwrap_err().code, "backup_unreadable");
        assert_eq!(stamp(0), "19700101T000000Z");
        let _ = std::fs::remove_dir_all(&d);
    }
}

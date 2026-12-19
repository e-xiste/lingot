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
//! La restauration ne se fait que base fermée : elle contrôle la sauvegarde
//! (intégrité, format, schéma, puis chaque arbre et chaque ligne), prend le
//! verrou du fichier de données (redb n'admet qu'un processus ; base absente,
//! elle en crée une vide pour la tenir), garde l'ancienne base sous un autre
//! nom et met la sauvegarde à sa place d'un seul renommage.
//!
//! Droits : une sauvegarde porte les hachages des mots de passe et la clé du
//! serveur. Tout fichier qu'écrit ce module naît en `0600`, tout dossier
//! qu'il crée en `0700` (Unix), dès la création.

use crate::db::{Store, StoreError};
use crate::format::{DATA_FORMAT, KEY_FORMAT, decode};
use crate::schema::{SYS_TREES, Schema, TREE_META, is_application_tree};
use crate::value::ColType;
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

pub(crate) fn storage(e: impl std::fmt::Display) -> BackupError {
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
    /// Objets du magasin local recopiés dans la sauvegarde (arbre
    /// `backup/objects`), et leurs octets (10 décembre 2026).
    pub objects: u64,
    pub object_bytes: u64,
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
pub(crate) fn summarize(txn: &ReadTransaction) -> Result<Summary, BackupError> {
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

/// Crée un fichier neuf (jamais par-dessus un autre, jamais à travers un
/// lien), lisible et inscriptible par son seul propriétaire dès sa création.
pub fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)
}

/// Crée un dossier et ceux qui lui manquent, en `0700`. Un dossier qui
/// existe déjà garde ses droits.
pub fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(dir)
}

/// Fichier de données absent : le crée vide, en `0600`, son dossier en
/// `0700` ; redb y fera une base. Présent, rien ne change.
pub fn create_private_data_file(path: &Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        create_private_dir(dir)?;
    }
    match create_private(path) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

/// Droits d'un fichier lisibles par d'autres que son propriétaire : son mode
/// (`0644`...) ; `None` sinon, ou hors Unix.
pub fn shared_mode(path: &Path) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path).ok()?.permissions().mode() & 0o777;
        (mode & 0o077 != 0).then_some(mode)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// Dossier existant où d'autres comptes que son propriétaire peuvent créer,
/// renommer ou retirer des fichiers (`0777`, `0775`...) : son mode ; `None`
/// sinon, s'il n'existe pas, ou hors Unix (après le rapport n° 35 : dans un
/// `backup_dir` ainsi ouvert, un autre compte peut remplacer une sauvegarde
/// que le serveur vient d'écrire).
pub fn open_dir_mode(path: &Path) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = std::fs::metadata(path).ok()?;
        let mode = meta.permissions().mode() & 0o7777;
        // Le mode entier, bit collant compris (`1777` s'affiche tel quel).
        (meta.is_dir() && mode & 0o022 != 0).then_some(mode)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// Copie `src` dans un fichier neuf `dest`, en `0600` dès sa création, et
/// synchronisé.
fn copy_private(src: &Path, dest: &Path) -> Result<u64, BackupError> {
    let mut from = std::fs::File::open(src)?;
    let mut to = create_private(dest)?;
    let n = std::io::copy(&mut from, &mut to)?;
    to.sync_all()?;
    Ok(n)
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

/// Âge au-delà duquel un fichier temporaire de sauvegarde est tenu pour
/// abandonné même si son processus semble vivre (numéro réutilisé) : une
/// copie en cours écrit sans cesse, sa date de modification avance.
const ORPHAN_AGE: std::time::Duration = std::time::Duration::from_secs(3600);

/// Le processus `pid` existe-t-il ? `None` si on ne peut pas le savoir
/// (pas de `/proc`).
pub(crate) fn process_alive(pid: u32) -> Option<bool> {
    let proc = Path::new("/proc");
    if !proc.join("self").exists() {
        return None;
    }
    Some(proc.join(pid.to_string()).exists())
}

/// Retire de `dir` les fichiers temporaires de sauvegarde qu'une copie
/// interrompue (`kill -9`, arrêt avant la fin de la copie) a laissés :
/// seulement les noms qu'écrit Lingot, `.<nom>.redb.backup-<pid>-<n>`, dont
/// le processus n'existe plus ou qui n'ont pas changé depuis une heure.
/// Rend les noms retirés. Un dossier absent n'en a aucun.
pub fn sweep_orphans(dir: &Path) -> Vec<String> {
    let mut removed = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return removed;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(pid) = orphan_pid(&name) else {
            continue;
        };
        let Ok(meta) = entry.path().symlink_metadata() else {
            continue;
        };
        if !meta.is_file() || pid == std::process::id() {
            continue;
        }
        let old = meta
            .modified()
            .ok()
            .and_then(|m| m.elapsed().ok())
            .is_some_and(|age| age > ORPHAN_AGE);
        if (old || process_alive(pid) == Some(false)) && std::fs::remove_file(entry.path()).is_ok() {
            removed.push(name);
        }
    }
    removed
}

/// Le processus qui écrivait le fichier temporaire `name`, si `name` est un
/// nom de fichier temporaire de sauvegarde : `.<x>.redb.backup-<pid>-<n>`.
fn orphan_pid(name: &str) -> Option<u32> {
    let rest = name.strip_prefix('.')?;
    let (base, tail) = rest.rsplit_once(".backup-")?;
    if !base.ends_with(".redb") || base.len() <= ".redb".len() {
        return None;
    }
    let (pid, n) = tail.split_once('-')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !(digits(pid) && digits(n)) {
        return None;
    }
    pid.parse().ok()
}

/// Longueur du suffixe aléatoire d'un nom de sauvegarde, en chiffres
/// hexadécimaux.
pub const NAME_NONCE_HEX: usize = 16;

/// Nom d'une sauvegarde que le serveur écrit : `<nom>-<instant>-<aléa>.redb`.
/// L'aléa (huit octets) rend le nom imprévisible : nul ne le réserve
/// d'avance.
pub fn backup_name(app: &str, micros: i64, nonce: [u8; 8]) -> String {
    let hex: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
    format!("{app}-{}-{hex}.redb", stamp(micros))
}

/// `name` est-il un nom que `backup_name` a pu donner pour l'application
/// `app` ? Ni dossier, ni point en tête, ni autre forme.
pub fn is_backup_name(app: &str, name: &str) -> bool {
    let Some(rest) = name.strip_prefix(app).and_then(|r| r.strip_prefix('-')) else {
        return false;
    };
    let Some(rest) = rest.strip_suffix(".redb") else {
        return false;
    };
    let Some((when, hex)) = rest.split_once('-') else {
        return false;
    };
    let stamp_ok = when.len() == 16
        && when.bytes().enumerate().all(|(i, b)| match i {
            8 => b == b'T',
            15 => b == b'Z',
            _ => b.is_ascii_digit(),
        });
    stamp_ok && hex.len() == NAME_NONCE_HEX && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Synchronise le dossier qui contient `path` : son entrée survit à une
/// coupure.
pub(crate) fn sync_dir(path: &Path) -> Result<(), BackupError> {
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
    copy_snapshot_until(src, dest, None, &|| false)
}

/// Code d'une sauvegarde interrompue par `cancel`.
pub const INTERRUPTED: &str = "backup_interrupted";

/// Lignes copiées entre deux consultations de `cancel`.
const CANCEL_EVERY: u64 = 4096;

/// `copy_snapshot`, interrompue dès que `cancel` rend vrai (rapport n° 56,
/// m2 et m8 : une passation, ou un client parti) : le fichier temporaire est
/// retiré, rien n'est publié, l'erreur est `INTERRUPTED`.
///
/// `objects` (10 décembre 2026) : le magasin d'objets de la base. Un magasin
/// local est recopié dans la sauvegarde (arbre `backup/objects`, par
/// morceaux d'1 Mio, empreinte vérifiée) : la sauvegarde se suffit, et la
/// restauration remet les objets en place. Un magasin S3 ne l'est pas : ses
/// objets ne changent jamais, la sauvegarde du seau se fait chez le
/// fournisseur (versions, réplication).
pub fn copy_snapshot_until(
    src: &ReadTransaction,
    dest: &Path,
    objects: Option<&dyn crate::objects::ObjectStore>,
    cancel: &dyn Fn() -> bool,
) -> Result<Summary, BackupError> {
    copy_trees(src, dest, objects, &[], cancel, false)
}

/// `copy_snapshot_until` ; `skip_damaged` (rapport n° 59, M2) : un objet
/// manquant ou altéré est laissé hors de la sauvegarde au lieu de
/// l'arrêter. `left_out` dit ensuite lesquels.
pub fn copy_snapshot_with(
    src: &ReadTransaction,
    dest: &Path,
    objects: Option<&dyn crate::objects::ObjectStore>,
    cancel: &dyn Fn() -> bool,
    skip_damaged: bool,
) -> Result<Summary, BackupError> {
    copy_trees(src, dest, objects, &[], cancel, skip_damaged)
}

/// Recopie les arbres de `src`, sauf ceux de `skip`, et les objets d'un
/// magasin local.
fn copy_trees(
    src: &ReadTransaction,
    dest: &Path,
    objects: Option<&dyn crate::objects::ObjectStore>,
    skip: &[&str],
    cancel: &dyn Fn() -> bool,
    skip_damaged: bool,
) -> Result<Summary, BackupError> {
    let interrupted = || {
        BackupError::new(
            INTERRUPTED,
            "the backup was interrupted: the server hands over to a new process, or the client left",
            "retry: `lingot backup` asks the running server again",
        )
    };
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
    // Fichier neuf et vide, en 0600 dès sa création : redb y crée une base.
    create_private(&tmp.0)?;
    let mut builder = Database::builder();
    builder.set_cache_size(COPY_CACHE);
    let mut db = builder.create(&tmp.0).map_err(storage)?;
    summary.trees.retain(|(name, _)| !skip.contains(&name.as_str()));
    let mut skipped_wal = false;
    for (name, _) in &summary.trees {
        let from = src.open_table(def(name))?;
        let is_meta = name == SYS_TREES[TREE_META];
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
                    // La sauvegarde ne garde pas l'identifiant du journal
                    // d'écriture de la base : copiée à la place d'une base,
                    // elle ne rejouerait jamais le journal resté à côté.
                    if is_meta && k.value() == crate::wal::KEY_WAL {
                        skipped_wal = true;
                        continue;
                    }
                    to.insert(k.value(), v.value())?;
                    copied += 1;
                    if copied % CANCEL_EVERY == 0 && cancel() {
                        return Err(interrupted());
                    }
                    if copied == CHUNK {
                        after = Some(k.value().to_vec());
                        break;
                    }
                }
            }
            txn.commit()?;
            if cancel() {
                return Err(interrupted());
            }
            if copied < CHUNK {
                break;
            }
        }
    }
    if skipped_wal && let Some(t) = summary.trees.iter_mut().find(|(n, _)| n == SYS_TREES[TREE_META]) {
        t.1 -= 1;
    }
    if let Some(objects) = objects.filter(|o| o.local_root().is_some()) {
        let (n, bytes) = embed_objects(src, &db, objects, cancel, skip_damaged)?;
        summary.objects = n;
        summary.object_bytes = bytes;
        if n > 0 {
            summary.trees.push((crate::objects::BACKUP_OBJECTS.to_string(), n));
            summary.trees.sort();
        }
    }
    // Une validation durable rend durables toutes celles d'avant.
    let mut last = db.begin_write()?;
    last.set_durability(Durability::Immediate)?;
    last.commit()?;
    // Des objets embarqués laissent des pages libres en fin de fichier :
    // compactée, la sauvegarde pèse à peu près ses données.
    if summary.objects > 0 {
        while db.compact(redb::CompactionMode::Maximum).map_err(storage)? {
            if cancel() {
                return Err(interrupted());
            }
        }
    }
    db.close().map_err(storage)?;
    std::fs::File::open(&tmp.0)?.sync_all()?;
    summary.bytes = std::fs::metadata(&tmp.0)?.len();
    publish(&tmp.0, dest)?;
    Ok(summary)
}

/// Taille d'un morceau d'objet dans une sauvegarde : un peu moins d'un Mio,
/// pour qu'un morceau et son en-tête tiennent dans une page de 1 Mio de
/// redb (1 Mio pile en prendrait 2 : mesuré, une sauvegarde 3,5 fois plus
/// grosse que ses objets).
const OBJECT_CHUNK: usize = (1 << 20) - 16 * 1024;
/// Octets d'objets par transaction d'une sauvegarde : une validation par
/// objet, sans durabilité, ne rend jamais ses pages (redb ne les libère
/// qu'après une validation durable).
const OBJECTS_PER_TXN: u64 = 64 << 20;

/// Recopie dans `db` (arbre `backup/objects`) chaque objet que l'instantané
/// `src` référence : clé = empreinte puis rang du morceau (4 octets,
/// gros-boutiste), valeur = 1 Mio au plus. Rend le nombre d'objets et leurs
/// octets.
fn embed_objects(
    src: &ReadTransaction,
    db: &Database,
    objects: &dyn crate::objects::ObjectStore,
    cancel: &dyn Fn() -> bool,
    skip_damaged: bool,
) -> Result<(u64, u64), BackupError> {
    use std::io::Read;
    let interrupted = || {
        BackupError::new(
            INTERRUPTED,
            "the backup was interrupted: the server hands over to a new process, or the client left",
            "retry: `lingot backup` asks the running server again",
        )
    };
    let table = match src.open_table(def(SYS_TREES[crate::schema::TREE_OBJECTS])) {
        Ok(t) => t,
        Err(redb::TableError::TableDoesNotExist(_)) => return Ok((0, 0)),
        Err(e) => return Err(e.into()),
    };
    let (mut n, mut bytes) = (0u64, 0u64);
    let mut buf = vec![0u8; OBJECT_CHUNK];
    let mut pending: Option<redb::WriteTransaction> = None;
    let mut in_txn = 0u64;
    for item in table.iter()? {
        let (k, v) = item?;
        let (Ok(sha), Ok(meta)) = (<[u8; 32]>::try_from(k.value()), <[u8; 16]>::try_from(v.value())) else {
            return Err(storage("an entry of the `objects` tree is unreadable"));
        };
        let size = u64::from_le_bytes(meta[8..].try_into().unwrap_or([0; 8]));
        let damaged = |why: &str| {
            BackupError::new(
                "backup_object",
                format!(
                    "object {} of the object store {why}; nothing was written",
                    crate::objects::hex(&sha)
                ),
                "stop the server and run `lingot storage <app> verify --deep`: it names the row of each damaged object. `lingot restore <app> <backup>` of an earlier backup puts the object back; `lingot backup <app> <file> --skip-damaged` writes a backup without it",
            )
        };
        let mut rd = match objects.read(&sha, 0, size) {
            Ok(r) => r,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if skip_damaged {
                    continue;
                }
                return Err(damaged("is missing"));
            }
            Err(e) => return Err(e.into()),
        };
        let mut h = crate::objects::Hasher::new();
        let txn = match pending.take() {
            Some(t) => t,
            None => db.begin_write()?,
        };
        {
            let mut to = txn.open_table(def(crate::objects::BACKUP_OBJECTS))?;
            let mut part = 0u32;
            let mut seen = 0u64;
            loop {
                let mut filled = 0;
                while filled < OBJECT_CHUNK && seen + (filled as u64) <= size {
                    let got = rd.read(&mut buf[filled..])?;
                    if got == 0 {
                        break;
                    }
                    filled += got;
                }
                if filled == 0 {
                    break;
                }
                h.update(&buf[..filled]);
                let mut key = [0u8; 36];
                key[..32].copy_from_slice(&sha);
                key[32..].copy_from_slice(&part.to_be_bytes());
                to.insert(key.as_slice(), &buf[..filled])?;
                part += 1;
                seen += filled as u64;
                if cancel() {
                    return Err(interrupted());
                }
            }
            if seen != size || h.finish() != sha {
                if !skip_damaged {
                    return Err(damaged("does not match its SHA-256 fingerprint"));
                }
                // Ce qui en a été recopié sort de la sauvegarde.
                for p in 0..part {
                    let mut key = [0u8; 36];
                    key[..32].copy_from_slice(&sha);
                    key[32..].copy_from_slice(&p.to_be_bytes());
                    to.remove(key.as_slice())?;
                }
                drop(to);
                pending = Some(txn);
                continue;
            }
        }
        in_txn += size;
        if in_txn >= OBJECTS_PER_TXN {
            txn.commit()?;
            in_txn = 0;
        } else {
            pending = Some(txn);
        }
        n += 1;
        bytes += size;
    }
    if let Some(txn) = pending {
        txn.commit()?;
    }
    Ok((n, bytes))
}

/// Les objets qu'une sauvegarde référence sans les porter, sans le schéma
/// (`lingot verify-backup`, rapport n° 60, m10). `None` : la sauvegarde ne
/// porte aucun objet (celle d'un seau, dont les objets restent dans le
/// seau, ou d'une base sans fichier).
pub fn missing_objects(path: &Path) -> Result<Option<Vec<crate::objects::Sha>>, BackupError> {
    let db = Database::builder()
        .set_cache_size(COPY_CACHE)
        .open_read_only(path)
        .map_err(|e| unreadable(path, &e))?;
    let txn = db.begin_read()?;
    let refs = match txn.open_table(def(SYS_TREES[crate::schema::TREE_OBJECTS])) {
        Ok(t) => t,
        Err(redb::TableError::TableDoesNotExist(_)) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let held = match txn.open_table(def(crate::objects::BACKUP_OBJECTS)) {
        Ok(t) => t,
        Err(redb::TableError::TableDoesNotExist(_)) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut out = Vec::new();
    for item in refs.iter()? {
        let (k, v) = item?;
        let (Ok(sha), Ok(meta)) = (<[u8; 32]>::try_from(k.value()), <[u8; 16]>::try_from(v.value())) else {
            continue;
        };
        if u64::from_le_bytes(meta[8..].try_into().unwrap_or([0; 8])) == 0 {
            continue;
        }
        let mut key = [0u8; 36];
        key[..32].copy_from_slice(&sha);
        if held.get(key.as_slice())?.is_none() {
            out.push(sha);
        }
    }
    Ok(Some(out))
}

/// Les objets qu'une sauvegarde référence sans les porter : ceux qu'un
/// `skip_damaged` a laissés de côté (rapport n° 59, M2). Ne vaut que pour
/// la sauvegarde d'un magasin local, qui recopie ses objets.
pub fn left_out(
    path: &Path,
    schema: &Schema,
) -> Result<Vec<(crate::objects::Sha, Vec<crate::objects::Holder>)>, BackupError> {
    let db = Database::builder()
        .set_cache_size(COPY_CACHE)
        .open_read_only(path)
        .map_err(|e| unreadable(path, &e))?;
    let txn = db.begin_read()?;
    let refs = match txn.open_table(def(SYS_TREES[crate::schema::TREE_OBJECTS])) {
        Ok(t) => t,
        Err(redb::TableError::TableDoesNotExist(_)) => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let held = match txn.open_table(def(crate::objects::BACKUP_OBJECTS)) {
        Ok(t) => Some(t),
        Err(redb::TableError::TableDoesNotExist(_)) => None,
        Err(e) => return Err(e.into()),
    };
    let mut out = Vec::new();
    for item in refs.iter()? {
        let (k, v) = item?;
        let (Ok(sha), Ok(meta)) = (<[u8; 32]>::try_from(k.value()), <[u8; 16]>::try_from(v.value())) else {
            continue;
        };
        // Un objet vide n'a aucun morceau.
        if u64::from_le_bytes(meta[8..].try_into().unwrap_or([0; 8])) == 0 {
            continue;
        }
        let mut key = [0u8; 36];
        key[..32].copy_from_slice(&sha);
        let there = match &held {
            Some(t) => t.get(key.as_slice())?.is_some(),
            None => false,
        };
        if !there {
            out.push(sha);
        }
    }
    drop(refs);
    drop(held);
    // Les lignes qui les portent, lues dans la sauvegarde.
    let snapshot = Snapshot {
        txn: &txn,
        trees: &schema.trees,
    };
    let mut holders = crate::objects::holders(&snapshot, schema, &out).map_err(|e| storage(e.to_string()))?;
    Ok(out
        .into_iter()
        .map(|sha| (sha, holders.remove(&sha).unwrap_or_default()))
        .collect())
}

/// Une sauvegarde ouverte, lue comme une transaction du magasin : un arbre
/// absent est vide.
struct Snapshot<'a> {
    txn: &'a ReadTransaction,
    trees: &'a [String],
}

impl Snapshot<'_> {
    fn each(
        &self,
        tree: usize,
        lo: std::ops::Bound<&[u8]>,
        hi: std::ops::Bound<&[u8]>,
        rev: bool,
        f: &mut crate::db::ScanFn<'_>,
    ) -> Result<(), crate::db::StoreError> {
        let gone = |e: &dyn std::fmt::Display| crate::db::StoreError(e.to_string());
        let Some(name) = self.trees.get(tree) else {
            return Ok(());
        };
        let table = match self.txn.open_table(def(name)) {
            Ok(t) => t,
            Err(redb::TableError::TableDoesNotExist(_)) => return Ok(()),
            Err(e) => return Err(gone(&e)),
        };
        let range = table.range((lo, hi)).map_err(|e| gone(&e))?;
        let mut one = |item: Result<_, redb::StorageError>| -> Result<bool, crate::db::StoreError> {
            let (k, v): (redb::AccessGuard<'_, &[u8]>, redb::AccessGuard<'_, &[u8]>) = item.map_err(|e| gone(&e))?;
            f(k.value(), v.value())
        };
        if rev {
            for item in range.rev() {
                if !one(item)? {
                    break;
                }
            }
        } else {
            for item in range {
                if !one(item)? {
                    break;
                }
            }
        }
        Ok(())
    }
}

impl crate::db::Reader for Snapshot<'_> {
    fn get(&self, tree: usize, key: &[u8], buf: &mut Vec<u8>) -> Result<bool, crate::db::StoreError> {
        let mut found = false;
        self.each(
            tree,
            std::ops::Bound::Included(key),
            std::ops::Bound::Included(key),
            false,
            &mut |_, v| {
                buf.clear();
                buf.extend_from_slice(v);
                found = true;
                Ok(false)
            },
        )?;
        Ok(found)
    }

    fn contains(&self, tree: usize, key: &[u8]) -> Result<bool, crate::db::StoreError> {
        self.get(tree, key, &mut Vec::new())
    }

    fn scan(
        &self,
        tree: usize,
        lo: std::ops::Bound<&[u8]>,
        hi: std::ops::Bound<&[u8]>,
        f: &mut crate::db::ScanFn<'_>,
    ) -> Result<(), crate::db::StoreError> {
        self.each(tree, lo, hi, false, f)
    }

    fn scan_rev(
        &self,
        tree: usize,
        lo: std::ops::Bound<&[u8]>,
        hi: std::ops::Bound<&[u8]>,
        f: &mut crate::db::ScanFn<'_>,
    ) -> Result<(), crate::db::StoreError> {
        self.each(tree, lo, hi, true, f)
    }
}

/// L'objet `sha` du magasin a-t-il `size` octets et la bonne empreinte ?
fn object_intact(
    objects: &dyn crate::objects::ObjectStore,
    sha: &crate::objects::Sha,
    size: u64,
) -> std::io::Result<bool> {
    use std::io::Read;
    if objects.size(sha)? != Some(size) {
        return Ok(false);
    }
    let mut rd = objects.read(sha, 0, size)?;
    let mut h = crate::objects::Hasher::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut seen = 0u64;
    loop {
        let n = rd.read(&mut buf)?;
        if n == 0 {
            break;
        }
        seen += n as u64;
        h.update(&buf[..n]);
    }
    Ok(seen == size && h.finish() == *sha)
}

/// Remet dans le magasin `objects` les objets que la sauvegarde ouverte par
/// `txn` porte (arbre `backup/objects`), chacun vérifié. Un objet déjà
/// présent n'est gardé que si son empreinte est la bonne (rapport n° 59,
/// M2 : avant, la bonne taille suffisait, et un objet altéré n'était jamais
/// remis). Rend le nombre d'objets écrits.
fn extract_objects(txn: &ReadTransaction, objects: &dyn crate::objects::ObjectStore) -> Result<u64, BackupError> {
    let table = match txn.open_table(def(crate::objects::BACKUP_OBJECTS)) {
        Ok(t) => t,
        Err(redb::TableError::TableDoesNotExist(_)) => return Ok(0),
        Err(e) => return Err(e.into()),
    };
    let sizes = match txn.open_table(def(SYS_TREES[crate::schema::TREE_OBJECTS])) {
        Ok(t) => Some(t),
        Err(redb::TableError::TableDoesNotExist(_)) => None,
        Err(e) => return Err(e.into()),
    };
    enum Cur {
        None,
        Skip([u8; 32]),
        Write([u8; 32], crate::objects::Spool),
    }
    let mut written = 0u64;
    let mut cur = Cur::None;
    let finish = |cur: Cur, written: &mut u64| -> Result<(), BackupError> {
        let Cur::Write(sha, spool) = cur else { return Ok(()) };
        let done = spool.finish()?;
        if done.sha != sha {
            return Err(BackupError::new(
                "backup_unreadable",
                format!(
                    "object {} of the backup does not match its fingerprint; no data was changed",
                    crate::objects::hex(&sha)
                ),
                "use another backup",
            ));
        }
        done.place(objects)?;
        *written += 1;
        Ok(())
    };
    for item in table.iter()? {
        let (k, v) = item?;
        let Ok(key) = <[u8; 36]>::try_from(k.value()) else {
            return Err(storage("an entry of `backup/objects` is unreadable"));
        };
        let mut sha = [0u8; 32];
        sha.copy_from_slice(&key[..32]);
        let same = match &cur {
            Cur::Skip(s) | Cur::Write(s, _) => *s == sha,
            Cur::None => false,
        };
        if !same {
            finish(std::mem::replace(&mut cur, Cur::None), &mut written)?;
            let expected = match &sizes {
                Some(t) => t
                    .get(sha.as_slice())?
                    .and_then(|v| <[u8; 16]>::try_from(v.value()).ok())
                    .map(|m| u64::from_le_bytes(m[8..].try_into().unwrap_or([0; 8]))),
                None => None,
            };
            let intact = match expected {
                Some(size) => object_intact(objects, &sha, size)?,
                None => false,
            };
            cur = if intact {
                Cur::Skip(sha)
            } else {
                Cur::Write(sha, crate::objects::Spool::create(objects.spool_dir(), u64::MAX)?)
            };
        }
        if let Cur::Write(_, spool) = &mut cur {
            spool.write(v.value())?;
        }
    }
    finish(cur, &mut written)?;
    Ok(written)
}

impl Store {
    /// Sauvegarde à chaud : un instantané de la base, recopié dans `dest`.
    /// Ne bloque ni les lectures ni l'écrivain ; tant que la copie dure,
    /// redb ne réutilise pas les pages libérées après l'instantané (le
    /// fichier de données peut grandir).
    pub fn backup(&self, dest: &Path) -> Result<Summary, BackupError> {
        self.backup_until(dest, &|| false)
    }

    /// `backup`, interrompue dès que `cancel` rend vrai.
    pub fn backup_until(&self, dest: &Path, cancel: &dyn Fn() -> bool) -> Result<Summary, BackupError> {
        self.backup_with(dest, cancel, false)
    }

    /// `backup_until` ; `skip_damaged` : voir `copy_snapshot_with`.
    pub fn backup_with(
        &self,
        dest: &Path,
        cancel: &dyn Fn() -> bool,
        skip_damaged: bool,
    ) -> Result<Summary, BackupError> {
        // Le ramasse-miettes attend la fin de la copie des objets : un
        // objet que l'instantané référence n'est pas retiré entre-temps.
        let inflight = self.inflight();
        let _paused = inflight.pause();
        let txn = self.begin_raw_read()?;
        let objects = self.objects();
        copy_snapshot_with(&txn, dest, Some(&*objects), cancel, skip_damaged)
    }
}

/// Le fichier de données est ouvert par un autre processus.
pub const IN_USE: &str = "data_file_in_use";

/// Une base tenue pour la sauvegarder ou la remplacer : son verrou exclut
/// tout serveur tant qu'elle est tenue.
pub(crate) enum Held {
    /// En lecture seule : rien n'est écrit dans le fichier, pas même son
    /// en-tête. Le cas d'une base fermée proprement.
    ReadOnly(redb::ReadOnlyDatabase),
    /// Base mal fermée (coupure, `kill -9`) : redb ne l'ouvre qu'en
    /// écriture, et la répare d'abord, comme `lingot serve` le ferait.
    Writer(Database),
}

impl Held {
    pub(crate) fn begin_read(&self) -> Result<ReadTransaction, redb::TransactionError> {
        match self {
            Held::ReadOnly(db) => db.begin_read(),
            Held::Writer(db) => db.begin_read(),
        }
    }

    pub(crate) fn close(self) -> Result<(), DatabaseError> {
        match self {
            Held::ReadOnly(db) => db.close(),
            Held::Writer(db) => db.close(),
        }
    }
}

/// Une erreur de redb à l'ouverture d'une base : un autre processus la
/// tient-il ?
pub fn already_open(e: &StoreError) -> bool {
    e.0 == DatabaseError::DatabaseAlreadyOpen.to_string()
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
pub(crate) fn hold(data: &Path) -> Result<Held, BackupError> {
    // Après un arrêt brutal, les dernières écritures sont dans le journal :
    // rejouées d'abord, la base lue ici est entière.
    crate::db::recover_file(data).map_err(|e| storage(e.0))?;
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
    backup_closed_with(data, dest, &crate::objects::LocalObjects::beside(data))
}

/// `backup_closed`, avec le magasin d'objets de l'application.
pub fn backup_closed_with(
    data: &Path,
    dest: &Path,
    objects: &dyn crate::objects::ObjectStore,
) -> Result<Summary, BackupError> {
    backup_closed_skipping(data, dest, objects, false)
}

/// `backup_closed_with` ; `skip_damaged` : voir `copy_snapshot_with`.
pub fn backup_closed_skipping(
    data: &Path,
    dest: &Path,
    objects: &dyn crate::objects::ObjectStore,
    skip_damaged: bool,
) -> Result<Summary, BackupError> {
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
    copy_snapshot_with(&txn, dest, Some(objects), &|| false, skip_damaged)
}

/// Ouvre une sauvegarde sans l'écrire et contrôle tout le fichier (sommes
/// de contrôle de redb), puis relève son contenu.
pub fn inspect(path: &Path) -> Result<Summary, BackupError> {
    inspect_against(path, None)
}

fn unreadable(path: &Path, e: &dyn std::fmt::Display) -> BackupError {
    BackupError::new(
        "backup_unreadable",
        format!("`{}` is not an intact backup: {e}", path.display()),
        "use another backup; keep this one aside for inspection",
    )
}

/// `inspect`, puis, avec un schéma, le contenu entier : chaque arbre que le
/// schéma attend, du bon type, aucun autre (sauf un arbre de table vide,
/// qu'une migration a pu laisser), et chaque ligne de chaque table lisible.
fn inspect_against(path: &Path, schema: Option<&Schema>) -> Result<Summary, BackupError> {
    let len = std::fs::metadata(path).map_err(|e| unreadable(path, &e))?.len();
    let mut builder = Database::builder();
    builder.set_cache_size(COPY_CACHE).set_check_integrity_on_open(true);
    let db = match builder.open_read_only(path) {
        Ok(db) => db,
        // Intact peut-être, mais tenu : un serveur l'a ouvert.
        Err(DatabaseError::DatabaseAlreadyOpen) => {
            return Err(BackupError::new(
                IN_USE,
                format!(
                    "`{}` is open in another process (a running `lingot serve` or `lingot dev`): a held data file is not read as a backup",
                    path.display()
                ),
                "give a backup file; to back up the data file of a running server, run `lingot backup <app> <file>`",
            ));
        }
        Err(e) => return Err(unreadable(path, &e)),
    };
    let txn = db.begin_read().map_err(|e| unreadable(path, &e))?;
    if txn
        .list_multimap_tables()
        .map_err(|e| unreadable(path, &e))?
        .next()
        .is_some()
    {
        return Err(unreadable(
            path,
            &"it holds a multimap table, which lingot never writes",
        ));
    }
    let mut s = summarize(&txn).map_err(|e| match e.code {
        STORAGE => unreadable(path, &e.message),
        _ => e,
    })?;
    s.bytes = len;
    let (n, bytes) = embedded(&txn).map_err(|why| unreadable(path, &why))?;
    s.objects = n;
    s.object_bytes = bytes;
    if let Some(schema) = schema {
        // Format et empreinte d'abord : leur refus dit quoi faire.
        check_restorable(&s, schema)?;
        check_content(&txn, &s, schema).map_err(|why| unreadable(path, &why))?;
    }
    Ok(s)
}

/// Les objets recopiés dans une sauvegarde : chacun complet, de la taille
/// et de l'empreinte que la sauvegarde enregistre. Rend leur nombre et leurs
/// octets.
fn embedded(txn: &ReadTransaction) -> Result<(u64, u64), String> {
    let table = match txn.open_table(def(crate::objects::BACKUP_OBJECTS)) {
        Ok(t) => t,
        Err(redb::TableError::TableDoesNotExist(_)) => return Ok((0, 0)),
        Err(e) => return Err(e.to_string()),
    };
    let sizes = txn
        .open_table(def(SYS_TREES[crate::schema::TREE_OBJECTS]))
        .map_err(|e| e.to_string())?;
    let (mut n, mut bytes) = (0u64, 0u64);
    let mut cur: Option<([u8; 32], u32, u64, crate::objects::Hasher)> = None;
    let close = |c: Option<([u8; 32], u32, u64, crate::objects::Hasher)>| -> Result<u64, String> {
        let Some((sha, _, seen, h)) = c else { return Ok(0) };
        let size = sizes
            .get(sha.as_slice())
            .map_err(|e| e.to_string())?
            .and_then(|v| <[u8; 16]>::try_from(v.value()).ok())
            .map(|m| u64::from_le_bytes(m[8..].try_into().unwrap_or([0; 8])));
        if size != Some(seen) || h.finish() != sha {
            return Err(format!(
                "object {} is incomplete or does not match its fingerprint",
                crate::objects::hex(&sha)
            ));
        }
        Ok(seen)
    };
    for item in table.iter().map_err(|e| e.to_string())? {
        let (k, v) = item.map_err(|e| e.to_string())?;
        let Ok(key) = <[u8; 36]>::try_from(k.value()) else {
            return Err("an entry of `backup/objects` is unreadable".into());
        };
        let mut sha = [0u8; 32];
        sha.copy_from_slice(&key[..32]);
        let part = u32::from_be_bytes(key[32..].try_into().unwrap_or([0; 4]));
        match cur.as_mut() {
            Some(c) if c.0 == sha => {
                if part != c.1 + 1 {
                    return Err(format!("object {} has a missing part", crate::objects::hex(&sha)));
                }
                c.1 = part;
                c.2 += v.value().len() as u64;
                c.3.update(v.value());
            }
            _ => {
                bytes += close(cur.take())?;
                if part != 0 {
                    return Err(format!("object {} has a missing part", crate::objects::hex(&sha)));
                }
                let mut h = crate::objects::Hasher::new();
                h.update(v.value());
                cur = Some((sha, 0, v.value().len() as u64, h));
                n += 1;
            }
        }
    }
    bytes += close(cur.take())?;
    Ok((n, bytes))
}

/// Le contenu d'une sauvegarde, arbre par arbre et ligne par ligne, contre
/// le schéma de la source. Rend ce qui ne va pas.
fn check_content(txn: &ReadTransaction, s: &Summary, schema: &Schema) -> Result<(), String> {
    let has = |name: &str| s.trees.iter().any(|(t, _)| t == name);
    for name in &schema.trees {
        // Un arbre système plus récent que le format de la sauvegarde
        // naîtra à l'ouverture, quand le serveur relève le format.
        if !has(name) && (is_application_tree(name) || s.format >= DATA_FORMAT) {
            return Err(format!("the tree `{name}` is missing"));
        }
    }
    for (name, rows) in &s.trees {
        if schema.trees.contains(name) || name == crate::objects::BACKUP_OBJECTS {
            continue;
        }
        if !is_application_tree(name) {
            return Err(format!("the tree `{name}` is not one that lingot writes"));
        }
        if *rows > 0 {
            return Err(format!(
                "the tree `{name}` holds {rows} entries and is not a table or index of the source"
            ));
        }
    }
    let meta = match txn.open_table(def(SYS_TREES[TREE_META])) {
        Ok(m) => Some(m),
        Err(redb::TableError::TableDoesNotExist(_)) => None,
        Err(e) => return Err(e.to_string()),
    };
    let max = crate::rows::MAX_ID;
    for t in &schema.tables {
        let Some(tree) = schema.trees.get(t.tree) else {
            continue;
        };
        // Rapport n° 40 : le compteur de la table (prochain identifiant)
        // dépasse chaque ligne et ne passe pas `MAX_ID + 1` ; sinon le
        // premier `insert` reprendrait l'identifiant d'une ligne, ou la
        // table n'accepterait plus de ligne.
        let stored = match &meta {
            Some(m) => m
                .get(crate::rows::counter_key(t).as_slice())
                .map_err(|e| e.to_string())?
                .map(|v| <[u8; 8]>::try_from(v.value()).map(u64::from_le_bytes)),
            None => None,
        };
        let counter = match stored {
            Some(Ok(n)) => n,
            Some(Err(_)) => return Err(format!("table `{}`: its identifier counter is unreadable", t.name)),
            None => 1,
        };
        if counter == 0 || counter > max + 1 {
            return Err(format!(
                "table `{}`: its identifier counter ({counter}) is outside 1 to {}",
                t.name,
                max + 1
            ));
        }
        let table = txn.open_table(def(tree)).map_err(|e| e.to_string())?;
        for item in table.iter().map_err(|e| e.to_string())? {
            let (k, v) = item.map_err(|e| e.to_string())?;
            let (key, row) = (k.value(), v.value());
            let Ok(id) = <[u8; 8]>::try_from(key).map(u64::from_be_bytes) else {
                return Err(format!("table `{}`: a key is not a row id", t.name));
            };
            if id == 0 || id > max {
                return Err(format!("table `{}`: row id {id} is outside 1 to {max}", t.name));
            }
            if id >= counter {
                return Err(format!(
                    "table `{}`: row {id} is not below its identifier counter ({counter}), so a new row would overwrite it",
                    t.name
                ));
            }
            if !t.layout.is_well_formed(row) {
                return Err(format!("table `{}`: row {id} is not readable", t.name));
            }
            for (c, col) in t.cols.iter().enumerate().skip(1) {
                if t.layout.is_null(row, c) {
                    if col.not_null {
                        return Err(format!("table `{}`: row {id} has `{}` null", t.name, col.name));
                    }
                    continue;
                }
                if let ColType::Enum(e) = col.ty
                    && let crate::value::Value::Enum(r) = t.layout.get(row, id, c)
                    && schema.enums.get(e as usize).is_none_or(|v| r as usize >= v.1.len())
                {
                    return Err(format!(
                        "table `{}`: row {id} has a value of `{}` outside its enum",
                        t.name, col.name
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Ce qu'a fait une restauration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restored {
    pub summary: Summary,
    /// Objets remis dans le magasin : absents, ou d'une autre empreinte que
    /// celle de leur nom.
    pub objects_written: u64,
    /// Le nom sous lequel l'ancienne base est gardée ; `None` s'il n'y en
    /// avait pas.
    pub kept: Option<PathBuf>,
    /// Le fichier remplacé, quand `[data] path` est un lien symbolique : la
    /// restauration se fait à travers le lien.
    pub target: Option<PathBuf>,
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

/// Le fichier de données que remplace une restauration : `data`, ou, si
/// `data` est un lien symbolique, le fichier qu'il désigne. La base reste
/// ainsi sur son volume ; le lien n'est pas touché. Un lien pendant est
/// refusé.
fn restore_target(data: &Path) -> Result<PathBuf, BackupError> {
    match data.symlink_metadata() {
        Ok(m) if m.file_type().is_symlink() => std::fs::canonicalize(data).map_err(|e| {
            BackupError::new(
                "data_file_is_link",
                format!(
                    "`{}` is a symbolic link whose target cannot be reached ({e}); no data was changed",
                    data.display()
                ),
                "point the link at the data file's place (or remove the link and set `[data] path` to that place), then retry",
            )
        }),
        _ => Ok(data.to_path_buf()),
    }
}

/// Base créée vide par une restauration pour en tenir le verrou : retirée si
/// la restauration échoue avant le renommage.
struct Placeholder(Option<PathBuf>);

impl Drop for Placeholder {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Tient la base `data` pour la remplacer. Absente, en crée une vide (en
/// `0600`) et la tient : un serveur qui démarre pendant la restauration
/// échoue (`data_file_in_use`) au lieu d'ouvrir une base que le renommage
/// final effacerait. Rend le verrou et `true` si la base existait.
fn hold_for_restore(data: &Path) -> Result<(Held, bool, Placeholder), BackupError> {
    if data.exists() {
        return Ok((hold(data)?, true, Placeholder(None)));
    }
    if let Some(dir) = data.parent()
        && !dir.as_os_str().is_empty()
    {
        create_private_dir(dir)?;
    }
    match create_private(data) {
        Ok(_) => {}
        // Créée entre-temps (un serveur qui démarre) : on la tient, ou on
        // apprend qu'elle est tenue.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            return Ok((hold(data)?, true, Placeholder(None)));
        }
        Err(e) => return Err(e.into()),
    }
    let mut placeholder = Placeholder(Some(data.to_path_buf()));
    let mut builder = Database::builder();
    builder.set_cache_size(1 << 20);
    match builder.create(data) {
        Ok(db) => Ok((Held::Writer(db), false, placeholder)),
        Err(DatabaseError::DatabaseAlreadyOpen) => {
            // Ce n'est plus notre fichier vide : ne pas le retirer.
            placeholder.0 = None;
            Err(in_use(data))
        }
        Err(e) => Err(storage(e)),
    }
}

/// Restaure `backup` à la place de la base `data`, qui doit être fermée.
/// L'ancienne base reste, sous `<data>.before-restore-<instant>`.
///
/// Les objets que la sauvegarde porte vont d'abord au magasin local de la
/// base ; la base restaurée ne garde pas leur copie.
pub fn restore(backup: &Path, data: &Path, schema: &Schema) -> Result<Restored, BackupError> {
    let objects = crate::objects::LocalObjects::beside(data);
    restore_with(backup, data, schema, &objects, || {})
}

/// `restore`, vers le magasin d'objets `objects`.
pub fn restore_into(
    backup: &Path,
    data: &Path,
    schema: &Schema,
    objects: &dyn crate::objects::ObjectStore,
) -> Result<Restored, BackupError> {
    restore_with(backup, data, schema, objects, || {})
}

/// `restore` ; `during_copy` est appelé pendant que la base est tenue, avant
/// la copie (les essais y démarrent un concurrent).
fn restore_with(
    backup: &Path,
    data: &Path,
    schema: &Schema,
    objects: &dyn crate::objects::ObjectStore,
    during_copy: impl FnOnce(),
) -> Result<Restored, BackupError> {
    let summary = inspect_against(backup, Some(schema))?;
    let target = restore_target(data)?;
    // Le verrou de la base est tenu jusqu'à la fin, qu'elle existe ou non :
    // aucun serveur ne l'ouvre pendant l'échange.
    let (lock, existed, mut placeholder) = hold_for_restore(&target)?;
    during_copy();
    let tmp = TempFile(temp_beside(&target, "restore"));
    let mut objects_written = 0u64;
    if summary.objects > 0 {
        // Les objets d'abord, puis la base sans leur copie.
        let db = Database::builder()
            .set_cache_size(COPY_CACHE)
            .open_read_only(backup)
            .map_err(|e| unreadable(backup, &e))?;
        let txn = db.begin_read()?;
        objects_written = extract_objects(&txn, objects)?;
        let copy = TempFile(temp_beside(&target, "restore-copy"));
        copy_trees(&txn, &copy.0, None, &[crate::objects::BACKUP_OBJECTS], &|| false, false)?;
        drop(txn);
        db.close().map_err(storage)?;
        std::fs::rename(&copy.0, &tmp.0)?;
    } else {
        copy_private(backup, &tmp.0)?;
    }
    let kept = if existed {
        let base = format!(
            "{}.before-restore-{}",
            target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            stamp(crate::value::now_micros())
        );
        let mut aside = target.with_file_name(&base);
        let mut n = 1;
        // L'ancienne base garde un second nom : le nom `data` ne manque
        // jamais, même un instant.
        loop {
            match std::fs::hard_link(&target, &aside) {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    n += 1;
                    aside = target.with_file_name(format!("{base}-{n}"));
                }
                Err(e) => return Err(storage(format!("cannot keep the old data file aside: {e}"))),
            }
        }
        // L'ancienne base ne garde que ce nom : lisible de son seul
        // propriétaire, comme une sauvegarde.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&aside, std::fs::Permissions::from_mode(0o600));
        }
        Some(aside)
    } else {
        None
    };
    std::fs::rename(&tmp.0, &target)?;
    placeholder.0 = None;
    // Le journal d'écriture de l'ancienne base (déjà rejoué par `hold`) ne
    // vaut rien pour la base restaurée.
    match std::fs::remove_file(crate::wal::path_of(&target)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    sync_dir(&target)?;
    // L'ancienne base, fermée sous son nouveau nom ; ou la base vide qui
    // tenait la place, qui n'a plus de nom.
    lock.close().map_err(storage)?;
    Ok(Restored {
        summary,
        objects_written,
        kept,
        target: (target != data).then_some(target),
    })
}

/// Déplace une sauvegarde déjà écrite (`src`) sous le nom `dest`, qui ne
/// doit pas exister : un lien dur sur le même système de fichiers, sinon
/// une copie synchronisée en `0600` ; `src` est retiré ensuite.
pub fn move_into(src: &Path, dest: &Path) -> Result<(), BackupError> {
    match std::fs::hard_link(src, dest) {
        Ok(()) => sync_dir(dest)?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(exists_refusal(dest)),
        Err(_) => {
            if dest.exists() {
                return Err(exists_refusal(dest));
            }
            let tmp = TempFile(temp_beside(dest, "copy"));
            copy_private(src, &tmp.0)?;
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
        // Aucun fichier temporaire ne reste (le journal d'écriture de la
        // base n'en est pas un, 19 décembre 2026).
        let names: Vec<String> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| !n.ends_with(".wal"))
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

    /// Le schéma des essais : les arbres de `trees()`, sans table.
    fn bare_schema() -> Schema {
        Schema {
            trees: trees(),
            ..Schema::default()
        }
    }

    /// Une base fermée de `n` paires, qui porte l'empreinte de `bare_schema`.
    fn served_base(path: &Path, n: u64) {
        let store = Store::open(path, &trees(), 8 << 20).unwrap();
        let (tables, indexes) = bare_schema().fingerprint();
        store
            .write(false, |w| {
                w.put(TREE_META, b"schema:tables", tables.as_bytes())?;
                w.put(TREE_META, b"schema:indexes", indexes.as_bytes())
            })
            .unwrap();
        for i in 0..n {
            put_pair(&store, i);
        }
        store.close().unwrap();
    }

    #[cfg(unix)]
    fn mode(p: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn a_restore_into_a_missing_data_file_holds_its_place() {
        let d = dir("race");
        served_base(&d.join("src.redb"), 5);
        backup_closed(&d.join("src.redb"), &d.join("bk.redb")).unwrap();
        let data = d.join("live/app.redb");
        // Un serveur qui démarre pendant la copie trouve la base tenue.
        let mut tried = None;
        let objects = crate::objects::LocalObjects::beside(&data);
        let done = restore_with(&d.join("bk.redb"), &data, &bare_schema(), &objects, || {
            tried = Some(Store::open(&data, &trees(), 8 << 20).map(|_| ()));
        })
        .unwrap();
        let e = tried.unwrap().unwrap_err();
        assert!(already_open(&e), "{e}");
        assert_eq!(done.kept, None);
        // Puis la base restaurée, et elle seule, s'ouvre.
        let s = inspect(&data).unwrap();
        assert_eq!(s.table_rows().collect::<Vec<_>>(), [("a", 5), ("b", 5)]);
        #[cfg(unix)]
        {
            assert_eq!(mode(&data), 0o600);
            assert_eq!(mode(&d.join("live")), 0o700);
            assert_eq!(mode(&d.join("bk.redb")), 0o600);
        }
        // Une restauration qui échoue ne laisse pas de base vide.
        let other = d.join("other/app.redb");
        std::fs::write(d.join("junk.redb"), b"junk").unwrap();
        assert!(restore(&d.join("junk.redb"), &other, &bare_schema()).is_err());
        assert!(!other.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_restore_keeps_the_old_file_private_and_goes_through_a_link() {
        let d = dir("link");
        served_base(&d.join("src.redb"), 3);
        backup_closed(&d.join("src.redb"), &d.join("bk.redb")).unwrap();
        std::fs::create_dir_all(d.join("vol")).unwrap();
        served_base(&d.join("vol/real.redb"), 1);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("vol/real.redb", d.join("app.redb")).unwrap();
            let done = restore(&d.join("bk.redb"), &d.join("app.redb"), &bare_schema()).unwrap();
            // Le lien reste un lien ; la base restaurée est sur son volume.
            assert!(d.join("app.redb").symlink_metadata().unwrap().file_type().is_symlink());
            let real = std::fs::canonicalize(d.join("vol/real.redb")).unwrap();
            assert_eq!(done.target.as_deref(), Some(real.as_path()));
            assert_eq!(inspect(&real).unwrap().table_rows().next(), Some(("a", 3)));
            let kept = done.kept.unwrap();
            assert_eq!(kept.parent(), real.parent());
            assert_eq!(inspect(&kept).unwrap().table_rows().next(), Some(("a", 1)));
            assert_eq!(mode(&kept), 0o600);
            assert_eq!(mode(&real), 0o600);
            // Un lien pendant : refusé.
            std::os::unix::fs::symlink("vol/none.redb", d.join("dangling.redb")).unwrap();
            let e = restore(&d.join("bk.redb"), &d.join("dangling.redb"), &bare_schema()).unwrap_err();
            assert_eq!(e.code, "data_file_is_link");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn restore_checks_every_tree_of_the_backup() {
        let d = dir("trees");
        served_base(&d.join("src.redb"), 2);
        let forged = |name: &str, change: &dyn Fn(&redb::WriteTransaction)| {
            let p = d.join(name);
            backup_closed(&d.join("src.redb"), &p).unwrap();
            let db = Database::create(&p).unwrap();
            let w = db.begin_write().unwrap();
            change(&w);
            w.commit().unwrap();
            drop(db);
            p
        };
        let multimap = forged("multi.redb", &|w| {
            let def = redb::MultimapTableDefinition::<&[u8], &[u8]>::new("evil");
            w.open_multimap_table(def)
                .unwrap()
                .insert(b"k".as_slice(), b"v".as_slice())
                .unwrap();
        });
        let extra = forged("extra.redb", &|w| {
            w.open_table(def("t/evil"))
                .unwrap()
                .insert(b"k".as_slice(), b"v".as_slice())
                .unwrap();
        });
        let foreign = forged("foreign.redb", &|w| {
            w.open_table(def("evil")).unwrap();
        });
        let missing = forged("missing.redb", &|w| {
            w.delete_table(def("t/a")).unwrap();
        });
        let typed = forged("typed.redb", &|w| {
            w.delete_table(def("t/b")).unwrap();
            w.open_table(TableDefinition::<u64, u64>::new("t/b")).unwrap();
        });
        let empty_extra = forged("empty-extra.redb", &|w| {
            w.open_table(def("t/old")).unwrap();
        });
        let data = d.join("data.redb");
        for (p, why) in [
            (&multimap, "multimap"),
            (&extra, "t/evil"),
            (&foreign, "evil"),
            (&missing, "t/a"),
            (&typed, "t/b"),
        ] {
            let e = restore(p, &data, &bare_schema()).unwrap_err();
            assert_eq!(e.code, "backup_unreadable", "{e}");
            assert!(e.message.contains(why), "{e}");
            assert!(!data.exists());
        }
        // Un arbre de table vide qu'une migration a laissé : admis.
        restore(&empty_extra, &data, &bare_schema()).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_open_to_other_accounts_is_recognised() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("opendir");
        let sub = d.join("b");
        std::fs::create_dir(&sub).unwrap();
        for (m, open) in [
            (0o777, true),
            (0o1777, true),
            (0o730, true),
            (0o702, true),
            (0o755, false),
            (0o700, false),
        ] {
            std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(m)).unwrap();
            assert_eq!(open_dir_mode(&sub).is_some(), open, "{m:o}");
        }
        assert_eq!(open_dir_mode(&d.join("absent")), None);
        std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o700)).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn orphan_temporary_files_are_swept_and_others_kept() {
        let d = dir("orphans");
        // Un processus qui n'existe pas (au-delà de `pid_max`).
        let dead = ".app-20260101T000000Z-0123456789abcdef.redb.backup-4194399-0";
        let mine = format!(".app.redb.backup-{}-3", std::process::id());
        for name in [
            dead,
            mine.as_str(),
            "app.redb",
            ".app.redb.restore-4194399-0",
            "notes.txt",
        ] {
            std::fs::write(d.join(name), b"x").unwrap();
        }
        if Path::new("/proc/self").exists() {
            assert_eq!(sweep_orphans(&d), [dead.to_string()]);
        }
        assert!(d.join(&mine).exists());
        assert!(d.join("app.redb").exists() && d.join("notes.txt").exists());
        assert!(d.join(".app.redb.restore-4194399-0").exists());
        assert!(sweep_orphans(&d.join("absent")).is_empty());
        assert_eq!(orphan_pid(".x.redb.backup-12-3"), Some(12));
        assert_eq!(orphan_pid(".redb.backup-12-3"), None);
        assert_eq!(orphan_pid("x.redb.backup-12-3"), None);
        assert_eq!(orphan_pid(".x.redb.backup-12"), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_backup_name_is_unpredictable_and_recognised() {
        let a = backup_name("app", 0, [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]);
        assert_eq!(a, "app-19700101T000000Z-0123456789abcdef.redb");
        assert!(is_backup_name("app", &a));
        for bad in [
            "app-19700101T000000Z.redb",
            "app-19700101T000000Z-0123456789abcdeg.redb",
            "app-19700101T000000Z-0123456789abcdef.redb.x",
            "other-19700101T000000Z-0123456789abcdef.redb",
            "../app-19700101T000000Z-0123456789abcdef.redb",
            "app-1970010XT000000Z-0123456789abcdef.redb",
        ] {
            assert!(!is_backup_name("app", bad), "{bad}");
        }
        #[cfg(unix)]
        {
            let d = dir("modes");
            served_base(&d.join("src.redb"), 1);
            create_private_dir(&d.join("bk/deep")).unwrap();
            assert_eq!(mode(&d.join("bk")), 0o700);
            backup_closed(&d.join("src.redb"), &d.join("bk/deep/one.redb")).unwrap();
            assert_eq!(mode(&d.join("bk/deep/one.redb")), 0o600);
            create_private_data_file(&d.join("new/app.redb")).unwrap();
            assert_eq!(mode(&d.join("new/app.redb")), 0o600);
            assert_eq!(shared_mode(&d.join("new/app.redb")), None);
            let _ = std::fs::remove_dir_all(&d);
        }
    }
}

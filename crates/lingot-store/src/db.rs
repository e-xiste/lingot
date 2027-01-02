//! Accès à redb : base, transactions de lecture et d'écriture.
//!
//! Tous les arbres ont des clés et des valeurs en octets. L'écriture tient un
//! journal d'annulation : plusieurs actions partagent une transaction redb (un
//! seul `fsync` pour le lot), et une action en échec est défaite sans toucher
//! aux autres.

use redb::{
    Database, Durability, ReadOnlyTable, ReadTransaction, ReadableDatabase, ReadableTable, ReadableTableMetadata,
    Table, TableDefinition, WriteTransaction,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use crate::objects::{Inflight, LocalObjects, ObjectStore, Quota};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError(pub String);

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "storage error: {}", self.0)
    }
}

impl std::error::Error for StoreError {}

macro_rules! from_redb {
    ($($t:ty),*) => {$(
        impl From<$t> for StoreError {
            fn from(e: $t) -> Self {
                StoreError(e.to_string())
            }
        }
    )*};
}
from_redb!(
    redb::DatabaseError,
    redb::TransactionError,
    redb::TableError,
    redb::StorageError,
    redb::CommitError,
    redb::SetDurabilityError,
    std::io::Error
);

type Bytes = &'static [u8];

fn def(name: &str) -> TableDefinition<'_, Bytes, Bytes> {
    TableDefinition::new(name)
}

/// Fonction appelée pour chaque couple (clé, valeur) d'un parcours.
pub type ScanFn<'a> = dyn FnMut(&[u8], &[u8]) -> Result<bool, StoreError> + 'a;

/// Lecture d'arbres, commune aux deux sortes de transactions.
pub trait Reader {
    /// Copie la valeur de `key` dans `buf`. Rend `false` si la clé manque.
    fn get(&self, tree: usize, key: &[u8], buf: &mut Vec<u8>) -> Result<bool, StoreError>;

    fn contains(&self, tree: usize, key: &[u8]) -> Result<bool, StoreError>;

    /// Parcourt un intervalle de clés dans l'ordre. `f` rend `false` pour
    /// arrêter.
    fn scan(&self, tree: usize, lo: Bound<&[u8]>, hi: Bound<&[u8]>, f: &mut ScanFn<'_>) -> Result<(), StoreError>;

    /// Parcourt le même intervalle à rebours, de la plus grande clé à la
    /// plus petite (page précédente d'une vue paginée, tranche 4).
    fn scan_rev(&self, tree: usize, lo: Bound<&[u8]>, hi: Bound<&[u8]>, f: &mut ScanFn<'_>) -> Result<(), StoreError>;

    /// Nombre d'entrées de l'arbre, lu dans son en-tête sans le parcourir.
    /// `None` : ce lecteur ne le sait pas.
    fn entries(&self, _tree: usize) -> Result<Option<u64>, StoreError> {
        Ok(None)
    }
}

/// Ce que le verrou de `Store` protège. Une lecture ne prend que ce verrou,
/// en partage, le temps d'ouvrir sa transaction : le même coût qu'avant la
/// fermeture explicite, où il gardait déjà la liste des arbres.
struct Shared {
    /// `None` après `close` : la base est fermée, plus rien ne s'ouvre.
    db: Option<Database>,
    /// Noms des arbres ; l'indice est l'identifiant utilisé par les plans.
    /// Remplaçable à chaud (mode `dev`) : une transaction garde la liste
    /// qu'elle a vue à son ouverture.
    trees: Arc<[String]>,
}

pub struct Store {
    shared: RwLock<Shared>,
    /// Magasin des contenus de fichiers et quotas (10 décembre 2026) : le
    /// magasin local à côté de la base, sauf si le serveur en pose un autre
    /// (`set_objects`).
    objects: RwLock<(Arc<dyn ObjectStore>, Quota)>,
    /// Envois en cours et pause du ramasse-miettes (`crate::objects`).
    inflight: Arc<Inflight>,
    /// Journal d'écriture en tête (`crate::wal`). `None` : chaque écriture
    /// durable attend le `fsync` de redb (base sans arbre `meta`, ou d'un
    /// format d'avant 5 jusqu'à sa migration). Tenu pendant toute écriture :
    /// l'ordre du journal est celui des validations.
    wal: Mutex<Option<crate::wal::Wal>>,
    /// Chemin du fichier de données, pour le journal.
    path: PathBuf,
    /// Entrées du journal rejouées à l'ouverture (arrêt brutal).
    replayed: std::sync::atomic::AtomicUsize,
    /// Rang de la dernière validation (#27) : chaque transaction d'écriture
    /// validée le fait avancer, après sa validation.
    seq: AtomicU64,
    /// Par arbre (indice modulo `VERSION_SLOTS`), le rang de la dernière
    /// validation qui l'a écrit. Un résultat calculé dans une lecture
    /// ouverte au rang `n` vaut tant que les arbres qu'elle a lus portent
    /// un rang au plus `n` (`unchanged_since`). Deux arbres qui partagent
    /// une case s'invalident l'un l'autre : un coût, jamais une erreur.
    versions: Box<[AtomicU64]>,
}

/// Cases de `Store::versions`.
const VERSION_SLOTS: usize = 4096;

/// Erreur rendue par toute écriture après un échec du journal suivi d'un
/// échec du point de reprise : le disque refuse d'écrire.
pub const BROKEN: &str = "the write-ahead log and the data file both failed to write; no write is accepted until the server restarts on a working disk";

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

/// Rejoue dans `txn` les écritures des entrées `payloads`, dans l'ordre.
fn replay_into(txn: &WriteTransaction, payloads: &[Vec<u8>]) -> Result<(), StoreError> {
    for p in payloads {
        let ops = crate::wal::ops(p).ok_or_else(|| StoreError("the write-ahead log holds a malformed entry".into()))?;
        for op in ops {
            match op {
                crate::wal::Op::Put(tree, k, v) => {
                    txn.open_table(def(tree))?.insert(k, v)?;
                }
                crate::wal::Op::Del(tree, k) => {
                    txn.open_table(def(tree))?.remove(k)?;
                }
                crate::wal::Op::Clear(tree) => {
                    txn.open_table(def(tree))?.retain(|_, _| false)?;
                }
            }
        }
    }
    Ok(())
}

/// L'identifiant de journal rangé dans `meta`, lu dans une transaction
/// d'écriture. `None` : aucun.
fn wal_id_in(txn: &WriteTransaction) -> Result<Option<u64>, StoreError> {
    let t = txn.open_table(def(crate::schema::SYS_TREES[crate::schema::TREE_META]))?;
    let v = t.get(crate::wal::KEY_WAL)?;
    Ok(v.and_then(|g| <[u8; 8]>::try_from(g.value()).ok())
        .map(u64::from_le_bytes)
        .filter(|&id| id != 0))
}

/// Relève à `DATA_FORMAT` une base de format 5 (le journal d'écriture est
/// la seule différence avec le format 6). Les formats plus anciens passent
/// par leur migration, qui relève elle-même le format.
fn raise_format(txn: &WriteTransaction) -> Result<(), StoreError> {
    let mut t = txn.open_table(def(crate::schema::SYS_TREES[crate::schema::TREE_META]))?;
    let recorded = match t.get(crate::format::KEY_FORMAT)? {
        Some(v) => crate::format::decode(v.value()).unwrap_or(0),
        None => 0,
    };
    if (5..crate::format::DATA_FORMAT).contains(&recorded) {
        t.insert(
            crate::format::KEY_FORMAT,
            crate::format::DATA_FORMAT.to_le_bytes().as_slice(),
        )?;
    }
    Ok(())
}

fn set_wal_id(txn: &WriteTransaction, id: u64) -> Result<(), StoreError> {
    let mut t = txn.open_table(def(crate::schema::SYS_TREES[crate::schema::TREE_META]))?;
    t.insert(crate::wal::KEY_WAL, id.to_le_bytes().as_slice())?;
    Ok(())
}

/// Rejoue le journal d'une base qu'aucun serveur ne tient (sauvegarde,
/// export ou restauration hors serveur) : après un arrêt brutal, la base
/// seule ne porte pas les dernières écritures. Ne fait rien sans journal,
/// sans entrée à rejouer, ou si un autre processus tient la base.
pub(crate) fn recover_file(data: &Path) -> Result<usize, StoreError> {
    let log = crate::wal::path_of(data);
    if !log.exists() || !data.exists() {
        return Ok(0);
    }
    // En lecture seule d'abord : sans entrée à rejouer (le cas d'une base
    // fermée proprement), le fichier n'est pas touché, pas même son en-tête.
    {
        let db = match Database::builder().open_read_only(data) {
            Ok(db) => db,
            Err(redb::DatabaseError::DatabaseAlreadyOpen) => return Ok(0),
            // Illisible en lecture seule (base à réparer) : l'ouverture en
            // écriture ci-dessous tranche.
            Err(_) => return recover_writable(data, &log),
        };
        let txn = db.begin_read()?;
        let id = match txn.open_table(def(crate::schema::SYS_TREES[crate::schema::TREE_META])) {
            Ok(t) => t
                .get(crate::wal::KEY_WAL)?
                .and_then(|g| <[u8; 8]>::try_from(g.value()).ok())
                .map(u64::from_le_bytes)
                .filter(|&id| id != 0),
            Err(_) => None,
        };
        let Some(id) = id else { return Ok(0) };
        if crate::wal::read(&log, id)?.is_empty() {
            return Ok(0);
        }
    }
    recover_writable(data, &log)
}

fn recover_writable(data: &Path, log: &Path) -> Result<usize, StoreError> {
    let db = match Database::builder().open(data) {
        Ok(db) => db,
        Err(redb::DatabaseError::DatabaseAlreadyOpen) => return Ok(0),
        Err(e) => return Err(e.into()),
    };
    let txn = db.begin_write()?;
    let n = match wal_id_in(&txn) {
        Ok(Some(id)) => {
            let payloads = crate::wal::read(log, id)?;
            if !payloads.is_empty() {
                replay_into(&txn, &payloads)?;
                set_wal_id(&txn, crate::wal::fresh_id(id))?;
            }
            payloads.len()
        }
        _ => 0,
    };
    if n > 0 {
        txn.commit()?;
    } else {
        txn.abort()?;
    }
    db.close()?;
    Ok(n)
}

/// Erreur rendue par toute ouverture de transaction après `Store::close`.
pub const CLOSED: &str = "the data file is closed (the server is stopping)";

fn closed() -> StoreError {
    StoreError(CLOSED.into())
}

impl Store {
    /// Ouvre ou crée la base et s'assure que tous les arbres existent.
    pub fn open(path: &Path, trees: &[String], cache_bytes: usize) -> Result<Store, StoreError> {
        Self::open_reporting(path, trees, cache_bytes, || {})
    }

    /// Comme `open`. `on_repair` est appelé une fois, avant le travail, si le
    /// fichier n'avait pas été fermé proprement : redb le relit alors en
    /// entier pour reconstruire l'état de son allocateur, ce qui prend du
    /// temps sur une grosse base.
    pub fn open_reporting(
        path: &Path,
        trees: &[String],
        cache_bytes: usize,
        on_repair: impl Fn() + 'static,
    ) -> Result<Store, StoreError> {
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
        {
            std::fs::create_dir_all(dir)?;
        }
        let mut builder = Database::builder();
        builder.set_cache_size(cache_bytes);
        // redb appelle ceci à chaque étape d'une réparation, et jamais pour un
        // fichier fermé proprement ou neuf (`Database::new`, redb 5).
        let told = std::cell::Cell::new(false);
        builder.set_repair_callback(move |_| {
            if !told.replace(true) {
                on_repair();
            }
        });
        let db = builder.create(path)?;
        // Le format se lit avant toute écriture de Lingot : une base d'un
        // binaire plus récent est refusée telle quelle, sans même un arbre
        // créé. (redb a pu écrire avant : sa réparation d'un fichier mal
        // fermé ; elle ne touche pas au contenu des arbres.)
        let fresh = match read_format(&db)? {
            None => true,
            Some(found) => {
                crate::format::check(found)?;
                false
            }
        };
        let store = Store {
            shared: RwLock::new(Shared {
                db: Some(db),
                trees: Arc::from(Vec::new()),
            }),
            objects: RwLock::new((Arc::new(LocalObjects::beside(path)), Quota::default())),
            inflight: Inflight::new(),
            wal: Mutex::new(None),
            path: path.to_path_buf(),
            replayed: std::sync::atomic::AtomicUsize::new(0),
            seq: AtomicU64::new(0),
            versions: (0..VERSION_SLOTS).map(|_| AtomicU64::new(0)).collect(),
        };
        store.set_trees(trees)?;
        // Base neuve : elle naît au format de ce binaire.
        let meta = crate::schema::SYS_TREES[crate::schema::TREE_META];
        if fresh && trees.get(crate::schema::TREE_META).is_some_and(|t| t == meta) {
            store.write(true, |w| crate::format::raise(w).map(|_| ()))?;
        }
        if trees.get(crate::schema::TREE_META).is_some_and(|t| t == meta) {
            store.attach_wal()?;
        }
        Ok(store)
    }

    /// Rejoue le journal d'écriture laissé par un arrêt brutal et ouvre le
    /// journal. Sans entrée à rejouer, l'ouverture n'écrit rien : une
    /// commande qui refuse ensuite la base (schéma, arbre inconnu) la laisse
    /// telle quelle ; le premier point de reprise est posé par la première
    /// écriture. Une base d'un format d'avant 5 attend sa migration : elle
    /// s'écrit sans journal jusqu'à la prochaine ouverture. Une base de
    /// format 5 passe au format 6 par le premier point de reprise : un
    /// binaire plus ancien ne lirait pas le journal.
    fn attach_wal(&self) -> Result<(), StoreError> {
        let mut g = lock(&self.wal);
        let (recorded, old) = {
            let r = self.read()?;
            let mut buf = Vec::new();
            let old = if r.get(crate::schema::TREE_META, crate::wal::KEY_WAL, &mut buf)? {
                <[u8; 8]>::try_from(buf.as_slice())
                    .ok()
                    .map(u64::from_le_bytes)
                    .filter(|&id| id != 0)
            } else {
                None
            };
            (crate::format::recorded(&r)?, old)
        };
        let payloads = match old {
            Some(id) => crate::wal::read(&crate::wal::path_of(&self.path), id)?,
            None => Vec::new(),
        };
        let enable = recorded >= 5;
        let mut fresh = None;
        if !payloads.is_empty() {
            let (txn, _) = self.begin_write()?;
            replay_into(&txn, &payloads)?;
            let id = crate::wal::fresh_id(old.unwrap_or(0));
            set_wal_id(&txn, id)?;
            if enable {
                raise_format(&txn)?;
            }
            txn.commit()?;
            self.replayed
                .store(payloads.len(), std::sync::atomic::Ordering::Relaxed);
            fresh = Some(id);
        }
        if !enable {
            return Ok(());
        }
        // Un journal qu'on ne peut pas créer (volume plein, dossier en lecture
        // seule pour ce fichier) ne bloque pas l'ouverture : la base écrit
        // alors comme avant le journal, chaque validation synchronisée.
        match crate::wal::Wal::open(&self.path, fresh.unwrap_or(0)) {
            Ok(mut wal) => {
                wal.pending = fresh.is_none();
                *g = Some(wal);
            }
            Err(e) => eprintln!(
                "lingot: warning: cannot create the write-ahead log `{}` ({e}): writes are made durable one by one, about four times slower; free {} KiB beside the data file to get it back",
                crate::wal::path_of(&self.path).display(),
                crate::wal::INITIAL >> 10
            ),
        }
        Ok(())
    }

    /// Point de reprise : valide redb avec `fsync` (ce qui rend durables les
    /// validations d'avant) et tire un nouvel identifiant de journal ; une
    /// base de format 5 passe au format 6 par la même validation. En échec,
    /// le journal est marqué cassé.
    fn checkpoint(&self, wal: &mut crate::wal::Wal) -> Result<(), StoreError> {
        let run = || -> Result<u64, StoreError> {
            let (txn, _) = self.begin_write()?;
            let id = crate::wal::fresh_id(wal.id);
            set_wal_id(&txn, id)?;
            raise_format(&txn)?;
            txn.commit()?;
            Ok(id)
        };
        match run() {
            Ok(id) => {
                wal.reset(id);
                Ok(())
            }
            Err(e) => {
                wal.broken = true;
                Err(e)
            }
        }
    }

    /// Écritures validées que l'ouverture a rejouées depuis le journal (un
    /// arrêt brutal les avait laissées hors de la base).
    pub fn replayed(&self) -> usize {
        self.replayed.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Entrées du journal depuis le dernier point de reprise (supervision,
    /// essais). `None` : pas de journal.
    pub fn wal_records(&self) -> Option<u64> {
        lock(&self.wal).as_ref().map(|w| w.records())
    }

    /// Remplace le magasin d'objets et les quotas (`[storage]`).
    pub fn set_objects(&self, objects: Arc<dyn ObjectStore>, quota: Quota) {
        match self.objects.write() {
            Ok(mut o) => *o = (objects, quota),
            Err(p) => *p.into_inner() = (objects, quota),
        }
    }

    /// Le magasin d'objets.
    pub fn objects(&self) -> Arc<dyn ObjectStore> {
        match self.objects.read() {
            Ok(o) => o.0.clone(),
            Err(p) => p.into_inner().0.clone(),
        }
    }

    /// Les envois en cours, que le ramasse-miettes épargne.
    pub fn inflight(&self) -> Arc<Inflight> {
        self.inflight.clone()
    }

    /// Les quotas du magasin.
    pub fn quota(&self) -> Quota {
        match self.objects.read() {
            Ok(o) => o.1,
            Err(p) => p.into_inner().1,
        }
    }

    /// Compacte le fichier (après `objects::migrate_legacy`, qui en vide
    /// l'arbre des contenus) : redb rend au système la place libre de la
    /// fin du fichier. Aucune transaction ne doit être ouverte.
    pub fn compact(&self) -> Result<bool, StoreError> {
        self.compact_with(redb::CompactionMode::Maximum)
    }

    /// Rend la place libre de la fin du fichier sans refaire les pages : pour
    /// un import, qui vient de les écrire pleines (#47).
    pub fn trim(&self) -> Result<bool, StoreError> {
        self.compact_with(redb::CompactionMode::Balanced)
    }

    fn compact_with(&self, mode: redb::CompactionMode) -> Result<bool, StoreError> {
        let mut g = lock(&self.wal);
        if let Some(w) = g.as_mut()
            && w.records() > 0
        {
            self.checkpoint(w)?;
        }
        let mut s = match self.shared.write() {
            Ok(s) => s,
            Err(p) => p.into_inner(),
        };
        let db = s.db.as_mut().ok_or_else(closed)?;
        let mut any = false;
        while db.compact(mode).map_err(|e| StoreError(e.to_string()))? {
            any = true;
        }
        Ok(any)
    }

    fn shared(&self) -> std::sync::RwLockReadGuard<'_, Shared> {
        match self.shared.read() {
            Ok(s) => s,
            Err(p) => p.into_inner(),
        }
    }

    /// Ouvre une transaction d'écriture, avec la liste des arbres du moment.
    /// Attend la fin de celle en cours : redb n'a qu'un écrivain.
    fn begin_write(&self) -> Result<(WriteTransaction, Arc<[String]>), StoreError> {
        let shared = self.shared();
        let db = shared.db.as_ref().ok_or_else(closed)?;
        Ok((db.begin_write()?, shared.trees.clone()))
    }

    /// Remplace la liste des arbres et crée ceux qui manquent.
    pub fn set_trees(&self, trees: &[String]) -> Result<(), StoreError> {
        let (txn, _) = self.begin_write()?;
        for name in trees {
            txn.open_table(def(name))?;
        }
        txn.commit()?;
        let new: Arc<[String]> = trees.into();
        match self.shared.write() {
            Ok(mut s) => s.trees = new,
            Err(p) => p.into_inner().trees = new,
        }
        // Les indices des arbres changent : plus aucun résultat ne vaut.
        let n = self.seq.fetch_add(1, Ordering::AcqRel) + 1;
        self.versions.iter().for_each(|v| v.store(n, Ordering::Release));
        Ok(())
    }

    /// Octets que tient le cache de redb (pages lues et tampon d'écriture).
    pub fn cache_bytes(&self) -> usize {
        self.shared().db.as_ref().map_or(0, Database::cached_bytes)
    }

    /// Rend la mémoire du cache de lecture de redb (issue #31) : appelé par
    /// le serveur après un long repos. Les pages se relisent ensuite du
    /// fichier, que le système garde le plus souvent en mémoire. Rend les
    /// octets du cache avant et après.
    pub fn release_cache(&self) -> (usize, usize) {
        let shared = self.shared();
        let Some(db) = shared.db.as_ref() else {
            return (0, 0);
        };
        let before = db.cached_bytes();
        db.release_read_cache();
        (before, db.cached_bytes())
    }

    /// Écrit d'avance les pages que le prochain point de reprise écrirait
    /// d'un coup (#42), sauf les `keep` octets les plus récents. Rend les
    /// octets écrits.
    pub fn write_back(&self, keep: usize) -> Result<usize, StoreError> {
        match self.shared().db.as_ref() {
            Some(db) => Ok(db.write_back(keep)?),
            None => Ok(0),
        }
    }

    /// Attend que les pages écrites par `write_back` soient sur le disque.
    pub fn sync_written(&self) -> Result<(), StoreError> {
        match self.shared().db.as_ref() {
            Some(db) => Ok(db.sync_written()?),
            None => Ok(()),
        }
    }

    /// Rang de validation d'une lecture : celui que `read` a relevé avant
    /// d'ouvrir sa transaction (`ReadTx::seq`).
    pub fn seq(&self) -> u64 {
        self.seq.load(Ordering::Acquire)
    }

    /// Vrai si aucune validation postérieure au rang `seq` n'a écrit l'un
    /// des arbres `trees` (#27).
    pub fn unchanged_since(&self, trees: &[usize], seq: u64) -> bool {
        trees
            .iter()
            .all(|&t| self.versions[t % VERSION_SLOTS].load(Ordering::Acquire) <= seq)
    }

    /// Une validation a écrit les arbres marqués dans `touched` : le rang
    /// avance, puis chacun d'eux le prend. Appelé juste après la validation
    /// redb, avant le journal : une écriture validée puis un journal en
    /// échec restent vues (rapport n° 77, m1) ; une lecture ouverte avant la
    /// validation voit toujours un rang plus grand que le sien.
    fn bump(&self, touched: &[bool]) {
        if !touched.iter().any(|&t| t) {
            return;
        }
        let n = self.seq.fetch_add(1, Ordering::AcqRel) + 1;
        for (t, _) in touched.iter().enumerate().filter(|(_, w)| **w) {
            self.versions[t % VERSION_SLOTS].fetch_max(n, Ordering::AcqRel);
        }
    }

    /// Transaction de lecture redb nue : un instantané de tout le fichier
    /// (sauvegarde).
    pub(crate) fn begin_raw_read(&self) -> Result<ReadTransaction, StoreError> {
        let shared = self.shared();
        let db = shared.db.as_ref().ok_or_else(closed)?;
        Ok(db.begin_read()?)
    }

    pub fn read(&self) -> Result<ReadTx, StoreError> {
        // Le rang avant l'ouverture : une validation que la lecture ne voit
        // pas porte un rang plus grand.
        let seq = self.seq();
        let (txn, trees) = {
            let shared = self.shared();
            let db = shared.db.as_ref().ok_or_else(closed)?;
            (db.begin_read()?, shared.trees.clone())
        };
        let tables = (0..trees.len()).map(|_| OnceCell::new()).collect();
        Ok(ReadTx {
            txn,
            tables,
            trees,
            seq,
        })
    }

    /// Ferme la base : les validations sans `fsync` deviennent durables, et
    /// redb inscrit l'état de son allocateur, de sorte que l'ouverture
    /// suivante ne répare rien. Ensuite toute ouverture de transaction rend
    /// l'erreur `CLOSED` ; une lecture encore ouverte rend une erreur à son
    /// prochain accès au fichier. Sans effet la seconde fois.
    ///
    /// Aucune écriture ne doit être en cours : redb reporterait alors la
    /// fermeture à la fin de cette écriture et le dirait par une erreur
    /// (`Database::close`, redb 5). L'appelant arrête donc d'abord le fil
    /// d'écriture.
    pub fn close(&self) -> Result<(), StoreError> {
        // Le journal sort des mains du magasin : plus aucune écriture.
        let wal = lock(&self.wal).take();
        let db = match self.shared.write() {
            Ok(mut s) => s.db.take(),
            Err(p) => p.into_inner().db.take(),
        };
        if let Some(db) = db {
            // redb rend durables les validations sans `fsync` à sa fermeture.
            db.close()?;
            // La base fermée porte tout : le journal ne doit plus rien
            // rejouer. Effacer sa première entrée suffit (la lecture exige
            // une suite depuis le rang 0), sans toucher à la base.
            if let Some(mut w) = wal.filter(|w| !w.broken && w.records() > 0) {
                w.invalidate()?;
            }
        }
        Ok(())
    }

    /// État pour `GET /_lingot/health` (#17) : `Err` si la base est fermée,
    /// ou si le journal et le fichier ont tous deux refusé d'écrire
    /// (`BROKEN`). N'attend jamais une écriture en cours : le journal tenu
    /// par elle vaut un état sain.
    pub fn health(&self) -> Result<(), &'static str> {
        if self.shared().db.is_none() {
            return Err("storage_closed");
        }
        let broken = match self.wal.try_lock() {
            Ok(g) => g.as_ref().is_some_and(|w| w.broken),
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner().as_ref().is_some_and(|w| w.broken),
            Err(std::sync::TryLockError::WouldBlock) => false,
        };
        if broken { Err("storage_broken") } else { Ok(()) }
    }

    /// Exécute `f` dans une transaction d'écriture, validée si `f` rend `Ok`.
    /// `durable` : l'écriture dure avant que `write` rende la main (`fsync`
    /// du journal d'écriture, ou de redb sans journal).
    pub fn write<R, E: From<StoreError>>(
        &self,
        durable: bool,
        f: impl FnOnce(&WriteTx) -> Result<R, E>,
    ) -> Result<R, E> {
        let mut guard = lock(&self.wal);
        if guard.as_ref().is_some_and(|w| w.broken) {
            return Err(StoreError(BROKEN.into()).into());
        }
        // Volume presque plein : le journal s'efface, la base redevient
        // propre (point de reprise s'il reste des entrées) et chaque
        // validation est durable.
        let mut low = false;
        if let Some(wal) = guard.as_mut()
            && wal.low_space()
        {
            if wal.records() > 0 {
                self.checkpoint(wal)?;
            }
            low = true;
        }
        let logging = guard.is_some() && !low;
        // Premier point de reprise de cette ouverture : l'identifiant neuf
        // avant la première entrée.
        if let Some(wal) = guard.as_mut()
            && logging
            && wal.pending
        {
            self.checkpoint(wal)?;
        }
        let (mut txn, trees) = self.begin_write()?;
        if !durable || logging {
            txn.set_durability(Durability::None).map_err(StoreError::from)?;
        }
        let (objects, quota) = match self.objects.read() {
            Ok(o) => (o.0.clone(), o.1),
            Err(p) => {
                let o = p.into_inner();
                (o.0.clone(), o.1)
            }
        };
        let holds;
        let touched;
        let result = {
            let w = WriteTx {
                objects,
                quota,
                txn: &txn,
                tables: (0..trees.len()).map(|_| RefCell::new(None)).collect(),
                trees: &trees,
                undo: RefCell::new(Vec::new()),
                dirty: RefCell::new(vec![false; trees.len()]),
                counted: Cell::new(0),
                touched: RefCell::new(vec![false; trees.len()]),
                author: RefCell::new(None),
                deferred: (0..trees.len()).map(|_| RefCell::new(None)).collect(),
                orphans: RefCell::new(Vec::new()),
                inflight: self.inflight.clone(),
                holds: RefCell::new(Vec::new()),
                log: RefCell::new(logging.then(crate::wal::Log::default)),
            };
            // Les écritures différées entrent dans l'arbre avant la
            // validation.
            let out = f(&w).and_then(|r| {
                w.flush_all()?;
                Ok(r)
            });
            let orphans = w.orphans.take();
            holds = w.holds.take();
            touched = w.touched.take();
            let log = w.log.take();
            match out {
                Ok(r) => Ok((r, orphans, log)),
                Err(e) => Err((e, orphans)),
            }
        };
        match result {
            Ok((r, orphans, log)) => {
                let mut lasting = durable;
                match (guard.as_mut().filter(|_| logging), log) {
                    // Trop d'écritures pour le journal : redb valide avec
                    // `fsync`, et c'est un point de reprise.
                    (Some(wal), Some(log)) if log.overflowed() => {
                        let id = crate::wal::fresh_id(wal.id);
                        set_wal_id(&txn, id)?;
                        txn.set_durability(Durability::Immediate).map_err(StoreError::from)?;
                        txn.commit().map_err(StoreError::from)?;
                        self.bump(&touched);
                        wal.reset(id);
                        lasting = true;
                    }
                    (Some(wal), Some(log)) => {
                        txn.commit().map_err(StoreError::from)?;
                        self.bump(&touched);
                        let logged = if log.is_empty() {
                            if durable { wal.sync().map(|_| true) } else { Ok(true) }
                        } else {
                            wal.append(&log, durable)
                        };
                        if !matches!(logged, Ok(true)) {
                            // Journal plein ou en échec : le point de reprise
                            // rend la transaction durable.
                            self.checkpoint(wal)?;
                            lasting = true;
                        } else if wal.due() {
                            // Déjà durable par le journal : un échec ici ne
                            // la défait pas, il ferme les écritures suivantes.
                            lasting |= self.checkpoint(wal).is_ok();
                        }
                    }
                    _ => {
                        txn.commit().map_err(StoreError::from)?;
                        self.bump(&touched);
                    }
                }
                drop(guard);
                // Les objets rangés dans la transaction sont restés tenus
                // jusqu'ici : leur référence est maintenant dans la base.
                drop(holds);
                // Une validation durable libère aussi ce qu'attendaient les
                // validations sans `fsync` d'avant.
                if lasting || !orphans.is_empty() {
                    self.inflight.orphaned(orphans, lasting);
                }
                Ok(r)
            }
            Err((e, orphans)) => {
                txn.abort().map_err(StoreError::from)?;
                drop(holds);
                // Les objets que la transaction défaite a rangés
                // (`WriteTx::placed`) sont à réexaminer : `reap` relit la
                // base et ne retire que ce que rien ne référence.
                for sha in orphans {
                    self.inflight.orphan(sha);
                }
                Err(e)
            }
        }
    }
}

/// Le format inscrit dans `meta`, lu sans rien créer. `None` : pas d'arbre
/// `meta` (fichier neuf) ; `Some(0)` : base d'avant le format.
fn read_format(db: &Database) -> Result<Option<u64>, StoreError> {
    let txn = db.begin_read()?;
    let meta = crate::schema::SYS_TREES[crate::schema::TREE_META];
    let table = match txn.open_table(def(meta)) {
        Ok(t) => t,
        Err(redb::TableError::TableDoesNotExist(_)) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    match table.get(crate::format::KEY_FORMAT)? {
        None => Ok(Some(0)),
        Some(v) => crate::format::decode(v.value())
            .map(Some)
            .ok_or_else(|| StoreError(crate::format::unreadable())),
    }
}

pub struct ReadTx {
    txn: ReadTransaction,
    tables: Vec<OnceCell<ReadOnlyTable<Bytes, Bytes>>>,
    trees: Arc<[String]>,
    seq: u64,
}

impl ReadTx {
    /// Rang de validation relevé avant l'ouverture (`Store::unchanged_since`).
    pub fn seq(&self) -> u64 {
        self.seq
    }

    fn table(&self, tree: usize) -> Result<&ReadOnlyTable<Bytes, Bytes>, StoreError> {
        if let Some(t) = self.tables[tree].get() {
            return Ok(t);
        }
        let t = self.txn.open_table(def(&self.trees[tree]))?;
        Ok(self.tables[tree].get_or_init(|| t))
    }

    /// Nombre d'entrées d'un arbre, sans parcours (redb le garde dans la
    /// racine de l'arbre). Sert à la supervision (sessions enregistrées).
    pub fn len(&self, tree: usize) -> Result<u64, StoreError> {
        Ok(self.table(tree)?.len()?)
    }
}

fn scan_table<T: ReadableTable<Bytes, Bytes>>(
    t: &T,
    lo: Bound<&[u8]>,
    hi: Bound<&[u8]>,
    rev: bool,
    f: &mut ScanFn<'_>,
) -> Result<(), StoreError> {
    let range = t.range((lo, hi))?;
    let mut each = |item: Result<(redb::AccessGuard<'_, Bytes>, redb::AccessGuard<'_, Bytes>), redb::StorageError>| {
        let (k, v) = item?;
        f(k.value(), v.value())
    };
    if rev {
        for item in range.rev() {
            if !each(item)? {
                break;
            }
        }
    } else {
        for item in range {
            if !each(item)? {
                break;
            }
        }
    }
    Ok(())
}

impl Reader for ReadTx {
    fn entries(&self, tree: usize) -> Result<Option<u64>, StoreError> {
        self.len(tree).map(Some)
    }

    fn get(&self, tree: usize, key: &[u8], buf: &mut Vec<u8>) -> Result<bool, StoreError> {
        match self.table(tree)?.get(key)? {
            Some(g) => {
                buf.clear();
                buf.extend_from_slice(g.value());
                Ok(true)
            }
            None => Ok(false),
        }
    }

    fn contains(&self, tree: usize, key: &[u8]) -> Result<bool, StoreError> {
        Ok(self.table(tree)?.get(key)?.is_some())
    }

    fn scan(&self, tree: usize, lo: Bound<&[u8]>, hi: Bound<&[u8]>, f: &mut ScanFn<'_>) -> Result<(), StoreError> {
        scan_table(self.table(tree)?, lo, hi, false, f)
    }

    fn scan_rev(&self, tree: usize, lo: Bound<&[u8]>, hi: Bound<&[u8]>, f: &mut ScanFn<'_>) -> Result<(), StoreError> {
        scan_table(self.table(tree)?, lo, hi, true, f)
    }
}

struct Undo {
    tree: usize,
    key: Vec<u8>,
    old: Option<Vec<u8>>,
}

/// Des paires à écrire ensemble par [`WriteTx::put_run`], dans un seul bloc de
/// mémoire.
#[derive(Default)]
pub struct Run {
    bytes: Vec<u8>,
    at: Vec<RunPair>,
}

/// La place d'une paire dans le bloc, et l'étiquette de l'appelant (le numéro
/// d'une ligne de CSV, un identifiant).
struct RunPair {
    start: usize,
    val: usize,
    end: usize,
    tag: u64,
}

impl Run {
    /// Octets tenus au-delà desquels l'appelant gagne à écrire.
    pub const FULL: usize = 4 << 20;

    pub fn push(&mut self, key: &[u8], val: &[u8], tag: u64) {
        let start = self.bytes.len();
        self.bytes.extend_from_slice(key);
        let at = self.bytes.len();
        self.bytes.extend_from_slice(val);
        self.at.push(RunPair {
            start,
            val: at,
            end: self.bytes.len(),
            tag,
        });
    }

    pub fn is_full(&self) -> bool {
        self.bytes.len() >= Self::FULL
    }

    fn pair(&self, p: &RunPair) -> (&[u8], &[u8]) {
        (&self.bytes[p.start..p.val], &self.bytes[p.val..p.end])
    }

    /// Range les paires par clé ; deux clés égales restent dans l'ordre reçu.
    fn sort(&mut self) {
        let b = &self.bytes;
        let key = |p: &RunPair| &b[p.start..p.val];
        if !self.at.is_sorted_by(|x, y| key(x) <= key(y)) {
            self.at.sort_by(|x, y| key(x).cmp(key(y)));
        }
    }

    fn clear(&mut self) {
        self.bytes.clear();
        self.at.clear();
    }
}

pub struct WriteTx<'t> {
    /// Magasin où ranger le contenu d'un fichier reçu en mémoire, et quotas.
    objects: Arc<dyn ObjectStore>,
    quota: Quota,
    txn: &'t WriteTransaction,
    tables: Vec<RefCell<Option<Table<'t, Bytes, Bytes>>>>,
    trees: &'t [String],
    undo: RefCell<Vec<Undo>>,
    /// Arbres écrits hors du journal d'annulation : écritures dont le
    /// journal a été oublié, `put_raw`, `clear`.
    dirty: RefCell<Vec<bool>>,
    /// Entrées du journal déjà relevées par `take_written`.
    counted: Cell<usize>,
    /// Arbres écrits pendant la transaction, défaits ou non : les rangs de
    /// `Store::versions` qu'avance sa validation.
    touched: RefCell<Vec<bool>>,
    /// Qui écrit en ce moment, pour l'historique des tables `with history`
    /// (`set_author`). `None` hors d'une exécution d'action : écrire alors
    /// une table à historique est une erreur, jamais une entrée sans auteur.
    author: RefCell<Option<Author>>,
    /// Écritures différées par arbre (`modify_deferred`) : clé → nouvelle
    /// valeur (`None` : supprimée). `Some` dès le premier usage : l'arbre
    /// reste alors différé jusqu'à la fin de la transaction.
    deferred: Vec<RefCell<Option<Pending>>>,
    /// Objets dont la dernière référence est tombée dans cette transaction
    /// (`objects::unlink`). Une écriture défaite ensuite y reste : `reap`
    /// relit la base avant de retirer quoi que ce soit.
    orphans: RefCell<Vec<crate::objects::Sha>>,
    /// Places des objets rangés dans cette transaction (`put_object`),
    /// tenues jusqu'après sa validation.
    inflight: Arc<crate::objects::Inflight>,
    holds: RefCell<Vec<crate::objects::Hold>>,
    /// Les écritures faites dans redb, pour le journal d'écriture. `None`
    /// sans journal.
    log: RefCell<Option<crate::wal::Log>>,
}

/// Écritures différées d'un arbre, rangées par clé.
type Pending = std::collections::BTreeMap<Vec<u8>, Option<Vec<u8>>>;

/// L'auteur d'une écriture, tel que l'historique le garde.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Author {
    /// `session.user_id` de l'exécution ; `None` sans utilisateur
    /// (opérateur, action planifiée, suite d'effet).
    pub user: Option<u64>,
    /// L'action qui écrit.
    pub action: Box<str>,
    /// Instant de l'exécution (horloge de la source), en microsecondes,
    /// arrondi à la seconde comme `now()`.
    pub at: i64,
}

impl<'t> WriteTx<'t> {
    /// L'objet `sha` vient de perdre sa dernière référence.
    pub(crate) fn orphaned(&self, sha: crate::objects::Sha) {
        self.orphans.borrow_mut().push(sha);
    }

    /// L'objet `sha` vient d'être rangé pour cette transaction (import) :
    /// si elle est défaite, il sera retiré par `objects::reap` (rapport
    /// n° 60, m12).
    pub(crate) fn placed(&self, sha: crate::objects::Sha) {
        self.orphans.borrow_mut().push(sha);
    }

    /// Range `bytes` sous `sha` pour cette transaction (fichier reçu en
    /// mémoire, fichier produit par une fonction d'extension dans la
    /// transaction). L'objet est tenu jusqu'après la validation : un
    /// retrait en cours du même contenu (`objects::reap`) est attendu, et
    /// aucun ne commence avant que la référence soit dans la base. Si la
    /// transaction est défaite, l'objet est réexaminé.
    pub fn put_object(&self, sha: &crate::objects::Sha, bytes: &[u8]) -> std::io::Result<()> {
        let hold = self.inflight.hold(sha);
        self.objects.put_bytes(sha, bytes)?;
        self.holds.borrow_mut().push(hold);
        self.placed(*sha);
        Ok(())
    }

    /// Le magasin d'objets de la base.
    pub fn objects(&self) -> &dyn ObjectStore {
        &*self.objects
    }

    /// Les quotas du magasin.
    pub fn quota(&self) -> Quota {
        self.quota
    }

    /// L'auteur des écritures qui suivent, jusqu'au prochain appel.
    pub fn set_author(&self, author: Option<Author>) {
        *self.author.borrow_mut() = author;
    }

    /// L'auteur des écritures en cours.
    pub fn author(&self) -> std::cell::Ref<'_, Option<Author>> {
        self.author.borrow()
    }

    /// Inscrit une écriture faite dans redb au journal de la transaction.
    fn note(&self, tree: usize, f: impl FnOnce(&mut crate::wal::Log, &str)) {
        if let Some(l) = self.log.borrow_mut().as_mut() {
            f(l, &self.trees[tree]);
        }
    }

    fn ensure(&self, tree: usize) -> Result<(), StoreError> {
        if self.tables[tree].borrow().is_none() {
            let t = self.txn.open_table(def(&self.trees[tree]))?;
            *self.tables[tree].borrow_mut() = Some(t);
        }
        Ok(())
    }

    /// Change la valeur d'une clé d'un arbre à écriture différée (index de
    /// recherche) : `f` reçoit la valeur courante (vide si la clé est
    /// absente) et rend `true` s'il l'a changée ; une valeur vidée supprime
    /// la clé. Le changement va au journal d'annulation comme `put`, mais
    /// n'entre dans l'arbre qu'à la validation, ou avant un parcours de cet
    /// arbre : une clé changée cent fois dans la transaction n'est écrite
    /// qu'une fois, et les clés sont écrites dans leur ordre. Une lecture
    /// (`get`, `contains`, `scan`) voit toujours les changements.
    pub fn modify_deferred(
        &self,
        tree: usize,
        key: &[u8],
        val: &mut Vec<u8>,
        f: impl FnOnce(&mut Vec<u8>) -> bool,
    ) -> Result<(), StoreError> {
        self.touched.borrow_mut()[tree] = true;
        let mut cell = self.deferred[tree].borrow_mut();
        let pending = cell.get_or_insert_with(Pending::new);
        let old = match pending.get(key) {
            Some(v) => v.clone(),
            None => {
                self.ensure(tree)?;
                let t = self.tables[tree].borrow();
                let t = t.as_ref().ok_or_else(|| StoreError("table not open".into()))?;
                t.get(key)?.map(|g| g.value().to_vec())
            }
        };
        val.clear();
        if let Some(v) = &old {
            val.extend_from_slice(v);
        }
        if !f(val) {
            return Ok(());
        }
        let new = (!val.is_empty()).then(|| val.clone());
        if new == old {
            return Ok(());
        }
        pending.insert(key.to_vec(), new);
        self.undo.borrow_mut().push(Undo {
            tree,
            key: key.to_vec(),
            old,
        });
        Ok(())
    }

    /// Écrit dans l'arbre ses écritures différées.
    /// Parcours d'un arbre, dans l'ordre ou à rebours.
    fn scan_dir(
        &self,
        tree: usize,
        lo: Bound<&[u8]>,
        hi: Bound<&[u8]>,
        rev: bool,
        f: &mut ScanFn<'_>,
    ) -> Result<(), StoreError> {
        self.flush(tree)?;
        self.ensure(tree)?;
        let cell = self.tables[tree].borrow();
        let t = cell.as_ref().ok_or_else(|| StoreError("table not open".into()))?;
        scan_table(t, lo, hi, rev, f)
    }

    fn flush(&self, tree: usize) -> Result<(), StoreError> {
        let pending = match self.deferred[tree].borrow_mut().as_mut() {
            Some(p) if !p.is_empty() => std::mem::take(p),
            _ => return Ok(()),
        };
        self.ensure(tree)?;
        let mut cell = self.tables[tree].borrow_mut();
        let t = cell.as_mut().ok_or_else(|| StoreError("table not open".into()))?;
        for (k, v) in pending {
            match v {
                Some(v) => {
                    t.insert(k.as_slice(), v.as_slice())?;
                    self.note(tree, |l, n| l.put(n, &k, &v));
                }
                None => {
                    if t.remove(k.as_slice())?.is_some() {
                        self.note(tree, |l, n| l.del(n, &k));
                    }
                }
            }
        }
        Ok(())
    }

    /// Écrit toutes les écritures différées (avant la validation).
    pub fn flush_all(&self) -> Result<(), StoreError> {
        for tree in 0..self.deferred.len() {
            self.flush(tree)?;
        }
        Ok(())
    }

    /// La valeur différée d'une clé : `Some(None)` supprimée, `None` pas de
    /// changement différé.
    fn pending(&self, tree: usize, key: &[u8]) -> Option<Option<Vec<u8>>> {
        self.deferred[tree].borrow().as_ref()?.get(key).cloned()
    }

    /// Écrit une clé. L'ancienne valeur va au journal d'annulation.
    pub fn put(&self, tree: usize, key: &[u8], val: &[u8]) -> Result<(), StoreError> {
        self.touched.borrow_mut()[tree] = true;
        self.flush(tree)?;
        self.ensure(tree)?;
        let mut cell = self.tables[tree].borrow_mut();
        let t = cell.as_mut().ok_or_else(|| StoreError("table not open".into()))?;
        let old = t.insert(key, val)?.map(|g| g.value().to_vec());
        self.note(tree, |l, n| l.put(n, key, val));
        self.undo.borrow_mut().push(Undo {
            tree,
            key: key.to_vec(),
            old,
        });
        Ok(())
    }

    /// Écrit sans journal d'annulation (import en masse).
    pub fn put_raw(&self, tree: usize, key: &[u8], val: &[u8]) -> Result<bool, StoreError> {
        self.touched.borrow_mut()[tree] = true;
        self.flush(tree)?;
        self.ensure(tree)?;
        let mut cell = self.tables[tree].borrow_mut();
        let t = cell.as_mut().ok_or_else(|| StoreError("table not open".into()))?;
        self.dirty.borrow_mut()[tree] = true;
        let existed = t.insert(key, val)?.is_some();
        self.note(tree, |l, n| l.put(n, key, val));
        Ok(existed)
    }

    /// Écrit une suite de paires sans journal d'annulation, la vide, et rend
    /// la clé et l'étiquette de la première dont la clé existait déjà.
    ///
    /// Des clés qui suivent toutes celles de l'arbre (un import, un index
    /// reconstruit) s'ajoutent par le curseur de redb, qui écrit des pages
    /// pleines sans redescendre l'arbre à chaque clé : deux à trois fois plus
    /// vite pour un index (#47). Dès qu'une clé n'est pas à sa place au bout,
    /// le reste s'écrit une par une.
    pub fn put_run(&self, tree: usize, run: &mut Run) -> Result<Option<(Vec<u8>, u64)>, StoreError> {
        if run.at.is_empty() {
            return Ok(None);
        }
        run.sort();
        self.touched.borrow_mut()[tree] = true;
        self.flush(tree)?;
        self.ensure(tree)?;
        let mut cell = self.tables[tree].borrow_mut();
        let t = cell.as_mut().ok_or_else(|| StoreError("table not open".into()))?;
        self.dirty.borrow_mut()[tree] = true;
        let mut done = 0;
        let mut end = t.upper_bound_mut(Bound::<&[u8]>::Unbounded)?;
        for p in &run.at {
            let (key, val) = run.pair(p);
            match end.insert_before(key, val) {
                Ok(()) => done += 1,
                Err(redb::CursorError::UnorderedKey) => break,
                Err(e) => return Err(StoreError(e.to_string())),
            }
        }
        end.close()?;
        let mut existed = None;
        for p in &run.at[done..] {
            let (key, val) = run.pair(p);
            if t.insert(key, val)?.is_some() && existed.is_none() {
                existed = Some((key.to_vec(), p.tag));
            }
        }
        for p in &run.at {
            let (key, val) = run.pair(p);
            self.note(tree, |l, n| l.put(n, key, val));
        }
        run.clear();
        Ok(existed)
    }

    /// Supprime une clé. Rend `true` si elle existait.
    pub fn del(&self, tree: usize, key: &[u8]) -> Result<bool, StoreError> {
        self.touched.borrow_mut()[tree] = true;
        self.flush(tree)?;
        self.ensure(tree)?;
        let mut cell = self.tables[tree].borrow_mut();
        let t = cell.as_mut().ok_or_else(|| StoreError("table not open".into()))?;
        let old = t.remove(key)?.map(|g| g.value().to_vec());
        let existed = old.is_some();
        if existed {
            self.note(tree, |l, n| l.del(n, key));
            self.undo.borrow_mut().push(Undo {
                tree,
                key: key.to_vec(),
                old,
            });
        }
        Ok(existed)
    }

    /// Position courante du journal d'annulation.
    pub fn mark(&self) -> usize {
        self.undo.borrow().len()
    }

    /// Défait toutes les écritures faites depuis `mark`.
    pub fn rollback_to(&self, mark: usize) -> Result<(), StoreError> {
        loop {
            let entry = {
                let mut undo = self.undo.borrow_mut();
                if undo.len() <= mark {
                    self.counted.set(self.counted.get().min(undo.len()));
                    return Ok(());
                }
                undo.pop()
            };
            let Some(u) = entry else { return Ok(()) };
            // Arbre différé : l'ancienne valeur redevient la valeur différée
            // (elle passe devant ce que l'arbre a déjà reçu).
            if let Some(p) = self.deferred[u.tree].borrow_mut().as_mut() {
                p.insert(u.key, u.old);
                continue;
            }
            let mut cell = self.tables[u.tree].borrow_mut();
            let t = cell.as_mut().ok_or_else(|| StoreError("table not open".into()))?;
            match u.old {
                Some(v) => {
                    t.insert(u.key.as_slice(), v.as_slice())?;
                    self.note(u.tree, |l, n| l.put(n, &u.key, &v));
                }
                None => {
                    t.remove(u.key.as_slice())?;
                    self.note(u.tree, |l, n| l.del(n, &u.key));
                }
            }
        }
    }

    /// Oublie le journal d'annulation (l'action a réussi). Ses arbres
    /// restent comptés parmi les arbres écrits.
    pub fn forget_undo(&self) {
        let mut dirty = self.dirty.borrow_mut();
        let mut undo = self.undo.borrow_mut();
        for u in &undo[self.counted.replace(0)..] {
            dirty[u.tree] = true;
        }
        undo.clear();
    }

    /// Les arbres écrits depuis le dernier appel (ou le début de la
    /// transaction), dans l'ordre, et repart de zéro. Une écriture défaite
    /// par `rollback_to` ne compte pas ; une clé récrite avec la même valeur
    /// compte.
    pub fn take_written(&self) -> Vec<usize> {
        let mut dirty = self.dirty.borrow_mut();
        let undo = self.undo.borrow();
        for u in &undo[self.counted.replace(undo.len())..] {
            dirty[u.tree] = true;
        }
        let trees = (0..dirty.len()).filter(|&t| dirty[t]).collect();
        dirty.iter_mut().for_each(|d| *d = false);
        trees
    }

    /// Nombre d'entrées d'un arbre. Immédiat : redb le garde dans la racine
    /// de l'arbre (`BtreeHeader::length`), il ne parcourt rien.
    pub fn len(&self, tree: usize) -> Result<u64, StoreError> {
        self.flush(tree)?;
        self.ensure(tree)?;
        let cell = self.tables[tree].borrow();
        let t = cell.as_ref().ok_or_else(|| StoreError("table not open".into()))?;
        Ok(t.len()?)
    }

    /// Vide un arbre.
    pub fn clear(&self, tree: usize) -> Result<(), StoreError> {
        self.touched.borrow_mut()[tree] = true;
        self.flush(tree)?;
        self.ensure(tree)?;
        let mut cell = self.tables[tree].borrow_mut();
        let t = cell.as_mut().ok_or_else(|| StoreError("table not open".into()))?;
        self.dirty.borrow_mut()[tree] = true;
        t.retain(|_, _| false)?;
        self.note(tree, |l, n| l.clear(n));
        Ok(())
    }
}

impl Reader for WriteTx<'_> {
    fn entries(&self, tree: usize) -> Result<Option<u64>, StoreError> {
        self.len(tree).map(Some)
    }

    fn get(&self, tree: usize, key: &[u8], buf: &mut Vec<u8>) -> Result<bool, StoreError> {
        if let Some(v) = self.pending(tree, key) {
            return Ok(match v {
                Some(v) => {
                    buf.clear();
                    buf.extend_from_slice(&v);
                    true
                }
                None => false,
            });
        }
        self.ensure(tree)?;
        let cell = self.tables[tree].borrow();
        let t = cell.as_ref().ok_or_else(|| StoreError("table not open".into()))?;
        match t.get(key)? {
            Some(g) => {
                buf.clear();
                buf.extend_from_slice(g.value());
                Ok(true)
            }
            None => Ok(false),
        }
    }

    fn contains(&self, tree: usize, key: &[u8]) -> Result<bool, StoreError> {
        if let Some(v) = self.pending(tree, key) {
            return Ok(v.is_some());
        }
        self.ensure(tree)?;
        let cell = self.tables[tree].borrow();
        let t = cell.as_ref().ok_or_else(|| StoreError("table not open".into()))?;
        Ok(t.get(key)?.is_some())
    }

    fn scan(&self, tree: usize, lo: Bound<&[u8]>, hi: Bound<&[u8]>, f: &mut ScanFn<'_>) -> Result<(), StoreError> {
        self.scan_dir(tree, lo, hi, false, f)
    }

    fn scan_rev(&self, tree: usize, lo: Bound<&[u8]>, hi: Bound<&[u8]>, f: &mut ScanFn<'_>) -> Result<(), StoreError> {
        self.scan_dir(tree, lo, hi, true, f)
    }
}

#[cfg(test)]
mod run_tests {
    use super::*;
    use std::collections::BTreeMap;

    /// `put_run` écrit ce qu'écriraient des insertions une par une, quel que
    /// soit l'ordre des clés, et nomme la première clé déjà prise.
    #[test]
    fn a_run_writes_what_single_inserts_write() {
        let dir = std::env::temp_dir().join(format!("lingot-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open(&dir.join("t.redb"), &["a".to_string()], 1 << 20).unwrap();
        let mut model: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
        let mut seed = 7u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for round in 0..60u64 {
            let mut run = Run::default();
            let mut taken = None;
            // Une fois sur deux à la suite des clés présentes, sinon mêlées.
            let base = if round.is_multiple_of(2) {
                round * 1000
            } else {
                next(round * 1000)
            };
            let mut pairs: Vec<(Vec<u8>, Vec<u8>, u64)> = (0..200)
                .map(|i| {
                    let k = if round.is_multiple_of(3) {
                        base + next(900)
                    } else {
                        base + i
                    };
                    (k.to_be_bytes().to_vec(), vec![round as u8; next(300) as usize], i)
                })
                .collect();
            for (k, v, tag) in &pairs {
                run.push(k, v, *tag);
            }
            pairs.sort_by(|x, y| x.0.cmp(&y.0));
            for (k, v, tag) in pairs {
                if model.insert(k.clone(), v).is_some() && taken.is_none() {
                    taken = Some((k, tag));
                }
            }
            let got = store.write(true, |w| w.put_run(0, &mut run)).unwrap();
            assert_eq!(got, taken, "round {round}");
        }
        let mut read = BTreeMap::new();
        store
            .read()
            .unwrap()
            .scan(0, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
                read.insert(k.to_vec(), v.to_vec());
                Ok(true)
            })
            .unwrap();
        assert!(read == model);
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! Accès à redb : base, transactions de lecture et d'écriture.
//!
//! Tous les arbres ont des clés et des valeurs en octets. L'écriture tient un
//! journal d'annulation : plusieurs actions partagent une transaction redb (un
//! seul `fsync` pour le lot), et une action en échec est défaite sans toucher
//! aux autres.

use redb::{
    Database, Durability, ReadOnlyTable, ReadTransaction, ReadableDatabase, ReadableTable, Table, TableDefinition,
    WriteTransaction,
};
use std::cell::{OnceCell, RefCell};
use std::ops::Bound;
use std::path::Path;
use std::sync::{Arc, RwLock};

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
}

pub struct Store {
    db: Database,
    /// Noms des arbres ; l'indice est l'identifiant utilisé par les plans.
    /// Remplaçable à chaud (mode `dev`) : une transaction garde la liste
    /// qu'elle a vue à son ouverture.
    trees: RwLock<Arc<[String]>>,
}

impl Store {
    /// Ouvre ou crée la base et s'assure que tous les arbres existent.
    pub fn open(path: &Path, trees: &[String], cache_bytes: usize) -> Result<Store, StoreError> {
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
        {
            std::fs::create_dir_all(dir)?;
        }
        let mut builder = Database::builder();
        builder.set_cache_size(cache_bytes);
        let db = builder.create(path)?;
        let store = Store {
            db,
            trees: RwLock::new(Arc::from(Vec::new())),
        };
        store.set_trees(trees)?;
        Ok(store)
    }

    fn trees(&self) -> Arc<[String]> {
        match self.trees.read() {
            Ok(t) => t.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }

    /// Remplace la liste des arbres et crée ceux qui manquent.
    pub fn set_trees(&self, trees: &[String]) -> Result<(), StoreError> {
        let txn = self.db.begin_write()?;
        for name in trees {
            txn.open_table(def(name))?;
        }
        txn.commit()?;
        let new: Arc<[String]> = trees.into();
        match self.trees.write() {
            Ok(mut t) => *t = new,
            Err(p) => *p.into_inner() = new,
        }
        Ok(())
    }

    pub fn read(&self) -> Result<ReadTx, StoreError> {
        let trees = self.trees();
        let txn = self.db.begin_read()?;
        let tables = (0..trees.len()).map(|_| OnceCell::new()).collect();
        Ok(ReadTx { txn, tables, trees })
    }

    /// Exécute `f` dans une transaction d'écriture, validée si `f` rend `Ok`.
    /// `durable` : `fsync` à la validation.
    pub fn write<R, E: From<StoreError>>(
        &self,
        durable: bool,
        f: impl FnOnce(&WriteTx) -> Result<R, E>,
    ) -> Result<R, E> {
        let trees = self.trees();
        let mut txn = self.db.begin_write().map_err(StoreError::from)?;
        if !durable {
            txn.set_durability(Durability::None).map_err(StoreError::from)?;
        }
        let result = {
            let w = WriteTx {
                txn: &txn,
                tables: (0..trees.len()).map(|_| RefCell::new(None)).collect(),
                trees: &trees,
                undo: RefCell::new(Vec::new()),
            };
            f(&w)
        };
        match result {
            Ok(r) => {
                txn.commit().map_err(StoreError::from)?;
                Ok(r)
            }
            Err(e) => {
                txn.abort().map_err(StoreError::from)?;
                Err(e)
            }
        }
    }
}

pub struct ReadTx {
    txn: ReadTransaction,
    tables: Vec<OnceCell<ReadOnlyTable<Bytes, Bytes>>>,
    trees: Arc<[String]>,
}

impl ReadTx {
    fn table(&self, tree: usize) -> Result<&ReadOnlyTable<Bytes, Bytes>, StoreError> {
        if let Some(t) = self.tables[tree].get() {
            return Ok(t);
        }
        let t = self.txn.open_table(def(&self.trees[tree]))?;
        Ok(self.tables[tree].get_or_init(|| t))
    }
}

fn scan_table<T: ReadableTable<Bytes, Bytes>>(
    t: &T,
    lo: Bound<&[u8]>,
    hi: Bound<&[u8]>,
    f: &mut ScanFn<'_>,
) -> Result<(), StoreError> {
    for item in t.range((lo, hi))? {
        let (k, v) = item?;
        if !f(k.value(), v.value())? {
            break;
        }
    }
    Ok(())
}

impl Reader for ReadTx {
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
        scan_table(self.table(tree)?, lo, hi, f)
    }
}

struct Undo {
    tree: usize,
    key: Vec<u8>,
    old: Option<Vec<u8>>,
}

pub struct WriteTx<'t> {
    txn: &'t WriteTransaction,
    tables: Vec<RefCell<Option<Table<'t, Bytes, Bytes>>>>,
    trees: &'t [String],
    undo: RefCell<Vec<Undo>>,
}

impl<'t> WriteTx<'t> {
    fn ensure(&self, tree: usize) -> Result<(), StoreError> {
        if self.tables[tree].borrow().is_none() {
            let t = self.txn.open_table(def(&self.trees[tree]))?;
            *self.tables[tree].borrow_mut() = Some(t);
        }
        Ok(())
    }

    /// Écrit une clé. L'ancienne valeur va au journal d'annulation.
    pub fn put(&self, tree: usize, key: &[u8], val: &[u8]) -> Result<(), StoreError> {
        self.ensure(tree)?;
        let mut cell = self.tables[tree].borrow_mut();
        let t = cell.as_mut().ok_or_else(|| StoreError("table not open".into()))?;
        let old = t.insert(key, val)?.map(|g| g.value().to_vec());
        self.undo.borrow_mut().push(Undo {
            tree,
            key: key.to_vec(),
            old,
        });
        Ok(())
    }

    /// Écrit sans journal d'annulation (import en masse).
    pub fn put_raw(&self, tree: usize, key: &[u8], val: &[u8]) -> Result<bool, StoreError> {
        self.ensure(tree)?;
        let mut cell = self.tables[tree].borrow_mut();
        let t = cell.as_mut().ok_or_else(|| StoreError("table not open".into()))?;
        Ok(t.insert(key, val)?.is_some())
    }

    /// Supprime une clé. Rend `true` si elle existait.
    pub fn del(&self, tree: usize, key: &[u8]) -> Result<bool, StoreError> {
        self.ensure(tree)?;
        let mut cell = self.tables[tree].borrow_mut();
        let t = cell.as_mut().ok_or_else(|| StoreError("table not open".into()))?;
        let old = t.remove(key)?.map(|g| g.value().to_vec());
        let existed = old.is_some();
        if existed {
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
                    return Ok(());
                }
                undo.pop()
            };
            let Some(u) = entry else { return Ok(()) };
            let mut cell = self.tables[u.tree].borrow_mut();
            let t = cell.as_mut().ok_or_else(|| StoreError("table not open".into()))?;
            match u.old {
                Some(v) => {
                    t.insert(u.key.as_slice(), v.as_slice())?;
                }
                None => {
                    t.remove(u.key.as_slice())?;
                }
            }
        }
    }

    /// Oublie le journal d'annulation (l'action a réussi).
    pub fn forget_undo(&self) {
        self.undo.borrow_mut().clear();
    }

    /// Vide un arbre.
    pub fn clear(&self, tree: usize) -> Result<(), StoreError> {
        self.ensure(tree)?;
        let mut cell = self.tables[tree].borrow_mut();
        let t = cell.as_mut().ok_or_else(|| StoreError("table not open".into()))?;
        t.retain(|_, _| false)?;
        Ok(())
    }
}

impl Reader for WriteTx<'_> {
    fn get(&self, tree: usize, key: &[u8], buf: &mut Vec<u8>) -> Result<bool, StoreError> {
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
        self.ensure(tree)?;
        let cell = self.tables[tree].borrow();
        let t = cell.as_ref().ok_or_else(|| StoreError("table not open".into()))?;
        Ok(t.get(key)?.is_some())
    }

    fn scan(&self, tree: usize, lo: Bound<&[u8]>, hi: Bound<&[u8]>, f: &mut ScanFn<'_>) -> Result<(), StoreError> {
        self.ensure(tree)?;
        let cell = self.tables[tree].borrow();
        let t = cell.as_ref().ok_or_else(|| StoreError("table not open".into()))?;
        scan_table(t, lo, hi, f)
    }
}

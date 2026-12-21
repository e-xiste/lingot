//! Lecteur qui relève les arbres lus (cache des résultats, #27) : un
//! résultat vaut tant qu'aucune validation n'a écrit l'un d'eux
//! (`lingot_store::Store::unchanged_since`).

use lingot_store::db::{Reader, ScanFn, StoreError};
use std::cell::RefCell;
use std::ops::Bound;

pub struct Tracked<'a, R: Reader> {
    inner: &'a R,
    trees: RefCell<Vec<usize>>,
}

impl<'a, R: Reader> Tracked<'a, R> {
    pub fn new(inner: &'a R) -> Self {
        Tracked {
            inner,
            trees: RefCell::new(Vec::new()),
        }
    }

    /// Les arbres lus, chacun une fois.
    pub fn trees(&self) -> Vec<usize> {
        self.trees.borrow().clone()
    }

    fn note(&self, tree: usize) {
        let mut t = self.trees.borrow_mut();
        if !t.contains(&tree) {
            t.push(tree);
        }
    }
}

impl<R: Reader> Reader for Tracked<'_, R> {
    fn get(&self, tree: usize, key: &[u8], buf: &mut Vec<u8>) -> Result<bool, StoreError> {
        self.note(tree);
        self.inner.get(tree, key, buf)
    }

    fn contains(&self, tree: usize, key: &[u8]) -> Result<bool, StoreError> {
        self.note(tree);
        self.inner.contains(tree, key)
    }

    fn scan(&self, tree: usize, lo: Bound<&[u8]>, hi: Bound<&[u8]>, f: &mut ScanFn<'_>) -> Result<(), StoreError> {
        self.note(tree);
        self.inner.scan(tree, lo, hi, f)
    }

    fn scan_rev(&self, tree: usize, lo: Bound<&[u8]>, hi: Bound<&[u8]>, f: &mut ScanFn<'_>) -> Result<(), StoreError> {
        self.note(tree);
        self.inner.scan_rev(tree, lo, hi, f)
    }

    fn entries(&self, tree: usize) -> Result<Option<u64>, StoreError> {
        self.note(tree);
        self.inner.entries(tree)
    }
}

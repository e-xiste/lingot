//! Cache des résultats de vues (#27, 21 décembre 2026).
//!
//! Une lecture coûteuse (au moins `MIN_US` de calcul) qui n'a lu ni
//! l'horloge ni une extension garde son résultat, avec le rang de validation
//! de sa lecture (`ReadTx::seq`) et les arbres qu'elle a lus. Le même appel
//! (vue, paramètres, curseur, taille, appelant s'il a été lu) le reprend
//! tant qu'aucune validation n'a écrit l'un de ces arbres
//! (`Store::unchanged_since`) : jamais un résultat que la base ne donnerait
//! plus. Rien n'est à déclarer.
//!
//! Le résultat d'une vue qui n'a pas lu l'appelant vaut pour tous ; celui
//! d'une vue qui l'a lu (`session.user_id`, une règle autre que `public`),
//! pour cet appelant seulement.
//!
//! La place est bornée (`budget`) : au-delà, le résultat le moins récemment
//! servi sort.

use lingot_check::ir::{Program, View};
use lingot_exec::{Caller, ExecError, ViewResult};
use lingot_store::Store;
use lingot_store::value::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Calcul au-dessous duquel une lecture ne se garde pas : la reprendre ne
/// coûterait guère moins que la refaire.
pub const MIN_US: u64 = 1_000;

static MIN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(MIN_US);

/// Change le seuil `MIN_US` pour tout le processus : les essais gardent
/// ainsi des lectures rapides.
pub fn set_min_us(us: u64) {
    MIN.store(us, std::sync::atomic::Ordering::Relaxed);
}

/// Résultats gardés, au plus.
const MAX_ENTRIES: usize = 4_096;

/// Place d'une entrée hors résultat, clé et arbres : l'entrée elle-même et
/// sa case dans la table.
const ENTRY_BYTES: usize = 160;

pub struct Results {
    inner: Mutex<Inner>,
    budget: usize,
    /// Résultats gardés : à zéro, un appel ne calcule pas sa clé et ne
    /// prend pas le verrou (une application dont toutes les vues sont
    /// rapides ne paie presque rien).
    len: AtomicUsize,
    hits: AtomicU64,
    misses: AtomicU64,
}

#[derive(Default)]
struct Inner {
    map: HashMap<Vec<u8>, Entry>,
    bytes: usize,
    tick: u64,
    /// Le programme des résultats gardés, tenu : un rechargement les retire
    /// tous, et l'adresse d'une vue ne peut pas resservir.
    program: Option<Arc<Program>>,
}

struct Entry {
    seq: u64,
    /// Ce que la lecture a dépensé sur le compteur partagé de sa requête
    /// (lignes, octets JSON), rejoué à chaque reprise (rapport n° 77, M2).
    spent: u64,
    trees: Vec<usize>,
    res: ViewResult,
    bytes: usize,
    used: u64,
}

/// Un appel de vue, tel que le cache le reconnaît.
pub struct Call<'a> {
    pub program: &'a Arc<Program>,
    /// La vue exécutée (la variante d'un tri, s'il y en a une).
    pub view: &'a View,
    pub params: &'a [Value],
    pub cursor: Option<&'a str>,
    pub limit: Option<u64>,
    pub caller: Caller,
}

impl Call<'_> {
    /// Clé de l'appel ; avec l'appelant s'il compte.
    fn key(&self, with_caller: bool) -> Vec<u8> {
        let view = self.view as *const View as usize;
        key_of(
            view,
            self.cursor,
            self.limit,
            self.params,
            with_caller.then_some(self.caller),
            // Issue #5 : le navigateur compte avec l'appelant.
            if with_caller {
                lingot_exec::current_visitor()
            } else {
                None
            }
            .as_deref(),
        )
    }
}

fn key_of(
    view: usize,
    cursor: Option<&str>,
    limit: Option<u64>,
    params: &[Value],
    caller: Option<Caller>,
    visitor: Option<&str>,
) -> Vec<u8> {
    use std::fmt::Write;
    let mut k = String::with_capacity(64);
    let _ = write!(k, "{view}|{cursor:?}|{limit:?}|{params:?}");
    if let Some(c) = caller {
        let _ = write!(k, "|{c:?}|{visitor:?}");
    }
    k.into_bytes()
}

impl Results {
    pub fn new(budget: usize) -> Results {
        Results {
            inner: Mutex::new(Inner::default()),
            budget,
            len: AtomicUsize::new(0),
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        match self.inner.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }

    /// Place comptée des résultats gardés, et la borne.
    pub fn bytes(&self) -> (usize, usize) {
        (self.lock().bytes, self.budget)
    }

    /// (résultats repris, lectures faites) depuis le démarrage.
    pub fn counts(&self) -> (u64, u64) {
        (self.hits.load(Ordering::Relaxed), self.misses.load(Ordering::Relaxed))
    }

    /// Le résultat gardé de `call`, s'il vaut encore.
    fn lookup(&self, store: &Store, call: &Call<'_>) -> Option<(ViewResult, u64)> {
        if self.len.load(Ordering::Relaxed) == 0 {
            return None;
        }
        let mut i = self.lock();
        if !i.program.as_ref().is_some_and(|p| Arc::ptr_eq(p, call.program)) {
            return None;
        }
        for key in [call.key(false), call.key(true)] {
            let valid = match i.map.get(&key) {
                None => continue,
                Some(e) => store.unchanged_since(&e.trees, e.seq),
            };
            if !valid {
                let e = i.map.remove(&key).expect("present");
                i.bytes -= e.bytes;
                self.len.store(i.map.len(), Ordering::Relaxed);
                continue;
            }
            i.tick += 1;
            let tick = i.tick;
            self.hits.fetch_add(1, Ordering::Relaxed);
            let e = i.map.get_mut(&key).expect("present");
            e.used = tick;
            let mut res = e.res.clone();
            res.rows_read = 0;
            return Some((res, e.spent));
        }
        None
    }

    /// Garde le résultat d'une lecture faite au rang `seq`, qui a lu `trees`.
    #[allow(clippy::too_many_arguments)]
    fn keep(
        &self,
        store: &Store,
        call: &Call<'_>,
        caller_read: bool,
        seq: u64,
        trees: Vec<usize>,
        spent: u64,
        res: &ViewResult,
    ) {
        let key = call.key(caller_read);
        // La clé compte : un paramètre de 60 Kio ferait sinon 4 096 clés de
        // 60 Kio hors de la place annoncée (rapport n° 77, M1).
        let bytes = size_of_result(res) + key.len() + trees.len() * 8 + ENTRY_BYTES;
        if bytes > self.budget / 8 || !store.unchanged_since(&trees, seq) {
            return;
        }
        let mut i = self.lock();
        if !i.program.as_ref().is_some_and(|p| Arc::ptr_eq(p, call.program)) {
            i.map.clear();
            i.bytes = 0;
            i.program = Some(call.program.clone());
        }
        if let Some(old) = i.map.remove(&key) {
            i.bytes -= old.bytes;
        }
        while !i.map.is_empty() && (i.bytes + bytes > self.budget || i.map.len() >= MAX_ENTRIES) {
            let oldest = i
                .map
                .iter()
                .min_by_key(|(_, e)| e.used)
                .map(|(k, _)| k.clone())
                .expect("not empty");
            let e = i.map.remove(&oldest).expect("present");
            i.bytes -= e.bytes;
        }
        i.tick += 1;
        let used = i.tick;
        i.bytes += bytes;
        i.map.insert(
            key,
            Entry {
                seq,
                spent,
                trees,
                res: res.clone(),
                bytes,
                used,
            },
        );
        self.len.store(i.map.len(), Ordering::Relaxed);
    }

    /// Sert `call` : le résultat gardé s'il vaut encore, sinon `run` sur un
    /// lecteur qui relève les arbres lus, et le résultat gardé s'il a coûté
    /// au moins `MIN_US` sans lire l'horloge ni une extension.
    ///
    /// `shared` : le compteur partagé des lectures de la requête, s'il y en
    /// a un (vues d'une page). Une reprise y rejoue ce que la lecture avait
    /// dépensé, contre les mêmes budgets : la page répond comme si elle
    /// avait tout relu (rapport n° 77, M2).
    #[allow(clippy::too_many_arguments)]
    pub fn serve<R: lingot_store::db::Reader>(
        &self,
        store: &Store,
        seq: u64,
        r: &R,
        call: &Call<'_>,
        shared: Option<&std::cell::Cell<u64>>,
        run: impl FnOnce(&lingot_exec::track::Tracked<'_, R>) -> Result<ViewResult, ExecError>,
    ) -> Result<ViewResult, ExecError> {
        if let Some((res, spent)) = self.lookup(store, call) {
            if let Some(shared) = shared {
                lingot_exec::replay_spent(shared, spent, call.caller == Caller::Operator)?;
            }
            return Ok(res);
        }
        let before = shared.map_or(0, |c| c.get());
        let tracked = lingot_exec::track::Tracked::new(r);
        lingot_exec::take_impure();
        lingot_exec::take_caller_read();
        let start = std::time::Instant::now();
        let res = run(&tracked);
        let spent = start.elapsed().as_micros() as u64;
        let impure = lingot_exec::take_impure();
        let caller_read = lingot_exec::take_caller_read();
        self.misses.fetch_add(1, Ordering::Relaxed);
        if let Ok(ok) = &res
            && spent >= MIN.load(std::sync::atomic::Ordering::Relaxed)
            && !impure
        {
            let spent = shared.map_or(0, |c| c.get().wrapping_sub(before));
            self.keep(store, call, caller_read, seq, tracked.trees(), spent, ok);
        }
        res
    }

    /// Sert un `or` de vues (#46) : dans l'ordre, la première dont la règle
    /// admet l'appelant, chacune par `serve`. Les règles des vues qui
    /// refusent sont jugées à chaque appel : un résultat gardé ne sert qu'à
    /// son tour, et seulement s'il vaut encore pour cet appelant.
    #[allow(clippy::too_many_arguments)]
    pub fn serve_first<R: lingot_store::db::Reader>(
        &self,
        store: &Store,
        seq: u64,
        r: &R,
        program: &Arc<Program>,
        calls: &[lingot_exec::ViewCall<'_>],
        caller: Caller,
        now: i64,
        spent: &std::cell::Cell<u64>,
    ) -> (usize, Result<ViewResult, ExecError>) {
        lingot_exec::first_admitted(calls.len(), |i, admitted| {
            let c = &calls[i];
            let call = Call {
                program,
                view: c.view,
                params: c.params,
                cursor: c.cursor,
                limit: c.limit,
                caller,
            };
            self.serve(store, seq, r, &call, Some(spent), |r| {
                lingot_exec::run_view_noting(&program.schema, r, c, caller, now, spent, admitted)
            })
        })
    }
}

/// Place approchée d'un résultat en mémoire.
fn size_of_result(res: &ViewResult) -> usize {
    let cell = std::mem::size_of::<Value>();
    let mut n = 64 + res.next_cursor.as_ref().map_or(0, |c| c.len()) + res.prev_cursor.as_ref().map_or(0, |c| c.len());
    for row in &res.rows {
        n += 24 + row.len() * cell;
        for v in row {
            n += size_of_value(v);
        }
    }
    n
}

fn size_of_value(v: &Value) -> usize {
    match v {
        Value::Text(t) => t.len(),
        Value::List(rows) => rows
            .iter()
            .map(|r| {
                24 + r
                    .iter()
                    .map(|v| std::mem::size_of::<Value>() + size_of_value(v))
                    .sum::<usize>()
            })
            .sum(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_names_the_caller_only_when_it_counts() {
        let p = [Value::Text("sa".into()), Value::Null];
        let key = |u: Option<u64>, with: bool| key_of(7, None, Some(25), &p, with.then_some(Caller::User(u)), None);
        assert_eq!(key(Some(1), false), key(Some(2), false));
        assert_ne!(key(Some(1), true), key(Some(2), true));
        assert_ne!(key(None, true), key(Some(2), true));
        assert_ne!(key(None, true), key(None, false));
        // Un texte qui contient le séparateur ne se confond pas.
        let q = [Value::Text("sa\"|".into()), Value::Null];
        assert_ne!(key_of(7, None, Some(25), &q, None, None), key(None, false));
        assert_ne!(key_of(7, Some("c"), Some(25), &p, None, None), key(None, false));
        assert_ne!(key_of(8, None, Some(25), &p, None, None), key(None, false));
        // Issue #5 : deux navigateurs sans compte, deux clés.
        let anon = Some(Caller::User(None));
        assert_ne!(
            key_of(7, None, Some(25), &p, anon, Some("ana")),
            key_of(7, None, Some(25), &p, anon, Some("bob"))
        );
        assert_eq!(
            key_of(7, None, Some(25), &p, None, None),
            key(None, false),
            "without the caller, no browser either"
        );
    }
}

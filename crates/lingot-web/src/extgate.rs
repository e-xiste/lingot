//! Partage des appels d'extension entre appelants (rapport n° 61, M1 et M2).
//!
//! Un appel d'extension coûte jusqu'à un budget de carburant, soit des
//! dizaines de millisecondes d'un cœur. Sans partage, un seul appelant
//! tenait toutes les places : les appels des autres passaient de 254 à 4
//! par seconde. Trois règles, par appelant (le compte ; sans compte,
//! l'adresse ramenée à son bloc) :
//!
//! - **part des places** : un appelant fait tourner au plus `share` appels
//!   à la fois avant la transaction (un quart des cœurs, au moins un), et
//!   un seul dans la transaction ; ses autres requêtes attendent sans rien
//!   coûter. Au-delà de `WAITING_MAX` requêtes en attente : refus ;
//! - **débit, compté en carburant** : `FUEL_PER_MINUTE` par minute par
//!   défaut, réglable (`[extensions] budgets_per_minute`). Un
//!   appel court (quelques milliers d'unités) n'y touche jamais ; celui qui
//!   brûle des budgets entiers est refusé après `FUEL_PER_MINUTE /
//!   ACTION_FUEL` d'entre eux ;
//! - **file du fil d'écriture** : au plus `TX_WAITING` actions à appel dans
//!   la transaction y attendent, tous appelants confondus. Une écriture
//!   ordinaire n'a donc jamais plus de `TX_WAITING` budgets devant elle.
//!
//! Un refus est `429 extension_rate_limited`. L'opérateur n'est pas compté.

use lingot_exec::ext::ACTION_FUEL;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Carburant qu'un appelant peut dépenser par minute, par défaut : trente
/// budgets entiers, soit 2,4 s d'un cœur à 80 ms le budget. Réglé par
/// `[extensions] budgets_per_minute`.
pub const FUEL_PER_MINUTE: u64 = lingot_check::ir::DEFAULT_EXT_BUDGETS_PER_MINUTE as u64 * ACTION_FUEL;
/// Requêtes d'un appelant admises à la fois, en cours et en attente, par
/// défaut (`[extensions] caller_waiting`).
pub const WAITING_MAX: usize = 16;

/// Le partage qu'une application déclare (`[extensions]`, 11 décembre
/// 2026) : part des fils de calcul d'un appelant, en pour cent, et requêtes
/// qu'il peut avoir en cours ou en attente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share {
    pub percent: u32,
    pub waiting: usize,
}

impl Default for Share {
    fn default() -> Self {
        Share {
            percent: 25,
            waiting: WAITING_MAX,
        }
    }
}

impl Share {
    pub fn of(b: &lingot_check::ir::ExtBounds) -> Share {
        Share {
            percent: b.caller_share_percent,
            waiting: b.caller_waiting as usize,
        }
    }
}
/// Actions à appel dans la transaction admises à la fois dans la file du
/// fil d'écriture.
pub const TX_WAITING: usize = 2;
/// Taille de la table à partir de laquelle les appelants oisifs en sortent.
const SWEEP_FLOOR: usize = 4096;

/// Qui appelle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Caller {
    Account(u64),
    Client(IpAddr),
    /// L'opérateur (console, jeton d'exploitation) : ni part ni débit.
    Operator,
}

impl Caller {
    pub fn of(user: Option<u64>, operator: bool, peer: IpAddr) -> Caller {
        match (operator, user) {
            (true, _) => Caller::Operator,
            (false, Some(u)) => Caller::Account(u),
            (false, None) => Caller::Client(crate::limiter::client_block(peer)),
        }
    }
}

struct Entry {
    minute: u64,
    spent: u64,
    /// Requêtes admises : en cours ou en attente d'une place.
    inside: usize,
    early: Arc<Semaphore>,
    tx: Arc<Semaphore>,
}

/// Refus : trop de carburant dépensé dans la minute, ou trop de requêtes en
/// attente pour cet appelant.
#[derive(Debug, PartialEq, Eq)]
pub struct Limited;

pub struct ExtGate {
    /// Places d'exécution avant la transaction : une par cœur.
    slots: Arc<Semaphore>,
    /// Places dans la file du fil d'écriture.
    tx_slots: Arc<Semaphore>,
    cores: usize,
    callers: Mutex<HashMap<Caller, Entry>>,
    born: Instant,
}

/// Une place tenue. La lâcher la rend ; `charge` inscrit le carburant
/// dépensé au compte de l'appelant.
pub struct Pass {
    gate: Arc<ExtGate>,
    caller: Caller,
    _own: Option<OwnedSemaphorePermit>,
    _slot: Option<OwnedSemaphorePermit>,
}

/// L'inscription d'une requête dans la table, défaite si elle n'obtient pas
/// sa place (refus, requête abandonnée pendant l'attente).
struct Inside {
    gate: Arc<ExtGate>,
    caller: Caller,
}

impl Drop for Inside {
    fn drop(&mut self) {
        self.gate.leave(self.caller);
    }
}

impl ExtGate {
    pub fn new(cores: usize) -> Arc<ExtGate> {
        let cores = cores.max(1);
        Arc::new(ExtGate {
            slots: Arc::new(Semaphore::new(cores)),
            tx_slots: Arc::new(Semaphore::new(TX_WAITING)),
            cores,
            callers: Mutex::new(HashMap::new()),
            born: Instant::now(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Caller, Entry>> {
        self.callers.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn minute(&self) -> u64 {
        self.born.elapsed().as_secs() / 60
    }

    fn leave(&self, caller: Caller) {
        if let Some(e) = self.lock().get_mut(&caller) {
            e.inside = e.inside.saturating_sub(1);
        }
    }

    /// Carburant dépensé par `caller` dans la minute en cours.
    pub fn spent(&self, caller: Caller) -> u64 {
        let now = self.minute();
        self.lock()
            .get(&caller)
            .filter(|e| e.minute == now)
            .map_or(0, |e| e.spent)
    }

    fn over(&self, caller: Caller, per_minute: u64) -> bool {
        caller != Caller::Operator && self.spent(caller) >= per_minute
    }

    /// Prend une place pour un appel de `caller` : avant la transaction
    /// (`tx` faux) ou dans la file du fil d'écriture (`tx` vrai). Attend la
    /// part de l'appelant, puis une place commune. `per_minute` : carburant
    /// que l'appelant peut dépenser dans la minute.
    pub async fn enter(self: &Arc<Self>, caller: Caller, tx: bool, per_minute: u64) -> Result<Pass, Limited> {
        self.enter_with(caller, tx, per_minute, Share::default()).await
    }

    /// Comme `enter`, sous le partage que l'application déclare. La part
    /// d'un appelant est fixée à sa première requête de la minute.
    pub async fn enter_with(
        self: &Arc<Self>,
        caller: Caller,
        tx: bool,
        per_minute: u64,
        rule: Share,
    ) -> Result<Pass, Limited> {
        let now = self.minute();
        let (own, inside) = {
            let mut map = self.lock();
            if map.len() >= SWEEP_FLOOR {
                map.retain(|_, e| e.inside > 0 || e.minute == now);
            }
            let share = (self.cores * rule.percent as usize / 100).clamp(1, self.cores);
            let e = map.entry(caller).or_insert_with(|| Entry {
                minute: now,
                spent: 0,
                inside: 0,
                early: Arc::new(Semaphore::new(share)),
                tx: Arc::new(Semaphore::new(1)),
            });
            if e.minute != now {
                (e.minute, e.spent) = (now, 0);
            }
            if caller != Caller::Operator && (e.spent >= per_minute || e.inside >= rule.waiting) {
                return Err(Limited);
            }
            e.inside += 1;
            let own = if tx { e.tx.clone() } else { e.early.clone() };
            (
                own,
                Inside {
                    gate: self.clone(),
                    caller,
                },
            )
        };
        let own = match caller {
            Caller::Operator => None,
            _ => Some(own.acquire_owned().await.map_err(|_| Limited)?),
        };
        let common = if tx { &self.tx_slots } else { &self.slots };
        let slot = common.clone().acquire_owned().await.map_err(|_| Limited)?;
        // Les appels passés pendant l'attente ont pu épuiser la minute.
        if self.over(caller, per_minute) {
            return Err(Limited);
        }
        // La requête reste inscrite tant que la place est tenue.
        std::mem::forget(inside);
        Ok(Pass {
            gate: self.clone(),
            caller,
            _own: own,
            _slot: Some(slot),
        })
    }
}

impl Pass {
    /// Inscrit `fuel` unités au compte de l'appelant.
    pub fn charge(&self, fuel: u64) {
        let now = self.gate.minute();
        if let Some(e) = self.gate.lock().get_mut(&self.caller) {
            if e.minute != now {
                (e.minute, e.spent) = (now, 0);
            }
            e.spent = e.spent.saturating_add(fuel);
        }
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        self.gate.leave(self.caller);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const A: Caller = Caller::Account(1);
    const B: Caller = Caller::Account(2);

    #[tokio::test]
    async fn r61_one_caller_never_holds_every_place() {
        let gate = ExtGate::new(8);
        // Huit cœurs : deux places par appelant.
        let a1 = gate.enter(A, false, FUEL_PER_MINUTE).await.unwrap();
        let _a2 = gate.enter(A, false, FUEL_PER_MINUTE).await.unwrap();
        let waiting = tokio::spawn({
            let gate = gate.clone();
            async move { gate.enter(A, false, FUEL_PER_MINUTE).await.is_ok() }
        });
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!waiting.is_finished(), "the third call of A waits for A's own share");
        // Un autre appelant passe tout de suite.
        let entered = tokio::time::timeout(Duration::from_millis(200), gate.enter(B, false, FUEL_PER_MINUTE)).await;
        assert!(entered.is_ok_and(|p| p.is_ok()), "B is not behind A");
        drop(a1);
        assert!(waiting.await.unwrap());
    }

    #[tokio::test]
    async fn r61_a_caller_is_refused_once_its_minute_of_fuel_is_spent() {
        let gate = ExtGate::new(8);
        for _ in 0..30 {
            let pass = gate.enter(A, false, FUEL_PER_MINUTE).await.unwrap();
            pass.charge(ACTION_FUEL);
        }
        assert_eq!(gate.spent(A), FUEL_PER_MINUTE);
        assert!(matches!(gate.enter(A, false, FUEL_PER_MINUTE).await, Err(Limited)));
        assert!(
            matches!(gate.enter(A, true, FUEL_PER_MINUTE).await, Err(Limited)),
            "one count for both kinds"
        );
        // Un appel court n'y touche presque pas ; un autre appelant, et
        // l'opérateur, ne sont pas concernés.
        let b = gate.enter(B, false, FUEL_PER_MINUTE).await.unwrap();
        b.charge(5_000);
        assert_eq!(gate.spent(B), 5_000);
        let op = gate.enter(Caller::Operator, false, FUEL_PER_MINUTE).await.unwrap();
        op.charge(100 * ACTION_FUEL);
        assert!(gate.enter(Caller::Operator, false, FUEL_PER_MINUTE).await.is_ok());
    }

    #[tokio::test]
    async fn r61_waiting_requests_are_bounded_and_given_back() {
        let gate = ExtGate::new(4);
        // Quatre cœurs : une place par appelant.
        let held = gate.enter(A, false, FUEL_PER_MINUTE).await.unwrap();
        let mut waiting = Vec::new();
        for _ in 1..WAITING_MAX {
            let gate = gate.clone();
            waiting.push(tokio::spawn(async move {
                gate.enter(A, false, FUEL_PER_MINUTE).await.map(|_| ())
            }));
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(
            matches!(gate.enter(A, false, FUEL_PER_MINUTE).await, Err(Limited)),
            "the queue of A is full"
        );
        // Une requête abandonnée pendant l'attente rend sa place dans la file.
        waiting.pop().unwrap().abort();
        tokio::time::sleep(Duration::from_millis(30)).await;
        let again = tokio::spawn({
            let gate = gate.clone();
            async move { gate.enter(A, false, FUEL_PER_MINUTE).await.map(|_| ()) }
        });
        drop(held);
        for w in waiting {
            assert_eq!(w.await.unwrap(), Ok(()));
        }
        assert_eq!(again.await.unwrap(), Ok(()));
        assert_eq!(gate.lock().get(&A).map(|e| e.inside), Some(0));
    }

    #[tokio::test]
    async fn r61_the_write_queue_holds_few_extension_calls() {
        let gate = ExtGate::new(8);
        // Un seul par appelant dans la transaction, `TX_WAITING` en tout.
        let _a = gate.enter(A, true, FUEL_PER_MINUTE).await.unwrap();
        let second = tokio::spawn({
            let gate = gate.clone();
            async move { gate.enter(A, true, FUEL_PER_MINUTE).await.is_ok() }
        });
        let _b = gate.enter(B, true, FUEL_PER_MINUTE).await.unwrap();
        let third = tokio::spawn({
            let gate = gate.clone();
            async move { gate.enter(Caller::Account(3), true, FUEL_PER_MINUTE).await.is_ok() }
        });
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!second.is_finished() && !third.is_finished());
        second.abort();
        third.abort();
    }
}

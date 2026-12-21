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
//!
//! **Le fil d'écriture a son propre compte (rapport n° 63, M1).** Le débit
//! ci-dessus vaut `budgets_per_minute` × `[extensions] fuel` : relever
//! `fuel` pour un import relevait d'autant ce qu'un appelant pouvait
//! dépenser **dans la transaction**, où un appel ne coûte que
//! `transaction_fuel`. Avec `fuel = 2000000000`, un compte tenait le fil
//! d'écriture 43 s par minute (269 écritures par seconde des autres
//! tombaient à 48), sans jamais recevoir de 429. Le carburant dépensé dans
//! la transaction se compte donc aussi à part, contre
//! `budgets_per_minute` × `TX_BUDGET` : une quantité qui ne dépend ni de
//! `fuel` ni de `transaction_fuel`. Par défaut, 30 budgets de 100 millions
//! d'unités, soit 2,2 s du fil d'écriture par minute et par appelant,
//! quelles que soient les bornes déclarées ; une application qui relève
//! `transaction_fuel` à un milliard y gagne des appels dix fois plus
//! longs, et dix fois moins nombreux.

//!
//! **Lectures à appels (rapport n° 68, M2).** Une vue peut appeler un module
//! pour chaque ligne rendue, sur le fil de la requête. Deux bornes de plus :
//!
//! - **le compte de l'adresse** : le carburant des lectures d'un compte se
//!   compte aussi à l'adresse de son client, contre `[extensions]
//!   address_budgets_per_minute` budgets (120 par défaut : quatre comptes
//!   pleins). Des comptes neufs ouverts depuis une même adresse partagent
//!   ce budget ; avant, seize comptes tenaient quatre cœurs douze secondes ;
//! - **la part des fils du serveur** : les lectures qui appellent ne
//!   tiennent à la fois que `[extensions] view_share_percent` des fils (50
//!   par défaut, au moins un). Les autres attendent, fil rendu au serveur,
//!   `VIEW_WAIT` au plus, `VIEW_QUEUE` par place au plus ; au-delà, `429
//!   extension_busy`. Les pages sans appel et les actions gardent les
//!   autres fils.

use lingot_exec::ext::ACTION_FUEL;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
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
    /// Carburant que l'appelant peut dépenser par minute **dans la
    /// transaction** (rapport n° 63, M1).
    pub tx_per_minute: u64,
}

impl Default for Share {
    fn default() -> Self {
        Share {
            percent: 25,
            waiting: WAITING_MAX,
            tx_per_minute: FUEL_PER_MINUTE,
        }
    }
}

impl Share {
    /// `budgets` : `[extensions] budgets_per_minute`.
    pub fn of(b: &lingot_check::ir::ExtBounds, budgets: u32) -> Share {
        Share {
            percent: b.caller_share_percent,
            waiting: b.caller_waiting as usize,
            tx_per_minute: lingot_check::ir::ext_tx_fuel_per_minute(budgets),
        }
    }
}
/// Attente d'une lecture à appels pour sa place, au plus (rapport n° 68).
pub const VIEW_WAIT: Duration = Duration::from_secs(1);
/// Lectures à appels en attente, par place, au plus.
pub const VIEW_QUEUE: usize = 32;
/// Durée d'un cœur pour 100 millions d'unités de carburant, retenue pour
/// estimer une attente (mesuré : de 20 à 90 ms).
const BUDGET_MILLIS: u64 = 75;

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
    /// Tous les comptes d'une même adresse, pour leurs lectures de vues
    /// (rapport n° 68, M2). À part de `Client` : les visiteurs sans compte
    /// de cette adresse gardent leur propre budget.
    Address(IpAddr),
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
    /// Dont le carburant dépensé dans la transaction.
    tx_spent: u64,
    /// Requêtes admises : en cours ou en attente d'une place.
    inside: usize,
    early: Arc<Semaphore>,
    tx: Arc<Semaphore>,
}

/// Refus : trop de carburant dépensé dans la minute, ou trop de requêtes en
/// attente pour cet appelant.
#[derive(Debug, PartialEq, Eq)]
pub struct Limited;

/// Refus d'une place pour un appel (issue #25) : les deux bornes ont des
/// réglages différents, la réponse doit nommer le bon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Le carburant de la minute est dépensé (`budgets_per_minute`) :
    /// `429 extension_rate_limited`.
    Spent,
    /// L'appelant a déjà `caller_waiting` requêtes à appel en cours ou en
    /// attente : `429 extension_queue_full`. Les visiteurs sans compte
    /// d'une même adresse sont un seul appelant.
    Queue,
}

pub struct ExtGate {
    /// Places d'exécution avant la transaction : une par cœur.
    slots: Arc<Semaphore>,
    /// Places dans la file du fil d'écriture.
    tx_slots: Arc<Semaphore>,
    cores: usize,
    callers: Mutex<HashMap<Caller, Entry>>,
    born: Instant,
    /// Lectures à appels : (en cours, en attente).
    views: Mutex<(usize, usize)>,
    views_freed: Condvar,
    /// Carburant dépensé par les lectures de vues depuis le démarrage, et
    /// lectures refusées faute de place (supervision).
    pub view_fuel: AtomicU64,
    pub view_busy: AtomicU64,
}

/// La place d'une lecture à appels, rendue en la lâchant.
pub struct ViewPass {
    gate: Arc<ExtGate>,
}

impl Drop for ViewPass {
    fn drop(&mut self) {
        let mut v = self.gate.views.lock().unwrap_or_else(|p| p.into_inner());
        v.0 = v.0.saturating_sub(1);
        drop(v);
        self.gate.views_freed.notify_one();
    }
}

/// Une place tenue. La lâcher la rend ; `charge` inscrit le carburant
/// dépensé au compte de l'appelant.
pub struct Pass {
    gate: Arc<ExtGate>,
    caller: Caller,
    /// Place dans la file du fil d'écriture.
    tx: bool,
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
            views: Mutex::new((0, 0)),
            views_freed: Condvar::new(),
            view_fuel: AtomicU64::new(0),
            view_busy: AtomicU64::new(0),
        })
    }

    /// Places des lectures à appels sous `percent` pour cent des fils.
    pub fn view_places(&self, percent: u32) -> usize {
        (self.cores * percent as usize / 100).clamp(1, self.cores)
    }

    /// Lectures à appels (en cours, en attente).
    pub fn views_now(&self) -> (usize, usize) {
        *self.views.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Prend la place d'une lecture qui va appeler un module. Attend
    /// `VIEW_WAIT` au plus, sans tenir un fil du serveur (`block_in_place` :
    /// un autre fil reprend les requêtes) ; `Err` : la file est pleine ou
    /// l'attente trop longue.
    pub fn view_enter(self: &Arc<Self>, percent: u32) -> Result<ViewPass, Limited> {
        let max = self.view_places(percent);
        let pass = || ViewPass { gate: self.clone() };
        {
            let mut v = self.views.lock().unwrap_or_else(|p| p.into_inner());
            if v.0 < max {
                v.0 += 1;
                return Ok(pass());
            }
            if v.1 >= VIEW_QUEUE * max {
                self.view_busy.fetch_add(1, Ordering::Relaxed);
                return Err(Limited);
            }
            v.1 += 1;
        }
        let wait = || {
            let until = Instant::now() + VIEW_WAIT;
            let mut v = self.views.lock().unwrap_or_else(|p| p.into_inner());
            loop {
                if v.0 < max {
                    v.0 += 1;
                    v.1 = v.1.saturating_sub(1);
                    return true;
                }
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    v.1 = v.1.saturating_sub(1);
                    return false;
                }
                v = self
                    .views_freed
                    .wait_timeout(v, left)
                    .unwrap_or_else(|p| p.into_inner())
                    .0;
            }
        };
        // Sur un fil du serveur à plusieurs fils, l'attente le rend ; sinon
        // (un seul fil, fil de calcul, essai) elle se fait sur place.
        let worker = tokio::runtime::Handle::try_current()
            .is_ok_and(|h| h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread);
        let entered = if worker {
            tokio::task::block_in_place(wait)
        } else {
            wait()
        };
        if entered {
            Ok(pass())
        } else {
            self.view_busy.fetch_add(1, Ordering::Relaxed);
            Err(Limited)
        }
    }

    /// Secondes avant que le compte de la minute reparte (`Retry-After`
    /// d'un `extension_rate_limited`, rapport n° 68, m6).
    pub fn minute_left(&self) -> u64 {
        60 - self.born.elapsed().as_secs() % 60
    }

    /// Secondes avant que les lectures à appels en file soient servies, au
    /// pire (chacune dépense tout `view_fuel`) : le `Retry-After` d'un
    /// `extension_busy`. Au moins une seconde.
    pub fn view_retry(&self, percent: u32, view_fuel: u64) -> u64 {
        let (running, waiting) = self.views_now();
        let max = self.view_places(percent) as u64;
        let each_ms = (view_fuel / 1_000_000).saturating_mul(BUDGET_MILLIS) / 100;
        ((running + waiting) as u64)
            .saturating_mul(each_ms)
            .div_ceil(max * 1000)
            .max(1)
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

    /// Carburant dépensé par `caller` dans la transaction, minute en cours.
    pub fn tx_spent(&self, caller: Caller) -> u64 {
        let now = self.minute();
        self.lock()
            .get(&caller)
            .filter(|e| e.minute == now)
            .map_or(0, |e| e.tx_spent)
    }

    fn over(&self, caller: Caller, tx: bool, per_minute: u64, rule: Share) -> bool {
        caller != Caller::Operator
            && (self.spent(caller) >= per_minute || (tx && self.tx_spent(caller) >= rule.tx_per_minute))
    }

    /// Prend une place pour un appel de `caller` : avant la transaction
    /// (`tx` faux) ou dans la file du fil d'écriture (`tx` vrai). Attend la
    /// part de l'appelant, puis une place commune. `per_minute` : carburant
    /// que l'appelant peut dépenser dans la minute.
    pub async fn enter(self: &Arc<Self>, caller: Caller, tx: bool, per_minute: u64) -> Result<Pass, Refused> {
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
    ) -> Result<Pass, Refused> {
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
                tx_spent: 0,
                inside: 0,
                early: Arc::new(Semaphore::new(share)),
                tx: Arc::new(Semaphore::new(1)),
            });
            if e.minute != now {
                (e.minute, e.spent, e.tx_spent) = (now, 0, 0);
            }
            let spent = e.spent >= per_minute || (tx && e.tx_spent >= rule.tx_per_minute);
            if caller != Caller::Operator && spent {
                return Err(Refused::Spent);
            }
            if caller != Caller::Operator && e.inside >= rule.waiting {
                return Err(Refused::Queue);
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
            _ => Some(own.acquire_owned().await.map_err(|_| Refused::Queue)?),
        };
        let common = if tx { &self.tx_slots } else { &self.slots };
        let slot = common.clone().acquire_owned().await.map_err(|_| Refused::Queue)?;
        // Les appels passés pendant l'attente ont pu épuiser la minute.
        if self.over(caller, tx, per_minute, rule) {
            return Err(Refused::Spent);
        }
        // La requête reste inscrite tant que la place est tenue.
        std::mem::forget(inside);
        Ok(Pass {
            gate: self.clone(),
            caller,
            tx,
            _own: own,
            _slot: Some(slot),
        })
    }
}

impl ExtGate {
    /// Inscrit au compte de `caller` le carburant que ses lectures de vues
    /// ont dépensé en appels par ligne (13 décembre 2026). Une lecture se
    /// fait sur le fil de la requête, sans place à prendre : elle est
    /// bornée par `view_fuel`, et le débit de la minute est le même compte
    /// que celui des actions.
    pub fn spend(&self, caller: Caller, fuel: u64, rule: Share) {
        if caller == Caller::Operator || fuel == 0 {
            return;
        }

        let now = self.minute();
        let mut map = self.lock();
        if map.len() >= SWEEP_FLOOR {
            map.retain(|_, e| e.inside > 0 || e.minute == now);
        }
        let share = (self.cores * rule.percent as usize / 100).clamp(1, self.cores);
        let e = map.entry(caller).or_insert_with(|| Entry {
            minute: now,
            spent: 0,
            tx_spent: 0,
            inside: 0,
            early: Arc::new(Semaphore::new(share)),
            tx: Arc::new(Semaphore::new(1)),
        });
        if e.minute != now {
            (e.minute, e.spent, e.tx_spent) = (now, 0, 0);
        }
        e.spent = e.spent.saturating_add(fuel);
    }
}

impl Pass {
    /// Inscrit `fuel` unités au compte de l'appelant.
    pub fn charge(&self, fuel: u64) {
        let now = self.gate.minute();
        if let Some(e) = self.gate.lock().get_mut(&self.caller) {
            if e.minute != now {
                (e.minute, e.spent, e.tx_spent) = (now, 0, 0);
            }
            e.spent = e.spent.saturating_add(fuel);
            if self.tx {
                e.tx_spent = e.tx_spent.saturating_add(fuel);
            }
        }
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        self.gate.leave(self.caller);
    }
}

/// Mémoire tenue par les routes `download ... through` en cours (rapport
/// n° 63, M2) : le document JSON de la vue pendant qu'il se construit et
/// que le module le lit, puis le fichier rendu jusqu'à ce que le client
/// l'ait reçu. Une somme bornée pour tout le serveur : au-delà, la requête
/// reçoit `503 busy` au lieu de faire grossir le processus. Avant, 48
/// requêtes d'un compte sur une vue de 60 Mo montaient le serveur à 5 Go.
pub struct Memory {
    used: Mutex<u64>,
    max: u64,
}

/// Des octets tenus : rendus en lâchant la valeur.
pub struct Held {
    owner: Arc<Memory>,
    bytes: u64,
    /// La borne de cette requête : celle du serveur, ou de quoi mener seule
    /// l'export le plus gros que l'application déclare.
    max: u64,
}

impl Memory {
    pub fn new(max: u64) -> Arc<Memory> {
        Arc::new(Memory {
            used: Mutex::new(0),
            max,
        })
    }

    /// Une réserve vide pour une requête dont le document et le fichier
    /// font chacun `file_bytes` au plus : elle passe toujours quand elle
    /// est seule, quelle que soit la borne déclarée.
    pub fn hold(self: &Arc<Self>, file_bytes: usize) -> Held {
        Held {
            owner: self.clone(),
            bytes: 0,
            max: self.max.max((file_bytes as u64).saturating_mul(2) + (4 << 20)),
        }
    }

    /// Octets tenus en ce moment.
    pub fn used(&self) -> u64 {
        *self.used.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl Held {
    /// Tient `more` octets de plus. Faux : le serveur en tient déjà trop.
    pub fn grow(&mut self, more: u64) -> bool {
        let mut used = self.owner.used.lock().unwrap_or_else(|p| p.into_inner());
        if used.saturating_add(more) > self.max {
            return false;
        }
        *used += more;
        self.bytes += more;
        true
    }

    /// Ne tient plus que `bytes` octets (le document est lâché, le fichier
    /// reste). Faux si c'est plus qu'avant et que la place manque.
    pub fn resize(&mut self, bytes: u64) -> bool {
        if bytes > self.bytes {
            return self.grow(bytes - self.bytes);
        }
        let mut used = self.owner.used.lock().unwrap_or_else(|p| p.into_inner());
        *used = used.saturating_sub(self.bytes - bytes);
        self.bytes = bytes;
        true
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut used = self.owner.used.lock().unwrap_or_else(|p| p.into_inner());
        *used = used.saturating_sub(self.bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const A: Caller = Caller::Account(1);
    const B: Caller = Caller::Account(2);

    /// Rapport n° 68, M2 : les lectures à appels ne tiennent qu'une part des
    /// fils ; les suivantes attendent, puis sont refusées.
    #[test]
    fn r68_reads_that_call_hold_a_share_of_the_threads() {
        let gate = ExtGate::new(4);
        assert_eq!(gate.view_places(50), 2);
        assert_eq!(gate.view_places(1), 1, "at least one thread");
        assert_eq!(gate.view_places(100), 4);
        assert_eq!(ExtGate::new(1).view_places(50), 1);
        let a = gate.view_enter(50).unwrap();
        let _b = gate.view_enter(50).unwrap();
        assert_eq!(gate.views_now(), (2, 0));
        // La troisième attend sa place, et l'obtient quand une se libère.
        let waiting = std::thread::spawn({
            let gate = gate.clone();
            move || gate.view_enter(50).is_ok()
        });
        while gate.views_now().1 == 0 {
            std::thread::yield_now();
        }
        drop(a);
        assert!(waiting.join().unwrap());
        assert_eq!(gate.views_now(), (1, 0), "the place of the third read is given back");
        assert_eq!(gate.view_busy.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn r68_a_read_that_waits_too_long_is_refused() {
        let gate = ExtGate::new(2);
        let _held = gate.view_enter(50).unwrap();
        let started = Instant::now();
        assert!(gate.view_enter(50).is_err());
        assert!(started.elapsed() >= VIEW_WAIT, "{:?}", started.elapsed());
        assert_eq!(gate.views_now(), (1, 0), "it left the queue");
        assert_eq!(gate.view_busy.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn r68_a_full_queue_refuses_at_once() {
        let gate = ExtGate::new(2);
        let _held = gate.view_enter(50).unwrap();
        let waiters: Vec<_> = (0..VIEW_QUEUE)
            .map(|_| {
                let gate = gate.clone();
                std::thread::spawn(move || gate.view_enter(50).is_ok())
            })
            .collect();
        while gate.views_now().1 < VIEW_QUEUE {
            std::thread::yield_now();
        }
        let started = Instant::now();
        assert!(gate.view_enter(50).is_err());
        assert!(started.elapsed() < VIEW_WAIT / 2, "refused without waiting");
        for w in waiters {
            assert!(!w.join().unwrap());
        }
    }

    /// `Retry-After` : le délai réel. La minute qui reste pour un compte
    /// épuisé ; le temps de servir la file pour une lecture refusée.
    #[test]
    fn r68_retry_after_is_the_real_delay() {
        let gate = ExtGate::new(4);
        assert!((59..=60).contains(&gate.minute_left()));
        // File vide : une seconde, le plancher.
        assert_eq!(gate.view_retry(50, 20_000_000), 1);
        // Deux lectures en cours à 500 millions d'unités (375 ms chacune)
        // sur une place : une seconde suffit ; à un milliard, deux.
        let _a = gate.view_enter(25).unwrap();
        assert_eq!(gate.view_retry(25, 500_000_000), 1);
        assert_eq!(gate.view_retry(25, 2_000_000_000), 2);
    }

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
        assert!(matches!(
            gate.enter(A, false, FUEL_PER_MINUTE).await,
            Err(Refused::Spent)
        ));
        assert!(
            matches!(gate.enter(A, true, FUEL_PER_MINUTE).await, Err(Refused::Spent)),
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

    /// Rapport n° 63, M1 : le carburant dépensé dans la transaction a son
    /// propre compte, qui ne suit pas `[extensions] fuel`. Avant, avec
    /// `fuel` vingt fois relevé, un appelant passait 600 appels dans la
    /// transaction par minute.
    #[tokio::test]
    async fn r63_the_write_thread_has_its_own_account() {
        let gate = ExtGate::new(8);
        // `fuel = 2000000000` : vingt fois le débit par défaut.
        let per_minute = 20 * FUEL_PER_MINUTE;
        let rule = Share::default();
        for _ in 0..30 {
            let pass = gate.enter_with(A, true, per_minute, rule).await.unwrap();
            pass.charge(ACTION_FUEL);
        }
        assert_eq!(gate.tx_spent(A), FUEL_PER_MINUTE);
        assert!(
            matches!(gate.enter_with(A, true, per_minute, rule).await, Err(Refused::Spent)),
            "thirty budgets in the transaction, whatever `fuel` is"
        );
        // Les appels faits avant la transaction gardent le débit déclaré.
        let early = gate.enter_with(A, false, per_minute, rule).await.unwrap();
        early.charge(ACTION_FUEL);
        assert_eq!(gate.tx_spent(A), FUEL_PER_MINUTE, "an early call does not count there");
        assert!(gate.enter_with(A, false, per_minute, rule).await.is_ok());
        // Un autre appelant, et l'opérateur, ne sont pas concernés.
        assert!(gate.enter_with(B, true, per_minute, rule).await.is_ok());
        let op = gate.enter_with(Caller::Operator, true, per_minute, rule).await.unwrap();
        op.charge(100 * ACTION_FUEL);
        drop(op);
        assert!(gate.enter_with(Caller::Operator, true, per_minute, rule).await.is_ok());
    }

    /// `budgets_per_minute` relève aussi le compte du fil d'écriture : c'est
    /// la seule clé qui le fait, et elle se lit dans `lingot access`.
    #[test]
    fn r63_only_budgets_per_minute_raises_the_write_thread_account() {
        let mut b = lingot_check::ir::ExtBounds::default();
        assert_eq!(Share::of(&b, 30).tx_per_minute, FUEL_PER_MINUTE);
        (b.fuel, b.transaction_fuel) = (10_000_000_000, 1_000_000_000);
        assert_eq!(Share::of(&b, 30).tx_per_minute, FUEL_PER_MINUTE);
        assert_eq!(Share::of(&b, 60).tx_per_minute, 2 * FUEL_PER_MINUTE);
    }

    /// Rapport n° 63, M2 : la mémoire des exports en cours est une somme
    /// bornée ; une requête seule passe toujours.
    #[test]
    fn r63_the_memory_of_exports_in_flight_is_bounded() {
        let mem = Memory::new(100 << 20);
        let mut a = mem.hold(2 << 20);
        assert!(a.grow(60 << 20));
        let mut b = mem.hold(2 << 20);
        assert!(b.grow(30 << 20));
        assert!(!b.grow(20 << 20), "110 MiB would be held");
        assert_eq!(mem.used(), 90 << 20);
        // Le document est lâché : seule la taille du fichier reste tenue.
        assert!(a.resize(1 << 20));
        assert!(b.grow(20 << 20));
        drop(a);
        drop(b);
        assert_eq!(mem.used(), 0);
        // Une application qui déclare des fichiers de 256 Mio : un export
        // seul tient son document et son fichier, pas deux à la fois.
        let mut big = mem.hold(256 << 20);
        assert!(big.grow(256 << 20) && big.grow(256 << 20));
        let mut second = mem.hold(256 << 20);
        assert!(!second.grow(64 << 20));
        drop(big);
        assert!(second.grow(64 << 20));
    }

    /// Rapport n° 63, non testé : `caller_share_percent` et `caller_waiting`
    /// à leurs extrêmes. À 1 % et une seule requête admise, un appelant
    /// tient une place et sa deuxième requête est refusée tout de suite ;
    /// les autres appelants passent.
    #[tokio::test]
    async fn r63_the_smallest_share_and_queue_admit_one_request_per_caller() {
        let gate = ExtGate::new(8);
        let rule = Share {
            percent: 1,
            waiting: 1,
            ..Share::default()
        };
        let a = gate.enter_with(A, false, FUEL_PER_MINUTE, rule).await.unwrap();
        assert!(matches!(
            gate.enter_with(A, false, FUEL_PER_MINUTE, rule).await,
            Err(Refused::Queue)
        ));
        let b = tokio::time::timeout(
            Duration::from_millis(200),
            gate.enter_with(B, false, FUEL_PER_MINUTE, rule),
        )
        .await;
        assert!(b.is_ok_and(|p| p.is_ok()), "B is not behind A");
        drop(a);
        assert!(gate.enter_with(A, false, FUEL_PER_MINUTE, rule).await.is_ok());
    }

    /// À 100 % et 1 024 requêtes admises, un appelant peut tenir tous les
    /// fils de calcul : c'est ce que la clé déclare. Les autres attendent
    /// une place, sans refus, et le compte de carburant borne toujours
    /// l'appelant ; la file du fil d'écriture ne s'élargit pas.
    #[tokio::test]
    async fn r63_the_largest_share_lets_one_caller_hold_every_place_and_no_more() {
        let gate = ExtGate::new(4);
        let rule = Share {
            percent: 100,
            waiting: 1024,
            ..Share::default()
        };
        let mut held = Vec::new();
        for _ in 0..4 {
            held.push(gate.enter_with(A, false, FUEL_PER_MINUTE, rule).await.unwrap());
        }
        // La cinquième requête de A attend ; elle n'est pas refusée.
        let fifth = tokio::spawn({
            let gate = gate.clone();
            async move { gate.enter_with(A, false, FUEL_PER_MINUTE, rule).await.is_ok() }
        });
        // B attend une place commune.
        let other = tokio::spawn({
            let gate = gate.clone();
            async move { gate.enter_with(B, false, FUEL_PER_MINUTE, rule).await.is_ok() }
        });
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!fifth.is_finished() && !other.is_finished());
        // Dans la transaction : toujours une requête à la fois par appelant.
        let tx = gate.enter_with(A, true, FUEL_PER_MINUTE, rule).await.unwrap();
        let second_tx = tokio::spawn({
            let gate = gate.clone();
            async move { gate.enter_with(A, true, FUEL_PER_MINUTE, rule).await.is_ok() }
        });
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!second_tx.is_finished(), "one call of A in the transaction at a time");
        drop(tx);
        assert!(second_tx.await.unwrap());
        // Le compte de la minute borne A quelle que soit sa part.
        held[0].charge(FUEL_PER_MINUTE);
        held.clear();
        assert!(!fifth.await.unwrap(), "A has spent its minute while waiting");
        assert!(other.await.unwrap());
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
            matches!(gate.enter(A, false, FUEL_PER_MINUTE).await, Err(Refused::Queue)),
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

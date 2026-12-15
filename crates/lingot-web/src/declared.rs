//! Débit déclaré dans la règle d'une vue ou d'une action (banc n° 4,
//! 14 décembre 2026 ; rapport n° 70, 15 décembre 2026) : `policy open: public
//! limit 10 failures per interval '10 minutes';`.
//!
//! **Le compte.** Jusqu'à `EXACT` appels par fenêtre, une fenêtre glissante
//! exacte : un instant par appel compté. Au-delà, la fenêtre est découpée en
//! 31 périodes et l'on compte par période (32 compteurs par clé, quelle que
//! soit la limite) : jamais plus de `n` appels dans une fenêtre, et un refus
//! qui peut durer une période de plus qu'un compte exact. La mémoire d'une
//! clé ne dépend donc ni de `n` ni de la durée.
//!
//! **La clé.** L'adresse du client telle que les autres limites la comptent
//! (adresse IPv4, /64 en IPv6), ou le compte avec `by account`. Un /48 ne
//! tient que `SPREAD` /64 suivis à part ; les suivants comptent ensemble,
//! dans le /48 : un abonné qui tourne dans son préfixe ne multiplie pas ses
//! essais sans fin, et dix échecs d'un /64 ne ferment rien à ses voisins.
//!
//! **Table pleine.** Chaque famille d'adresses a `LEVEL_KEYS` clés par
//! niveau. Quand le premier niveau est plein (après retrait des clés sorties
//! de la fenêtre), une adresse nouvelle compte dans son préfixe : /24 puis
//! /16 en IPv4, /48 puis /32 en IPv6, sous la même limite. Les adresses déjà
//! suivies gardent leur compte. Qui remplit la table ne ferme donc pas
//! l'action aux autres (il lui faudrait `n` échecs dans le préfixe de chaque
//! victime) et n'ouvre rien (un préfixe compte plus large, jamais moins).
//!
//! **`failures`.** Seul un appel refusé compte, à sa fin. Un appel en cours
//! réserve une place : tant que les échecs inscrits et les appels en cours
//! atteignent la limite, un appel de plus attend la fin d'un autre (une
//! seconde au plus) au lieu d'être refusé. Cent codes faux simultanés ne
//! passent donc pas à plus de `n`, et cent codes justes passent tous. Une
//! requête abandonnée en route compte comme un échec.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lingot_check::ir::Limit;

/// Clés suivies par règle, par famille d'adresses et par niveau, au plus.
pub(crate) const LEVEL_KEYS: usize = 32_768;

/// Comptes suivis par règle `by account`, au plus.
pub(crate) const ACCOUNT_KEYS: usize = 65_536;

/// /64 d'un même /48 suivis à part ; les suivants comptent dans le /48.
pub(crate) const SPREAD: u32 = 64;

/// Jusqu'à cette limite, le compte est une fenêtre glissante exacte. Même
/// valeur que `lingot_check::ir::LIMIT_EXACT`, que `lingot check` annonce.
pub(crate) const EXACT: u32 = lingot_check::ir::LIMIT_EXACT;

/// Compteurs d'une clé au-delà d'`EXACT` : 31 périodes couvrent la fenêtre,
/// la trente-deuxième est celle qui sort.
const SLOTS: usize = 32;

/// Attente d'une place tenue par un appel en cours, au plus.
const WAIT: Duration = Duration::from_secs(1);

/// Appels en attente d'une place, au plus, toutes règles confondues.
const WAITERS: usize = 1_024;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Key {
    /// Une adresse ou un préfixe, et sa longueur.
    Net(IpAddr, u8),
    Account(u64),
    /// Les clés qu'aucun niveau n'a pu créer.
    Rest,
}

/// Les clés possibles d'une adresse, de la plus fine à la plus large, et
/// l'indice du niveau de chacune dans `Rule::levels`.
fn chain(ip: IpAddr) -> [(Key, usize); 3] {
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            let bits = u32::from(v4);
            let net = |len: u8| Key::Net(IpAddr::V4(Ipv4Addr::from(bits & (u32::MAX << (32 - len)))), len);
            [(net(32), 0), (net(24), 1), (net(16), 2)]
        }
        IpAddr::V6(v6) => {
            let bits = u128::from(v6);
            let net = |len: u8| Key::Net(IpAddr::V6(Ipv6Addr::from(bits & (u128::MAX << (128 - len)))), len);
            [(net(64), 3), (net(48), 4), (net(32), 5)]
        }
    }
}

/// Qui appelle, pour le compte.
#[derive(Clone, Copy)]
pub(crate) struct Who {
    pub user: Option<u64>,
    pub peer: IpAddr,
}

enum Kind {
    /// Les instants comptés, du plus ancien au plus récent.
    Exact(VecDeque<i64>),
    /// Un compteur par période ; `last` est la période la plus récente.
    Slots { last: i64, ring: Box<[u32; SLOTS]> },
}

struct Count {
    /// Appels en cours d'une règle `failures` : places réservées.
    pending: u32,
    kind: Kind,
}

/// Durée d'une période : 31 couvrent la fenêtre.
fn slot_len(window: i64) -> i64 {
    (window + 30) / 31
}

impl Count {
    fn new(limit: &Limit) -> Count {
        Count {
            pending: 0,
            kind: if limit.count <= EXACT {
                Kind::Exact(VecDeque::new())
            } else {
                Kind::Slots {
                    last: i64::MIN,
                    ring: Box::new([0; SLOTS]),
                }
            },
        }
    }

    /// Retire ce qui est sorti de la fenêtre (ou postérieur à `now` :
    /// l'horloge de l'opérateur a reculé).
    fn prune(&mut self, now: i64, window: i64) {
        match &mut self.kind {
            Kind::Exact(times) => {
                while times.front().is_some_and(|&t| now - t >= window) {
                    times.pop_front();
                }
                while times.back().is_some_and(|&t| t > now) {
                    times.pop_back();
                }
            }
            Kind::Slots { last, ring } => {
                let cur = now.div_euclid(slot_len(window));
                if cur < *last || cur.saturating_sub(*last) >= SLOTS as i64 {
                    ring.fill(0);
                } else {
                    for s in *last + 1..=cur {
                        ring[s.rem_euclid(SLOTS as i64) as usize] = 0;
                    }
                }
                *last = cur;
            }
        }
    }

    /// Appels comptés dans la fenêtre (après `prune`).
    fn live(&self) -> u64 {
        match &self.kind {
            Kind::Exact(times) => times.len() as u64,
            Kind::Slots { ring, .. } => ring.iter().map(|&n| u64::from(n)).sum(),
        }
    }

    /// Inscrit un appel fait à l'instant `at`.
    fn record(&mut self, at: i64, window: i64) {
        match &mut self.kind {
            Kind::Exact(times) => {
                let i = times.iter().rposition(|&t| t <= at).map_or(0, |i| i + 1);
                times.insert(i, at);
            }
            Kind::Slots { last, ring } => {
                let s = at.div_euclid(slot_len(window));
                if s > *last {
                    if s.saturating_sub(*last) >= SLOTS as i64 {
                        ring.fill(0);
                    } else {
                        for k in *last + 1..=s {
                            ring[k.rem_euclid(SLOTS as i64) as usize] = 0;
                        }
                    }
                    *last = s;
                }
                if *last - s < SLOTS as i64 {
                    let n = &mut ring[s.rem_euclid(SLOTS as i64) as usize];
                    *n = n.saturating_add(1);
                }
            }
        }
    }

    /// Microsecondes avant qu'il reste moins de `count` appels comptés.
    fn wait(&self, count: u64, now: i64, window: i64) -> i64 {
        match &self.kind {
            Kind::Exact(times) => times[times.len() - count as usize] + window - now,
            Kind::Slots { last, ring } => {
                let len = slot_len(window);
                let mut left = self.live();
                for s in *last - (SLOTS as i64 - 1)..=*last {
                    left -= u64::from(ring[s.rem_euclid(SLOTS as i64) as usize]);
                    if left < count {
                        return (s + SLOTS as i64) * len - now;
                    }
                }
                len
            }
        }
    }

    fn idle(&self) -> bool {
        self.pending == 0 && self.live() == 0
    }
}

#[derive(Default)]
struct Rule {
    /// La déclaration comptée : une règle récrite repart de zéro.
    spec: Option<Limit>,
    /// Change quand la règle repart de zéro : une place prise avant ne se
    /// rend pas dans la table d'après.
    generation: u64,
    keys: HashMap<Key, Count>,
    /// Clés par niveau : IPv4 (adresse, /24, /16), IPv6 (/64, /48, /32).
    levels: [usize; 6],
    accounts: usize,
    /// /64 suivis à part, par /48.
    spread: HashMap<IpAddr, u32>,
    /// Dernier retrait des clés sorties de la fenêtre.
    swept: i64,
    /// Dernière ligne de journal sur le repli.
    told: Option<i64>,
}

fn group_of(key: &Key) -> Option<IpAddr> {
    match key {
        Key::Net(IpAddr::V6(v6), 64) => Some(IpAddr::V6(Ipv6Addr::from(u128::from(*v6) & (u128::MAX << 80)))),
        _ => None,
    }
}

fn level_of(key: &Key) -> Option<usize> {
    match key {
        Key::Net(IpAddr::V4(_), len) => Some(match len {
            32 => 0,
            24 => 1,
            _ => 2,
        }),
        Key::Net(IpAddr::V6(_), len) => Some(match len {
            64 => 3,
            48 => 4,
            _ => 5,
        }),
        _ => None,
    }
}

impl Rule {
    fn added(&mut self, key: &Key) {
        match key {
            Key::Account(_) => self.accounts += 1,
            Key::Rest => {}
            net => {
                if let Some(l) = level_of(net) {
                    self.levels[l] += 1;
                }
                if let Some(g) = group_of(net) {
                    *self.spread.entry(g).or_default() += 1;
                }
            }
        }
    }

    fn remove(&mut self, key: &Key) {
        if self.keys.remove(key).is_none() {
            return;
        }
        match key {
            Key::Account(_) => self.accounts -= 1,
            Key::Rest => {}
            net => {
                if let Some(l) = level_of(net) {
                    self.levels[l] -= 1;
                }
                if let Some(g) = group_of(net)
                    && let Some(n) = self.spread.get_mut(&g)
                {
                    *n -= 1;
                    if *n == 0 {
                        self.spread.remove(&g);
                    }
                }
            }
        }
    }

    /// Retire les clés sans appel dans la fenêtre. Coût proportionnel à la
    /// table : au plus une fois par seizième de fenêtre.
    fn sweep(&mut self, now: i64, window: i64) {
        if (now - self.swept).abs() < (window / 16).max(1_000_000) {
            return;
        }
        self.swept = now;
        self.keys.retain(|_, c| {
            c.prune(now, window);
            !c.idle()
        });
        self.levels = [0; 6];
        self.accounts = 0;
        self.spread.clear();
        let keys: Vec<Key> = self.keys.keys().copied().collect();
        for k in &keys {
            self.added(k);
        }
        if self.keys.capacity() > 4 * self.keys.len().max(64) {
            self.keys.shrink_to_fit();
        }
    }

    /// Une clé de ce niveau peut-elle être créée ? Le /16 d'une adresse
    /// IPv4 le peut toujours : il n'en existe que 65 536.
    fn room(&mut self, key: &Key, level: usize, now: i64, window: i64) -> bool {
        let fits = |r: &Rule| {
            (level == 2 || r.levels[level] < LEVEL_KEYS)
                && group_of(key).is_none_or(|g| r.spread.get(&g).copied().unwrap_or(0) < SPREAD)
        };
        if fits(self) {
            return true;
        }
        self.sweep(now, window);
        fits(self)
    }

    /// La clé qui compte cet appelant : la sienne si elle existe ou peut
    /// être créée, sinon celle de son préfixe.
    fn key_for(&mut self, limit: &Limit, who: Who, now: i64) -> Option<(Key, bool)> {
        let window = limit.micros;
        if limit.by_account {
            let key = Key::Account(who.user?);
            if self.keys.contains_key(&key) {
                return Some((key, false));
            }
            if self.accounts >= ACCOUNT_KEYS {
                self.sweep(now, window);
            }
            return Some(if self.accounts < ACCOUNT_KEYS {
                (key, false)
            } else {
                (Key::Rest, true)
            });
        }
        for (i, (key, level)) in chain(who.peer).into_iter().enumerate() {
            if self.keys.contains_key(&key) || self.room(&key, level, now, window) {
                // Le /48 d'un abonné qui tourne dans son préfixe n'est pas
                // un repli de table pleine : rien à en dire au journal.
                let full = i > 0 && self.levels[level - 1] >= LEVEL_KEYS;
                return Some((key, full));
            }
        }
        Some((Key::Rest, true))
    }
}

/// Les compteurs de toutes les règles à débit de l'application.
#[derive(Default)]
pub(crate) struct Declared {
    rules: Mutex<HashMap<(bool, String), Rule>>,
    /// Une place d'une règle `failures` vient d'être rendue ou inscrite.
    freed: tokio::sync::Notify,
    waiting: AtomicUsize,
}

/// Une place réservée par un appel en cours d'une règle `failures` : rendue
/// par `settle(true)`, inscrite comme un échec sinon (échec, requête
/// abandonnée).
pub(crate) struct Pass {
    held: Option<Held>,
}

struct Held {
    declared: Arc<Declared>,
    unit: (bool, String),
    generation: u64,
    key: Key,
    at: i64,
    window: i64,
}

impl Pass {
    /// L'appel est fini : `ok` rend la place, sinon l'échec est inscrit.
    pub(crate) fn settle(mut self, ok: bool) {
        self.finish(ok);
    }

    fn finish(&mut self, ok: bool) {
        let Some(h) = self.held.take() else { return };
        {
            let mut rules = match h.declared.rules.lock() {
                Ok(r) => r,
                Err(p) => p.into_inner(),
            };
            let Some(rule) = rules.get_mut(&h.unit).filter(|r| r.generation == h.generation) else {
                return;
            };
            if let Some(c) = rule.keys.get_mut(&h.key) {
                c.pending = c.pending.saturating_sub(1);
                if !ok {
                    c.record(h.at, h.window);
                }
                if c.idle() {
                    rule.remove(&h.key);
                }
            }
        }
        h.declared.freed.notify_waiters();
    }
}

impl Drop for Pass {
    /// Une requête abandonnée en route n'a pas réussi : elle compte.
    fn drop(&mut self) {
        self.finish(false);
    }
}

/// Le sort d'un appel à l'entrée.
pub(crate) enum Entry {
    Pass(Pass),
    /// La limite est atteinte : secondes avant la prochaine place.
    Refused(u64),
    /// Règle `failures` : les places restantes sont tenues par des appels
    /// en cours, dont l'issue n'est pas connue.
    Busy,
}

impl Declared {
    /// Compte un appel de `who` à l'unité (`action`, nom) sous `limit`, à
    /// l'instant `now`, sans attendre : une place tenue par un appel en
    /// cours est un refus d'une seconde. `Err(secondes)` : rien n'est
    /// compté, et la prochaine place se libère dans ce délai.
    #[cfg(test)]
    pub(crate) fn enter(
        self: &Arc<Self>,
        action: bool,
        name: &str,
        limit: &Limit,
        who: Who,
        now: i64,
    ) -> Result<Pass, u64> {
        match self.try_enter(action, name, limit, who, now) {
            Entry::Pass(p) => Ok(p),
            Entry::Refused(wait) => Err(wait),
            Entry::Busy => Err(1),
        }
    }

    /// Comme `try_enter`, mais attend (une seconde au plus) la place qu'un
    /// appel en cours d'une règle `failures` tient : elle revient s'il
    /// réussit. Passé ce délai, ou si trop d'appels attendent déjà, refus
    /// d'une seconde.
    pub(crate) async fn admit(
        self: &Arc<Self>,
        action: bool,
        name: &str,
        limit: &Limit,
        who: Who,
        now: impl Fn() -> i64,
    ) -> Result<Pass, u64> {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            // Inscrit avant le contrôle : une place rendue entre le contrôle
            // et l'attente réveille quand même.
            let freed = self.freed.notified();
            tokio::pin!(freed);
            freed.as_mut().enable();
            match self.try_enter(action, name, limit, who, now()) {
                Entry::Pass(p) => return Ok(p),
                Entry::Refused(wait) => return Err(wait),
                Entry::Busy => {}
            }
            if self.waiting.fetch_add(1, Ordering::Relaxed) >= WAITERS {
                self.waiting.fetch_sub(1, Ordering::Relaxed);
                return Err(1);
            }
            let woken = tokio::time::timeout_at(deadline, freed).await;
            self.waiting.fetch_sub(1, Ordering::Relaxed);
            if woken.is_err() {
                return Err(1);
            }
        }
    }

    /// Comme `admit`, pour le rendu d'une page, qui n'est pas asynchrone :
    /// la place tenue par une lecture en cours revient en moins d'une
    /// milliseconde, attendue ici un dixième de seconde au plus.
    pub(crate) fn admit_now(
        self: &Arc<Self>,
        action: bool,
        name: &str,
        limit: &Limit,
        who: Who,
        now: impl Fn() -> i64,
    ) -> Result<Pass, u64> {
        for _ in 0..500 {
            match self.try_enter(action, name, limit, who, now()) {
                Entry::Pass(p) => return Ok(p),
                Entry::Refused(wait) => return Err(wait),
                Entry::Busy => std::thread::sleep(Duration::from_micros(200)),
            }
        }
        Err(1)
    }

    pub(crate) fn try_enter(self: &Arc<Self>, action: bool, name: &str, limit: &Limit, who: Who, now: i64) -> Entry {
        let window = limit.micros;
        let count = u64::from(limit.count.max(1));
        let mut rules = match self.rules.lock() {
            Ok(r) => r,
            Err(p) => p.into_inner(),
        };
        let rule = match rules.get_mut(&(action, name.to_string())) {
            Some(r) => r,
            None => rules.entry((action, name.to_string())).or_default(),
        };
        if rule.spec.as_ref() != Some(limit) {
            *rule = Rule {
                spec: Some(limit.clone()),
                generation: rule.generation + 1,
                ..Rule::default()
            };
        }
        // Sans compte sous `by account`, la règle refuse : rien à compter.
        let Some((key, fallback)) = rule.key_for(limit, who, now) else {
            return Entry::Pass(Pass { held: None });
        };
        if fallback && rule.told.is_none_or(|t| (now - t).abs() >= window) {
            rule.told = Some(now);
            eprintln!(
                "lingot: warning: the limit of {} `{name}` follows {} addresses, as many as it keeps apart: new ones are counted by their prefix (/24 then /16, /48 then /32 in IPv6) until the window has passed. Many addresses are calling at once.",
                if action { "action" } else { "view" },
                rule.keys.len()
            );
        }
        if let std::collections::hash_map::Entry::Vacant(e) = rule.keys.entry(key) {
            e.insert(Count::new(limit));
            rule.added(&key);
        }
        let Some(c) = rule.keys.get_mut(&key) else {
            return Entry::Pass(Pass { held: None });
        };
        c.prune(now, window);
        let live = c.live();
        if live >= count {
            let wait = c.wait(count, now, window).max(1);
            return Entry::Refused((wait as u64).div_ceil(1_000_000).max(1));
        }
        if !limit.failures {
            c.record(now, window);
            return Entry::Pass(Pass { held: None });
        }
        if live + u64::from(c.pending) >= count {
            return Entry::Busy;
        }
        c.pending += 1;
        Entry::Pass(Pass {
            held: Some(Held {
                declared: self.clone(),
                unit: (action, name.to_string()),
                generation: rule.generation,
                key,
                at: now,
                window,
            }),
        })
    }

    /// Oublie les règles que l'application rechargée ne déclare plus.
    pub(crate) fn keep(&self, declared: impl Fn(bool, &str) -> bool) {
        let mut rules = match self.rules.lock() {
            Ok(r) => r,
            Err(p) => p.into_inner(),
        };
        rules.retain(|(action, name), _| declared(*action, name));
    }

    /// Vide tous les comptes : `lingot dev` le fait à chaque rechargement,
    /// pour qu'un essai refusé ne reste pas fermé toute la fenêtre.
    pub(crate) fn clear(&self) {
        let mut rules = match self.rules.lock() {
            Ok(r) => r,
            Err(p) => p.into_inner(),
        };
        for rule in rules.values_mut() {
            *rule = Rule {
                spec: rule.spec.take(),
                generation: rule.generation + 1,
                ..Rule::default()
            };
        }
        drop(rules);
        self.freed.notify_waiters();
    }

    /// (clés, appels comptés) d'une règle.
    #[cfg(test)]
    fn sizes(&self, action: bool, name: &str) -> (usize, usize) {
        let rules = self.rules.lock().unwrap();
        rules.get(&(action, name.to_string())).map_or((0, 0), |r| {
            (r.keys.len(), r.keys.values().map(|c| c.live() as usize).sum())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    const S: i64 = 1_000_000;

    fn limit(count: u32, failures: bool, secs: i64, by_account: bool) -> Limit {
        Limit {
            count,
            failures,
            micros: secs * S,
            by_account,
            interval: format!("{secs} seconds"),
        }
    }

    fn who(ip: &str) -> Who {
        Who {
            user: None,
            peer: ip.parse().unwrap(),
        }
    }

    #[test]
    fn calls_are_counted_per_address_in_a_sliding_window() {
        let d = Arc::new(Declared::default());
        let l = limit(3, false, 600, false);
        for k in 0..3 {
            assert!(d.enter(true, "a", &l, who("203.0.113.9"), k * 100 * S).is_ok());
        }
        // Refusé, avec le délai exact jusqu'à la sortie du premier instant.
        assert_eq!(d.enter(true, "a", &l, who("203.0.113.9"), 250 * S).err(), Some(350));
        assert_eq!(
            d.enter(true, "a", &l, who("::ffff:203.0.113.9"), 599 * S + 1).err(),
            Some(1)
        );
        // Un refus n'est pas compté ; une autre adresse n'est pas touchée.
        assert!(d.enter(true, "a", &l, who("203.0.113.10"), 250 * S).is_ok());
        assert!(d.enter(true, "a", &l, who("203.0.113.9"), 600 * S).is_ok());
        assert_eq!(d.enter(true, "a", &l, who("203.0.113.9"), 600 * S).err(), Some(100));
        // Une autre unité du même nom (vue) a son compte.
        assert!(d.enter(false, "a", &l, who("203.0.113.9"), 600 * S).is_ok());
    }

    #[test]
    fn only_failures_count_when_the_rule_says_so() {
        let d = Arc::new(Declared::default());
        let l = limit(2, true, 60, false);
        // Les réussites rendent leur place : sans fin.
        for k in 0..50 {
            d.enter(true, "a", &l, who("203.0.113.9"), k).unwrap().settle(true);
        }
        assert_eq!(d.sizes(true, "a"), (0, 0));
        // Deux échecs, puis même un appel juste est refusé.
        d.enter(true, "a", &l, who("203.0.113.9"), 100).unwrap().settle(false);
        // Une requête abandonnée (place lâchée sans verdict) compte.
        drop(d.enter(true, "a", &l, who("203.0.113.9"), 200).unwrap());
        assert_eq!(d.enter(true, "a", &l, who("203.0.113.9"), 30 * S).err(), Some(31));
        // Deux appels en cours tiennent les deux places.
        let l2 = limit(2, true, 60, false);
        let a = d.enter(true, "b", &l2, who("203.0.113.9"), 0).unwrap();
        let b = d.enter(true, "b", &l2, who("203.0.113.9"), 0).unwrap();
        assert!(d.enter(true, "b", &l2, who("203.0.113.9"), 0).is_err());
        a.settle(true);
        b.settle(true);
        assert!(d.enter(true, "b", &l2, who("203.0.113.9"), 0).is_ok());
    }

    /// Rapport n° 70, A-m1 (règle changée à dessein) : un /64 a son
    /// compte ; dix échecs d'un /64 ne ferment rien aux autres /64 du /48.
    /// Le /48 ne compte que les /64 au-delà du soixante-quatrième.
    #[test]
    fn ipv6_counts_by_64_and_a_48_keeps_64_of_them_apart() {
        let d = Arc::new(Declared::default());
        let l = limit(2, false, 60, false);
        assert!(d.enter(true, "a", &l, who("2001:db8:1:2::1"), 0).is_ok());
        assert!(d.enter(true, "a", &l, who("2001:db8:1:2:ffff::9"), 0).is_ok());
        assert!(d.enter(true, "a", &l, who("2001:db8:1:2::3"), 0).is_err());
        // Un autre /64 du même /48 : son propre compte.
        assert!(d.enter(true, "a", &l, who("2001:db8:1:3::1"), 0).is_ok());
        assert!(d.enter(true, "a", &l, who("2001:db8:2:3::1"), 0).is_ok());
        // Un abonné qui tourne dans son /48 : 64 /64 à part, puis le /48.
        let d = Arc::new(Declared::default());
        let turning = |i: u32| who(&format!("2001:db8:7:{i:x}::1"));
        let mut passed = 0;
        for i in 0..1_000 {
            for _ in 0..2 {
                passed += u32::from(d.enter(true, "a", &l, turning(i), 0).is_ok());
            }
        }
        assert_eq!(passed, 2 * (SPREAD + 1));
        // Ses voisins déjà suivis gardent leur compte ; un autre /48 aussi.
        assert_eq!(d.enter(true, "a", &l, turning(3), 59 * S).err(), Some(1));
        assert!(d.enter(true, "a", &l, who("2001:db8:8::1"), 0).is_ok());
    }

    #[test]
    fn by_account_counts_the_account_wherever_it_comes_from() {
        let d = Arc::new(Declared::default());
        let l = limit(1, false, 60, true);
        let u = |user, ip: &str| Who {
            user,
            peer: ip.parse().unwrap(),
        };
        assert!(d.enter(true, "a", &l, u(Some(7), "203.0.113.1"), 0).is_ok());
        assert!(d.enter(true, "a", &l, u(Some(7), "203.0.113.2"), 0).is_err());
        assert!(d.enter(true, "a", &l, u(Some(8), "203.0.113.1"), 0).is_ok());
        // Sans compte : la règle refusera, rien n'est compté.
        assert!(d.enter(true, "a", &l, u(None, "203.0.113.1"), 0).is_ok());
        assert_eq!(d.sizes(true, "a").0, 2);
    }

    fn v4(i: u32) -> Who {
        Who {
            user: None,
            peer: IpAddr::V4(Ipv4Addr::from(i)),
        }
    }

    /// Rapport n° 70, A-M1 (règle changée à dessein : avant, les adresses
    /// nouvelles partageaient un seul compte, que dix échecs fermaient à
    /// tous). Table pleine : une adresse nouvelle compte dans son /24.
    #[test]
    fn a_full_table_counts_new_addresses_by_prefix_and_closes_nothing() {
        let d = Arc::new(Declared::default());
        let l = limit(3, true, 600, false);
        // L'attaquant : un échec depuis chacune de 40 000 adresses de 11/8.
        for i in 0..40_000u32 {
            let _ = d
                .enter(true, "a", &l, v4(0x0b00_0000 + i), i64::from(i))
                .map(|p| p.settle(false));
        }
        let (keys, counted) = d.sizes(true, "a");
        // 32 768 adresses à part, puis les 29 /24 des 7 232 suivantes,
        // trois essais chacun.
        assert_eq!(keys, LEVEL_KEYS + 29, "{keys}");
        assert_eq!(counted, LEVEL_KEYS + 29 * 3, "{counted}");
        // Puis trois échecs de plus : avant, toute adresse nouvelle était
        // fermée. Une victime d'un autre réseau garde ses trois essais.
        for k in 0..3 {
            let _ = d
                .enter(true, "a", &l, v4(0x0b00_9c40 + k), 50_000)
                .map(|p| p.settle(false));
        }
        let victim = v4(0xc633_6407);
        for k in 0..3 {
            d.enter(true, "a", &l, victim, 60_000 + k).unwrap().settle(false);
        }
        // Elle est comptée (dans son /24) : pas d'ouverture non plus.
        assert_eq!(d.enter(true, "a", &l, victim, 70_000).err(), Some(600));
        assert!(d.enter(true, "a", &l, v4(0xc633_6408), 70_000).is_err(), "same /24");
        assert!(d.enter(true, "a", &l, v4(0xc633_6507), 70_000).is_ok(), "another /24");
        // Une adresse déjà suivie garde son propre compte.
        assert!(d.enter(true, "a", &l, v4(0x0b00_0001), 100_000).is_ok());
        // Les adresses de l'attaquant au-delà de la table partagent leur
        // /24 : trois essais pour 256 adresses.
        assert!(d.enter(true, "a", &l, v4(0x0b00_9c40 + 9), 100_000).is_err());
        // La fenêtre passée, la table se vide au premier besoin de place.
        for i in 0..40_000u32 {
            let _ = d
                .enter(true, "a", &l, v4(0x0c00_0000 + i), 700 * S)
                .map(|p| p.settle(false));
        }
        assert!(d.sizes(true, "a").0 <= LEVEL_KEYS + 40);
    }

    /// Les /24 pleins aussi : le /16, qui a toujours sa place.
    #[test]
    fn past_the_24s_an_address_counts_in_its_16() {
        let d = Arc::new(Declared::default());
        let l = limit(2, false, 600, false);
        // 32 768 adresses, puis 32 768 /24 : deux niveaux pleins.
        for i in 0..LEVEL_KEYS as u32 {
            assert!(d.enter(true, "a", &l, v4(0x0b00_0000 + i), 0).is_ok());
        }
        for i in 0..LEVEL_KEYS as u32 {
            assert!(d.enter(true, "a", &l, v4(0x1400_0000 + (i << 8)), 0).is_ok());
        }
        let a = v4(0xc633_6407);
        assert!(d.enter(true, "a", &l, a, 1).is_ok());
        assert!(d.enter(true, "a", &l, v4(0xc633_0101), 1).is_ok(), "same /16");
        assert!(d.enter(true, "a", &l, a, 1).is_err());
        assert!(d.enter(true, "a", &l, v4(0xc634_0101), 1).is_ok(), "another /16");
        assert_eq!(d.sizes(true, "a").0, 2 * LEVEL_KEYS + 2);
    }

    /// Rapport n° 70, A-M2 : au-delà de seize appels par fenêtre, le compte
    /// se tient par périodes. Jamais plus de `n` appels dans une fenêtre,
    /// et le délai annoncé est tenu : à son terme, une place est libre.
    #[test]
    fn a_wide_limit_counts_by_periods_and_never_passes_more_than_n() {
        let d = Arc::new(Declared::default());
        let l = limit(100, false, 3_100, false);
        let w = who("203.0.113.9");
        // 2,5 appels par seconde pendant trois fenêtres.
        let mut passed: Vec<i64> = Vec::new();
        let mut t = 0;
        while t < 3 * 3_100 * S {
            match d.enter(true, "a", &l, w, t) {
                Ok(_) => passed.push(t),
                Err(wait) => {
                    // Le délai est réel : juste avant, refusé ; à son terme, admis.
                    let then = t + wait as i64 * S;
                    assert!(d.enter(true, "a", &l, w, then - S).is_err(), "{t} {wait}");
                    assert!(wait <= 3_100 + 100, "{wait}");
                    t = then;
                    continue;
                }
            }
            t += 400_000;
        }
        for (i, &at) in passed.iter().enumerate() {
            let within = passed[i..].iter().take_while(|&&x| x - at < 3_100 * S).count();
            assert!(within <= 100, "{within} calls in the window from {at}");
        }
        // Le débit tenu reste proche de la limite : trois fenêtres, 300
        // appels au plus, et pas moins de neuf dixièmes.
        assert!((270..=300).contains(&passed.len()), "{}", passed.len());
        // Une clé pèse autant pour 100 000 appels par jour : douze adresses
        // à quota ne changent rien pour la treizième (avant : 1 048 576
        // instants par règle, puis un compte partagé).
        let l = limit(100_000, false, 86_400, false);
        for a in 0..12u32 {
            for k in 0..100_000i64 {
                assert!(d.enter(false, "big", &l, v4(0x0b00_0000 + a), k).is_ok());
            }
            assert!(d.enter(false, "big", &l, v4(0x0b00_0000 + a), 100_000).is_err());
        }
        assert_eq!(d.sizes(false, "big"), (12, 1_200_000));
        for k in 0..100_000i64 {
            assert!(d.enter(false, "big", &l, v4(0x0b00_0063), k).is_ok());
        }
    }

    /// Rapport n° 70, A-M3 : des appels justes simultanés passent tous (la
    /// place d'un appel en cours s'attend, elle ne se refuse pas), et des
    /// appels faux simultanés ne dépassent pas la limite.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn simultaneous_calls_wait_for_a_held_place_instead_of_being_refused() {
        async fn burst(d: &Arc<Declared>, unit: &'static str, l: &Limit, n: usize, ok: bool) -> (usize, usize) {
            let mut tasks = Vec::new();
            for _ in 0..n {
                let (d, l) = (d.clone(), l.clone());
                tasks.push(tokio::spawn(async move {
                    match d.admit(true, unit, &l, who("203.0.113.9"), || 5 * S).await {
                        Ok(pass) => {
                            // L'action s'exécute : une milliseconde.
                            tokio::time::sleep(Duration::from_millis(1)).await;
                            pass.settle(ok);
                            Ok(())
                        }
                        Err(wait) => Err(wait),
                    }
                }));
            }
            let (mut ran, mut refused) = (0, 0);
            for t in tasks {
                match t.await.unwrap() {
                    Ok(()) => ran += 1,
                    Err(_) => refused += 1,
                }
            }
            (ran, refused)
        }
        let d = Arc::new(Declared::default());
        let l = limit(10, true, 600, false);
        // 300 codes justes d'une même adresse : aucun refus.
        assert_eq!(burst(&d, "good", &l, 300, true).await, (300, 0));
        assert_eq!(d.sizes(true, "good"), (0, 0));
        // 100 codes faux : dix s'exécutent, pas un de plus.
        assert_eq!(burst(&d, "bad", &l, 100, false).await, (10, 90));
        // Après neuf échecs, 50 codes justes simultanés passent encore.
        for k in 0..9 {
            d.enter(true, "nine", &l, who("203.0.113.9"), k).unwrap().settle(false);
        }
        assert_eq!(burst(&d, "nine", &l, 50, true).await, (50, 0));
        // La limite atteinte : le délai est celui de la fenêtre, exact.
        d.enter(true, "nine", &l, who("203.0.113.9"), 9).unwrap().settle(false);
        assert_eq!(
            d.admit(true, "nine", &l, who("203.0.113.9"), || 100 * S).await.err(),
            Some(500)
        );
        // Une place tenue par un appel qui ne finit pas : une seconde
        // d'attente, puis un refus d'une seconde, pas de la fenêtre.
        let l1 = limit(1, true, 600, false);
        let held = d.enter(true, "slow", &l1, who("203.0.113.9"), 0).unwrap();
        let started = std::time::Instant::now();
        assert_eq!(
            d.admit(true, "slow", &l1, who("203.0.113.9"), || 1).await.err(),
            Some(1)
        );
        assert!(started.elapsed() >= Duration::from_millis(900));
        // Abandonné : c'est un échec, inscrit à l'instant de son entrée.
        drop(held);
        assert_eq!(d.enter(true, "slow", &l1, who("203.0.113.9"), 100 * S).err(), Some(500));
    }

    #[test]
    fn a_rewritten_rule_starts_again_and_a_removed_rule_is_forgotten() {
        let d = Arc::new(Declared::default());
        let l = limit(1, false, 60, false);
        assert!(d.enter(true, "a", &l, who("203.0.113.9"), 0).is_ok());
        assert!(d.enter(true, "a", &l, who("203.0.113.9"), 1).is_err());
        let wider = limit(2, false, 60, false);
        assert!(d.enter(true, "a", &wider, who("203.0.113.9"), 2).is_ok());
        d.keep(|_, _| false);
        assert_eq!(d.sizes(true, "a"), (0, 0));
    }

    /// Mémoire d'une règle dont chaque niveau est plein, pour le journal de
    /// bord : `cargo test -p lingot-web --release declared::tests::memory
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn memory() {
        fn rss() -> u64 {
            let s = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
            s.split(' ').nth(1).and_then(|p| p.parse::<u64>().ok()).unwrap_or(0) * 4096
        }
        for (name, count) in [("exact", 16u32), ("periods", 100_000)] {
            let d = Arc::new(Declared::default());
            let l = limit(count, false, 86_400, false);
            let before = rss();
            let started = std::time::Instant::now();
            let mut calls = 0u64;
            // Chaque adresse au plein de son compte exact, 16 appels.
            for i in 0..(3 * LEVEL_KEYS as u32) {
                for k in 0..16 {
                    let _ = d.enter(true, "a", &l, v4(0x0b00_0000 + (i << 6)), k);
                    let _ = d.enter(
                        true,
                        "a",
                        &l,
                        who(&format!("2001:{:x}:{:x}::1", i >> 16, i & 0xffff)),
                        k,
                    );
                    calls += 2;
                }
            }
            println!(
                "{name}: {} keys, {} MiB, {:?} per call",
                d.sizes(true, "a").0,
                (rss().saturating_sub(before)) >> 20,
                started.elapsed() / calls as u32
            );
        }
    }

    /// Coût d'un appel compté, pour le journal de bord : `cargo test -p
    /// lingot-web --release declared::tests::cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn cost() {
        let d = Arc::new(Declared::default());
        let l = limit(1000, true, 60, false);
        let n = 2_000_000u32;
        let started = std::time::Instant::now();
        for i in 0..n {
            let w = Who {
                user: None,
                peer: IpAddr::V4(std::net::Ipv4Addr::from(0x0b00_0000 + (i % 50_000))),
            };
            d.enter(true, "a", &l, w, i64::from(i)).unwrap().settle(i % 2 == 0);
        }
        println!("{:?} per counted call", started.elapsed() / n);
    }
}

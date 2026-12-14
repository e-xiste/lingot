//! Débit déclaré dans la règle d'une vue ou d'une action (banc n° 4,
//! 14 décembre 2026) : `policy open: public limit 10 failures per interval
//! '10 minutes';`.
//!
//! Le compte est une fenêtre glissante exacte : un instant par appel compté,
//! par clé. La clé est l'adresse du client telle que les autres limites la
//! comptent (adresse IPv4, /64 en IPv6, et le /48 en plus : un abonné IPv6
//! ne vaut pas plus qu'une adresse IPv4), ou le compte avec `by account`.
//!
//! Avec `failures`, un appel prend sa place avant de s'exécuter, dans la
//! même prise du verrou que le contrôle, et la rend s'il réussit : des
//! appels simultanés ne passent pas tous le contrôle avant le premier échec
//! inscrit, et une requête abandonnée en route garde sa place.
//!
//! Mémoire bornée par règle : au plus `MAX_KEYS` clés et `MAX_INSTANTS`
//! instants. Au-delà, après le retrait des clés sorties de la fenêtre, une
//! clé nouvelle n'est pas créée : elle compte dans une clé commune (`Rest`),
//! sous la même limite. Un attaquant aux adresses nombreuses ne fait donc
//! pas grossir le serveur ; il ramène les adresses nouvelles à un compteur
//! partagé, sans toucher aux adresses déjà suivies.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use lingot_check::ir::Limit;

use crate::limiter::{client_block, client_group};

/// Clés suivies par règle, au plus.
pub(crate) const MAX_KEYS: usize = 65_536;

/// Instants gardés par règle, au plus (8 octets chacun).
pub(crate) const MAX_INSTANTS: usize = 1 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Key {
    /// Adresse IPv4, ou /64.
    Address(IpAddr),
    /// /48 d'une adresse IPv6.
    Group(IpAddr),
    Account(u64),
    /// Les clés que la table pleine n'a pas pu créer.
    Rest,
}

/// Qui appelle, pour le compte.
#[derive(Clone, Copy)]
pub(crate) struct Who {
    pub user: Option<u64>,
    pub peer: IpAddr,
}

#[derive(Default)]
struct Rule {
    /// La déclaration comptée : une règle récrite repart de zéro.
    spec: Option<Limit>,
    keys: HashMap<Key, VecDeque<i64>>,
    instants: usize,
    /// Dernier retrait des clés sorties de la fenêtre.
    swept: i64,
}

impl Rule {
    /// Retire de `key` les instants sortis de la fenêtre (ou postérieurs à
    /// `now` : l'horloge de l'opérateur a reculé).
    fn prune(&mut self, key: &Key, now: i64, window: i64) {
        if let Some(times) = self.keys.get_mut(key) {
            let before = times.len();
            while times.front().is_some_and(|&t| now - t >= window || t > now) {
                times.pop_front();
            }
            self.instants -= before - times.len();
        }
    }

    fn full(&self) -> bool {
        self.keys.len() >= MAX_KEYS || self.instants >= MAX_INSTANTS
    }

    /// Retire les clés sans instant dans la fenêtre. Coût proportionnel à
    /// la table : au plus une fois par seizième de fenêtre.
    fn sweep(&mut self, now: i64, window: i64) {
        if (now - self.swept).abs() < (window / 16).max(1_000_000) {
            return;
        }
        self.swept = now;
        let mut left = 0;
        self.keys.retain(|_, times| {
            while times.front().is_some_and(|&t| now - t >= window || t > now) {
                times.pop_front();
            }
            left += times.len();
            !times.is_empty()
        });
        self.instants = left;
        if self.keys.capacity() > 4 * self.keys.len().max(64) {
            self.keys.shrink_to_fit();
        }
    }
}

/// Les compteurs de toutes les règles à débit de l'application.
#[derive(Default)]
pub(crate) struct Declared {
    rules: Mutex<HashMap<(bool, String), Rule>>,
}

/// Une place prise dans la fenêtre d'une règle `failures` : rendue par
/// `settle(true)`, gardée sinon (échec, requête abandonnée).
pub(crate) struct Pass {
    held: Option<Held>,
}

struct Held {
    declared: Arc<Declared>,
    unit: (bool, String),
    keys: [Option<Key>; 2],
    at: i64,
}

impl Pass {
    /// L'appel est fini : `ok` rend la place d'une règle `failures`.
    pub(crate) fn settle(self, ok: bool) {
        let Some(h) = self.held else { return };
        if !ok {
            return;
        }
        let mut rules = match h.declared.rules.lock() {
            Ok(r) => r,
            Err(p) => p.into_inner(),
        };
        let Some(rule) = rules.get_mut(&h.unit) else { return };
        for key in h.keys.iter().flatten() {
            if let Some(times) = rule.keys.get_mut(key)
                && let Some(i) = times.iter().rposition(|&t| t == h.at)
            {
                times.remove(i);
                rule.instants -= 1;
                if times.is_empty() {
                    rule.keys.remove(key);
                }
            }
        }
    }
}

impl Declared {
    /// Compte un appel de `who` à l'unité (`action`, nom) sous `limit`, à
    /// l'instant `now`. `Err(secondes)` : la limite est atteinte, rien n'est
    /// compté, et la prochaine place se libère dans ce délai.
    pub(crate) fn enter(
        self: &Arc<Self>,
        action: bool,
        name: &str,
        limit: &Limit,
        who: Who,
        now: i64,
    ) -> Result<Pass, u64> {
        let keys: [Option<Key>; 2] = if limit.by_account {
            match who.user {
                Some(u) => [Some(Key::Account(u)), None],
                // Sans compte, la règle refuse : rien à compter.
                None => return Ok(Pass { held: None }),
            }
        } else {
            [
                Some(Key::Address(client_block(who.peer))),
                client_group(who.peer).map(Key::Group),
            ]
        };
        let window = limit.micros;
        let count = limit.count.max(1) as usize;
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
                ..Rule::default()
            };
        }
        // Une clé nouvelle dans une table pleine compte dans la clé commune.
        let mut keys = keys;
        for key in keys.iter_mut().flatten() {
            rule.prune(key, now, window);
            if !rule.keys.contains_key(key) && rule.full() {
                rule.sweep(now, window);
                if rule.full() {
                    *key = Key::Rest;
                    rule.prune(key, now, window);
                }
            }
        }
        if keys[0] == keys[1] {
            keys[1] = None;
        }
        // Le délai : la clé la plus chargée libère sa plus vieille place.
        let mut wait = 0i64;
        for key in keys.iter().flatten() {
            if let Some(times) = rule.keys.get(key)
                && times.len() >= count
            {
                let frees = times[times.len() - count] + window - now;
                wait = wait.max(frees.max(1));
            }
        }
        if wait > 0 {
            return Err((wait as u64).div_ceil(1_000_000).max(1));
        }
        for key in keys.iter().flatten() {
            rule.keys.entry(*key).or_default().push_back(now);
            rule.instants += 1;
        }
        Ok(Pass {
            held: limit.failures.then(|| Held {
                declared: self.clone(),
                unit: (action, name.to_string()),
                keys,
                at: now,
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

    #[cfg(test)]
    fn sizes(&self, action: bool, name: &str) -> (usize, usize) {
        let rules = self.rules.lock().unwrap();
        rules
            .get(&(action, name.to_string()))
            .map_or((0, 0), |r| (r.keys.len(), r.instants))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn ipv6_counts_by_64_and_by_48() {
        let d = Arc::new(Declared::default());
        let l = limit(2, false, 60, false);
        assert!(d.enter(true, "a", &l, who("2001:db8:1:2::1"), 0).is_ok());
        assert!(d.enter(true, "a", &l, who("2001:db8:1:2:ffff::9"), 0).is_ok());
        assert!(d.enter(true, "a", &l, who("2001:db8:1:2::3"), 0).is_err());
        // Un autre /64 du même /48 : le /48 est plein lui aussi.
        assert!(d.enter(true, "a", &l, who("2001:db8:1:3::1"), 0).is_err());
        assert!(d.enter(true, "a", &l, who("2001:db8:2:3::1"), 0).is_ok());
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

    #[test]
    fn the_table_is_bounded_and_new_addresses_then_share_one_count() {
        let d = Arc::new(Declared::default());
        let l = limit(3, false, 600, false);
        let ip = |i: u32| Who {
            user: None,
            peer: IpAddr::V4(std::net::Ipv4Addr::from(0x0b00_0000 + i)),
        };
        for i in 0..(MAX_KEYS as u32 + 5_000) {
            let _ = d.enter(true, "a", &l, ip(i), i64::from(i));
        }
        let (keys, instants) = d.sizes(true, "a");
        assert!(keys <= MAX_KEYS + 1, "{keys}");
        assert!(instants <= MAX_KEYS + 3, "{instants}");
        // Les adresses nouvelles partagent la clé commune, pleine à trois.
        assert!(d.enter(true, "a", &l, ip(9_000_000), 100_000).is_err());
        // Une adresse déjà suivie garde son propre compte.
        assert!(d.enter(true, "a", &l, ip(1), 100_000).is_ok());
        // La fenêtre passée, la table se vide au premier appel.
        assert!(d.enter(true, "a", &l, ip(9_000_001), 700 * S).is_ok());
        assert!(d.sizes(true, "a").0 <= 2);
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

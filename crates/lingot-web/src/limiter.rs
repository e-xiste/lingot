//! Limite de connexion en fenêtre glissante et file des hachages de mot de
//! passe (rapport n° 28 du testeur).
//!
//! Une tentative de connexion réserve sa place dans la fenêtre avant le
//! hachage, dans la même prise du verrou que le contrôle : des requêtes
//! simultanées ne peuvent plus toutes passer le contrôle avant que le premier
//! échec soit inscrit. Une réussite rend sa place ; un échec, ou une requête
//! abandonnée en cours de route, la garde.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv6Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Fenêtre de la limite de connexion : une minute, en microsecondes.
pub(crate) const LOGIN_WINDOW: i64 = 60_000_000;

/// Longueur maximale d'une adresse de compte, en octets, une fois normalisée
/// (espaces retirés, minuscules). Même borne que `auth::valid_email` (RFC
/// 5321) : une adresse plus longue ne désigne aucun compte inscrit.
pub(crate) const MAX_LOGIN_EMAIL: usize = 254;

/// Taille de la table à partir de laquelle un nettoyage peut avoir lieu.
const SWEEP_FLOOR: usize = 10_000;

/// Hachages en attente ou en cours admis par place de hachage (un par cœur).
/// Un hachage dure environ 24 ms : huit tours font environ 0,2 s d'attente
/// pour le dernier admis, ce qu'un visiteur ne remarque pas. Au-delà, le
/// serveur est saturé de toute façon, et attendre plus longtemps ne ferait
/// que prolonger la saturation.
pub(crate) const HASH_QUEUE_PER_SLOT: usize = 8;

/// Plancher de la file des hachages : sur une petite machine (deux cœurs),
/// 64 hachages font 32 tours, moins d'une seconde d'attente.
pub(crate) const HASH_QUEUE_FLOOR: usize = 64;

/// Nombre maximal de hachages en attente ou en cours pour `slots` places.
pub(crate) fn hash_queue_bound(slots: usize) -> usize {
    (slots * HASH_QUEUE_PER_SLOT).max(HASH_QUEUE_FLOOR)
}

/// Clé du limiteur : l'empreinte SHA-256 de l'adresse normalisée (taille
/// fixe, quelle que soit la longueur de l'adresse) et le client.
pub(crate) type LimitKey = ([u8; 32], IpAddr);

pub(crate) fn limit_key(email: &str, client: IpAddr) -> LimitKey {
    (lingot_exec::auth::sha256(email.as_bytes()), client_block(client))
}

/// Le client tel que le limiteur le compte. Une adresse IPv4 écrite en IPv6
/// (`::ffff:a.b.c.d`) est l'adresse IPv4. En IPv6, c'est le préfixe /64 :
/// un abonné en reçoit au moins un entier, et chacune de ses 2^64 adresses
/// ne doit pas valoir un client neuf.
pub(crate) fn client_block(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(u128::from(v6) & !(u64::MAX as u128))),
        v4 => v4,
    }
}

/// Tient les instants des derniers échecs d'une adresse (au plus `limit`) et
/// dit si la limite est atteinte : `limit` échecs dans la dernière minute.
pub(crate) fn over_limit(fails: &mut VecDeque<i64>, now: i64, limit: usize, failed: bool) -> bool {
    while fails.front().is_some_and(|&first| now - first >= LOGIN_WINDOW) {
        fails.pop_front();
    }
    if failed {
        fails.push_back(now);
        while fails.len() > limit {
            fails.pop_front();
        }
    }
    fails.len() >= limit
}

/// Échecs et tentatives en cours par couple (adresse, client).
#[derive(Default)]
pub(crate) struct LoginLimiter {
    fails: HashMap<LimitKey, VecDeque<i64>>,
    /// Taille de la table qui déclenche le prochain nettoyage.
    next_sweep: usize,
}

impl LoginLimiter {
    /// Réserve une place dans la fenêtre pour une tentative à l'instant
    /// `now`. Faux si la limite est atteinte : les échecs de la dernière
    /// minute et les tentatives en cours sont déjà `limit`. La place compte
    /// comme un échec tant que `release` ne l'a pas rendue.
    pub(crate) fn reserve(&mut self, key: LimitKey, now: i64, limit: usize) -> bool {
        let limit = limit.max(1);
        self.sweep(now);
        let fails = self.fails.entry(key).or_default();
        if over_limit(fails, now, limit, false) {
            return false;
        }
        fails.push_back(now);
        // Une clé qui a tenu beaucoup d'instants puis en a perdu ne garde
        // pas sa grande réserve.
        if fails.capacity() > 64 && fails.len() * 4 < fails.capacity() {
            fails.shrink_to(fails.len() * 2);
        }
        true
    }

    /// Rend la place réservée à l'instant `at` : la tentative a réussi. Si
    /// elle est déjà sortie de la fenêtre, il n'y a rien à rendre.
    pub(crate) fn release(&mut self, key: &LimitKey, at: i64) {
        if let Some(fails) = self.fails.get_mut(key)
            && let Some(i) = fails.iter().rposition(|&t| t == at)
        {
            fails.remove(i);
        }
    }

    /// Retire les clés sans échec ni tentative dans la fenêtre, une fois la
    /// table plus grande que `SWEEP_FLOOR` et que deux fois sa taille après
    /// le nettoyage précédent : le coût reste amorti, même quand presque
    /// toutes les clés sont vivantes, et la table ne dépasse jamais deux
    /// fois le nombre de clés vivantes (ou le plancher).
    fn sweep(&mut self, now: i64) {
        if self.fails.len() < self.next_sweep.max(SWEEP_FLOOR) {
            return;
        }
        self.fails
            .retain(|_, v| v.back().is_some_and(|&last| now - last < LOGIN_WINDOW));
        self.fails.shrink_to_fit();
        self.next_sweep = (2 * self.fails.len()).max(SWEEP_FLOOR);
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.fails.len()
    }
}

/// Compte des hachages admis (en attente d'une place ou en cours), borné.
pub(crate) struct HashQueue {
    admitted: Arc<AtomicUsize>,
    max: usize,
}

/// Place dans la file des hachages, rendue quand elle est lâchée : à la fin
/// du hachage, ou quand la requête est abandonnée avant qu'il commence.
pub(crate) struct HashTicket(Arc<AtomicUsize>);

impl Drop for HashTicket {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl HashQueue {
    pub(crate) fn new(max: usize) -> HashQueue {
        HashQueue {
            admitted: Arc::new(AtomicUsize::new(0)),
            max,
        }
    }

    /// Une place, ou rien si la file est pleine.
    pub(crate) fn ticket(&self) -> Option<HashTicket> {
        self.admitted
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| (n < self.max).then_some(n + 1))
            .ok()
            .map(|_| HashTicket(self.admitted.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1_000_000;

    fn key(email: &str, ip: &str) -> LimitKey {
        limit_key(email, ip.parse().unwrap())
    }

    #[test]
    fn a_reservation_counts_until_released() {
        let mut l = LoginLimiter::default();
        let k = key("ana@example.org", "203.0.113.9");
        // Dix tentatives en cours, aucune finie : la onzième est refusée.
        for _ in 0..10 {
            assert!(l.reserve(k, 5 * S, 10));
        }
        assert!(!l.reserve(k, 5 * S, 10));
        // Une réussite rend sa place, et une seule.
        l.release(&k, 5 * S);
        assert!(l.reserve(k, 6 * S, 10));
        assert!(!l.reserve(k, 6 * S, 10));
        // Les échecs sortent de la fenêtre un par un.
        assert!(!l.reserve(k, 5 * S + LOGIN_WINDOW - 1, 10));
        assert!(l.reserve(k, 5 * S + LOGIN_WINDOW, 10));
    }

    #[test]
    fn a_success_frees_nothing_else() {
        let mut l = LoginLimiter::default();
        let k = key("ana@example.org", "203.0.113.9");
        for i in 0..9 {
            assert!(l.reserve(k, i, 10));
        }
        assert!(l.reserve(k, 100, 10));
        l.release(&k, 100);
        // Les neuf échecs restent : une seule place libre.
        assert!(l.reserve(k, 200, 10));
        assert!(!l.reserve(k, 300, 10));
        // Rendre une place déjà sortie de la fenêtre ne rend rien.
        l.release(&k, 12_345);
        assert!(!l.reserve(k, 400, 10));
    }

    #[test]
    fn a_long_address_costs_one_digest() {
        let long = "a".repeat(60_000) + "@example.org";
        let k = key(&long, "203.0.113.9");
        // La clé est de taille fixe, sans allocation : 32 octets d'empreinte
        // et l'adresse du client.
        assert!(std::mem::size_of::<LimitKey>() <= 64);
        assert_eq!(k.0, lingot_exec::auth::sha256(long.as_bytes()));
        let mut l = LoginLimiter::default();
        assert!(l.reserve(k, 0, 10));
        assert_eq!(l.len(), 1);
    }

    #[test]
    fn ipv6_clients_are_counted_by_64_block() {
        let a = key("ana@example.org", "2001:db8:1:2::1");
        let b = key("ana@example.org", "2001:db8:1:2:ffff:ffff:ffff:fffe");
        let c = key("ana@example.org", "2001:db8:1:3::1");
        assert_eq!(a, b);
        assert_ne!(a, c);
        // Une adresse IPv4 écrite en IPv6 est la même cliente.
        assert_eq!(key("x@y.z", "::ffff:203.0.113.7"), key("x@y.z", "203.0.113.7"));
        assert_ne!(key("x@y.z", "203.0.113.7"), key("x@y.z", "203.0.113.8"));
    }

    #[test]
    fn the_table_is_swept_and_stays_bounded() {
        let mut l = LoginLimiter::default();
        // Des clés réussies (place rendue) puis oubliées.
        for i in 0..30_000u32 {
            let k = key(&format!("u{i}@example.org"), "203.0.113.9");
            assert!(l.reserve(k, i64::from(i), 10));
            l.release(&k, i64::from(i));
        }
        assert!(l.len() <= SWEEP_FLOOR, "{}", l.len());
        // Des échecs vivants : la table suit leur nombre, à deux fois près.
        let mut l = LoginLimiter::default();
        for i in 0..30_000u32 {
            let k = key(&format!("u{i}@example.org"), "203.0.113.9");
            assert!(l.reserve(k, i64::from(i), 10));
        }
        assert_eq!(l.len(), 30_000);
        // Une minute plus tard, ils sont tous sortis : le nettoyage suivant
        // les retire.
        for i in 0..40_000u32 {
            let k = key(&format!("v{i}@example.org"), "203.0.113.9");
            assert!(l.reserve(k, LOGIN_WINDOW + 30_000 + i64::from(i), 10));
        }
        assert!(l.len() <= 2 * 40_000, "{}", l.len());
        assert!(!l.fails.contains_key(&key("u0@example.org", "203.0.113.9")));
    }

    #[test]
    fn the_hash_queue_is_bounded() {
        let q = HashQueue::new(3);
        let held: Vec<HashTicket> = (0..3).map(|_| q.ticket().unwrap()).collect();
        assert!(q.ticket().is_none());
        drop(held);
        assert!(q.ticket().is_some());
        assert_eq!(hash_queue_bound(1), HASH_QUEUE_FLOOR);
        assert_eq!(hash_queue_bound(32), 32 * HASH_QUEUE_PER_SLOT);
    }
}

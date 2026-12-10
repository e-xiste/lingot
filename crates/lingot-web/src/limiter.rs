//! Limite de connexion en fenêtre glissante, limite d'inscription par client
//! et file des hachages de mot de passe (rapport n° 28 du testeur et son
//! contre-essai).
//!
//! Une tentative de connexion réserve sa place dans la fenêtre avant le
//! hachage, dans la même prise du verrou que le contrôle : des requêtes
//! simultanées ne peuvent plus toutes passer le contrôle avant que le premier
//! échec soit inscrit. Une réussite rend sa place ; un échec, ou une requête
//! abandonnée en cours de route, la garde.
//!
//! La file des hachages est partagée par client : un client tient au plus
//! `HASH_PLACES_PER_CLIENT` places, et une requête qui trouve la file pleine
//! attend une place au plus `HASH_QUEUE_WAIT`, dans l'ordre d'arrivée.
//!
//! En IPv6, le client est le /64, mais un abonné en reçoit souvent un /48
//! (65 536 /64) : les places de file et les inscriptions sont aussi bornées
//! par /48 (second contre-essai du rapport n° 28).

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Fenêtre de la limite de connexion et de la limite d'inscription : une
/// minute, en microsecondes.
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

/// Places de la file des hachages (en attente d'une place globale, admises
/// ou en cours de hachage) qu'un même client tient à la fois. Au-delà, sa
/// requête suivante reçoit `rate_limited` tout de suite.
///
/// Dix : la limite de connexion par défaut. Une rafale d'un client sur un
/// seul couple (adresse, client) prend donc toute sa limite, comme avant le
/// partage, et un réseau derrière une seule adresse (NAT de bureau, de
/// campus) garde dix connexions simultanées, soit des centaines par seconde
/// à 24 ms le hachage. Avec la borne de 64, il faut au moins sept clients
/// distincts pour remplir la file ; il en faut bien plus pour faire attendre
/// un visiteur plus de `HASH_QUEUE_WAIT` (voir ce dernier).
pub(crate) const HASH_PLACES_PER_CLIENT: usize = 10;

/// Places de la file des hachages qu'un même /48 IPv6 tient à la fois, tous
/// ses /64 ensemble. Au-delà, la requête suivante de l'un d'eux reçoit
/// `rate_limited` tout de suite.
///
/// Vingt, deux fois les places d'un client : un /64 garde toutes ses places
/// même quand un second /64 du même /48 est occupé (un foyer, une petite
/// entreprise), et un /48 entier ne pèse que deux clients IPv4. Il faut donc
/// au moins quatre /48 distincts pour remplir la file de 64 places, et, pour
/// faire attendre un visiteur plus de `HASH_QUEUE_WAIT`, la moitié autant de
/// /48 que de clients IPv4 (une vingtaine au lieu d'une quarantaine sur huit
/// cœurs) : là où il suffisait d'un abonné. Plus large, un /48 pèserait plus
/// lourd ; plus étroit, deux /64 voisins se gêneraient. Un fournisseur qui
/// découpe un /48 en /56 pour plusieurs abonnés leur fait partager ces
/// vingt places : c'est le choix strict.
pub(crate) const HASH_PLACES_PER_GROUP: usize = 2 * HASH_PLACES_PER_CLIENT;

/// Attente au plus d'une place quand la file est pleine, puis `rate_limited`.
///
/// Une seconde : la file se vide de `cœurs / 24 ms` hachages par seconde,
/// soit environ 330 sur huit cœurs et 80 sur deux. Une requête qui attend
/// passe donc tant que moins d'environ 40 hachages par cœur sont devant elle,
/// c'est-à-dire, avec dix places par client, tant que l'encombrement vient
/// de moins de quatre clients par cœur (34 sur huit cœurs, 9 sur deux). Une
/// seconde de plus sur une connexion reste acceptable ; au-delà, le serveur
/// est saturé et attendre davantage ne ferait qu'allonger la file. L'attente
/// ne tient ni verrou ni place de hachage : c'est une entrée dans la file
/// d'attente du sémaphore, servie dans l'ordre d'arrivée.
pub(crate) const HASH_QUEUE_WAIT: Duration = Duration::from_secs(1);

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

/// Le groupe d'un client IPv6 : son préfixe /48. Aucun en IPv4 (ni pour une
/// adresse IPv4 écrite en IPv6) : le client IPv4 reste l'adresse seule.
pub(crate) fn client_group(ip: IpAddr) -> Option<IpAddr> {
    match ip.to_canonical() {
        IpAddr::V6(v6) => Some(IpAddr::V6(Ipv6Addr::from(u128::from(v6) & !(u128::MAX >> 48)))),
        IpAddr::V4(_) => None,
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

/// Échecs et tentatives en cours par couple (adresse, client), et
/// inscriptions tentées par client et par /48.
#[derive(Default)]
pub(crate) struct LoginLimiter {
    fails: HashMap<LimitKey, VecDeque<i64>>,
    /// Taille de la table qui déclenche le prochain nettoyage.
    next_sweep: usize,
    /// Instants des inscriptions tentées dans la fenêtre, par client.
    signups: HashMap<IpAddr, VecDeque<i64>>,
    next_signup_sweep: usize,
    /// Instants des inscriptions tentées dans la fenêtre, par /48 IPv6.
    signup_groups: HashMap<IpAddr, VecDeque<i64>>,
    next_signup_group_sweep: usize,
}

impl LoginLimiter {
    /// Réserve une place dans la fenêtre pour une tentative à l'instant
    /// `now`. Faux si la limite est atteinte : les échecs de la dernière
    /// minute et les tentatives en cours sont déjà `limit`. La place compte
    /// comme un échec tant que `release` ne l'a pas rendue.
    pub(crate) fn reserve(&mut self, key: LimitKey, now: i64, limit: usize) -> bool {
        sweep(&mut self.fails, &mut self.next_sweep, now);
        take(&mut self.fails, key, now, limit)
    }

    /// Compte une inscription tentée par `client` (IPv4, ou /64) à l'instant
    /// `now`. Faux si le client en a déjà tenté `limit` dans la dernière
    /// minute, ou, en IPv6, si son /48 en a déjà tenté `limit` : la
    /// tentative n'est alors comptée nulle part. Même limite par /48 que par
    /// client : un abonné IPv6 n'obtient pas plus qu'une adresse IPv4. Une
    /// inscription comptée ne se rend jamais, qu'elle réussisse ou non.
    pub(crate) fn signup(&mut self, client: IpAddr, now: i64, limit: usize) -> bool {
        sweep(&mut self.signups, &mut self.next_signup_sweep, now);
        sweep(&mut self.signup_groups, &mut self.next_signup_group_sweep, now);
        let block = client_block(client);
        let group = client_group(client);
        if !has_room(&mut self.signups, &block, now, limit)
            || group.is_some_and(|g| !has_room(&mut self.signup_groups, &g, now, limit))
        {
            return false;
        }
        take(&mut self.signups, block, now, limit);
        if let Some(g) = group {
            take(&mut self.signup_groups, g, now, limit);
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

    #[cfg(test)]
    fn len(&self) -> usize {
        self.fails.len()
    }
}

/// Recherches d'une référence (`GET /_lingot/ui/reference/<vue>`) par
/// minute glissante et par compte connecté (rapport n° 58, m9). Le module
/// en pose une 200 ms après la dernière frappe : une saisie soutenue en fait
/// quelques-unes par seconde, loin de cette borne (dix par seconde en
/// moyenne sur la minute).
pub(crate) const REFERENCE_PER_USER: usize = 600;

/// Même borne par client (adresse IPv4, /64 en IPv6) et par /48 : plusieurs
/// personnes derrière une même adresse en ont le double.
pub(crate) const REFERENCE_PER_CLIENT: usize = 2 * REFERENCE_PER_USER;

/// Instants des recherches d'une référence dans la dernière minute, par
/// compte, par client et par /48. Mêmes fenêtres et même nettoyage que les
/// inscriptions.
#[derive(Default)]
pub(crate) struct ReferenceLimiter {
    users: HashMap<u64, VecDeque<i64>>,
    next_user_sweep: usize,
    clients: HashMap<IpAddr, VecDeque<i64>>,
    next_client_sweep: usize,
    groups: HashMap<IpAddr, VecDeque<i64>>,
    next_group_sweep: usize,
}

impl ReferenceLimiter {
    /// Compte une recherche du client `peer` ; faux (rien n'est compté) si
    /// ce client, ou son /48, en a déjà fait `limit` dans la minute.
    pub(crate) fn client(&mut self, peer: IpAddr, now: i64, limit: usize) -> bool {
        sweep(&mut self.clients, &mut self.next_client_sweep, now);
        sweep(&mut self.groups, &mut self.next_group_sweep, now);
        let block = client_block(peer);
        let group = client_group(peer);
        if !has_room(&mut self.clients, &block, now, limit)
            || group.is_some_and(|g| !has_room(&mut self.groups, &g, now, limit))
        {
            return false;
        }
        take(&mut self.clients, block, now, limit);
        if let Some(g) = group {
            take(&mut self.groups, g, now, limit);
        }
        true
    }

    /// Compte une recherche du compte `user` ; faux au-delà de `limit` dans
    /// la minute.
    pub(crate) fn user(&mut self, user: u64, now: i64, limit: usize) -> bool {
        sweep(&mut self.users, &mut self.next_user_sweep, now);
        take(&mut self.users, user, now, limit)
    }
}

/// Vrai si moins de `limit` instants de `key` sont dans la fenêtre qui finit
/// à `now`. Ne prend rien.
fn has_room<K: Hash + Eq>(map: &mut HashMap<K, VecDeque<i64>>, key: &K, now: i64, limit: usize) -> bool {
    map.get_mut(key)
        .is_none_or(|times| !over_limit(times, now, limit.max(1), false))
}

/// Prend une place pour `key` dans la fenêtre qui finit à `now`, si moins de
/// `limit` instants y sont déjà.
fn take<K: Hash + Eq>(map: &mut HashMap<K, VecDeque<i64>>, key: K, now: i64, limit: usize) -> bool {
    let limit = limit.max(1);
    let times = map.entry(key).or_default();
    if over_limit(times, now, limit, false) {
        return false;
    }
    times.push_back(now);
    // Une clé qui a tenu beaucoup d'instants puis en a perdu ne garde pas sa
    // grande réserve.
    if times.capacity() > 64 && times.len() * 4 < times.capacity() {
        times.shrink_to(times.len() * 2);
    }
    true
}

/// Retire les clés sans instant dans la fenêtre, une fois la table plus
/// grande que `SWEEP_FLOOR` et que deux fois sa taille après le nettoyage
/// précédent (`next`) : le coût reste amorti, même quand presque toutes les
/// clés sont vivantes, et la table ne dépasse jamais deux fois le nombre de
/// clés vivantes (ou le plancher).
fn sweep<K: Hash + Eq>(map: &mut HashMap<K, VecDeque<i64>>, next: &mut usize, now: i64) {
    if map.len() < (*next).max(SWEEP_FLOOR) {
        return;
    }
    map.retain(|_, v| v.back().is_some_and(|&last| now - last < LOGIN_WINDOW));
    map.shrink_to_fit();
    *next = (2 * map.len()).max(SWEEP_FLOOR);
}

/// File des hachages : des places globales (bornées), des places par
/// client (au plus `per_client`) et, en IPv6, par /48 (au plus `per_group`).
pub(crate) struct HashQueue {
    global: Arc<tokio::sync::Semaphore>,
    places: Arc<Mutex<Places>>,
    per_client: usize,
    per_group: usize,
    wait: Duration,
}

/// Places tenues par client et par /48. Un client ou un /48 sans place n'a
/// pas d'entrée.
#[derive(Default)]
struct Places {
    clients: HashMap<IpAddr, usize>,
    groups: HashMap<IpAddr, usize>,
}

/// Rend une place de `key` ; retire l'entrée quand il n'en reste aucune.
fn give_back(map: &mut HashMap<IpAddr, usize>, key: &IpAddr) {
    if let Some(n) = map.get_mut(key) {
        *n -= 1;
        if *n == 0 {
            map.remove(key);
        }
    }
}

/// Place dans la file des hachages, rendue quand elle est lâchée : à la fin
/// du hachage, ou quand la requête est abandonnée avant qu'il commence.
pub(crate) struct HashTicket {
    _place: ClientPlace,
    _permit: tokio::sync::OwnedSemaphorePermit,
}

/// Une des places d'un client, et de son /48 en IPv6, rendue quand elle est
/// lâchée, y compris pendant l'attente d'une place globale.
struct ClientPlace {
    places: Arc<Mutex<Places>>,
    client: IpAddr,
    group: Option<IpAddr>,
}

impl Drop for ClientPlace {
    fn drop(&mut self) {
        let mut places = match self.places.lock() {
            Ok(c) => c,
            Err(p) => p.into_inner(),
        };
        give_back(&mut places.clients, &self.client);
        if let Some(g) = &self.group {
            give_back(&mut places.groups, g);
        }
    }
}

impl HashQueue {
    /// `max` places en tout, `per_client` par client, `per_group` par /48
    /// IPv6, `wait` d'attente au plus quand la file est pleine.
    pub(crate) fn new(max: usize, per_client: usize, per_group: usize, wait: Duration) -> HashQueue {
        HashQueue {
            global: Arc::new(tokio::sync::Semaphore::new(max)),
            places: Arc::new(Mutex::new(Places::default())),
            per_client: per_client.max(1),
            per_group: per_group.max(1),
            wait,
        }
    }

    /// Une place pour `client` (compté comme le limiteur : IPv4, ou /64).
    /// Rien tout de suite si le client, ou son /48 en IPv6, tient déjà toutes
    /// ses places ; sinon
    /// attend une place globale au plus `wait`, dans l'ordre d'arrivée, sans
    /// verrou tenu pendant l'attente. Rien si l'attente expire.
    pub(crate) async fn ticket(&self, client: IpAddr) -> Option<HashTicket> {
        let place = self.client_place(client)?;
        let permit = tokio::time::timeout(self.wait, self.global.clone().acquire_owned())
            .await
            .ok()?
            .ok()?;
        Some(HashTicket {
            _place: place,
            _permit: permit,
        })
    }

    /// Prend une place du client et une de son /48, les deux ou aucune,
    /// sous un seul verrou.
    fn client_place(&self, ip: IpAddr) -> Option<ClientPlace> {
        let client = client_block(ip);
        let group = client_group(ip);
        let mut guard = match self.places.lock() {
            Ok(c) => c,
            Err(p) => p.into_inner(),
        };
        let places = &mut *guard;
        if places.clients.get(&client).is_some_and(|&n| n >= self.per_client)
            || group.is_some_and(|g| places.groups.get(&g).is_some_and(|&n| n >= self.per_group))
        {
            return None;
        }
        *places.clients.entry(client).or_insert(0) += 1;
        if let Some(g) = group {
            *places.groups.entry(g).or_insert(0) += 1;
        }
        Some(ClientPlace {
            places: self.places.clone(),
            client,
            group,
        })
    }

    #[cfg(test)]
    fn clients(&self) -> usize {
        self.places.lock().unwrap().clients.len()
    }

    #[cfg(test)]
    fn groups(&self) -> usize {
        self.places.lock().unwrap().groups.len()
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

    #[tokio::test]
    async fn the_hash_queue_is_bounded() {
        // Sans attente, trois places, trois clients distincts.
        let q = HashQueue::new(3, 10, 20, Duration::ZERO);
        let mut held = Vec::new();
        for c in ["203.0.113.1", "203.0.113.2", "203.0.113.3"] {
            held.push(q.ticket(c.parse().unwrap()).await.unwrap());
        }
        assert!(q.ticket("203.0.113.4".parse().unwrap()).await.is_none());
        drop(held);
        assert!(q.ticket("203.0.113.4".parse().unwrap()).await.is_some());
        assert_eq!(hash_queue_bound(1), HASH_QUEUE_FLOOR);
        assert_eq!(hash_queue_bound(32), 32 * HASH_QUEUE_PER_SLOT);
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    /// Un client tient au plus `per_client` places, et le refus est
    /// immédiat même quand il attendrait sinon : les autres clients gardent
    /// la file. Un /64 est un seul client.
    #[tokio::test]
    async fn a_client_holds_at_most_its_places() {
        let q = HashQueue::new(64, 4, 8, Duration::from_secs(30));
        let mut held = Vec::new();
        for _ in 0..4 {
            held.push(q.ticket(ip("198.51.100.7")).await.unwrap());
        }
        let started = std::time::Instant::now();
        assert!(q.ticket(ip("198.51.100.7")).await.is_none());
        assert!(q.ticket(ip("::ffff:198.51.100.7")).await.is_none());
        assert!(started.elapsed() < Duration::from_secs(1));
        // Un autre client passe.
        assert!(q.ticket(ip("198.51.100.8")).await.is_some());
        // Le même /64 : refusé ; un autre /64 : admis.
        for _ in 0..4 {
            held.push(q.ticket(ip("2001:db8:1:2::1")).await.unwrap());
        }
        assert!(q.ticket(ip("2001:db8:1:2:ffff::9")).await.is_none());
        assert!(q.ticket(ip("2001:db8:1:3::1")).await.is_some());
        // Une place rendue est reprise ; la table ne garde pas les clients
        // sans place.
        held.remove(0);
        assert!(q.ticket(ip("198.51.100.7")).await.is_some());
        drop(held);
        assert_eq!(q.clients(), 0);
    }

    /// File pleine : la requête attend une place, et passe si une place se
    /// libère dans le délai ; sinon elle n'obtient rien. Une requête qui
    /// attend tient sa place de client, et la rend si elle abandonne.
    #[tokio::test]
    async fn a_full_queue_waits_then_gives_up() {
        let q = Arc::new(HashQueue::new(2, 4, 8, Duration::from_millis(300)));
        let a = q.ticket(ip("203.0.113.1")).await.unwrap();
        let _b = q.ticket(ip("203.0.113.2")).await.unwrap();
        // Une place se libère après 100 ms : la requête en attente l'obtient.
        let waiter = {
            let q = q.clone();
            tokio::spawn(async move {
                let started = std::time::Instant::now();
                let t = q.ticket(ip("203.0.113.3")).await;
                (t, started.elapsed())
            })
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        drop(a);
        let (got, waited) = waiter.await.unwrap();
        assert!(got.is_some());
        assert!(waited >= Duration::from_millis(80), "{waited:?}");
        // Plus rien ne se libère : refus au bout du délai.
        let started = std::time::Instant::now();
        assert!(q.ticket(ip("203.0.113.4")).await.is_none());
        assert!(started.elapsed() >= Duration::from_millis(250));
        // Le client qui a renoncé n'a gardé aucune place : restent les deux
        // clients qui tiennent la file.
        assert_eq!(q.clients(), 2);
        drop((got, _b));
        assert_eq!(q.clients(), 0);
    }

    /// Au plus `limit` inscriptions tentées par client et par minute ; un
    /// autre client n'est pas touché ; une minute plus tard, c'est reparti.
    #[test]
    fn signups_are_limited_per_client() {
        let mut l = LoginLimiter::default();
        for i in 0..10 {
            assert!(l.signup(ip("203.0.113.9"), i, 10));
        }
        assert!(!l.signup(ip("203.0.113.9"), 20, 10));
        assert!(!l.signup(ip("::ffff:203.0.113.9"), 30, 10));
        assert!(l.signup(ip("203.0.113.10"), 40, 10));
        // Un refus n'est pas compté : la place suivante se libère à la
        // sortie de la première tentative.
        assert!(l.signup(ip("203.0.113.9"), LOGIN_WINDOW, 10));
        assert!(!l.signup(ip("203.0.113.9"), LOGIN_WINDOW, 10));
        // Un /64 est un seul client.
        for i in 0..3 {
            assert!(l.signup(ip("2001:db8:1:2::1"), i, 3));
        }
        assert!(!l.signup(ip("2001:db8:1:2::abcd"), 5, 3));
        // Aligné après le second contre-essai du rapport n° 28 : un autre /64
        // du même /48 est désormais refusé avec lui ; celui-ci est dans un
        // autre /48.
        assert!(l.signup(ip("2001:db8:2:3::1"), 5, 3));
    }

    /// Quarante /64 d'un même /48 ne tiennent ensemble que `per_group`
    /// places, refusées tout de suite au-delà ; un autre /48 et une adresse
    /// IPv4 passent. Une place rendue par un /64 sert à un autre /64 du /48.
    #[tokio::test]
    async fn a_48_block_holds_at_most_its_places() {
        let q = HashQueue::new(1000, 10, 20, Duration::from_secs(30));
        let mut held = Vec::new();
        let mut refused = 0;
        let started = std::time::Instant::now();
        for i in 1..=40u16 {
            for _ in 0..10 {
                match q.ticket(ip(&format!("2001:db8:77:{i:x}::1"))).await {
                    Some(t) => held.push(t),
                    None => refused += 1,
                }
            }
        }
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(held.len(), 20);
        assert_eq!(refused, 380);
        assert!(q.ticket(ip("2001:db8:78:1::1")).await.is_some());
        assert!(q.ticket(ip("198.51.100.9")).await.is_some());
        // Un /64 au-delà de ses places est refusé même si son /48 en a.
        drop(held.split_off(10));
        assert!(q.ticket(ip("2001:db8:77:1::2")).await.is_none());
        assert!(q.ticket(ip("2001:db8:77:ff::1")).await.is_some());
        drop(held);
        assert_eq!((q.clients(), q.groups()), (0, 0));
        // L'IPv4, même écrite en IPv6, n'a pas de groupe.
        assert_eq!(client_group(ip("::ffff:203.0.113.7")), None);
        assert_eq!(client_group(ip("2001:db8:77:ffff:1::1")), Some(ip("2001:db8:77::")));
    }

    /// La limite d'inscription compte aussi par /48, avec la même limite ;
    /// un refus par le /48 n'est compté ni pour le /64 ni pour le /48.
    #[test]
    fn signups_are_limited_per_48_block() {
        let mut l = LoginLimiter::default();
        for i in 0..5u16 {
            assert!(l.signup(ip(&format!("2001:db8:aa:{i:x}::1")), i64::from(i), 5));
        }
        assert!(!l.signup(ip("2001:db8:aa:ff::1"), 10, 5));
        assert!(l.signup(ip("2001:db8:ab::1"), 10, 5));
        assert!(l.signup(ip("203.0.113.9"), 10, 5));
        // Une minute après la première, une place se libère, une seule.
        assert!(l.signup(ip("2001:db8:aa:ff::1"), LOGIN_WINDOW, 5));
        assert!(!l.signup(ip("2001:db8:aa:fe::1"), LOGIN_WINDOW, 5));
        // Le /64 refusé n'a rien compté : il n'a qu'une inscription.
        assert_eq!(l.signups[&client_block(ip("2001:db8:aa:ff::1"))].len(), 1);
    }

    #[test]
    fn reference_searches_are_limited_per_account_and_per_client() {
        let mut l = ReferenceLimiter::default();
        let a = ip("192.0.2.7");
        for k in 0..REFERENCE_PER_CLIENT as i64 {
            assert!(l.client(a, k, REFERENCE_PER_CLIENT));
        }
        assert!(!l.client(a, 1_000_000, REFERENCE_PER_CLIENT));
        assert!(l.client(ip("192.0.2.8"), 1_000_000, REFERENCE_PER_CLIENT));
        // Une minute plus tard, la fenêtre a glissé.
        assert!(l.client(a, LOGIN_WINDOW + REFERENCE_PER_CLIENT as i64, REFERENCE_PER_CLIENT));
        for k in 0..REFERENCE_PER_USER as i64 {
            assert!(l.user(7, k, REFERENCE_PER_USER));
        }
        assert!(!l.user(7, 2_000_000, REFERENCE_PER_USER));
        assert!(l.user(8, 2_000_000, REFERENCE_PER_USER));
        // Un /48 IPv6 ne vaut pas plus qu'une adresse IPv4.
        let mut l = ReferenceLimiter::default();
        for k in 0..4u16 {
            assert!(l.client(ip(&format!("2001:db8:0:{k}::1")), 0, 4));
        }
        assert!(!l.client(ip("2001:db8:0:99::1"), 0, 4));
    }
}

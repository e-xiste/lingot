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
/// inscriptions tentées par client.
#[derive(Default)]
pub(crate) struct LoginLimiter {
    fails: HashMap<LimitKey, VecDeque<i64>>,
    /// Taille de la table qui déclenche le prochain nettoyage.
    next_sweep: usize,
    /// Instants des inscriptions tentées dans la fenêtre, par client.
    signups: HashMap<IpAddr, VecDeque<i64>>,
    next_signup_sweep: usize,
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
    /// minute : la tentative n'est alors pas comptée. Une inscription
    /// comptée ne se rend jamais, qu'elle réussisse ou non.
    pub(crate) fn signup(&mut self, client: IpAddr, now: i64, limit: usize) -> bool {
        sweep(&mut self.signups, &mut self.next_signup_sweep, now);
        take(&mut self.signups, client_block(client), now, limit)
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

/// File des hachages : des places globales (bornées) et des places par
/// client (au plus `per_client`).
pub(crate) struct HashQueue {
    global: Arc<tokio::sync::Semaphore>,
    clients: Arc<Mutex<HashMap<IpAddr, usize>>>,
    per_client: usize,
    wait: Duration,
}

/// Place dans la file des hachages, rendue quand elle est lâchée : à la fin
/// du hachage, ou quand la requête est abandonnée avant qu'il commence.
pub(crate) struct HashTicket {
    _place: ClientPlace,
    _permit: tokio::sync::OwnedSemaphorePermit,
}

/// Une des places d'un client, rendue quand elle est lâchée, y compris
/// pendant l'attente d'une place globale.
struct ClientPlace {
    clients: Arc<Mutex<HashMap<IpAddr, usize>>>,
    client: IpAddr,
}

impl Drop for ClientPlace {
    fn drop(&mut self) {
        let mut clients = match self.clients.lock() {
            Ok(c) => c,
            Err(p) => p.into_inner(),
        };
        if let Some(n) = clients.get_mut(&self.client) {
            *n -= 1;
            if *n == 0 {
                clients.remove(&self.client);
            }
        }
    }
}

impl HashQueue {
    /// `max` places en tout, `per_client` par client, `wait` d'attente au
    /// plus quand la file est pleine.
    pub(crate) fn new(max: usize, per_client: usize, wait: Duration) -> HashQueue {
        HashQueue {
            global: Arc::new(tokio::sync::Semaphore::new(max)),
            clients: Arc::new(Mutex::new(HashMap::new())),
            per_client: per_client.max(1),
            wait,
        }
    }

    /// Une place pour `client` (compté comme le limiteur : IPv4, ou /64).
    /// Rien tout de suite si le client tient déjà toutes ses places ; sinon
    /// attend une place globale au plus `wait`, dans l'ordre d'arrivée, sans
    /// verrou tenu pendant l'attente. Rien si l'attente expire.
    pub(crate) async fn ticket(&self, client: IpAddr) -> Option<HashTicket> {
        let place = self.client_place(client_block(client))?;
        let permit = tokio::time::timeout(self.wait, self.global.clone().acquire_owned())
            .await
            .ok()?
            .ok()?;
        Some(HashTicket {
            _place: place,
            _permit: permit,
        })
    }

    fn client_place(&self, client: IpAddr) -> Option<ClientPlace> {
        let mut clients = match self.clients.lock() {
            Ok(c) => c,
            Err(p) => p.into_inner(),
        };
        let n = clients.entry(client).or_insert(0);
        if *n >= self.per_client {
            return None;
        }
        *n += 1;
        Some(ClientPlace {
            clients: self.clients.clone(),
            client,
        })
    }

    #[cfg(test)]
    fn clients(&self) -> usize {
        self.clients.lock().unwrap().len()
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
        let q = HashQueue::new(3, 10, Duration::ZERO);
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
        let q = HashQueue::new(64, 4, Duration::from_secs(30));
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
        let q = Arc::new(HashQueue::new(2, 4, Duration::from_millis(300)));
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
        assert!(l.signup(ip("2001:db8:1:3::1"), 5, 3));
    }
}

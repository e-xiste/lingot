//! Le message d'une action, porté par le cookie signé `lingot_flash`.
//!
//! Contenu : une suite d'enregistrements `<longueur>:<clé><longueur>:<valeur>`
//! (longueurs en octets, en décimal). Aucun caractère n'est échappé : un
//! texte accentué coûte ses octets UTF-8, pas trois fois plus. Les deux
//! premiers enregistrements sont l'instant d'émission (`t`, en secondes) et
//! un aléa (`n`) ; la signature (HMAC, voir `App::flash`) les couvre.
//!
//! À la lecture : signature, puis échéance (60 s après l'émission), puis
//! usage unique (l'aléa d'un message déjà lu est refusé jusqu'à son
//! échéance). Un cookie rejoué, même dans les 60 s, n'affiche plus rien.

use std::collections::{HashMap, VecDeque};

/// Durée de vie d'un message, en secondes.
pub(crate) const TTL_SECS: i64 = 60;

/// Aléas lus retenus au plus par navigateur. Un navigateur ne garde que son
/// dernier cookie : au-delà, seul ce navigateur perd l'usage unique de ses
/// plus vieux messages, qu'il n'a plus.
const PER_CLIENT: usize = 4;

/// Navigateurs retenus au plus dans chaque réserve (sessions, visiteurs
/// anonymes). Pleine, la réserve oublie d'abord les navigateurs dont tous
/// les messages sont échus, puis celui qui a lu le moins récemment : jamais
/// un message n'est refusé parce que la table est pleine.
const CLIENTS_MAX: usize = 100_000;

/// Ajoute l'enregistrement (`key`, `value`).
pub(crate) fn push(out: &mut String, key: &str, value: &str) {
    out.push_str(&key.len().to_string());
    out.push(':');
    out.push_str(key);
    out.push_str(&value.len().to_string());
    out.push(':');
    out.push_str(value);
}

/// Taille de l'enregistrement (`key`, `value`), en octets.
pub(crate) fn record_len(key: &str, value: &str) -> usize {
    key.len().to_string().len() + key.len() + value.len().to_string().len() + value.len() + 2
}

/// Les enregistrements d'un message ; `None` s'il est mal formé.
pub(crate) fn pairs(mut s: &str) -> Option<Vec<(String, String)>> {
    fn take<'a>(s: &mut &'a str) -> Option<&'a str> {
        let (len, rest) = s.split_once(':')?;
        if len.is_empty() || len.len() > 6 || !len.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n: usize = len.parse().ok()?;
        let field = rest.get(..n)?;
        *s = rest.get(n..)?;
        Some(field)
    }
    let mut out = Vec::new();
    while !s.is_empty() {
        let k = take(&mut s)?;
        let v = take(&mut s)?;
        out.push((k.to_string(), v.to_string()));
    }
    Some(out)
}

/// Le message à signer : instant d'émission et aléa, puis `body`.
pub(crate) fn seal(body: &str, now_secs: i64, nonce: &str) -> String {
    let mut out = String::with_capacity(body.len() + 48);
    push(&mut out, "t", &now_secs.to_string());
    push(&mut out, "n", nonce);
    out.push_str(body);
    out
}

/// Clé d'un navigateur : l'empreinte de son cookie de liaison (session ou
/// cookie anonyme), jamais le cookie lui-même.
pub(crate) type ClientKey = [u8; 32];

/// Aléas lus d'un navigateur, et son dernier passage.
struct Client {
    /// (échéance, aléa), dans l'ordre de lecture ; `PER_CLIENT` au plus.
    nonces: VecDeque<(i64, String)>,
    /// Numéro du dernier passage (voir `Pool::log`).
    last: u64,
}

/// Une réserve bornée de navigateurs.
struct Pool {
    clients: HashMap<ClientKey, Client>,
    /// Passages dans l'ordre : (instant de lecture, numéro, navigateur). Une
    /// entrée dont le numéro n'est plus le dernier de son navigateur est
    /// périmée et sautée ; le journal est compacté quand il dépasse deux
    /// fois le nombre de navigateurs (coût amorti constant).
    log: VecDeque<(i64, u64, ClientKey)>,
    tick: u64,
    max: usize,
}

impl Pool {
    fn new(max: usize) -> Pool {
        Pool {
            clients: HashMap::new(),
            log: VecDeque::new(),
            tick: 0,
            max,
        }
    }

    fn current(&self, tick: u64, key: &ClientKey) -> bool {
        self.clients.get(key).is_some_and(|c| c.last == tick)
    }

    /// Marque `nonce` lu pour `key` ; faux s'il l'était déjà.
    fn first_read(&mut self, key: ClientKey, nonce: String, expires: i64, now: i64) -> bool {
        // Navigateurs dont le dernier passage date de plus d'une échéance
        // (plus une seconde d'écart d'émission) : tous leurs messages sont
        // échus, on les oublie.
        while let Some(&(at, tick, k)) = self.log.front() {
            if at.saturating_add(TTL_SECS + 1) >= now {
                break;
            }
            self.log.pop_front();
            if self.current(tick, &k) {
                self.clients.remove(&k);
            }
        }
        if !self.clients.contains_key(&key) && self.clients.len() >= self.max {
            // Le navigateur qui a lu le moins récemment cède sa place.
            while let Some((_, tick, k)) = self.log.pop_front() {
                if self.current(tick, &k) {
                    self.clients.remove(&k);
                    break;
                }
            }
        }
        self.tick += 1;
        let tick = self.tick;
        let c = self.clients.entry(key).or_insert_with(|| Client {
            nonces: VecDeque::new(),
            last: 0,
        });
        c.nonces.retain(|(at, _)| *at >= now);
        if c.nonces.iter().any(|(_, n)| *n == nonce) {
            return false;
        }
        if c.nonces.len() >= PER_CLIENT {
            c.nonces.pop_front();
        }
        c.nonces.push_back((expires, nonce));
        c.last = tick;
        self.log.push_back((now, tick, key));
        if self.log.len() > 2 * self.clients.len() + 64 {
            let clients = &self.clients;
            self.log
                .retain(|(_, t, k)| clients.get(k).is_some_and(|c| c.last == *t));
        }
        true
    }
}

/// Aléas des messages déjà lus, jusqu'à leur échéance, par navigateur.
/// Deux réserves : un flot de visiteurs anonymes (qui fabriquent autant de
/// cookies anonymes qu'ils veulent) n'évince aucune session.
pub(crate) struct Seen {
    users: Pool,
    visitors: Pool,
}

impl Default for Seen {
    fn default() -> Seen {
        Seen::with_max(CLIENTS_MAX)
    }
}

impl Seen {
    fn with_max(max: usize) -> Seen {
        Seen {
            users: Pool::new(max),
            visitors: Pool::new(max),
        }
    }

    /// Lit un message signé pour le navigateur `key` (`user` : lié à une
    /// session) : rend ses enregistrements (sans `t` ni `n`) si son échéance
    /// n'est pas passée et si ce navigateur ne l'a jamais lu, et le marque
    /// lu.
    pub(crate) fn open(
        &mut self,
        key: ClientKey,
        user: bool,
        payload: &str,
        now_secs: i64,
    ) -> Option<Vec<(String, String)>> {
        let mut all = pairs(payload)?;
        if all.len() < 2 || all[0].0 != "t" || all[1].0 != "n" {
            return None;
        }
        let issued: i64 = all[0].1.parse().ok()?;
        let expires = issued.checked_add(TTL_SECS)?;
        // Ni expiré, ni émis dans le futur (au-delà d'une seconde d'écart).
        if now_secs > expires || issued > now_secs + 1 {
            return None;
        }
        let nonce = std::mem::take(&mut all[1].1);
        if nonce.is_empty() {
            return None;
        }
        let pool = if user { &mut self.users } else { &mut self.visitors };
        if !pool.first_read(key, nonce, expires, now_secs) {
            return None;
        }
        Some(all.split_off(2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_carry_any_text_without_escaping() {
        let mut s = String::new();
        for (k, v) in [("e", "too_long"), ("i.title", "é&=%;\0\n:12:"), ("i.x", "")] {
            let before = s.len();
            push(&mut s, k, v);
            assert_eq!(s.len() - before, record_len(k, v));
        }
        let p = pairs(&s).unwrap();
        assert_eq!(p[1], ("i.title".to_string(), "é&=%;\0\n:12:".to_string()));
        assert_eq!(p[2].1, "");
        // Accentué : deux octets par lettre, pas six.
        assert_eq!(record_len("i.t", &"é".repeat(466)), 3 + 1 + 932 + 3 + 2);
        for bad in ["1:", "x:a1:b", "2:é", "1:a", "1:a2:b", "01234567:a"] {
            assert!(pairs(bad).is_none(), "{bad}");
        }
        assert_eq!(pairs("").unwrap(), []);
    }

    #[test]
    fn a_message_is_read_once_and_expires() {
        let mut seen = Seen::default();
        let mut body = String::new();
        push(&mut body, "e", "taken");
        let sealed = seal(&body, 1_000, "abc");
        // Une fois.
        assert_eq!(
            seen.open(K, true, &sealed, 1_010).unwrap(),
            [("e".to_string(), "taken".to_string())]
        );
        assert_eq!(seen.open(K, true, &sealed, 1_011), None);
        // Échu, ou émis dans le futur.
        let other = seal(&body, 1_000, "def");
        assert_eq!(seen.open(K, true, &other, 1_061), None);
        assert_eq!(seen.open(K, true, &other, 998), None);
        assert!(seen.open(K, true, &other, 1_060).is_some());
        // Sans instant ni aléa : refusé.
        assert_eq!(seen.open(K, true, &body, 1_000), None);
        assert_eq!(seen.open(K, true, &seal(&body, 1_000, ""), 1_000), None);
        // Les aléas échus sont oubliés.
        assert_eq!(seen.open(K, true, &seal(&body, 5_000, "ghi"), 5_000).unwrap().len(), 1);
        assert_eq!(seen.users.clients.len(), 1);
        assert_eq!(seen.users.clients[&K].nonces.len(), 1);
    }

    const K: ClientKey = [7; 32];

    fn key(i: u64) -> ClientKey {
        let mut k = [0u8; 32];
        k[..8].copy_from_slice(&i.to_le_bytes());
        k[31] = 1;
        k
    }

    fn msg(nonce: &str, at: i64) -> String {
        let mut body = String::new();
        push(&mut body, "e", "taken");
        seal(&body, at, nonce)
    }

    /// Rapport n° 35, M2 : un flot anonyme (un seul cookie, puis un cookie
    /// neuf par message) ne prive aucune session de son message, ni de son
    /// usage unique ; la table reste bornée et ne refuse jamais un message.
    #[test]
    fn an_anonymous_flood_never_hides_nor_replays_a_session_message() {
        let mut seen = Seen::default();
        let t = 10_000;
        let victim = msg("victim-1", t);
        assert!(seen.open(K, true, &victim, t).is_some());
        let attacker = key(u64::MAX);
        for i in 0..300_000u64 {
            let m = msg(&format!("a{i}"), t);
            assert!(seen.open(attacker, false, &m, t).is_some(), "{i}");
        }
        assert_eq!(seen.visitors.clients.len(), 1);
        assert!(seen.visitors.clients[&attacker].nonces.len() <= PER_CLIENT);
        assert!(seen.visitors.log.len() <= 2 * seen.visitors.clients.len() + 64);
        for i in 0..300_000u64 {
            let m = msg(&format!("b{i}"), t);
            assert!(seen.open(key(i), false, &m, t).is_some(), "{i}");
        }
        assert!(seen.visitors.clients.len() <= CLIENTS_MAX);
        assert!(seen.visitors.log.len() <= 2 * CLIENTS_MAX + 64);
        // La session : son message déjà lu reste refusé, un nouveau
        // s'affiche, une fois.
        assert_eq!(seen.open(K, true, &victim, t + 1), None);
        let next = msg("victim-2", t + 1);
        assert!(seen.open(K, true, &next, t + 1).is_some());
        assert_eq!(seen.open(K, true, &next, t + 2), None);
        // Le dernier visiteur anonyme aussi.
        let last = msg("b299999", t);
        assert_eq!(seen.open(key(299_999), false, &last, t + 2), None);
    }

    #[test]
    fn a_full_pool_forgets_the_oldest_client_and_expired_ones() {
        let mut seen = Seen::with_max(3);
        for i in 0..3 {
            assert!(seen.open(key(i), false, &msg("x", 100), 100).is_some());
        }
        // Le premier relit : il redevient le plus récent.
        assert!(seen.open(key(0), false, &msg("y", 100), 101).is_some());
        // Plein : `key(1)`, le moins récent, cède sa place.
        assert!(seen.open(key(9), false, &msg("x", 101), 101).is_some());
        assert!(!seen.visitors.clients.contains_key(&key(1)));
        assert_eq!(seen.open(key(0), false, &msg("x", 100), 102), None);
        assert_eq!(seen.open(key(2), false, &msg("x", 100), 102), None);
        // Plus d'une échéance après : tout est oublié, sans éviction.
        assert!(seen.open(key(5), false, &msg("z", 200), 200).is_some());
        assert_eq!(seen.visitors.clients.len(), 1);
        // Au plus `PER_CLIENT` aléas par navigateur : le plus ancien part.
        for i in 0..6 {
            assert!(seen.open(K, true, &msg(&format!("n{i}"), 300), 300).is_some());
        }
        assert_eq!(seen.users.clients[&K].nonces.len(), PER_CLIENT);
        assert_eq!(seen.open(K, true, &msg("n5", 300), 300), None);
    }
}

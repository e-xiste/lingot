//! Accès humain au tableau de bord.
//!
//! Un navigateur n'envoie pas d'en-tête choisi : l'humain reçoit donc un
//! **ticket** par `lingot monitor <app>`, qui le demande au serveur sur sa
//! socket Unix (les droits du système de fichiers authentifient, comme pour
//! `lingot backup`). Le ticket est à usage unique et vaut `TICKET_TTL`.
//! Présenté une fois à `GET /_lingot/monitor?ticket=...`, il est échangé
//! contre un cookie `lingot_monitor` (`HttpOnly; Secure; SameSite=Strict;
//! Path=/_lingot/monitor`, `SESSION_TTL`), et la page se recharge sans lui
//! dans l'adresse.
//!
//! Tickets et sessions vivent en mémoire, en nombre borné : un redémarrage
//! les révoque tous. Seules leurs empreintes HMAC (clé du serveur) sont
//! gardées, comparées en temps constant.

use lingot_exec::auth;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const TICKET_TTL: Duration = Duration::from_secs(60);
pub const SESSION_TTL: Duration = Duration::from_secs(12 * 3600);
/// Tickets en attente au plus ; le plus ancien laisse sa place.
pub const TICKETS_MAX: usize = 8;
/// Sessions du tableau de bord au plus ; la plus ancienne laisse sa place.
pub const SESSIONS_MAX: usize = 16;
pub const COOKIE: &str = "lingot_monitor";

#[derive(Default)]
pub struct Access {
    tickets: Mutex<Vec<([u8; 32], Instant)>>,
    sessions: Mutex<Vec<([u8; 32], Instant)>>,
}

fn mac(key: &[u8; 32], kind: &str, token: &str) -> [u8; 32] {
    auth::hmac_sha256(key, format!("monitor\0{kind}\0{token}").as_bytes())
}

fn push(list: &Mutex<Vec<([u8; 32], Instant)>>, entry: ([u8; 32], Instant), max: usize) {
    let mut l = list.lock().unwrap_or_else(|p| p.into_inner());
    let now = Instant::now();
    l.retain(|(_, until)| *until > now);
    if l.len() >= max {
        l.remove(0);
    }
    l.push(entry);
}

/// Cherche `token` ; `consume` : le retire s'il est trouvé.
fn find(list: &Mutex<Vec<([u8; 32], Instant)>>, m: &[u8; 32], consume: bool) -> bool {
    let mut l = list.lock().unwrap_or_else(|p| p.into_inner());
    let now = Instant::now();
    l.retain(|(_, until)| *until > now);
    // Toutes les entrées sont comparées, en temps constant chacune.
    let mut hit = None;
    for (i, (h, _)) in l.iter().enumerate() {
        if auth::ct_eq(h, m) {
            hit = Some(i);
        }
    }
    match hit {
        Some(i) => {
            if consume {
                l.remove(i);
            }
            true
        }
        None => false,
    }
}

impl Access {
    /// Un ticket neuf (43 caractères d'URL).
    pub fn ticket(&self, key: &[u8; 32]) -> String {
        let t = auth::b64_encode(&auth::random_bytes::<32>());
        push(
            &self.tickets,
            (mac(key, "ticket", &t), Instant::now() + TICKET_TTL),
            TICKETS_MAX,
        );
        t
    }

    /// Échange un ticket valide contre une session ; `None` sinon. Le ticket
    /// ne sert qu'une fois.
    pub fn redeem(&self, key: &[u8; 32], ticket: &str) -> Option<String> {
        if ticket.len() != 43 || !find(&self.tickets, &mac(key, "ticket", ticket), true) {
            return None;
        }
        let s = auth::b64_encode(&auth::random_bytes::<32>());
        push(
            &self.sessions,
            (mac(key, "session", &s), Instant::now() + SESSION_TTL),
            SESSIONS_MAX,
        );
        Some(s)
    }

    pub fn session_ok(&self, key: &[u8; 32], cookie: &str) -> bool {
        cookie.len() == 43 && find(&self.sessions, &mac(key, "session", cookie), false)
    }
}

/// L'en-tête `Set-Cookie` de la session du tableau de bord.
pub fn set_cookie(value: &str) -> String {
    format!(
        "{COOKIE}={value}; Path=/_lingot/monitor; HttpOnly; Secure; SameSite=Strict; Max-Age={}",
        SESSION_TTL.as_secs()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_works_once_and_gives_a_session() {
        let key = [7u8; 32];
        let a = Access::default();
        let t = a.ticket(&key);
        assert_eq!(t.len(), 43);
        let s = a.redeem(&key, &t).expect("valid ticket");
        assert!(a.redeem(&key, &t).is_none(), "used once");
        assert!(a.session_ok(&key, &s));
        assert!(!a.session_ok(&key, &t), "a ticket is not a session");
        assert!(!a.session_ok(&[8u8; 32], &s), "another server key");
        assert!(!a.session_ok(&key, "short"));
    }

    #[test]
    fn tickets_and_sessions_are_bounded() {
        let key = [1u8; 32];
        let a = Access::default();
        let first = a.ticket(&key);
        for _ in 0..TICKETS_MAX {
            a.ticket(&key);
        }
        assert!(a.redeem(&key, &first).is_none(), "the oldest ticket was dropped");
        let mut sessions = Vec::new();
        for _ in 0..(SESSIONS_MAX + 1) {
            let t = a.ticket(&key);
            sessions.push(a.redeem(&key, &t).unwrap());
        }
        assert!(!a.session_ok(&key, &sessions[0]));
        assert!(a.session_ok(&key, sessions.last().unwrap()));
        assert!(a.sessions.lock().unwrap().len() <= SESSIONS_MAX);
    }
}

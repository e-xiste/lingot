//! Accès humain au tableau de bord.
//!
//! Un navigateur n'envoie pas d'en-tête choisi : l'humain reçoit donc un
//! **ticket** par `lingot monitor <app>`, qui le demande au serveur sur sa
//! socket Unix (les droits du système de fichiers authentifient, comme pour
//! `lingot backup`). Le ticket est à usage unique et vaut `TICKET_TTL`.
//! `GET /_lingot/monitor?ticket=...` ne le consomme pas (rapport n° 42 : un
//! `HEAD`, un robot d'aperçu de lien ou un préchargement l'auraient pris) :
//! il sert une page sans script dont le bouton envoie un formulaire
//! `POST /_lingot/monitor` (ticket en champ caché). Ce `POST` l'échange une
//! fois contre un cookie `lingot_monitor` (`HttpOnly; Secure;
//! SameSite=Strict; Path=/_lingot/monitor`, `SESSION_TTL`), et la page se
//! recharge sans lui dans l'adresse. Le chemin du cookie couvre
//! `/_lingot/monitor`, `/_lingot/monitor/json` et `/_lingot/monitor/logs`,
//! rien d'autre.
//!
//! Le cookie porte `Secure` : un navigateur le refuse sur `http://` hors de
//! la boucle locale. L'échange y est donc refusé, ticket intact
//! (`exchange_allowed`).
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

    /// Le ticket est-il valide ? Ne le consomme pas.
    pub fn ticket_ok(&self, key: &[u8; 32], ticket: &str) -> bool {
        ticket.len() == 43 && find(&self.tickets, &mac(key, "ticket", ticket), false)
    }

    pub fn session_ok(&self, key: &[u8; 32], cookie: &str) -> bool {
        cookie.len() == 43 && find(&self.sessions, &mac(key, "session", cookie), false)
    }
}

/// Le navigateur gardera-t-il un cookie `Secure` posé par cette réponse ?
/// Oui en HTTPS (`X-Forwarded-Proto: https`, posé par le mandataire TLS),
/// ou quand l'adresse ouverte est la boucle locale (`localhost`,
/// `127.0.0.1`, `[::1]`, par exemple au bout d'un tunnel `ssh -L`), que
/// les navigateurs tiennent pour sûre.
pub fn exchange_allowed(host: &str, forwarded_proto: &str) -> bool {
    if forwarded_proto.eq_ignore_ascii_case("https") {
        return true;
    }
    let name = match host.strip_prefix('[') {
        Some(v6) => match v6.split_once(']') {
            Some((name, _)) => name,
            None => return false,
        },
        None => host.split(':').next().unwrap_or(""),
    };
    name.eq_ignore_ascii_case("localhost") || name == "127.0.0.1" || name == "::1"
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

    /// Rapport n° 42, défaut 4 : vérifier un ticket ne le consomme pas.
    #[test]
    fn checking_a_ticket_does_not_use_it() {
        let key = [5u8; 32];
        let a = Access::default();
        let t = a.ticket(&key);
        for _ in 0..3 {
            assert!(a.ticket_ok(&key, &t));
        }
        assert!(a.redeem(&key, &t).is_some());
        assert!(!a.ticket_ok(&key, &t));
        assert!(!a.ticket_ok(&key, "é"));
    }

    /// Rapport n° 42, défaut 5 : le chemin du cookie couvre, selon la
    /// RFC 6265 (§ 5.1.4), les trois routes que le navigateur ouvre, et
    /// rien d'autre sous `/_lingot`.
    #[test]
    fn the_cookie_path_covers_the_three_routes() {
        fn path_matches(cookie_path: &str, path: &str) -> bool {
            path == cookie_path
                || path.starts_with(cookie_path)
                    && (cookie_path.ends_with('/') || path.as_bytes().get(cookie_path.len()) == Some(&b'/'))
        }
        let set = set_cookie("x");
        let cookie_path = set.split("; ").find_map(|a| a.strip_prefix("Path=")).unwrap();
        for p in ["/_lingot/monitor", "/_lingot/monitor/json", "/_lingot/monitor/logs"] {
            assert!(path_matches(cookie_path, p), "{p}");
        }
        for p in ["/_lingot/jobs", "/_lingot/monitor.json", "/", "/_lingot/health"] {
            assert!(!path_matches(cookie_path, p), "{p}");
        }
    }

    /// Rapport n° 42, défaut 9 : sur `http://` hors de la boucle locale,
    /// le cookie `Secure` serait refusé : pas d'échange.
    #[test]
    fn the_exchange_needs_https_or_loopback() {
        for (host, proto) in [
            ("localhost:8080", ""),
            ("LOCALHOST", ""),
            ("127.0.0.1:8080", ""),
            ("[::1]:8080", ""),
            ("shop.example.com", "https"),
            ("203.0.113.5:8080", "HTTPS"),
        ] {
            assert!(exchange_allowed(host, proto), "{host} {proto}");
        }
        for (host, proto) in [
            ("203.0.113.5:8080", ""),
            ("shop.example.com", "http"),
            ("localhost.example.com", ""),
            ("127.0.0.2", ""),
            ("", ""),
            ("[::1", "x"),
        ] {
            assert!(!exchange_allowed(host, proto), "{host} {proto}");
        }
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

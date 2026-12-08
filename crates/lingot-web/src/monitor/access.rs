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
use std::net::IpAddr;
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

/// `exchange_allowed`, d'après la connexion réelle (rapport n° 44, B4) :
/// `X-Forwarded-Proto` n'est cru que si la configuration déclare un
/// mandataire de confiance (`proxied`) ; sans mandataire, Lingot (qui ne
/// sert pas TLS lui-même) n'admet que la boucle locale, connexion comprise
/// (un tunnel `ssh -L` arrive de `127.0.0.1`), pas un `Host` écrit à la
/// main.
pub fn exchange_allowed_on(host: &str, forwarded_proto: &str, proxied: bool, conn: IpAddr) -> bool {
    if proxied {
        return exchange_allowed(host, forwarded_proto);
    }
    loopback(conn) && exchange_allowed(host, "")
}

/// Adresse de boucle locale, IPv4 vue en IPv6 (`::ffff:127.0.0.1`) comprise.
fn loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(v6.is_loopback(), |v4| v4.is_loopback()),
    }
}

/// Le corps de l'échange est un formulaire (rapport n° 44, B5) : ni
/// `text/plain` (qu'un formulaire d'un autre site envoie sans contrôle
/// préalable), ni JSON.
pub fn form_body(content_type: &str) -> bool {
    content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .eq_ignore_ascii_case("application/x-www-form-urlencoded")
}

/// La requête vient-elle de la page du ticket elle-même (rapport n° 44,
/// B5) ? `Origin`, s'il nomme une origine, doit nommer l'hôte de `Host` ;
/// `Origin: null` (ce qu'envoie un navigateur pour le `POST` d'une page en
/// `no-referrer`, la nôtre) ou absent laisse juger `Sec-Fetch-Site`, qui
/// doit valoir `same-origin`, puis `Referer`, qui doit nommer l'hôte. Un
/// `Origin: null` sans `Sec-Fetch-Site` est refusé (un formulaire d'un autre
/// site peut le produire) ; une requête sans aucun de ces en-têtes
/// (`curl`) passe : seul un navigateur peut être poussé par un autre site.
pub fn same_origin(headers: &hyper::HeaderMap) -> bool {
    let h = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let host = h("host").unwrap_or("");
    let names_host = |url: &str| {
        url.split_once("://")
            .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(""))
            .is_some_and(|authority| !host.is_empty() && authority.eq_ignore_ascii_case(host))
    };
    let origin = h("origin");
    if let Some(o) = origin
        && o != "null"
    {
        return names_host(o);
    }
    if let Some(site) = h("sec-fetch-site") {
        return site.eq_ignore_ascii_case("same-origin");
    }
    if origin.is_some() {
        return false;
    }
    h("referer").is_none_or(names_host)
}

/// L'adresse d'un client telle que le journal la note : l'IPv4 entière,
/// le /64 d'une IPv6 (ce qui désigne un abonné, pas un appareil).
pub fn client_block(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let s = v6.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
        },
    }
}

/// Un `User-Agent` tel que le journal le note : ASCII imprimable seulement
/// (ni contrôle, ni direction bidi, ni guillemet), 80 caractères au plus.
pub fn agent(ua: &str) -> String {
    let mut out: String = ua
        .chars()
        .filter(|c| (' '..='~').contains(c) && !matches!(c, '"' | '\\'))
        .take(80)
        .collect();
    if ua.chars().count() > 80 {
        out.push('…');
    }
    out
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

    /// Rapport n° 44, B4 : `X-Forwarded-Proto: https` sans mandataire
    /// déclaré ouvrait l'échange à n'importe quel `Host` ; un `Host` local
    /// venu d'une connexion distante non plus.
    #[test]
    fn the_exchange_trusts_forwarded_proto_only_behind_a_declared_proxy() {
        let far: IpAddr = "203.0.113.5".parse().unwrap();
        let near: IpAddr = "127.0.0.1".parse().unwrap();
        let mapped: IpAddr = "::ffff:127.0.0.1".parse().unwrap();
        assert!(!exchange_allowed_on("203.0.113.5:8096", "https", false, far));
        assert!(!exchange_allowed_on("203.0.113.5:8096", "https", false, near));
        assert!(!exchange_allowed_on("localhost:8096", "", false, far));
        assert!(exchange_allowed_on("localhost:8096", "", false, near));
        assert!(exchange_allowed_on("[::1]:8096", "", false, "::1".parse().unwrap()));
        assert!(exchange_allowed_on("127.0.0.1:8096", "", false, mapped));
        assert!(exchange_allowed_on("shop.example.com", "https", true, near));
        assert!(!exchange_allowed_on("shop.example.com", "http", true, near));
    }

    /// Rapport n° 44, B5 : formulaire seulement, et même origine quand le
    /// navigateur le dit ; l'adresse et l'agent notés sans rien de
    /// dangereux.
    #[test]
    fn the_exchange_comes_from_the_ticket_page() {
        assert!(form_body("application/x-www-form-urlencoded"));
        assert!(form_body("Application/X-WWW-Form-Urlencoded; charset=UTF-8"));
        for t in ["text/plain", "multipart/form-data; boundary=x", "application/json", ""] {
            assert!(!form_body(t), "{t}");
        }
        let headers = |pairs: &[(&'static str, &'static str)]| {
            let mut h = hyper::HeaderMap::new();
            h.insert("host", hyper::header::HeaderValue::from_static("localhost:8096"));
            for (k, v) in pairs {
                h.insert(*k, hyper::header::HeaderValue::from_static(v));
            }
            h
        };
        for ok in [
            vec![],
            vec![("origin", "http://localhost:8096")],
            vec![("origin", "null"), ("sec-fetch-site", "same-origin")],
            vec![("sec-fetch-site", "same-origin")],
            vec![("referer", "http://localhost:8096/_lingot/monitor?x")],
        ] {
            assert!(same_origin(&headers(&ok)), "{ok:?}");
        }
        for bad in [
            vec![("origin", "https://evil.example")],
            vec![("origin", "http://localhost:8096.evil.example")],
            vec![("origin", "null")],
            vec![("origin", "null"), ("sec-fetch-site", "cross-site")],
            vec![("sec-fetch-site", "cross-site")],
            vec![("sec-fetch-site", "same-site")],
            vec![("referer", "https://evil.example/localhost:8096")],
        ] {
            assert!(!same_origin(&headers(&bad)), "{bad:?}");
        }
        assert_eq!(client_block("203.0.113.5".parse().unwrap()), "203.0.113.5");
        assert_eq!(
            client_block("2001:db8:1:2:3:4:5:6".parse().unwrap()),
            "2001:db8:1:2::/64"
        );
        assert_eq!(client_block("::ffff:198.51.100.7".parse().unwrap()), "198.51.100.7");
        assert_eq!(agent("curl/8.0 \u{202e}\"x\"\n"), "curl/8.0 x");
        assert_eq!(agent(&"a".repeat(200)).chars().count(), 81);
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

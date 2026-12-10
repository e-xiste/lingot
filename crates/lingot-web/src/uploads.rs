//! Budget de mémoire des envois de fichiers en cours (rapport n° 45).
//!
//! Le corps d'un formulaire à fichier est gardé en mémoire jusqu'à la
//! réponse (lecture, attente d'une place de réduction, réduction, action).
//! Le budget (`UPLOAD_BUDGET_KIB`, ou le quart du groupe de contrôle) borne
//! la mémoire de tous ces corps ensemble. Trois règles empêchent un seul
//! envoyeur de le prendre aux autres :
//!
//! - **Ce qui est reçu, pas ce qui est annoncé.** Un envoi réserve sa
//!   mémoire au fil des octets reçus (par tranches de `STEP_KIB`), pas la
//!   longueur qu'il annonce : un envoi au compte-gouttes qui annonce 12 Mo
//!   et en envoie 134 octets ne tient que 256 Kio.
//! - **Par envoyeur, pas par cookie.** L'envoyeur est le compte quand il y
//!   a une session (un compte tient jusqu'à 50 sessions), sinon le client
//!   tel que le compte le limiteur des connexions : l'adresse IPv4, ou le
//!   /64 d'une IPv6, et son /48. Un envoyeur a au plus `PER_SENDER` envois
//!   en cours (un /48 : `PER_GROUP`), et au plus le quart du budget (ou la
//!   borne d'un seul formulaire, si elle est plus grande).
//! - **Un débit minimal** (`app.rs`, `body_spooled`) : passé `RATE_GRACE`, un
//!   corps doit arriver à `MIN_RATE` octets par seconde en moyenne, sinon
//!   la connexion est coupée (408) et sa réservation rendue.

use crate::limiter::{client_block, client_group};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::Duration;

/// Envois en cours admis pour un même envoyeur (compte, ou client sans
/// session).
pub(crate) const PER_SENDER: usize = 2;
/// Envois en cours admis pour un même /48 IPv6 sans session, tous ses /64
/// ensemble (deux fois un client, comme la file des hachages).
pub(crate) const PER_GROUP: usize = 2 * PER_SENDER;
/// Tranche de réservation, en Kio.
pub(crate) const STEP_KIB: usize = 256;
/// Attente au plus d'une tranche quand le budget est plein (pas la part de
/// l'envoyeur) : la lecture du corps s'arrête pendant ce temps (le client
/// est retenu par TCP), puis 503.
pub(crate) const BUDGET_WAIT: Duration = Duration::from_secs(5);
/// Débit minimal d'un corps de formulaire à fichier, en moyenne depuis le
/// début, une fois `RATE_GRACE` passé : 16 Kio/s (128 kbit/s, le débit
/// montant d'une mauvaise connexion mobile).
pub(crate) const MIN_RATE: u64 = 16 * 1024;
pub(crate) const RATE_GRACE: Duration = Duration::from_secs(10);

/// Qui envoie.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Sender {
    /// Un compte, quelle que soit sa session.
    Account(u64),
    /// Sans session : l'adresse IPv4, ou le /64 d'une IPv6.
    Client(IpAddr),
    /// Sans session : le /48 d'une IPv6.
    Group(IpAddr),
}

#[derive(Default)]
struct Held {
    /// Envois en cours.
    uploads: usize,
    /// Kio réservés par ces envois.
    kib: usize,
    /// Octets de fichier reçus par ces envois et pas encore référencés
    /// (rapport n° 59, G2).
    pending: u64,
    /// Borne de `pending` : celle du plus grand formulaire en cours.
    cap: u64,
}

pub(crate) struct Uploads {
    budget: tokio::sync::Semaphore,
    total_kib: usize,
    held: Mutex<HashMap<Sender, Held>>,
    /// `BUDGET_WAIT`, plus court dans les essais.
    wait: Duration,
}

/// Pourquoi un envoi n'a pas sa place : 503 `busy` dans les deux cas.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Full {
    /// L'envoyeur tient déjà ses envois ou sa part du budget.
    Sender,
    /// Le budget de tous est plein depuis `BUDGET_WAIT`.
    Budget,
}

impl Uploads {
    pub(crate) fn new(total_kib: usize) -> Uploads {
        Uploads {
            budget: tokio::sync::Semaphore::new(total_kib),
            total_kib,
            held: Mutex::new(HashMap::new()),
            wait: BUDGET_WAIT,
        }
    }

    /// Kio libres du budget.
    #[cfg(test)]
    fn free_kib(&self) -> usize {
        self.budget.available_permits()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Sender, Held>> {
        self.held.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Un envoi de `user` (sinon du client `peer`), dont le formulaire admet
    /// au plus `form_bytes` octets ; `None` si l'envoyeur a déjà tous ses
    /// envois en cours. Rien n'est encore réservé.
    pub(crate) fn start(&self, user: Option<u64>, peer: IpAddr, form_bytes: usize) -> Option<Upload<'_>> {
        let senders = match user {
            Some(u) => [Some(Sender::Account(u)), None],
            None => [
                Some(Sender::Client(client_block(peer))),
                client_group(peer).map(Sender::Group),
            ],
        };
        let mut held = self.lock();
        for s in senders.iter().flatten() {
            let max = if matches!(s, Sender::Group(_)) {
                PER_GROUP
            } else {
                PER_SENDER
            };
            if held.get(s).is_some_and(|h| h.uploads >= max) {
                return None;
            }
        }
        for s in senders.iter().flatten() {
            let h = held.entry(*s).or_default();
            h.uploads += 1;
            h.cap = h.cap.max(form_bytes as u64);
        }
        // Part d'un envoyeur : le quart du budget, ou un formulaire entier.
        let share = (self.total_kib / 4).max(form_bytes / 1024 + 1).min(self.total_kib);
        Some(Upload {
            uploads: self,
            sender: senders[0].unwrap_or(Sender::Client(peer)),
            group: senders[1],
            kib: 0,
            share,
            pending: 0,
        })
    }
}

/// Un envoi en cours et ce qu'il réserve ; tout est rendu quand il est
/// lâché (fin de la requête, connexion coupée).
pub(crate) struct Upload<'a> {
    uploads: &'a Uploads,
    sender: Sender,
    group: Option<Sender>,
    kib: usize,
    share: usize,
    /// Octets de fichier reçus par cet envoi.
    pending: u64,
}

impl Upload<'_> {
    /// Compte les `total` octets de fichier que cet envoi a reçus. Faux :
    /// avec ses autres envois en cours, l'envoyeur aurait en attente plus
    /// d'octets que n'en admet un seul formulaire (rapport n° 59, G2) ;
    /// l'envoi s'arrête, 503 `busy`.
    pub(crate) fn spooled(&mut self, total: u64) -> bool {
        let mut held = self.uploads.lock();
        let h = held.entry(self.sender).or_default();
        let sum = h.pending - self.pending + total;
        if sum > h.cap && total > self.pending {
            return false;
        }
        h.pending = sum;
        self.pending = total;
        true
    }

    /// Kio réservés.
    #[cfg(test)]
    fn kib(&self) -> usize {
        self.kib
    }

    /// Réserve de quoi tenir `bytes` octets reçus en tout (par tranches de
    /// `STEP_KIB`). Refus immédiat si l'envoyeur dépasse sa part ; attente
    /// au plus `BUDGET_WAIT` si c'est le budget de tous qui est plein.
    pub(crate) async fn grow(&mut self, bytes: usize) -> Result<(), Full> {
        let want = (bytes / 1024 + 1).div_ceil(STEP_KIB) * STEP_KIB;
        let want = want.min(self.share.max(bytes / 1024 + 1));
        if want <= self.kib {
            return Ok(());
        }
        let more = want - self.kib;
        {
            let mut held = self.uploads.lock();
            let h = held.entry(self.sender).or_default();
            if h.kib + more > self.share {
                return Err(Full::Sender);
            }
            // Compté avant d'attendre : deux envois du même envoyeur ne
            // dépassent pas sa part ensemble.
            h.kib += more;
        }
        let got = tokio::time::timeout(self.uploads.wait, self.uploads.budget.acquire_many(more as u32)).await;
        match got {
            Ok(Ok(permit)) => {
                permit.forget();
                self.kib = want;
                Ok(())
            }
            _ => {
                let mut held = self.uploads.lock();
                if let Some(h) = held.get_mut(&self.sender) {
                    h.kib -= more;
                }
                Err(Full::Budget)
            }
        }
    }
}

impl Drop for Upload<'_> {
    fn drop(&mut self) {
        self.uploads.budget.add_permits(self.kib);
        let mut held = self.uploads.lock();
        for s in [Some(self.sender), self.group].into_iter().flatten() {
            if let Some(h) = held.get_mut(&s) {
                h.uploads -= 1;
                if s == self.sender {
                    h.kib -= self.kib;
                    h.pending -= self.pending;
                }
                if h.uploads == 0 {
                    held.remove(&s);
                }
            }
        }
    }
}

/// Instant au-delà duquel un corps commencé à `started`, dont `received`
/// octets sont arrivés, va trop lentement : `RATE_GRACE`, plus le temps
/// d'avoir reçu ces octets à `MIN_RATE`.
pub(crate) fn too_slow_after(started: tokio::time::Instant, received: usize) -> tokio::time::Instant {
    started + RATE_GRACE + Duration::from_millis(received as u64 * 1000 / MIN_RATE)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: usize = 1 << 20;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    /// Rapport n° 59, G2 : les octets de fichier en attente d'un envoyeur,
    /// tous ses envois confondus, ne dépassent pas ce qu'admet un seul
    /// formulaire ; ils sont rendus avec l'envoi.
    #[tokio::test]
    async fn r59_pending_file_bytes_are_bounded_per_sender() {
        let u = Uploads::new(256 * 1024);
        let mut a = u.start(Some(1), ip("10.0.0.1"), 12 * MIB).unwrap();
        let mut b = u.start(Some(1), ip("10.0.0.2"), 12 * MIB).unwrap();
        assert!(a.spooled(8 * MIB as u64));
        assert!(b.spooled(4 * MIB as u64));
        // Ensemble, plus qu'un formulaire : celui qui dépasse s'arrête.
        assert!(!b.spooled(4 * MIB as u64 + 1));
        assert!(!a.spooled(9 * MIB as u64));
        // Un autre compte n'est pas touché.
        let mut c = u.start(Some(2), ip("10.0.0.1"), 12 * MIB).unwrap();
        assert!(c.spooled(12 * MIB as u64));
        assert!(!c.spooled(12 * MIB as u64 + 1));
        // Rendu avec l'envoi.
        drop(a);
        assert!(b.spooled(12 * MIB as u64));
        drop(b);
        let mut d = u.start(Some(1), ip("10.0.0.1"), 2 * MIB).unwrap();
        assert!(d.spooled(2 * MIB as u64));
        assert!(!d.spooled(2 * MIB as u64 + 1));
    }

    /// Cinquante sessions d'un compte ne font pas cent envois : deux.
    #[tokio::test]
    async fn uploads_are_counted_per_account_not_per_cookie() {
        let u = Uploads::new(256 * 1024);
        let a = u.start(Some(1), ip("10.0.0.1"), 12 * MIB).unwrap();
        // Une autre session, une autre adresse : le même compte.
        let b = u.start(Some(1), ip("10.9.9.9"), 12 * MIB).unwrap();
        assert!(u.start(Some(1), ip("10.0.0.1"), 12 * MIB).is_none());
        // Un autre compte, à la même adresse : sa place.
        let c = u.start(Some(2), ip("10.0.0.1"), 12 * MIB).unwrap();
        drop(a);
        assert!(u.start(Some(1), ip("10.0.0.1"), 12 * MIB).is_some());
        drop((b, c));
        assert!(u.lock().is_empty());
    }

    /// Sans session : le client (IPv4, /64) et son /48.
    #[tokio::test]
    async fn anonymous_uploads_are_counted_per_block() {
        let u = Uploads::new(256 * 1024);
        let _a = u.start(None, ip("2001:db8:1:1::1"), MIB).unwrap();
        let _b = u.start(None, ip("2001:db8:1:1::2"), MIB).unwrap();
        // Le même /64 : plus de place.
        assert!(u.start(None, ip("2001:db8:1:1::3"), MIB).is_none());
        // Un autre /64 du même /48 : deux places de plus, pas davantage.
        let _c = u.start(None, ip("2001:db8:1:2::1"), MIB).unwrap();
        let _d = u.start(None, ip("2001:db8:1:3::1"), MIB).unwrap();
        assert!(u.start(None, ip("2001:db8:1:4::1"), MIB).is_none());
        assert!(u.start(None, ip("2001:db8:2::1"), MIB).is_some());
        // IPv4 mappée : l'adresse IPv4.
        let _e = u.start(None, ip("192.0.2.7"), MIB).unwrap();
        let _f = u.start(None, ip("::ffff:192.0.2.7"), MIB).unwrap();
        assert!(u.start(None, ip("192.0.2.7"), MIB).is_none());
    }

    /// La mémoire réservée suit les octets reçus, par tranches, et revient
    /// au budget à la fin.
    #[tokio::test]
    async fn what_is_reserved_is_what_was_received() {
        let u = Uploads::new(64 * 1024);
        let mut a = u.start(Some(1), ip("10.0.0.1"), 12 * MIB).unwrap();
        a.grow(0).await.unwrap();
        assert_eq!(a.kib(), STEP_KIB);
        a.grow(134).await.unwrap();
        assert_eq!(a.kib(), STEP_KIB);
        a.grow(3 * MIB).await.unwrap();
        assert_eq!(a.kib(), 3 * 1024 + STEP_KIB);
        assert_eq!(u.free_kib(), 64 * 1024 - a.kib());
        drop(a);
        assert_eq!(u.free_kib(), 64 * 1024);
    }

    /// Un envoyeur ne prend pas plus du quart du budget (ou d'un formulaire
    /// entier), ses deux envois ensemble ; les autres gardent le reste.
    #[tokio::test]
    async fn one_sender_holds_at_most_its_share() {
        let mut u = Uploads::new(48 * 1024);
        u.wait = Duration::from_millis(50);
        let mut a = u.start(Some(1), ip("10.0.0.1"), 12 * MIB + 65_536).unwrap();
        // Un formulaire entier : plus que le quart (12 Mio) de 48 Mio.
        a.grow(12 * MIB + 65_536).await.unwrap();
        let mut b = u.start(Some(1), ip("10.0.0.1"), 12 * MIB + 65_536).unwrap();
        assert_eq!(b.grow(MIB).await, Err(Full::Sender));
        drop(b);
        let mut c = u.start(Some(2), ip("10.0.0.2"), 12 * MIB + 65_536).unwrap();
        c.grow(12 * MIB).await.unwrap();
        // Le budget plein : attente, puis refus ; rien de compté de trop.
        let mut d = u.start(Some(3), ip("10.0.0.3"), 40 * MIB).unwrap();
        let full = d.grow(30 * MIB).await;
        assert_eq!(full, Err(Full::Budget));
        assert_eq!(d.kib(), 0);
        drop((a, c, d));
        assert_eq!(u.free_kib(), 48 * 1024);
        assert!(u.lock().is_empty());
    }

    #[test]
    fn a_body_must_keep_a_minimal_rate_after_the_grace() {
        let t = tokio::time::Instant::now();
        assert_eq!(too_slow_after(t, 0), t + RATE_GRACE);
        // 160 Kio reçus : dix secondes de plus.
        assert_eq!(too_slow_after(t, 160 * 1024), t + RATE_GRACE + Duration::from_secs(10));
    }
}

//! Envoi direct d'un fichier au seau (refonte du stockage, 10 décembre
//! 2026) : le navigateur envoie les octets au seau par une adresse signée,
//! le serveur ne les voit pas.
//!
//! Trois temps :
//!
//! 1. **Admission** (`POST /_action/<nom>`, en-tête `X-Lingot-Upload`). Le
//!    serveur juge la session, le jeton CSRF, la règle de l'action, la
//!    taille annoncée contre `max_file_bytes` et les quotas, puis les octets
//!    que cet envoyeur a déjà en attente. Alors seulement il signe une
//!    adresse d'envoi vers une clé d'attente tirée au hasard, pour cette
//!    taille exacte, et rend un jeton.
//! 2. **Envoi.** Le module `upload` envoie le fichier au seau (`PUT`).
//! 3. **Confirmation.** Le formulaire part avec le jeton à la place du
//!    fichier. Le serveur retire le jeton de sa table (il ne sert qu'une
//!    fois), copie l'objet d'attente sous son nom définitif, relit sa
//!    taille et son type sur la copie, puis l'attache à la ligne comme un
//!    fichier reçu.
//!
//! Sans JavaScript, ou si l'un de ces temps échoue, le formulaire part comme
//! avant : le serveur reçoit le fichier et le range lui-même.
//!
//! Cette table est en mémoire : un redémarrage oublie les envois en
//! attente (le formulaire dit alors de renvoyer le fichier), et les objets
//! d'attente restés dans le seau sont retirés par le ramasse-miettes.

use lingot_store::objects::PendingId;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// En-tête de la demande d'admission ; sa valeur est `1`.
pub const HEADER: &str = "x-lingot-upload";
/// Préfixe de la valeur qu'un champ fichier porte à la place du fichier.
pub const TOKEN_PREFIX: &str = "lingot-upload:";
/// Durée de vie d'un envoi admis et pas encore confirmé : celle d'un
/// fichier d'attente local (`objects::SPOOL_GRACE`). Un envoi de plusieurs
/// gigaoctets sur une ligne lente y tient.
pub const PENDING_LIFE: Duration = Duration::from_secs(24 * 3600);
/// Envois admis et pas encore confirmés, au plus, tous envoyeurs confondus.
pub const PENDING_MAX: usize = 4096;

/// Qui envoie : un compte, ou un client sans session (son adresse, ramenée
/// à son bloc comme pour les autres bornes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sender {
    Account(u64),
    Client(IpAddr),
}

impl Sender {
    pub fn of(user: Option<u64>, peer: IpAddr) -> Sender {
        match user {
            Some(u) => Sender::Account(u),
            None => Sender::Client(crate::limiter::client_block(peer)),
        }
    }
}

/// Un envoi admis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Admitted {
    pub sender: Sender,
    /// Rang de l'action et nom du paramètre `file`.
    pub action: usize,
    pub field: String,
    /// Taille annoncée, signée dans l'adresse d'envoi.
    pub size: u64,
    /// Nom du fichier, tel que le navigateur l'a donné (nettoyé plus tard,
    /// comme celui d'un fichier reçu).
    pub name: String,
    /// Un refus jugé à l'admission (`file_too_large`, `quota_exceeded`,
    /// `file_empty`) : rien n'a été signé, et le formulaire le dira au
    /// champ, comme pour un fichier reçu.
    pub refused: Option<&'static str>,
    at: Instant,
}

/// Les envois directs admis et pas encore confirmés.
#[derive(Default)]
pub struct Pending {
    map: Mutex<HashMap<PendingId, Admitted>>,
}

/// Pourquoi une admission n'a pas de place.
#[derive(Debug, PartialEq, Eq)]
pub struct Busy;

impl Pending {
    pub fn new() -> Pending {
        Pending::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<PendingId, Admitted>> {
        self.map.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Inscrit un envoi sous le nom `id`. Un envoi déjà admis pour le même
    /// champ du même envoyeur est remplacé (l'utilisateur a choisi un autre
    /// fichier) : son nom est rendu, pour retirer son objet d'attente.
    /// `bound` : octets que cet envoyeur peut avoir en attente, tous envois
    /// confondus (ce qu'admet un formulaire) ; au-delà, `Busy`.
    #[allow(clippy::too_many_arguments)]
    pub fn admit(
        &self,
        id: PendingId,
        sender: Sender,
        action: usize,
        field: &str,
        size: u64,
        name: &str,
        refused: Option<&'static str>,
        bound: u64,
    ) -> Result<Vec<PendingId>, Busy> {
        let now = Instant::now();
        let mut map = self.lock();
        // Ce qui a expiré, et l'envoi que celui-ci remplace.
        let mut gone: Vec<PendingId> = map
            .iter()
            .filter(|(_, a)| {
                now.duration_since(a.at) >= PENDING_LIFE
                    || (a.sender == sender && a.action == action && a.field == field)
            })
            .map(|(k, _)| *k)
            .collect();
        let mut dropped = Vec::new();
        for k in gone.drain(..) {
            if let Some(a) = map.remove(&k)
                && a.refused.is_none()
            {
                dropped.push(k);
            }
        }
        let held: u64 = map
            .values()
            .filter(|a| a.sender == sender && a.refused.is_none())
            .map(|a| a.size)
            .sum();
        let counted = if refused.is_some() { 0 } else { size };
        if map.len() >= PENDING_MAX || held.saturating_add(counted) > bound {
            return Err(Busy);
        }
        map.insert(
            id,
            Admitted {
                sender,
                action,
                field: field.to_string(),
                size,
                name: name.to_string(),
                refused,
                at: now,
            },
        );
        Ok(dropped)
    }

    /// Retire l'envoi `id` s'il est bien celui de cet envoyeur, pour ce
    /// champ de cette action. Il ne sert qu'une fois : deux confirmations
    /// du même jeton, même simultanées, n'en obtiennent qu'une.
    pub fn take(&self, id: &PendingId, sender: Sender, action: usize, field: &str) -> Option<Admitted> {
        let mut map = self.lock();
        let a = map.get(id)?;
        if a.sender != sender || a.action != action || a.field != field || a.at.elapsed() >= PENDING_LIFE {
            return None;
        }
        map.remove(id)
    }

    /// Envois en attente.
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Le jeton d'un envoi : `lingot-upload:<32 chiffres hexadécimaux>`.
pub fn token(id: &PendingId) -> String {
    let mut out = String::with_capacity(TOKEN_PREFIX.len() + 32);
    out.push_str(TOKEN_PREFIX);
    for b in id {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Lit un jeton, strictement : rien d'autre que le préfixe et trente-deux
/// chiffres hexadécimaux minuscules.
pub fn parse_token(value: &str) -> Option<PendingId> {
    let hex = value.strip_prefix(TOKEN_PREFIX)?;
    if hex.len() != 32 || !hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut id = [0u8; 16];
    for (i, out) in id.iter_mut().enumerate() {
        *out = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(id)
}

/// Le module `upload`, servi sous un nom à empreinte, gardé pour toujours
/// et compressé une fois (comme `lingot-live`).
pub struct Script {
    pub path: String,
    pub etag: String,
    pub raw: hyper::body::Bytes,
    pub gzip: hyper::body::Bytes,
}

pub fn script() -> &'static Script {
    static S: std::sync::OnceLock<Script> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let js = lingot_ui::scripts::UPLOAD.as_bytes();
        let hash = format!("{:016x}", lingot_ui::sheet::fnv1a(js));
        Script {
            path: format!("/_lingot/upload.{hash}.js"),
            etag: format!("\"{hash}\""),
            raw: hyper::body::Bytes::from_static(js),
            gzip: hyper::body::Bytes::from(lingot_ui::gzip::gzip(js)),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Sender = Sender::Account(1);
    const B: Sender = Sender::Account(2);

    #[test]
    fn a_token_is_read_strictly() {
        let id = [0xa5u8; 16];
        let t = token(&id);
        assert_eq!(t, "lingot-upload:a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5");
        assert_eq!(parse_token(&t), Some(id));
        for bad in [
            "",
            "a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5",
            "lingot-upload:",
            "lingot-upload:A5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5",
            "lingot-upload:a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a",
            "lingot-upload:a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a",
            "lingot-upload:../../a5a5a5a5a5a5a5a5a5a5a5a5a5a",
            "lingot-upload: a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a",
        ] {
            assert_eq!(parse_token(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_admitted_upload_is_confirmed_once_by_its_sender_only() {
        let p = Pending::new();
        let id = [1u8; 16];
        assert_eq!(p.admit(id, A, 3, "doc", 100, "a.pdf", None, 1000), Ok(vec![]));
        // Un autre compte, une autre action, un autre champ : rien.
        assert_eq!(p.take(&id, B, 3, "doc"), None);
        assert_eq!(p.take(&id, A, 4, "doc"), None);
        assert_eq!(p.take(&id, A, 3, "other"), None);
        assert_eq!(p.take(&[9u8; 16], A, 3, "doc"), None);
        assert_eq!(p.len(), 1);
        let got = p.take(&id, A, 3, "doc").map(|a| (a.size, a.name));
        assert_eq!(got, Some((100, "a.pdf".to_string())));
        // Une seconde confirmation du même jeton n'obtient rien.
        assert_eq!(p.take(&id, A, 3, "doc"), None);
        assert!(p.is_empty());
    }

    #[test]
    fn pending_bytes_are_bounded_per_sender() {
        let p = Pending::new();
        assert!(p.admit([1; 16], A, 0, "a", 600, "x", None, 1000).is_ok());
        // Le même envoyeur, un autre champ : la somme dépasse.
        assert_eq!(p.admit([2; 16], A, 0, "b", 500, "x", None, 1000), Err(Busy));
        // Un autre envoyeur a sa propre borne.
        assert!(p.admit([3; 16], B, 0, "b", 500, "x", None, 1000).is_ok());
        // Le même champ : le nouvel envoi remplace l'ancien, dont le nom est
        // rendu pour retirer son objet d'attente.
        assert_eq!(p.admit([4; 16], A, 0, "a", 900, "x", None, 1000), Ok(vec![[1; 16]]));
        assert_eq!(p.take(&[1; 16], A, 0, "a"), None);
        // Un refus ne compte pas d'octets et n'a pas d'objet à retirer.
        assert!(
            p.admit([5; 16], A, 0, "c", 9999, "x", Some("file_too_large"), 1000)
                .is_ok()
        );
        assert_eq!(p.admit([6; 16], A, 0, "c", 50, "x", None, 1000), Ok(vec![]));
        let refused = p.take(&[5; 16], A, 0, "c");
        assert_eq!(refused, None, "replaced by the later admission of the same field");
    }
}

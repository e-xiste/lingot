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

use std::collections::{HashSet, VecDeque};

/// Durée de vie d'un message, en secondes.
pub(crate) const TTL_SECS: i64 = 60;

/// Messages lus retenus au plus en même temps (une minute de messages) ;
/// au-delà, un message de plus n'est pas affiché : l'usage unique ne cède
/// jamais.
const SEEN_MAX: usize = 200_000;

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

/// Aléas des messages déjà lus, jusqu'à leur échéance.
#[derive(Default)]
pub(crate) struct Seen {
    nonces: HashSet<String>,
    /// (échéance, aléa), dans l'ordre de lecture.
    order: VecDeque<(i64, String)>,
}

impl Seen {
    /// Lit un message signé : rend ses enregistrements (sans `t` ni `n`) si
    /// son échéance n'est pas passée et s'il n'a jamais été lu, et le
    /// marque lu.
    pub(crate) fn open(&mut self, payload: &str, now_secs: i64) -> Option<Vec<(String, String)>> {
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
        while let Some((at, _)) = self.order.front()
            && *at < now_secs
        {
            if let Some((_, n)) = self.order.pop_front() {
                self.nonces.remove(&n);
            }
        }
        let nonce = std::mem::take(&mut all[1].1);
        if nonce.is_empty() || self.nonces.contains(&nonce) || self.nonces.len() >= SEEN_MAX {
            return None;
        }
        self.nonces.insert(nonce.clone());
        self.order.push_back((expires, nonce));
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
            seen.open(&sealed, 1_010).unwrap(),
            [("e".to_string(), "taken".to_string())]
        );
        assert_eq!(seen.open(&sealed, 1_011), None);
        // Échu, ou émis dans le futur.
        let other = seal(&body, 1_000, "def");
        assert_eq!(seen.open(&other, 1_061), None);
        assert_eq!(seen.open(&other, 998), None);
        assert!(seen.open(&other, 1_060).is_some());
        // Sans instant ni aléa : refusé.
        assert_eq!(seen.open(&body, 1_000), None);
        assert_eq!(seen.open(&seal(&body, 1_000, ""), 1_000), None);
        // Les aléas échus sont oubliés.
        assert_eq!(seen.open(&seal(&body, 5_000, "ghi"), 5_000).unwrap().len(), 1);
        assert_eq!(seen.nonces.len(), 1);
    }
}

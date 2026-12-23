//! Curseurs signés (rapport n° 48, 9 décembre 2026).
//!
//! Le moteur rend comme curseur la clé d'index de la dernière ligne émise.
//! Laissée telle quelle, elle se forge : un curseur placé où l'on veut dans
//! un index de tri faisait lire les lignes cachées jusqu'à la prochaine
//! ligne visible, et le budget de lecture (`too_costly`) disait s'il y en
//! avait plus de N (oracle d'existence). Le serveur signe donc chaque
//! curseur qu'il rend, et refuse tout curseur qu'il n'a pas signé pour la
//! même lecture.
//!
//! Format : `base64url(clé ‖ étiquette)`, sans remplissage. L'étiquette est
//! HMAC-SHA-256 tronqué à 16 octets, sous une clé tirée de celle du serveur
//! (`HMAC(secret, "lingot\0cursor")`), sur : la vue déclarée (son nom), la
//! clé de tri (`""` pour l'ordre écrit), les arguments de la vue (filtres,
//! hors `cursor` et `limit`) et la clé d'index. La taille de page n'en fait
//! pas partie : un curseur reste valable quand `limit` change.
//!
//! Page précédente (tranche 4, 9 décembre 2026) : un curseur « avant »
//! désigne la première ligne montrée, et se lit à rebours. Son étiquette
//! porte un champ de plus (`before`), si bien qu'un curseur « après » ne
//! s'ouvre jamais comme « avant » ni l'inverse. Le format ne change pas :
//! les curseurs suivants déjà donnés restent valables.

use lingot_check::ir::Value;
use lingot_exec::auth;

/// Octets de l'étiquette (128 bits).
pub const TAG: usize = 16;

/// La clé des curseurs, tirée de celle du serveur.
#[derive(Clone)]
pub struct CursorKey([u8; 32]);

impl CursorKey {
    pub fn new(secret: &[u8]) -> CursorKey {
        CursorKey(auth::hmac_sha256(secret, b"lingot\0cursor"))
    }

    /// La clé des curseurs d'une version des index (rapport n° 79, m2) :
    /// la clé d'index d'un curseur ne vaut que dans l'index qui l'a donnée.
    /// Une migration qui change un index (l'ordre d'un tri) change donc la
    /// clé, et un curseur d'avant rend `invalid_cursor` au lieu de reprendre
    /// à une position qui ne veut plus rien dire.
    pub fn for_indexes(&self, fingerprint: u64) -> CursorKey {
        let mut m = b"lingot\0indexes\0".to_vec();
        m.extend_from_slice(&fingerprint.to_be_bytes());
        CursorKey(auth::hmac_sha256(&self.0, &m))
    }

    /// La clé des curseurs d'un navigateur (issue #5) : un curseur d'une vue
    /// qui dépend de l'appelant ne s'ouvre pas pour un autre navigateur.
    pub fn for_visitor(&self, visitor: Option<&str>) -> CursorKey {
        let mut m = b"lingot\0visitor\0".to_vec();
        match visitor {
            None => m.push(0),
            Some(v) => {
                m.push(1);
                m.extend_from_slice(v.as_bytes());
            }
        }
        CursorKey(auth::hmac_sha256(&self.0, &m))
    }

    /// La clé des curseurs d'un lecteur (rapport n° 49, M1) : `None` pour un
    /// appelant anonyme (ou l'opérateur). Elle sert les vues dont le résultat
    /// dépend de la session (`View::reads_session`) : un curseur donné à un
    /// utilisateur ne s'ouvre pas pour un autre. Les vues qui n'en dépendent
    /// pas gardent la clé commune, et leurs liens se partagent.
    pub fn for_reader(&self, user: Option<u64>) -> CursorKey {
        let mut m = b"lingot\0reader\0".to_vec();
        match user {
            None => m.push(0),
            Some(u) => {
                m.push(1);
                m.extend_from_slice(&u.to_be_bytes());
            }
        }
        CursorKey(auth::hmac_sha256(&self.0, &m))
    }

    fn tag(&self, view: &str, sort: &str, args: &[Value], key: &[u8], before: bool) -> [u8; 32] {
        let mut m = Vec::with_capacity(80 + view.len() + key.len());
        put(&mut m, view.as_bytes());
        put(&mut m, sort.as_bytes());
        m.extend_from_slice(&(args.len() as u32).to_be_bytes());
        for a in args {
            value(&mut m, a);
        }
        put(&mut m, key);
        // Un champ de plus, préfixé par sa longueur comme les autres :
        // l'encodage reste injectif entre les deux sens.
        if before {
            put(&mut m, b"before");
        }
        auth::hmac_sha256(&self.0, &m)
    }

    fn seal_dir(&self, view: &str, sort: &str, args: &[Value], raw: &str, before: bool) -> Option<String> {
        let mut key = auth::b64_decode_max(raw, auth::CURSOR_MAX)?;
        let tag = self.tag(view, sort, args, &key, before);
        key.extend_from_slice(&tag[..TAG]);
        Some(auth::b64_encode(&key))
    }

    /// Signe le curseur suivant rendu par le moteur (`base64url(clé)`).
    pub fn seal(&self, view: &str, sort: &str, args: &[Value], raw: &str) -> Option<String> {
        self.seal_dir(view, sort, args, raw, false)
    }

    /// Signe le curseur de la page précédente rendu par le moteur.
    pub fn seal_before(&self, view: &str, sort: &str, args: &[Value], raw: &str) -> Option<String> {
        self.seal_dir(view, sort, args, raw, true)
    }

    fn open_dir(&self, view: &str, sort: &str, args: &[Value], token: &str, before: bool) -> Option<String> {
        let bytes = auth::b64_decode_max(token, auth::CURSOR_MAX)?;
        if bytes.len() <= TAG {
            return None;
        }
        let (key, tag) = bytes.split_at(bytes.len() - TAG);
        let want = self.tag(view, sort, args, key, before);
        auth::ct_eq(&want[..TAG], tag).then(|| auth::b64_encode(key))
    }

    /// Le curseur du moteur (`base64url(clé)`) d'un curseur suivant signé
    /// pour cette lecture ; `None` s'il est mal formé ou signé pour une
    /// autre, ou si c'est un curseur de page précédente.
    pub fn open(&self, view: &str, sort: &str, args: &[Value], token: &str) -> Option<String> {
        self.open_dir(view, sort, args, token, false)
    }

    /// Comme [`CursorKey::open`], en admettant aussi un curseur de page
    /// précédente : celui-ci revient précédé de [`lingot_exec::BEFORE`],
    /// que le moteur lit à rebours.
    pub fn open_either(&self, view: &str, sort: &str, args: &[Value], token: &str) -> Option<String> {
        self.open(view, sort, args, token).or_else(|| {
            self.open_dir(view, sort, args, token, true)
                .map(|raw| format!("{}{raw}", lingot_exec::BEFORE))
        })
    }
}

/// Longueur puis octets : l'encodage reste injectif.
fn put(m: &mut Vec<u8>, b: &[u8]) {
    m.extend_from_slice(&(b.len() as u64).to_be_bytes());
    m.extend_from_slice(b);
}

/// Une valeur d'argument, étiquetée par son type.
fn value(m: &mut Vec<u8>, v: &Value) {
    match v {
        Value::Null => m.push(0),
        Value::Id(n) => {
            m.push(1);
            m.extend_from_slice(&n.to_be_bytes());
        }
        Value::Int(n) => {
            m.push(2);
            m.extend_from_slice(&n.to_be_bytes());
        }
        Value::Bool(b) => m.extend_from_slice(&[3, *b as u8]),
        Value::Text(t) => {
            m.push(4);
            put(m, t.as_bytes());
        }
        Value::Date(d) => {
            m.push(5);
            m.extend_from_slice(&d.to_be_bytes());
        }
        Value::Ts(t) => {
            m.push(6);
            m.extend_from_slice(&t.to_be_bytes());
        }
        Value::Enum(e) => m.extend_from_slice(&[7, *e]),
        // Ni liste ni fichier ne sont des arguments de vue ; par prudence,
        // leur forme de débogage.
        other => {
            m.push(8);
            put(m, format!("{other:?}").as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rapport n° 79, m2 : un curseur donné avant une migration qui change
    /// les index ne s'ouvre plus après ; il ne reprend jamais à une position
    /// d'un autre index.
    #[test]
    fn a_cursor_opens_only_under_the_indexes_that_gave_it() {
        let k = CursorKey::new(&[7; 32]);
        let raw = auth::b64_encode(b"\x80\0\0\0\0\0\0\x05\0\0\0\0\0\0\0\x09");
        let before = k.for_indexes(1);
        let t = before.seal("items", "-score", &[], &raw).unwrap();
        assert_eq!(before.open("items", "-score", &[], &t).as_deref(), Some(raw.as_str()));
        assert_eq!(k.for_indexes(2).open("items", "-score", &[], &t), None);
        assert_eq!(
            k.for_indexes(1).for_reader(Some(3)).open("items", "-score", &[], &t),
            None
        );
    }

    #[test]
    fn a_sealed_cursor_opens_only_for_its_own_read() {
        let k = CursorKey::new(&[7; 32]);
        let raw = auth::b64_encode(b"\x80\0\0\0\0\0\0\x05\0\0\0\0\0\0\0\x09");
        let args = [Value::Text("abc".into()), Value::Null];
        let t = k.seal("items", "-score", &args, &raw).unwrap();
        assert_eq!(k.open("items", "-score", &args, &t).as_deref(), Some(raw.as_str()));
        // Une autre vue, un autre tri, un autre filtre, une autre clé du
        // serveur : refusé.
        assert_eq!(k.open("items2", "-score", &args, &t), None);
        assert_eq!(k.open("items", "score", &args, &t), None);
        assert_eq!(k.open("items", "", &args, &t), None);
        assert_eq!(
            k.open("items", "-score", &[Value::Text("abd".into()), Value::Null], &t),
            None
        );
        assert_eq!(k.open("items", "-score", &[Value::Text("abc".into())], &t), None);
        assert_eq!(CursorKey::new(&[8; 32]).open("items", "-score", &args, &t), None);
        // Le curseur nu (l'ancien format), forgé ou tronqué : refusé.
        assert_eq!(k.open("items", "-score", &args, &raw), None);
        assert_eq!(k.open("items", "-score", &args, &t[..t.len() - 1]), None);
        assert_eq!(k.open("items", "-score", &args, ""), None);
        assert_eq!(k.open("items", "-score", &args, "!!!"), None);
        // Tranche 4 : un curseur « avant » ne s'ouvre que par `open_either`,
        // marqué ; un curseur « après » ne devient jamais « avant ».
        let b = k.seal_before("items", "-score", &args, &raw).unwrap();
        assert_ne!(b, t);
        assert_eq!(b.len(), t.len());
        assert_eq!(k.open("items", "-score", &args, &b), None);
        assert_eq!(
            k.open_either("items", "-score", &args, &b),
            Some(format!("{}{raw}", lingot_exec::BEFORE))
        );
        assert_eq!(
            k.open_either("items", "-score", &args, &t).as_deref(),
            Some(raw.as_str())
        );
        assert_eq!(k.open_either("items", "score", &args, &b), None);
        assert_eq!(k.open_either("items2", "-score", &args, &b), None);
        assert_eq!(CursorKey::new(&[8; 32]).open_either("items", "-score", &args, &b), None);
        // Une valeur ne se confond pas avec une autre de même texte.
        assert_ne!(
            k.seal("v", "", &[Value::Int(1)], &raw),
            k.seal("v", "", &[Value::Id(1)], &raw)
        );
        // 16 octets de clé : 32 octets signés, 43 caractères.
        assert_eq!(t.len(), 43);
    }

    #[test]
    fn rapport_49_a_reader_key_opens_only_its_reader_cursors() {
        let k = CursorKey::new(&[7; 32]);
        let raw = auth::b64_encode(b"\x80\0\0\0\0\0\0\x05\0\0\0\0\0\0\0\x09");
        let a = k.for_reader(Some(1));
        let t = a.seal("feed", "score", &[], &raw).unwrap();
        assert_eq!(a.open("feed", "score", &[], &t).as_deref(), Some(raw.as_str()));
        assert_eq!(
            k.for_reader(Some(1)).open("feed", "score", &[], &t).as_deref(),
            Some(raw.as_str())
        );
        // Un autre utilisateur, un anonyme, la clé commune : refusé.
        assert_eq!(k.for_reader(Some(2)).open("feed", "score", &[], &t), None);
        assert_eq!(k.for_reader(None).open("feed", "score", &[], &t), None);
        assert_eq!(k.open("feed", "score", &[], &t), None);
        assert_eq!(a.open_either("feed", "score", &[], &t).as_deref(), Some(raw.as_str()));
        assert_eq!(k.for_reader(Some(2)).open_either("feed", "score", &[], &t), None);
        // Un curseur de la clé commune ne s'ouvre pas sous celle d'un lecteur.
        let p = k.seal("feed", "score", &[], &raw).unwrap();
        assert_eq!(a.open("feed", "score", &[], &p), None);
        // Même format, même longueur.
        assert_eq!(t.len(), p.len());
    }

    /// Mesure (rapport n° 48) : `cargo test --release -p lingot-web --lib
    /// cursor_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn cursor_cost() {
        let k = CursorKey::new(&[7; 32]);
        let args = [Value::Text("abc".into()), Value::Null, Value::Int(3)];
        for len in [16usize, 64, 256] {
            let raw = auth::b64_encode(&vec![9u8; len]);
            let n = 200_000;
            let t0 = std::time::Instant::now();
            let mut tok = String::new();
            for _ in 0..n {
                tok = k.seal("countries_list", "-name", &args, &raw).unwrap();
            }
            let seal = t0.elapsed().as_nanos() / n;
            let t0 = std::time::Instant::now();
            for _ in 0..n {
                assert!(k.open("countries_list", "-name", &args, &tok).is_some());
            }
            let open = t0.elapsed().as_nanos() / n;
            eprintln!(
                "key {len} B: {} -> {} chars, seal {seal} ns, open {open} ns",
                raw.len(),
                tok.len()
            );
        }
    }
}

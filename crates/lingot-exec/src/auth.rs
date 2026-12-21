//! Authentification : mots de passe (Argon2id), sessions, jetons d'API,
//! primitives (aléa, SHA-256, HMAC, base64 d'URL).
//!
//! Ni le mot de passe ni son hachage ne sont lisibles depuis la source
//! Lingot : ils vivent dans un arbre que seul ce module ouvre.

use crate::eval::ExecError;
use argon2::{Algorithm, Argon2, Block, Params, Version};
use lingot_check::ir::{Schema, Value};
use lingot_store::rows::id_key;
use lingot_store::schema::{
    TABLE_AUTH_USER, TREE_AUTH_PW, TREE_AUTH_SESSIONS, TREE_AUTH_TOKENS, TREE_AUTH_TOKENS_BY_USER, TREE_META,
};
use lingot_store::{Reader, StoreError, WriteError, WriteTx, encode_key_part, insert_row};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// Durée de vie d'une session par défaut : trente jours.
pub const SESSION_MICROS: i64 = 30 * 24 * 3600 * 1_000_000;

/// Durée de vie d'une session de l'application servie (`[auth]
/// session_days`, issue #6), réglée au chargement du programme.
static SESSION_LIFE: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(SESSION_MICROS);

/// Règle la durée de vie des sessions, en jours.
pub fn set_session_days(days: u32) {
    SESSION_LIFE.store(
        i64::from(days) * 24 * 3600 * 1_000_000,
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// Durée de vie d'une session, en microsecondes.
pub fn session_micros() -> i64 {
    SESSION_LIFE.load(std::sync::atomic::Ordering::Relaxed)
}

// Paramètres Argon2id : ceux par défaut de la crate (19 Mio, 2 passes, 1 fil),
// le minimum conseillé par l'OWASP.
const M_COST: u32 = 19 * 1024;
const T_COST: u32 = 2;
const P_COST: u32 = 1;

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    // Sans source d'aléa, aucun secret ne peut être créé : mieux vaut s'arrêter.
    getrandom::fill(&mut b).expect("no system randomness");
    b
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

/// HMAC-SHA-256 (RFC 2104).
pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&sha256(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(k.map(|b| b ^ 0x36));
    inner.update(msg);
    let mut outer = Sha256::new();
    outer.update(k.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

/// Comparaison en temps constant.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64 d'URL, sans remplissage.
pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n =
            (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..=chunk.len() {
            out.push(B64[(n >> (18 - 6 * i)) as usize & 63] as char);
        }
    }
    out
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    b64_decode_max(s, 4096)
}

/// Un curseur porte la clé d'index de la dernière ligne lue : un texte trié
/// long l'allonge d'autant. Sa borne est celle d'une ligne de requête.
pub const CURSOR_MAX: usize = 64 * 1024;

pub fn b64_decode_max(s: &str, max: usize) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    if b.len() % 4 == 1 || b.len() > max {
        return None;
    }
    let mut out = Vec::with_capacity(b.len() * 3 / 4);
    for chunk in b.chunks(4) {
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            let v = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'-' => 62,
                b'_' => 63,
                _ => return None,
            };
            n |= (v as u32) << (18 - 6 * i);
        }
        for i in 0..chunk.len() - 1 {
            out.push((n >> (16 - 8 * i)) as u8);
        }
    }
    // Forme canonique seulement : un curseur n'a qu'une écriture.
    (b64_encode(&out) == s).then_some(out)
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok())
        .collect()
}

/// Octets au-dessus desquels l'allocateur du système (glibc) prend toujours
/// une allocation à part et la rend au système dès qu'elle est libérée : le
/// plus haut que puisse monter son seuil, 32 Mio.
const RETURNED_ABOVE: usize = 32 << 20;

/// Mémoire de travail d'un hachage au coût nominal (19 Mio), gardée pour le
/// suivant : une seule. Mesures du 15 décembre 2026 : sans rien garder, une
/// connexion passe de 19 à 34 ms (19 Mio de pages neuves à chaque fois) ;
/// en laissant faire l'allocateur, huit connexions simultanées laissaient
/// 96 Mo au processus pour toujours. Un hachage qui trouve la place prise
/// réserve la sienne au-dessus de `RETURNED_ABOVE` : elle est rendue à la
/// fin. Le processus garde donc 19 Mio, quel que soit le nombre de cœurs.
static SPARE: std::sync::Mutex<Option<Vec<Block>>> = std::sync::Mutex::new(None);

fn argon(m: u32, t: u32, p: u32, pw: &[u8], salt: &[u8]) -> Option<[u8; 32]> {
    let params = Params::new(m, t, p, Some(32)).ok()?;
    let n = params.block_count();
    // Un coût réduit (import) travaille dans 1 Mio : l'allocateur suffit.
    let large = n * Block::SIZE >= 8 << 20;
    let kept = if large {
        SPARE.lock().ok().and_then(|mut s| s.take()).filter(|b| b.len() == n)
    } else {
        None
    };
    let mut blocks = match kept {
        Some(b) => b,
        None => {
            let room = if large {
                n.max(RETURNED_ABOVE / Block::SIZE + 1)
            } else {
                n
            };
            let mut b: Vec<Block> = Vec::with_capacity(room);
            b.resize(n, Block::new());
            b
        }
    };
    let mut out = [0u8; 32];
    let done = Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into_with_memory(
        pw,
        salt,
        &mut out,
        &mut blocks[..],
    );
    if large
        && let Ok(mut spare) = SPARE.lock()
        && spare.is_none()
    {
        *spare = Some(blocks);
    }
    done.ok()?;
    Some(out)
}

/// Hache un mot de passe. Coûteux (dizaines de millisecondes) : à appeler
/// hors du fil d'écriture et hors des tâches asynchrones.
pub fn hash_password(pw: &str) -> String {
    hash_at(pw, M_COST, T_COST)
}

fn hash_at(pw: &str, m: u32, t: u32) -> String {
    let salt: [u8; 16] = random_bytes();
    let h = argon(m, t, P_COST, pw.as_bytes(), &salt).expect("argon2 parameters are valid");
    format!("argon2id${m}${t}${P_COST}${}${}", hex(&salt), hex(&h))
}

// Coût réduit d'un import déclaré `[auth] import_password_cost = "reduced"`
// (15 décembre 2026) : 1 Mio, une passe, soit environ 1/40 du coût nominal.
// Le hachage porte ses paramètres : il se vérifie comme un autre, et la
// première connexion réussie le remplace par un hachage au coût nominal
// (`needs_rehash`).
const IMPORT_M_COST: u32 = 1024;
const IMPORT_T_COST: u32 = 1;

/// Hache un mot de passe au coût réduit d'un import déclaré. Jamais pour une
/// inscription ni pour un changement de mot de passe.
pub fn hash_password_for_import(pw: &str) -> String {
    hash_at(pw, IMPORT_M_COST, IMPORT_T_COST)
}

/// Vrai si ce hachage a été calculé sous le coût nominal (import à coût
/// réduit, ou coût relevé depuis) : la connexion qui le vérifie le refait.
pub fn needs_rehash(stored: &str) -> bool {
    let mut parts = stored.split('$');
    match (
        parts.next(),
        parts.next().map(str::parse::<u32>),
        parts.next().map(str::parse::<u32>),
    ) {
        (Some("argon2id"), Some(Ok(m)), Some(Ok(t))) => m < M_COST || t < T_COST,
        _ => false,
    }
}

/// Remplace le hachage `checked` du compte par `new`, calculé du même mot de
/// passe au coût nominal. Rien si le hachage a changé entre-temps. Les
/// sessions restent ouvertes : le mot de passe est le même.
pub fn rehash(w: &WriteTx, user: u64, checked: &str, new: &str) -> Result<(), ExecError> {
    if password_hash(w, user)?.as_deref() == Some(checked) {
        w.put(TREE_AUTH_PW, &id_key(user), new.as_bytes())?;
    }
    Ok(())
}

pub fn verify_password(pw: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    let [alg, m, t, p, salt, hash] = parts.as_slice() else {
        return false;
    };
    let (Ok(m), Ok(t), Ok(p), Some(salt), Some(hash)) = (m.parse(), t.parse(), p.parse(), unhex(salt), unhex(hash))
    else {
        return false;
    };
    if *alg != "argon2id" {
        return false;
    }
    match argon(m, t, p, pw.as_bytes(), &salt) {
        Some(h) => ct_eq(&h, &hash),
        None => false,
    }
}

/// Forme admise d'une adresse : `local@domaine`, sans espace ni caractère de
/// contrôle, 254 octets au plus. L'adresse est déjà en minuscules.
pub fn valid_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    email.len() <= 254
        && !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && email.chars().all(|c| !c.is_whitespace() && !c.is_control())
}

/// Contrôle une inscription et rend l'adresse en minuscules. Codes :
/// `email_invalid`, `password_too_short`.
pub fn check_signup(email: &str, password: &str, min_len: usize) -> Result<String, ExecError> {
    let email = email.trim().to_lowercase();
    if !valid_email(&email) {
        return Err(ExecError::Failed("email_invalid".into()));
    }
    if password.chars().count() < min_len {
        return Err(ExecError::Failed("password_too_short".into()));
    }
    Ok(email)
}

/// Identifiant de l'utilisateur qui porte cette adresse (en minuscules).
pub fn find_user(r: &impl Reader, schema: &Schema, email: &str) -> Result<Option<u64>, ExecError> {
    let t = &schema.tables[TABLE_AUTH_USER];
    let Some(idx) = t
        .indexes
        .iter()
        .find(|i| i.unique && i.cols.len() == 1 && i.cols[0].col == 1)
    else {
        return Ok(None);
    };
    let mut key = Vec::new();
    encode_key_part(&mut key, &idx.cols[0], &Value::text(email));
    let mut buf = Vec::new();
    if r.get(idx.tree, &key, &mut buf)? && buf.len() == 8 {
        let mut a = [0u8; 8];
        a.copy_from_slice(&buf);
        return Ok(Some(u64::from_be_bytes(a)));
    }
    Ok(None)
}

/// Hachage enregistré d'un utilisateur.
pub fn password_hash(r: &impl Reader, user: u64) -> Result<Option<String>, ExecError> {
    let mut buf = Vec::new();
    if r.get(TREE_AUTH_PW, &id_key(user), &mut buf)? {
        return Ok(String::from_utf8(buf).ok());
    }
    Ok(None)
}

/// Crée un utilisateur. `email` est en minuscules et valide ; `hash` vient de
/// `hash_password`.
pub fn create_user(w: &WriteTx, schema: &Schema, email: &str, hash: &str, now: i64) -> Result<u64, ExecError> {
    let id = insert_user(w, schema, email, now)?;
    w.put(TREE_AUTH_PW, &id_key(id), hash.as_bytes())?;
    Ok(id)
}

/// Préfixe, dans `meta`, des liaisons d'un compte à une identité d'un
/// fournisseur OIDC (8 décembre 2026) : clé `auth:oidc:` + longueur de
/// l'émetteur (2 octets) + émetteur + `sub`, valeur : le compte (8 octets).
/// Ni arbre nouveau ni changement de format, comme l'index des sessions par
/// compte : un binaire plus ancien ignore ces clés, et un compte créé par un
/// fournisseur n'a pas de mot de passe (il ne s'y connecte pas).
const OIDC_LINK: &[u8] = b"auth:oidc:";

/// Longueur au plus d'un émetteur et d'un `sub` (OpenID Connect Core,
/// 2 : 255 caractères ASCII pour `sub`).
pub const OIDC_ID_MAX: usize = 255;

fn oidc_key(issuer: &str, sub: &str) -> Vec<u8> {
    let mut k = Vec::with_capacity(OIDC_LINK.len() + 2 + issuer.len() + sub.len());
    k.extend_from_slice(OIDC_LINK);
    k.extend_from_slice(&(issuer.len() as u16).to_be_bytes());
    k.extend_from_slice(issuer.as_bytes());
    k.extend_from_slice(sub.as_bytes());
    k
}

/// Le compte lié à l'identité (`issuer`, `sub`). Jamais par l'adresse.
pub fn oidc_user(r: &impl Reader, issuer: &str, sub: &str) -> Result<Option<u64>, ExecError> {
    if issuer.len() > OIDC_ID_MAX || sub.is_empty() || sub.len() > OIDC_ID_MAX {
        return Ok(None);
    }
    let mut buf = Vec::new();
    if r.get(TREE_META, &oidc_key(issuer, sub), &mut buf)?
        && let Ok(a) = <[u8; 8]>::try_from(buf.as_slice())
    {
        return Ok(Some(u64::from_be_bytes(a)));
    }
    Ok(None)
}

/// Crée un compte sans mot de passe lié à l'identité (`issuer`, `sub`), ou
/// rend celui qui lui est déjà lié (deux connexions simultanées d'une même
/// personne). `email` est en minuscules et valide ; prise par un autre
/// compte : `email_taken`, rien n'est écrit et aucune liaison n'est faite.
pub fn create_oidc_user(
    w: &WriteTx,
    schema: &Schema,
    issuer: &str,
    sub: &str,
    email: &str,
    now: i64,
) -> Result<u64, ExecError> {
    if issuer.len() > OIDC_ID_MAX || sub.is_empty() || sub.len() > OIDC_ID_MAX {
        return Err(ExecError::Failed("oidc_invalid".into()));
    }
    if let Some(user) = oidc_user(w, issuer, sub)? {
        return Ok(user);
    }
    let id = insert_user(w, schema, email, now)?;
    w.put(TREE_META, &oidc_key(issuer, sub), &id.to_be_bytes())?;
    Ok(id)
}

/// Insère la ligne d'`auth_user`, sans mot de passe.
fn insert_user(w: &WriteTx, schema: &Schema, email: &str, now: i64) -> Result<u64, ExecError> {
    let mark = w.mark();
    // À la seconde, comme `now()`.
    let mut vals = [
        Value::Null,
        Value::text(email),
        Value::Ts(now.div_euclid(1_000_000) * 1_000_000),
    ];
    match insert_row(w, schema, TABLE_AUTH_USER, &mut vals, false) {
        Ok(Some(id)) => Ok(id),
        Ok(None) | Err(WriteError::Unique(..)) => {
            w.rollback_to(mark)?;
            Err(ExecError::Failed("email_taken".into()))
        }
        Err(WriteError::Store(e)) => Err(ExecError::Store(e)),
        Err(_) => {
            w.rollback_to(mark)?;
            Err(ExecError::Failed("email_invalid".into()))
        }
    }
}

/// Ouvre une session et rend la valeur du cookie. Seule son empreinte est
/// stockée : une copie de la base ne donne aucune session.
///
/// Chaque session ouverte en examine `SWEEP_AT_LOGIN` autres et retire les
/// expirées : la purge suit le rythme des connexions. Un tour complet d'un
/// arbre de `S` sessions prend au plus `S / 4` connexions ; à rythme
/// constant, l'arbre ne dépasse donc pas quarante jours de connexions
/// (trente de validité, dix pour le tour), quel que soit ce rythme.
///
/// Un compte a au plus `MAX_SESSIONS_PER_USER` sessions ouvertes : au-delà,
/// la plus ancienne est fermée (rapport n° 36, BA).
pub fn create_session(w: &WriteTx, user: u64, now: i64) -> Result<String, ExecError> {
    let id: [u8; 32] = random_bytes();
    let token = b64_encode(&id);
    let hash = sha256(token.as_bytes());
    let mut val = [0u8; 16];
    val[..8].copy_from_slice(&user.to_be_bytes());
    val[8..].copy_from_slice(&now.to_be_bytes());
    w.put(TREE_AUTH_SESSIONS, &hash, &val)?;
    w.put(TREE_META, &by_user_key(user, now, &hash), &[])?;
    bound_sessions(w, user, now)?;
    sweep_sessions(w, now, SWEEP_AT_LOGIN)?;
    Ok(token)
}

/// Sessions ouvertes au plus par compte (rapport n° 36, BA). Au-delà, la
/// plus ancienne est fermée. Un compte ne peut donc pas, seul, ouvrir des
/// centaines de milliers de sessions (la limite de connexion ne compte que
/// les échecs) ; cinquante couvrent les navigateurs et appareils d'une
/// personne.
pub const MAX_SESSIONS_PER_USER: usize = 50;

/// Index des sessions par compte, dans `meta` (pas d'arbre de plus) : clé
/// `auth:su:` + compte + création + empreinte du jeton, valeur vide. Rangé
/// par compte puis par date : la plus ancienne vient la première.
const BY_USER: &[u8] = b"auth:su:";

fn by_user_key(user: u64, created: i64, hash: &[u8]) -> Vec<u8> {
    let mut k = Vec::with_capacity(BY_USER.len() + 16 + hash.len());
    k.extend_from_slice(BY_USER);
    k.extend_from_slice(&user.to_be_bytes());
    k.extend_from_slice(&created.to_be_bytes());
    k.extend_from_slice(hash);
    k
}

/// L'entrée d'index d'une session, d'après sa valeur (compte, création).
fn index_of(hash: &[u8], v: &[u8]) -> Option<Vec<u8>> {
    let user = u64::from_be_bytes(v.get(..8)?.try_into().ok()?);
    let created = i64::from_be_bytes(v.get(8..16)?.try_into().ok()?);
    (v.len() == 16).then(|| by_user_key(user, created, hash))
}

/// Les entrées d'index du compte `user`, de la plus ancienne à la plus
/// récente.
fn user_index(w: &WriteTx, user: u64) -> Result<Vec<Vec<u8>>, StoreError> {
    let mut lo = BY_USER.to_vec();
    lo.extend_from_slice(&user.to_be_bytes());
    let mut hi = BY_USER.to_vec();
    hi.extend_from_slice(&user.wrapping_add(1).to_be_bytes());
    let hi_bound = if user == u64::MAX {
        std::ops::Bound::Unbounded
    } else {
        std::ops::Bound::Excluded(hi.as_slice())
    };
    let mut keys = Vec::new();
    w.scan(
        TREE_META,
        std::ops::Bound::Included(lo.as_slice()),
        hi_bound,
        &mut |k, _| {
            keys.push(k.to_vec());
            Ok(true)
        },
    )?;
    Ok(keys)
}

/// Ferme les plus anciennes sessions du compte au-delà de
/// `MAX_SESSIONS_PER_USER`, et retire de l'index les entrées dont la session
/// n'existe plus (fermée, expirée, balayée).
fn bound_sessions(w: &WriteTx, user: u64, now: i64) -> Result<(), StoreError> {
    let mut live: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let mut buf = Vec::new();
    for k in user_index(w, user)? {
        let hash = k[BY_USER.len() + 16..].to_vec();
        if w.get(TREE_AUTH_SESSIONS, &hash, &mut buf)? && !session_expired(&buf, now) {
            live.push((k, hash));
        } else {
            w.del(TREE_META, &k)?;
        }
    }
    let over = live.len().saturating_sub(MAX_SESSIONS_PER_USER);
    for (k, hash) in live.into_iter().take(over) {
        w.del(TREE_AUTH_SESSIONS, &hash)?;
        w.del(TREE_META, &k)?;
    }
    Ok(())
}

/// Sessions examinées par le balayage à chaque session ouverte.
pub const SWEEP_AT_LOGIN: usize = 4;
/// Sessions examinées par le balayage de fond (purge périodique du serveur,
/// toutes les dix minutes) : quelques millisecondes du fil d'écriture.
pub const SWEEP_PASS: usize = 10_000;
/// Clé, dans `meta`, de la dernière session examinée par le balayage.
const SWEEP_KEY: &[u8] = b"auth:sessions:sweep";

/// Une session expirée : sa valeur a la forme connue, et elle a été créée il
/// y a plus de `SESSION_MICROS` (la règle de `session_user`). Une valeur
/// d'une autre forme n'est jamais retirée.
fn session_expired(v: &[u8], now: i64) -> bool {
    let Ok(created) = <[u8; 8]>::try_from(&v[8.min(v.len())..]) else {
        return false;
    };
    v.len() == 16 && now - i64::from_be_bytes(created) > session_micros()
}

/// Bilan d'un passage du balayage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sweep {
    pub examined: usize,
    pub removed: usize,
}

/// Balayage des sessions expirées. L'arbre est rangé par empreinte de jeton
/// (aléatoire) : ni par compte ni par date. Le balayage le parcourt donc
/// par tranches, dans l'ordre des clés, en reprenant après la dernière clé
/// examinée (gardée dans `meta`) ; arrivé au bout, il repart du début au
/// passage suivant. Un passage examine `budget` sessions au plus et ne
/// retire que les expirées.
pub fn sweep_sessions(w: &WriteTx, now: i64, budget: usize) -> Result<Sweep, StoreError> {
    if budget == 0 {
        return Ok(Sweep::default());
    }
    let mut cursor = Vec::new();
    let resumed = w.get(TREE_META, SWEEP_KEY, &mut cursor)?;
    let lo = if resumed {
        std::ops::Bound::Excluded(cursor.as_slice())
    } else {
        std::ops::Bound::Unbounded
    };
    let mut done = Sweep::default();
    let mut gone: Vec<Vec<u8>> = Vec::new();
    let mut index: Vec<Vec<u8>> = Vec::new();
    let mut last = Vec::new();
    w.scan(TREE_AUTH_SESSIONS, lo, std::ops::Bound::Unbounded, &mut |k, v| {
        done.examined += 1;
        if session_expired(v, now) {
            gone.push(k.to_vec());
            index.extend(index_of(k, v));
        }
        last.clear();
        last.extend_from_slice(k);
        Ok(done.examined < budget)
    })?;
    for k in &gone {
        w.del(TREE_AUTH_SESSIONS, k)?;
    }
    for k in &index {
        w.del(TREE_META, k)?;
    }
    done.removed = gone.len();
    if done.examined < budget {
        // Au bout de l'arbre : le passage suivant repart du début.
        if resumed {
            w.del(TREE_META, SWEEP_KEY)?;
        }
    } else {
        w.put(TREE_META, SWEEP_KEY, &last)?;
    }
    Ok(done)
}

pub fn session_user(r: &impl Reader, token: &str, now: i64) -> Result<Option<u64>, ExecError> {
    if token.len() != 43 {
        return Ok(None);
    }
    let mut buf = Vec::new();
    if !r.get(TREE_AUTH_SESSIONS, &sha256(token.as_bytes()), &mut buf)? || buf.len() != 16 {
        return Ok(None);
    }
    let (mut u, mut c) = ([0u8; 8], [0u8; 8]);
    u.copy_from_slice(&buf[..8]);
    c.copy_from_slice(&buf[8..]);
    if now - i64::from_be_bytes(c) > session_micros() {
        return Ok(None);
    }
    Ok(Some(u64::from_be_bytes(u)))
}

pub fn delete_session(w: &WriteTx, token: &str) -> Result<(), ExecError> {
    let hash = sha256(token.as_bytes());
    let mut v = Vec::new();
    if w.get(TREE_AUTH_SESSIONS, &hash, &mut v)?
        && let Some(k) = index_of(&hash, &v)
    {
        w.del(TREE_META, &k)?;
    }
    w.del(TREE_AUTH_SESSIONS, &hash)?;
    Ok(())
}

/// Ferme toutes les sessions d'un compte. Les sessions ne sont indexées que
/// par l'empreinte de leur jeton : l'arbre est parcouru en entier. Rare (un
/// changement de mot de passe), et sans coût pour les requêtes ordinaires.
pub fn close_sessions(w: &WriteTx, user: u64) -> Result<u64, ExecError> {
    let mut keys: Vec<Vec<u8>> = Vec::new();
    let who = user.to_be_bytes();
    w.scan(
        TREE_AUTH_SESSIONS,
        std::ops::Bound::Unbounded,
        std::ops::Bound::Unbounded,
        &mut |k, v| {
            if v.len() == 16 && v[..8] == who {
                keys.push(k.to_vec());
            }
            Ok(true)
        },
    )?;
    for k in &keys {
        w.del(TREE_AUTH_SESSIONS, k)?;
    }
    for k in user_index(w, user)? {
        w.del(TREE_META, &k)?;
    }
    Ok(keys.len() as u64)
}

/// Remplace le mot de passe d'un compte et ferme toutes ses sessions ; ses
/// jetons d'API restent valables. `hash` vient de `hash_password`. Compte
/// inexistant : code `not_found`, rien n'est écrit.
pub fn set_password(w: &WriteTx, schema: &Schema, user: u64, hash: &str) -> Result<(), ExecError> {
    if !w.contains(schema.tables[TABLE_AUTH_USER].tree, &id_key(user))? {
        return Err(ExecError::Failed("not_found".into()));
    }
    w.put(TREE_AUTH_PW, &id_key(user), hash.as_bytes())?;
    close_sessions(w, user)?;
    Ok(())
}

/// Jeton imprévisible pour la source (`random_token()`) : 32 octets d'aléa
/// du système, en base64 d'URL sans remplissage, soit 43 caractères. Même
/// source que les jetons de session et d'API.
pub fn random_token() -> String {
    b64_encode(&random_bytes::<32>())
}

/// Code à `digits` chiffres décimaux pour la source (`random_code(n)`),
/// zéros de tête gardés. Même source d'aléa que `random_token()` ; chaque
/// chiffre est uniforme : un octet de 250 à 255 est rejeté, sans quoi 0 à 5
/// sortiraient plus souvent.
pub fn random_code(digits: u8) -> String {
    let mut out = String::with_capacity(digits as usize);
    while out.len() < digits as usize {
        for b in random_bytes::<32>() {
            if b < 250 && out.len() < digits as usize {
                out.push(char::from(b'0' + b % 10));
            }
        }
    }
    out
}

/// Crée un jeton d'API et le rend. Il n'est montré qu'ici : seule son
/// empreinte SHA-256 est stockée.
pub fn create_token(w: &WriteTx, user: u64, label: &str) -> Result<String, ExecError> {
    ensure_token_index(w)?;
    let id: [u8; 32] = random_bytes();
    let token = format!("lgt_{}", b64_encode(&id));
    let hash = sha256(token.as_bytes());
    let who = user.to_be_bytes();
    let mut val = who.to_vec();
    val.extend_from_slice(label.as_bytes());
    w.put(TREE_AUTH_TOKENS, &hash, &val)?;
    w.put(TREE_AUTH_TOKENS_BY_USER, &[&who[..], &hash[..]].concat(), &[])?;
    Ok(token)
}

/// Marque que l'index des jetons par compte a été bâti par ce binaire. Elle
/// vit dans l'index lui-même, sous une clé plus courte que toute entrée (huit
/// octets de compte et trente-deux d'empreinte).
const TOKENS_INDEX_MARK: &[u8] = b"format";
const TOKENS_FORMAT: u8 = 1;

/// Tient l'index des jetons par compte (`auth/tokens/by-user` : le compte,
/// puis l'empreinte du jeton). Il est juste quand il porte sa marque et
/// autant d'entrées que l'arbre des jetons (plus la marque) : deux comptes
/// immédiats, sans parcours. Sinon il est refait : base d'avant l'index, ou
/// binaire plus ancien passé depuis, qui a pu vider l'index ou créer des
/// jetons sans entrée. Aucun binaire ne retire un jeton sans retirer son
/// entrée, de sorte qu'un jeton ajouté à l'insu de l'index change toujours
/// les comptes. Ne repose sur aucune marque extérieure (modèle, `meta`) :
/// une marque se laisse tromper par une migration, un arrêt brutal entre
/// deux transactions ou un binaire qui n'écrit pas de modèle (rapport
/// n° 27).
fn ensure_token_index(w: &WriteTx) -> Result<(), ExecError> {
    let mut buf = Vec::new();
    if w.get(TREE_AUTH_TOKENS_BY_USER, TOKENS_INDEX_MARK, &mut buf)?
        && buf == [TOKENS_FORMAT]
        && w.len(TREE_AUTH_TOKENS_BY_USER)? == w.len(TREE_AUTH_TOKENS)? + 1
    {
        return Ok(());
    }
    let mut keys: Vec<Vec<u8>> = Vec::new();
    w.scan(
        TREE_AUTH_TOKENS,
        std::ops::Bound::Unbounded,
        std::ops::Bound::Unbounded,
        &mut |k, v| {
            // Une valeur trop courte pour porter un compte (base abîmée ou
            // forgée) est rangée sous le compte 0, qui n'existe pas : elle
            // compte, et l'index ne se refait pas à chaque écriture
            // (contre-essai n° 27, N1). Elle ne se révoque pas.
            let who = v.get(..8).unwrap_or(&[0u8; 8]);
            keys.push([who, k].concat());
            Ok(true)
        },
    )?;
    // Hors du journal d'annulation : l'index est refait d'après ce que la
    // base contient déjà, que l'écriture en cours aboutisse ou soit défaite.
    // Vidé d'abord : une entrée dont le jeton n'existe plus fausserait les
    // comptes.
    w.clear(TREE_AUTH_TOKENS_BY_USER)?;
    for k in &keys {
        w.put_raw(TREE_AUTH_TOKENS_BY_USER, k, &[])?;
    }
    w.put_raw(TREE_AUTH_TOKENS_BY_USER, TOKENS_INDEX_MARK, &[TOKENS_FORMAT])?;
    Ok(())
}

/// Révoque les jetons d'API d'un compte : ceux dont le libellé est `label`,
/// tous si `label` est `None`. Rend leur nombre. Seules les entrées du compte
/// sont lues (index par compte), jamais l'arbre des jetons en entier.
pub fn revoke_tokens(w: &WriteTx, user: u64, label: Option<&str>) -> Result<u64, ExecError> {
    ensure_token_index(w)?;
    let who = user.to_be_bytes();
    let mut keys: Vec<Vec<u8>> = Vec::new();
    // Les clés du compte : celles qui commencent par ses huit octets.
    w.scan(
        TREE_AUTH_TOKENS_BY_USER,
        std::ops::Bound::Included(&who[..]),
        std::ops::Bound::Unbounded,
        &mut |k, _| {
            // Quarante octets : la marque de l'index, plus courte, n'en est pas.
            let mine = k.len() == 40 && k.starts_with(&who);
            if mine {
                keys.push(k.to_vec());
            }
            Ok(mine)
        },
    )?;
    let mut revoked = 0;
    let mut val = Vec::new();
    for k in &keys {
        let hash = &k[8..];
        // Le libellé vit dans l'arbre des jetons, après le compte.
        let known = w.get(TREE_AUTH_TOKENS, hash, &mut val)? && val.len() >= 8 && val[..8] == who;
        if known && label.is_some_and(|l| l.as_bytes() != &val[8..]) {
            continue;
        }
        // Une entrée d'index sans jeton n'a plus lieu d'être.
        w.del(TREE_AUTH_TOKENS_BY_USER, k)?;
        if known {
            w.del(TREE_AUTH_TOKENS, hash)?;
            revoked += 1;
        }
    }
    Ok(revoked)
}

/// Révoque les jetons d'un compte désigné par une action
/// (`auth_revoke_tokens(<compte>, <libellé>);`). Compte inexistant : code
/// `not_found`, rien n'est écrit.
pub fn revoke_tokens_of(w: &WriteTx, schema: &Schema, user: u64, label: Option<&str>) -> Result<u64, ExecError> {
    if !w.contains(schema.tables[TABLE_AUTH_USER].tree, &id_key(user))? {
        return Err(ExecError::Failed("not_found".into()));
    }
    revoke_tokens(w, user, label)
}

pub fn token_user(r: &impl Reader, token: &str) -> Result<Option<u64>, ExecError> {
    if token.len() != 47 || !token.starts_with("lgt_") {
        return Ok(None);
    }
    let mut buf = Vec::new();
    if !r.get(TREE_AUTH_TOKENS, &sha256(token.as_bytes()), &mut buf)? || buf.len() < 8 {
        return Ok(None);
    }
    let mut u = [0u8; 8];
    u.copy_from_slice(&buf[..8]);
    Ok(Some(u64::from_be_bytes(u)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Banc n° 3 : `n` chiffres, zéros de tête gardés, chaque chiffre
    /// présent à chaque rang et à peu près aussi souvent que les autres.
    #[test]
    fn random_code_has_its_length_and_every_digit() {
        for n in [4u8, 6, 12] {
            let c = random_code(n);
            assert!(c.len() == n as usize && c.bytes().all(|b| b.is_ascii_digit()), "{c}");
        }
        let mut seen = [[0u32; 10]; 6];
        for _ in 0..6000 {
            for (i, b) in random_code(6).bytes().enumerate() {
                seen[i][(b - b'0') as usize] += 1;
            }
        }
        // 600 attendus par case ; l'écart type est 23 : 400 à 800 est à
        // plus de huit écarts.
        for (i, row) in seen.iter().enumerate() {
            assert!(row.iter().all(|&k| (400..800).contains(&k)), "rank {i}: {row:?}");
        }
        assert_ne!(random_code(12), random_code(12));
    }

    #[test]
    fn base64_round_trip_and_canonical() {
        for n in 0..40usize {
            let data: Vec<u8> = (0..n).map(|i| (i * 37 + n) as u8).collect();
            let s = b64_encode(&data);
            assert_eq!(b64_decode(&s), Some(data));
            assert!(!s.contains('='));
        }
        assert_eq!(b64_decode("' OR 1=1 --"), None);
        assert_eq!(b64_decode("A"), None);
        assert_eq!(b64_decode("AB"), None, "non canonical trailing bits");
        assert_eq!(b64_decode("AA"), Some(vec![0]));
    }

    #[test]
    fn hmac_matches_rfc_4231() {
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            hex(&mac),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        let mac = hmac_sha256(&[0xaa; 131], b"Test Using Larger Than Block-Size Key - Hash Key First");
        assert_eq!(
            hex(&mac),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    /// Une identité est le couple (émetteur, `sub`) : deux couples qui
    /// s'écrivent pareil bout à bout restent deux clés.
    #[test]
    fn oidc_keys_keep_issuer_and_subject_apart() {
        assert_ne!(oidc_key("https://a.example", "bc"), oidc_key("https://a.exampleb", "c"));
        assert_ne!(oidc_key("https://a.example", "x"), oidc_key("https://b.example", "x"));
        assert!(oidc_key("i", "s").starts_with(OIDC_LINK));
        // Ni l'index des sessions (`auth:su:`) ni rien d'autre ne commence ainsi.
        assert!(!BY_USER.starts_with(OIDC_LINK) && !OIDC_LINK.starts_with(BY_USER));
    }

    #[test]
    fn passwords() {
        let h = hash_password("motdepasse-1");
        assert!(h.starts_with("argon2id$19456$2$1$"));
        assert!(verify_password("motdepasse-1", &h));
        assert!(!verify_password("motdepasse-2", &h));
        assert!(!verify_password("x", "garbage"));
        assert_ne!(h, hash_password("motdepasse-1"), "salted");
    }

    #[test]
    fn emails() {
        for ok in ["a@b", "user0001@example.test", "x.y+z@sub.example.org"] {
            assert!(valid_email(ok), "{ok}");
        }
        for bad in ["", "a", "@b", "a@", "a b@c.d", "a@b@c", "a@.b", "a@b.", "a\n@b.c"] {
            assert!(!valid_email(bad), "{bad}");
        }
    }

    /// Une base aux seuls arbres système, dans un dossier temporaire.
    fn store(name: &str) -> (lingot_store::Store, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("lingot-auth-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let trees: Vec<String> = lingot_store::schema::SYS_TREES.iter().map(|t| t.to_string()).collect();
        let store = lingot_store::Store::open(&dir.join("db.redb"), &trees, 1 << 20).unwrap();
        (store, dir)
    }

    /// Écrit une session à la main : empreinte, compte, création.
    fn put_session(w: &WriteTx, key: [u8; 32], user: u64, created: i64) {
        let mut val = [0u8; 16];
        val[..8].copy_from_slice(&user.to_be_bytes());
        val[8..].copy_from_slice(&created.to_be_bytes());
        w.put(TREE_AUTH_SESSIONS, &key, &val).unwrap();
    }

    fn sessions(store: &lingot_store::Store) -> Vec<Vec<u8>> {
        let r = store.read().unwrap();
        let mut out = Vec::new();
        r.scan(
            TREE_AUTH_SESSIONS,
            std::ops::Bound::Unbounded,
            std::ops::Bound::Unbounded,
            &mut |k, _| {
                out.push(k.to_vec());
                Ok(true)
            },
        )
        .unwrap();
        out
    }

    const NOW: i64 = 1_800_000_000_000_000;

    #[test]
    fn the_sweep_removes_expired_sessions_only_and_in_bounded_slices() {
        let (store, dir) = store("sweep");
        // 300 sessions : un tiers expiré, un tiers à la limite exacte (encore
        // valide), un tiers récent.
        let mut expired = Vec::new();
        let mut valid = Vec::new();
        store
            .write(true, |w| -> Result<(), StoreError> {
                for i in 0..300u32 {
                    let key = sha256(&i.to_be_bytes());
                    let created = match i % 3 {
                        0 => NOW - SESSION_MICROS - 1,
                        1 => NOW - SESSION_MICROS,
                        _ => NOW - 1_000_000,
                    };
                    put_session(w, key, 7, created);
                    if i % 3 == 0 { expired.push(key) } else { valid.push(key) }
                }
                // Une valeur d'une autre forme n'est jamais retirée.
                w.put(TREE_AUTH_SESSIONS, &[0u8; 32], b"odd")?;
                Ok(())
            })
            .unwrap();
        let total = sessions(&store).len();
        assert_eq!(total, 301);

        // Tranches de 64 : chaque passage examine 64 sessions au plus ; le
        // tour complet en prend ceil(301 / 64) = 5, et retire tout l'expiré.
        let mut passes = Vec::new();
        loop {
            let done = store.write(true, |w| sweep_sessions(w, NOW, 64)).unwrap();
            assert!(done.examined <= 64, "{done:?}");
            passes.push(done);
            if done.examined < 64 {
                break;
            }
        }
        assert_eq!(passes.len(), 5, "{passes:?}");
        assert_eq!(passes.iter().map(|p| p.examined).sum::<usize>(), total);
        assert_eq!(passes.iter().map(|p| p.removed).sum::<usize>(), expired.len());
        let left = sessions(&store);
        assert_eq!(left.len(), total - expired.len());
        for k in &expired {
            assert!(!left.contains(&k.to_vec()));
        }
        for k in &valid {
            assert!(left.contains(&k.to_vec()), "a valid session was removed");
        }
        assert!(left.contains(&vec![0u8; 32]));
        // Au bout, le curseur est retiré : le passage suivant repart du début.
        let r = store.read().unwrap();
        assert!(!r.contains(TREE_META, SWEEP_KEY).unwrap());
        drop(r);
        let again = store.write(true, |w| sweep_sessions(w, NOW, 1000)).unwrap();
        assert_eq!(
            again,
            Sweep {
                examined: left.len(),
                removed: 0
            }
        );

        // Une microseconde plus tard, les sessions « à la limite » ont expiré.
        let later = store.write(true, |w| sweep_sessions(w, NOW + 1, 1000)).unwrap();
        assert_eq!(later.removed, 100);
        store.close().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_account_keeps_at_most_fifty_sessions_and_loses_the_oldest() {
        let (store, dir) = store("bound");
        let open = |user: u64, at: i64| {
            store
                .write(true, |w| -> Result<String, ExecError> { create_session(w, user, at) })
                .unwrap()
        };
        let mut tokens = Vec::new();
        for i in 0..(MAX_SESSIONS_PER_USER as i64 + 20) {
            tokens.push(open(5, NOW + i));
        }
        // Un autre compte n'est pas touché.
        let other = open(6, NOW);
        let r = store.read().unwrap();
        let alive: Vec<bool> = tokens
            .iter()
            .map(|t| session_user(&r, t, NOW + 100).unwrap() == Some(5))
            .collect();
        assert_eq!(alive.iter().filter(|a| **a).count(), MAX_SESSIONS_PER_USER);
        // Les vingt plus anciennes sont fermées, les cinquante récentes restent.
        assert!(alive[..20].iter().all(|a| !a), "{alive:?}");
        assert!(alive[20..].iter().all(|a| *a), "{alive:?}");
        assert_eq!(session_user(&r, &other, NOW + 100).unwrap(), Some(6));
        drop(r);
        // Une session fermée par déconnexion libère sa place : rien d'autre
        // n'est fermé à la suivante.
        store
            .write(true, |w| -> Result<(), ExecError> { delete_session(w, &tokens[69]) })
            .unwrap();
        let next = open(5, NOW + 200);
        let r = store.read().unwrap();
        assert_eq!(session_user(&r, &tokens[20], NOW + 300).unwrap(), Some(5));
        assert_eq!(session_user(&r, &next, NOW + 300).unwrap(), Some(5));
        drop(r);
        // Fermer toutes les sessions du compte vide aussi son index.
        store
            .write(true, |w| -> Result<u64, ExecError> { close_sessions(w, 5) })
            .unwrap();
        let w_count = store
            .write(true, |w| -> Result<usize, StoreError> { Ok(user_index(w, 5)?.len()) })
            .unwrap();
        assert_eq!(w_count, 0);
        assert_eq!(sessions(&store).len(), 1);
        store.close().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn opening_a_session_sweeps_a_few_others() {
        let (store, dir) = store("login");
        store
            .write(true, |w| -> Result<(), StoreError> {
                for i in 0..20u32 {
                    put_session(w, sha256(&i.to_be_bytes()), 3, NOW - SESSION_MICROS - 1);
                }
                Ok(())
            })
            .unwrap();
        // Chaque connexion examine `SWEEP_AT_LOGIN` sessions : quelques
        // connexions suffisent à tout purger, sans parcours de l'arbre.
        let mut tokens = Vec::new();
        for _ in 0..15 {
            let token = store
                .write(true, |w| -> Result<String, ExecError> { create_session(w, 9, NOW) })
                .unwrap();
            tokens.push(token);
        }
        let r = store.read().unwrap();
        for t in &tokens {
            assert_eq!(
                session_user(&r, t, NOW).unwrap(),
                Some(9),
                "a fresh session was removed"
            );
        }
        drop(r);
        assert_eq!(sessions(&store).len(), tokens.len(), "expired sessions are left");
        store.close().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}

//! Service d'un fichier téléversé (10 décembre 2026) : depuis le magasin
//! d'objets, en flux, l'empreinte vérifiée, avec `ETag`, 304 et `Range`.
//!
//! Le corps passe par un canal (`csv::Streamed`, comme un export). Depuis le
//! rapport n° 59 (G3), aucun fil n'est tenu par un client : une tâche
//! asynchrone lit l'objet **un morceau à la fois**, à la demande (un fil
//! bloquant le temps d'une lecture de 64 Kio, rendu aussitôt), et attend
//! sans fil que le client prenne le morceau. Un client qui ne lit pas ne
//! tient donc que sa connexion et trois morceaux, jusqu'au délai
//! d'inactivité d'écriture de la connexion (`crate::WRITE_IDLE`). Les
//! téléchargements en cours sont bornés par adresse, par compte et au total
//! (`Downloads`).
//!
//! L'empreinte est calculée au passage, et le dernier morceau est gardé
//! jusqu'à la vérification : un objet altéré coupe la réponse avant sa fin.
//! Une plage (`Range`), et un objet entier d'au plus `VERIFY_FIRST` octets,
//! vérifient d'abord l'objet entier : rien d'un petit objet altéré ne part.
//! La vérification est retenue (`VERIFIED_MAX` objets) avec la **marque** de
//! l'objet (taille, dates, numéro d'inode : rapport n° 59, M1) : un objet
//! modifié depuis est relu, et un défaut détecté efface ce qui était retenu.

use crate::limiter::client_block;
use crate::live::Cut;
use hyper::HeaderMap;
use hyper::body::Bytes;
use hyper::header;
use lingot_store::objects::{Hasher, ObjectRead, ObjectStore, Sha, Stamp};
use std::collections::HashMap;
use std::io::Read;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, OnceLock};

/// Taille d'un morceau lu et envoyé.
const CHUNK: usize = 64 * 1024;
/// Morceaux d'avance dans le canal, au plus.
const AHEAD: usize = 1;
/// Objets vérifiés retenus, au plus.
const VERIFIED_MAX: usize = 4096;
/// Un objet entier d'au plus cette taille est vérifié avant d'envoyer son
/// premier octet (rapport n° 59, m1) ; au-delà, il est vérifié au passage et
/// la réponse est coupée avant sa fin. Rapport n° 60, m13 : 64 Mio (4
/// avant), soit quelques dixièmes de seconde une fois par objet, et un
/// objet altéré plus gros n'est livré qu'une fois (`is_damaged`).
pub const VERIFY_FIRST: u64 = 64 << 20;
/// Vérifications d'objets entiers menées ensemble, au plus : chacune lit
/// tout un objet.
const VERIFYING: usize = 4;
/// Lectures de morceaux menées ensemble, au plus (rapport n° 60, M1 : 512
/// téléchargements ouverts ensemble prenaient 523 fils).
const READING: usize = 32;

/// Téléchargements en cours admis pour une adresse (IPv4, ou /64 en IPv6).
pub const PER_CLIENT: usize = 32;
/// Téléchargements en cours admis pour un compte.
pub const PER_ACCOUNT: usize = 32;
/// Téléchargements en cours admis en tout : environ 256 Kio chacun.
pub const TOTAL: usize = 512;
/// Rapport n° 60, M1 : une adresse ou un compte ne prend jamais plus de
/// cette part des places **encore libres**. Tant que la moitié des places
/// est libre, la borne reste `PER_CLIENT` ; ensuite elle se resserre, et
/// seize adresses ne peuvent plus tout prendre.
pub const SHARE_OF_FREE: usize = 8;

/// Ce qu'une adresse ou un compte peut tenir quand `held` places sont
/// prises en tout.
pub fn share(held: usize) -> usize {
    (TOTAL.saturating_sub(held) / SHARE_OF_FREE).clamp(1, PER_CLIENT)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Who {
    Account(u64),
    Client(IpAddr),
}

/// Les téléchargements de fichiers en cours (rapport n° 59, G3).
#[derive(Default)]
pub struct Downloads {
    held: Mutex<(usize, HashMap<Who, usize>)>,
}

/// La place d'un téléchargement en cours : rendue en la lâchant.
pub struct Slot {
    owner: Arc<Downloads>,
    who: [Option<Who>; 2],
}

impl Downloads {
    pub fn new() -> Arc<Downloads> {
        Arc::new(Downloads::default())
    }

    /// Une place pour un téléchargement de `user` depuis `peer` ; `None` si
    /// l'adresse, le compte ou le serveur ont déjà tous les leurs.
    pub fn start(self: &Arc<Self>, user: Option<u64>, peer: IpAddr) -> Option<Slot> {
        let who = [Some(Who::Client(client_block(peer))), user.map(Who::Account)];
        let mut held = self.held.lock().unwrap_or_else(|p| p.into_inner());
        if held.0 >= TOTAL {
            return None;
        }
        let share = share(held.0);
        for w in who.iter().flatten() {
            let max = match w {
                Who::Account(_) => PER_ACCOUNT.min(share),
                Who::Client(_) => PER_CLIENT.min(share),
            };
            if held.1.get(w).is_some_and(|n| *n >= max) {
                return None;
            }
        }
        held.0 += 1;
        for w in who.iter().flatten() {
            *held.1.entry(*w).or_default() += 1;
        }
        Some(Slot {
            owner: self.clone(),
            who,
        })
    }

    /// Téléchargements en cours.
    pub fn running(&self) -> usize {
        self.held.lock().unwrap_or_else(|p| p.into_inner()).0
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut held = self.owner.held.lock().unwrap_or_else(|p| p.into_inner());
        held.0 = held.0.saturating_sub(1);
        for w in self.who.iter().flatten() {
            if let Some(n) = held.1.get_mut(w) {
                *n -= 1;
                if *n == 0 {
                    held.1.remove(w);
                }
            }
        }
    }
}

/// Objets vérifiés, chacun avec sa marque au moment de la vérification
/// (`None` : un magasin sans marque, un seau).
fn verified() -> &'static Mutex<HashMap<Sha, Option<Stamp>>> {
    static SET: OnceLock<Mutex<HashMap<Sha, Option<Stamp>>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashMap::new()))
}

/// L'objet a été vérifié, et il porte toujours la marque `stamp`.
fn is_verified(sha: &Sha, stamp: &Option<Stamp>) -> bool {
    verified().lock().map(|s| s.get(sha) == Some(stamp)).unwrap_or(false)
}

fn mark_verified(sha: &Sha, stamp: Option<Stamp>) {
    if let Ok(mut s) = verified().lock() {
        if s.len() >= VERIFIED_MAX {
            s.clear();
        }
        s.insert(*sha, stamp);
    }
}

/// Un défaut a été vu : plus rien n'est retenu de cet objet.
fn forget(sha: &Sha) {
    if let Ok(mut s) = verified().lock() {
        s.remove(sha);
    }
}

/// Objets trouvés altérés, avec leur marque d'alors (magasin local).
fn faulty() -> &'static Mutex<HashMap<Sha, Stamp>> {
    static SET: OnceLock<Mutex<HashMap<Sha, Stamp>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashMap::new()))
}

/// L'objet a été trouvé altéré et porte toujours la même marque : inutile
/// de le relire, et rien n'en part (rapport n° 60, m13). Un objet remis en
/// état change de marque et se relit.
fn is_damaged(sha: &Sha, stamp: &Option<Stamp>) -> bool {
    stamp.is_some() && faulty().lock().map(|s| s.get(sha) == stamp.as_ref()).unwrap_or(false)
}

fn mark_damaged(sha: &Sha, stamp: Option<Stamp>) {
    forget(sha);
    if let (Some(stamp), Ok(mut s)) = (stamp, faulty().lock()) {
        if s.len() >= VERIFIED_MAX {
            s.clear();
        }
        s.insert(*sha, stamp);
    }
}

fn verifying() -> &'static tokio::sync::Semaphore {
    static S: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
    S.get_or_init(|| tokio::sync::Semaphore::new(VERIFYING))
}

fn reading() -> &'static tokio::sync::Semaphore {
    static S: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
    S.get_or_init(|| tokio::sync::Semaphore::new(READING))
}

/// L'état d'un objet avant d'écrire le premier en-tête de sa réponse.
#[derive(Debug, PartialEq, Eq)]
pub enum Ready {
    Good,
    /// La base le référence, le magasin ne l'a pas.
    Missing,
    /// Il ne correspond pas à son empreinte.
    Damaged,
}

/// Juge l'objet **avant** la réponse (rapport n° 60, m11) : un objet
/// manquant ou altéré reçoit une erreur, pas un 200 au corps vide.
/// `verify` : relire l'objet entier s'il n'est pas déjà vérifié (toujours
/// pour une plage, et pour un objet d'au plus `VERIFY_FIRST` octets).
pub async fn precheck(objects: Arc<dyn ObjectStore>, sha: Sha, size: u64, verify: bool) -> std::io::Result<Ready> {
    let opaque = lingot_store::objects::is_opaque(&sha);
    let o = objects.clone();
    let seen = {
        let _turn = reading().acquire().await;
        tokio::task::spawn_blocking(move || -> std::io::Result<Option<Option<Stamp>>> {
            Ok(o.size(&sha)?.map(|_| o.stamp(&sha)))
        })
        .await
        .map_err(std::io::Error::other)??
    };
    let Some(stamp) = seen else {
        return Ok(Ready::Missing);
    };
    if is_damaged(&sha, &stamp) {
        return Ok(Ready::Damaged);
    }
    if !verify || opaque || is_verified(&sha, &stamp) {
        return Ok(Ready::Good);
    }
    let _turn = verifying().acquire().await;
    // Un autre lecteur du même objet l'a peut-être vérifié entre-temps.
    if is_verified(&sha, &stamp) {
        return Ok(Ready::Good);
    }
    let good = tokio::task::spawn_blocking(move || check(&*objects, &sha, size))
        .await
        .map_err(std::io::Error::other)??;
    if good {
        mark_verified(&sha, stamp);
        Ok(Ready::Good)
    } else {
        damaged(&sha, stamp);
        Ok(Ready::Damaged)
    }
}

/// La plage demandée, jugée contre la taille `size` (RFC 9110, 14.2).
#[derive(Debug, PartialEq, Eq)]
pub enum Range {
    /// Tout l'objet (pas d'en-tête, une forme ignorée, plusieurs plages, ou
    /// `If-Range` qui ne désigne plus ce contenu).
    Whole,
    /// `start..start + len`.
    Part(u64, u64),
    /// Aucun octet de la plage n'existe : 416.
    Unsatisfiable,
}

/// Lit `Range` (une seule plage `bytes=`) et `If-Range` (l'`ETag` fort).
pub fn range(headers: &HeaderMap, size: u64, etag: &str) -> Range {
    let Some(v) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) else {
        return Range::Whole;
    };
    if let Some(cond) = headers.get(header::IF_RANGE)
        && cond.to_str().ok().map(str::trim) != Some(etag)
    {
        return Range::Whole;
    }
    let Some(spec) = v.trim().strip_prefix("bytes=") else {
        return Range::Whole;
    };
    if spec.contains(',') {
        return Range::Whole;
    }
    let Some((a, b)) = spec.trim().split_once('-') else {
        return Range::Whole;
    };
    let num = |s: &str| {
        let s = s.trim();
        (!s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
            .then(|| s.parse::<u64>().ok())
            .flatten()
    };
    match (a.trim().is_empty(), num(a), num(b)) {
        // `bytes=-n` : les n derniers octets.
        (true, _, Some(n)) => {
            if n == 0 || size == 0 {
                Range::Unsatisfiable
            } else {
                let n = n.min(size);
                Range::Part(size - n, n)
            }
        }
        (false, Some(start), end) if b.trim().is_empty() || end.is_some() => {
            if start >= size {
                return Range::Unsatisfiable;
            }
            let last = end.map_or(size - 1, |e| e.min(size - 1));
            if last < start {
                return Range::Whole;
            }
            Range::Part(start, last - start + 1)
        }
        _ => Range::Whole,
    }
}

/// D'où vient le contenu.
pub enum Source {
    Store(Arc<dyn ObjectStore>),
    /// Encore dans la base (avant `lingot migrate`), déjà lu.
    Memory(Bytes),
}

/// Ouvre le flux de `start..start + len` de l'objet `sha` de taille
/// `size`. Rend le canal à mettre dans la réponse (`csv::Streamed`). `slot`
/// : la place du téléchargement, tenue jusqu'à la fin du flux.
pub fn stream(source: Source, sha: Sha, size: u64, start: u64, len: u64, slot: Option<Slot>) -> crate::csv::Chunks {
    let (tx, rx) = tokio::sync::mpsc::channel(AHEAD);
    match source {
        Source::Memory(b) => {
            let part = b.slice(start as usize..(start + len) as usize);
            let _ = tx.try_send(Ok(part));
        }
        Source::Store(objects) => {
            tokio::spawn(async move {
                let _slot = slot;
                serve_object(objects, sha, size, start, len, tx).await;
            });
        }
    }
    rx
}

enum Fault {
    Damaged(Option<Stamp>),
    Io(std::io::Error),
}

/// Ouvre l'objet pour `start..start + len`, vérifié d'abord en entier s'il
/// le faut. Rend la lecture et la marque de l'objet. Bloquant.
fn open(
    objects: &dyn ObjectStore,
    sha: &Sha,
    size: u64,
    start: u64,
    len: u64,
) -> Result<(ObjectRead, Option<Stamp>), Fault> {
    let whole = start == 0 && len == size;
    // La marque d'avant la lecture : un objet modifié pendant qu'on le lit
    // sera relu la prochaine fois.
    let stamp = objects.stamp(sha);
    // Un objet envoyé directement à un seau n'a pas d'empreinte (son nom
    // est tiré au hasard) : rien à comparer s'il se retrouve sur un disque.
    let opaque = lingot_store::objects::is_opaque(sha);
    if is_damaged(sha, &stamp) {
        return Err(Fault::Damaged(stamp));
    }
    if (!whole || size <= VERIFY_FIRST) && !opaque && !is_verified(sha, &stamp) {
        match check(objects, sha, size) {
            Ok(true) => mark_verified(sha, stamp),
            Ok(false) => return Err(Fault::Damaged(stamp)),
            Err(e) => return Err(Fault::Io(e)),
        }
    }
    let rd = objects.read(sha, start, len).map_err(Fault::Io)?;
    Ok((rd, stamp))
}

/// Lit l'objet morceau par morceau et le remet au client. Un fil bloquant
/// n'est pris que le temps d'une lecture ; l'attente du client n'en tient
/// aucun.
async fn serve_object(
    objects: Arc<dyn ObjectStore>,
    sha: Sha,
    size: u64,
    start: u64,
    len: u64,
    tx: crate::csv::ChunkSender,
) {
    let whole = start == 0 && len == size;
    let unreadable = |e: &dyn std::fmt::Display| {
        forget(&sha);
        eprintln!("lingot: cannot read object {}: {e}", lingot_store::objects::hex(&sha));
    };
    let opened = {
        let _turn = reading().acquire().await;
        tokio::task::spawn_blocking(move || open(&*objects, &sha, size, start, len)).await
    };
    let (mut rd, stamp) = match opened {
        Ok(Ok(x)) => x,
        Ok(Err(Fault::Damaged(stamp))) => {
            damaged(&sha, stamp);
            let _ = tx.send(Err(Cut)).await;
            return;
        }
        Ok(Err(Fault::Io(e))) => {
            unreadable(&e);
            let _ = tx.send(Err(Cut)).await;
            return;
        }
        Err(e) => {
            unreadable(&e);
            let _ = tx.send(Err(Cut)).await;
            return;
        }
    };
    let mut hasher = Hasher::new();
    let mut held: Option<Bytes> = None;
    let mut sent = 0u64;
    loop {
        // Un morceau plein, sauf le dernier ; son empreinte au passage.
        let turn = reading().acquire().await;
        let read = tokio::task::spawn_blocking(move || {
            let mut buf = vec![0u8; CHUNK];
            let mut n = 0;
            let mut fault = None;
            while n < CHUNK {
                match rd.read(&mut buf[n..]) {
                    Ok(0) => break,
                    Ok(k) => n += k,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) => {
                        fault = Some(e);
                        break;
                    }
                }
            }
            buf.truncate(n);
            if whole {
                hasher.update(&buf);
            }
            (rd, hasher, buf, fault)
        })
        .await;
        drop(turn);
        let buf;
        let fault;
        (rd, hasher, buf, fault) = match read {
            Ok(x) => x,
            Err(e) => {
                unreadable(&e);
                let _ = tx.send(Err(Cut)).await;
                return;
            }
        };
        if let Some(e) = fault {
            unreadable(&e);
            let _ = tx.send(Err(Cut)).await;
            return;
        }
        if buf.is_empty() {
            break;
        }
        sent += buf.len() as u64;
        if let Some(prev) = held.replace(Bytes::from(buf))
            && tx.send(Ok(prev)).await.is_err()
        {
            // Le client est parti, ou sa connexion a été coupée.
            return;
        }
    }
    let good = sent == len && (!whole || lingot_store::objects::is_opaque(&sha) || hasher.finish() == sha);
    if !good {
        damaged(&sha, stamp);
        let _ = tx.send(Err(Cut)).await;
        return;
    }
    if whole {
        mark_verified(&sha, stamp);
    }
    if let Some(last) = held {
        let _ = tx.send(Ok(last)).await;
    }
}

/// Relit tout l'objet : son empreinte et sa taille sont-elles les bonnes ?
fn check(objects: &dyn ObjectStore, sha: &Sha, size: u64) -> std::io::Result<bool> {
    let mut rd = objects.read(sha, 0, size)?;
    let mut hasher = Hasher::new();
    let mut buf = vec![0u8; CHUNK];
    let mut n = 0u64;
    loop {
        let k = rd.read(&mut buf)?;
        if k == 0 {
            break;
        }
        n += k as u64;
        hasher.update(&buf[..k]);
    }
    Ok(n == size && hasher.finish() == *sha)
}

fn damaged(sha: &Sha, stamp: Option<Stamp>) {
    mark_damaged(sha, stamp);
    eprintln!(
        "lingot: error[object_damaged]: object {} does not match its SHA-256 fingerprint; it is not served\n  fix: stop the server, run `lingot storage <app> verify --deep` to find the row, then `lingot restore <app> <backup>` puts the object back",
        lingot_store::objects::hex(sha)
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyper::header::HeaderValue;

    fn h(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut m = HeaderMap::new();
        for (k, v) in pairs {
            m.insert(
                header::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                HeaderValue::from_str(v).unwrap(),
            );
        }
        m
    }

    /// Rapport n° 60, M1 : dix-sept adresses qui prennent tout ce qu'on
    /// leur donne ne privent plus les autres de téléchargements. Avant :
    /// 16 × 32 = les 512 places.
    #[test]
    fn a_few_addresses_cannot_take_every_place() {
        let d = Downloads::new();
        let ip = |n: u8| IpAddr::from([127, 0, 0, n]);
        let mut held = Vec::new();
        // Une adresse seule garde sa borne de 32.
        for _ in 0..40 {
            held.extend(d.start(None, ip(1)));
        }
        assert_eq!(held.len(), PER_CLIENT);
        for n in 2..=17 {
            for _ in 0..PER_CLIENT {
                held.extend(d.start(None, ip(n)));
            }
        }
        let taken = d.running();
        assert!(taken < TOTAL - 64, "{taken} of {TOTAL} places taken by 17 addresses");
        // Une autre adresse, et un compte connecté depuis une autre
        // adresse, sont encore servis.
        let mut others = Vec::new();
        for _ in 0..8 {
            others.extend(d.start(None, ip(200)));
            others.extend(d.start(Some(7), ip(201)));
        }
        assert_eq!(others.len(), 16);
        // Les places rendues se reprennent.
        drop(held);
        assert_eq!(d.running(), 16);
        assert_eq!(share(0), PER_CLIENT);
        assert_eq!(share(TOTAL), 1);
    }

    #[test]
    fn ranges_follow_rfc_9110() {
        let e = "\"ab\"";
        assert_eq!(range(&h(&[]), 100, e), Range::Whole);
        assert_eq!(range(&h(&[("range", "bytes=0-9")]), 100, e), Range::Part(0, 10));
        assert_eq!(range(&h(&[("range", "bytes=90-")]), 100, e), Range::Part(90, 10));
        assert_eq!(range(&h(&[("range", "bytes=90-500")]), 100, e), Range::Part(90, 10));
        assert_eq!(range(&h(&[("range", "bytes=-10")]), 100, e), Range::Part(90, 10));
        assert_eq!(range(&h(&[("range", "bytes=-500")]), 100, e), Range::Part(0, 100));
        assert_eq!(range(&h(&[("range", "bytes=100-")]), 100, e), Range::Unsatisfiable);
        assert_eq!(range(&h(&[("range", "bytes=-0")]), 100, e), Range::Unsatisfiable);
        // Formes ignorées : tout l'objet.
        for v in [
            "bytes=5-1",
            "bytes=0-1,5-9",
            "items=0-1",
            "bytes=a-b",
            "bytes=-",
            "bytes=+1-2",
        ] {
            assert_eq!(range(&h(&[("range", v)]), 100, e), Range::Whole, "{v}");
        }
        // `If-Range` : la plage seulement si le contenu est toujours celui-là.
        assert_eq!(
            range(&h(&[("range", "bytes=0-9"), ("if-range", "\"ab\"")]), 100, e),
            Range::Part(0, 10)
        );
        assert_eq!(
            range(&h(&[("range", "bytes=0-9"), ("if-range", "\"cd\"")]), 100, e),
            Range::Whole
        );
    }
}

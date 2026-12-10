//! Service d'un fichier téléversé (10 décembre 2026) : depuis le magasin
//! d'objets, en flux, l'empreinte vérifiée, avec `ETag`, 304 et `Range`.
//!
//! Le corps passe par un canal (`csv::Streamed`, comme un export) : un fil
//! bloquant lit l'objet par morceaux de 256 Kio, en calcule l'empreinte, et
//! garde le dernier morceau jusqu'à la vérification. Un objet altéré coupe
//! la réponse avant sa fin (le navigateur voit un téléchargement échoué,
//! jamais un contenu faux complet). Une plage (`Range`) vérifie d'abord
//! l'objet entier une fois ; les empreintes vérifiées sont retenues
//! (`VERIFIED_MAX`) pour ne pas relire un gros fichier à chaque plage.

use crate::live::Cut;
use hyper::HeaderMap;
use hyper::body::Bytes;
use hyper::header;
use lingot_store::objects::{Hasher, ObjectStore, Sha};
use std::collections::HashSet;
use std::io::Read;
use std::sync::{Arc, Mutex, OnceLock};

/// Taille d'un morceau envoyé.
const CHUNK: usize = 256 * 1024;
/// Morceaux d'avance dans le canal, au plus.
const AHEAD: usize = 4;
/// Empreintes vérifiées retenues, au plus.
const VERIFIED_MAX: usize = 4096;

fn verified() -> &'static Mutex<HashSet<Sha>> {
    static SET: OnceLock<Mutex<HashSet<Sha>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

fn is_verified(sha: &Sha) -> bool {
    verified().lock().map(|s| s.contains(sha)).unwrap_or(false)
}

fn mark_verified(sha: &Sha) {
    if let Ok(mut s) = verified().lock() {
        if s.len() >= VERIFIED_MAX {
            s.clear();
        }
        s.insert(*sha);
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
/// `size`. Rend le canal à mettre dans la réponse (`csv::Streamed`).
pub fn stream(source: Source, sha: Sha, size: u64, start: u64, len: u64) -> crate::csv::Chunks {
    let (tx, rx) = tokio::sync::mpsc::channel(AHEAD);
    match source {
        Source::Memory(b) => {
            let part = b.slice(start as usize..(start + len) as usize);
            let _ = tx.try_send(Ok(part));
        }
        Source::Store(objects) => {
            tokio::task::spawn_blocking(move || {
                let send = |r: Result<Bytes, Cut>| tx.blocking_send(r).is_ok();
                let whole = start == 0 && len == size;
                if !whole && !is_verified(&sha) {
                    match check(&*objects, &sha, size) {
                        Ok(true) => mark_verified(&sha),
                        Ok(false) => {
                            damaged(&sha);
                            send(Err(Cut));
                            return;
                        }
                        Err(e) => {
                            eprintln!("lingot: cannot read object {}: {e}", lingot_store::objects::hex(&sha));
                            send(Err(Cut));
                            return;
                        }
                    }
                }
                let mut rd = match objects.read(&sha, start, len) {
                    Ok(r) => r,
                    Err(e) => {
                        eprintln!("lingot: cannot read object {}: {e}", lingot_store::objects::hex(&sha));
                        send(Err(Cut));
                        return;
                    }
                };
                let mut hasher = Hasher::new();
                let mut held: Option<Bytes> = None;
                let mut sent = 0u64;
                loop {
                    let mut buf = vec![0u8; CHUNK];
                    let mut n = 0;
                    // Un morceau plein, sauf le dernier.
                    while n < CHUNK {
                        match rd.read(&mut buf[n..]) {
                            Ok(0) => break,
                            Ok(k) => n += k,
                            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                            Err(e) => {
                                eprintln!("lingot: cannot read object {}: {e}", lingot_store::objects::hex(&sha));
                                send(Err(Cut));
                                return;
                            }
                        }
                    }
                    if n == 0 {
                        break;
                    }
                    buf.truncate(n);
                    sent += n as u64;
                    if whole {
                        hasher.update(&buf);
                    }
                    if let Some(prev) = held.replace(Bytes::from(buf))
                        && !send(Ok(prev))
                    {
                        // Le client est parti.
                        return;
                    }
                }
                let good = sent == len && (!whole || hasher.finish() == sha);
                if !good {
                    damaged(&sha);
                    send(Err(Cut));
                    return;
                }
                if whole {
                    mark_verified(&sha);
                }
                if let Some(last) = held {
                    send(Ok(last));
                }
            });
        }
    }
    rx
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

fn damaged(sha: &Sha) {
    eprintln!(
        "lingot: error[object_damaged]: object {} does not match its SHA-256 fingerprint; the response was cut\n  fix: run `lingot storage verify` and restore the file from a backup",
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

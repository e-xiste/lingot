//! Réponses gardées des pages `cache` (rapport n° 52, B3).
//!
//! Une page `cache` rend le même corps à tout visiteur (E0523, et rendue
//! pour un anonyme) : Lingot la garde rendue et compressée, une fois, pour
//! la durée déclarée, au lieu de la rendre et la compresser à chaque
//! requête. Une entrée tombe à la fin de sa durée, ou dès qu'une écriture
//! est validée (le compteur `App::generation` a changé) : un visiteur qui
//! vient à l'origine ne lit jamais une donnée plus vieille qu'avant. Un
//! rechargement de la source (`lingot dev`) remplace `Live`, et ce cache
//! avec lui.

use hyper::body::Bytes;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Entrées au plus, et octets gardés au plus (corps et forme compressée) :
/// une page à paramètre de chemin (`/p/{slug}`) ne fait pas grossir la
/// mémoire sans borne. Au-delà, les entrées échues sont retirées, puis
/// une nouvelle page n'est plus gardée (elle est rendue à chaque fois).
pub const MAX_ENTRIES: usize = 4096;
pub const MAX_BYTES: usize = 64 << 20;

#[derive(Clone)]
pub struct Entry {
    /// Empreinte du corps (20 chiffres hexadécimaux).
    pub hex: String,
    pub body: Bytes,
    /// Le corps compressé par gzip (niveau 10, une fois), s'il dépasse
    /// le seuil de compression des pages.
    pub gzip: Option<Bytes>,
    /// Langue de la page.
    pub lang: usize,
    generation: u64,
    until: Instant,
}

#[derive(Default)]
pub struct PageCache {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    entries: HashMap<String, Entry>,
    bytes: usize,
}

impl Entry {
    pub fn new(hex: String, body: Bytes, gzip: Option<Bytes>, lang: usize) -> Entry {
        Entry {
            hex,
            body,
            gzip,
            lang,
            generation: 0,
            until: Instant::now(),
        }
    }

    fn size(&self) -> usize {
        self.body.len() + self.gzip.as_ref().map_or(0, |g| g.len())
    }
}

impl PageCache {
    /// L'entrée de `key`, si elle vaut encore pour `generation`.
    pub fn get(&self, key: &str, generation: u64) -> Option<Entry> {
        let inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        inner
            .entries
            .get(key)
            .filter(|e| e.generation == generation && Instant::now() < e.until)
            .cloned()
    }

    /// Garde `body` (et sa forme compressée) pour `secs` secondes, ou
    /// jusqu'à la prochaine écriture.
    pub fn put(&self, key: String, generation: u64, secs: u32, mut entry: Entry) {
        entry.generation = generation;
        entry.until = Instant::now() + Duration::from_secs(u64::from(secs));
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(old) = inner.entries.remove(&key) {
            inner.bytes -= old.size();
        }
        if inner.entries.len() >= MAX_ENTRIES || inner.bytes + entry.size() > MAX_BYTES {
            let now = Instant::now();
            inner.entries.retain(|_, e| e.generation == generation && now < e.until);
            inner.bytes = inner.entries.values().map(Entry::size).sum();
            if inner.entries.len() >= MAX_ENTRIES || inner.bytes + entry.size() > MAX_BYTES {
                return;
            }
        }
        inner.bytes += entry.size();
        inner.entries.insert(key, entry);
    }

    /// Nombre d'entrées gardées (tests).
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).entries.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_lasts_until_a_write_or_its_end() {
        let c = PageCache::default();
        c.put(
            "k".into(),
            3,
            60,
            Entry::new("ab".into(), Bytes::from_static(b"x"), None, 0),
        );
        assert!(c.get("k", 3).is_some());
        assert!(c.get("k", 4).is_none());
        c.put(
            "z".into(),
            3,
            0,
            Entry::new("ab".into(), Bytes::from_static(b"x"), None, 0),
        );
        assert!(c.get("z", 3).is_none());
    }

    #[test]
    fn the_cache_is_bounded() {
        let c = PageCache::default();
        for i in 0..MAX_ENTRIES + 10 {
            c.put(
                format!("k{i}"),
                1,
                60,
                Entry::new("ab".into(), Bytes::from_static(b"x"), None, 0),
            );
        }
        assert_eq!(c.len(), MAX_ENTRIES);
        // Une écriture rend tout échu : la place revient.
        c.put(
            "new".into(),
            2,
            60,
            Entry::new("ab".into(), Bytes::from_static(b"x"), None, 0),
        );
        assert_eq!(c.len(), 1);
        let big = Bytes::from(vec![0u8; MAX_BYTES + 1]);
        c.put("big".into(), 2, 60, Entry::new("ab".into(), big, None, 0));
        assert!(c.get("big", 2).is_none());
    }
}

//! Réponses gardées des pages `cache` (rapport n° 52, B3).
//!
//! Une page `cache` rend le même corps à tout visiteur (E0523, et rendue
//! pour un anonyme) : Lingot la garde rendue, et compressée à la première
//! demande d'un client qui accepte gzip, pour la durée déclarée, au lieu
//! de la rendre et la compresser à chaque requête. Une entrée tombe à la
//! fin de sa durée, ou dès qu'une écriture qui touche une table est
//! validée (le compteur `App::generation` a changé) : un visiteur qui
//! vient à l'origine ne lit jamais une donnée plus vieille qu'avant. Un
//! rechargement de la source (`lingot dev`) remplace `Live`, et ce cache
//! avec lui.

use hyper::body::Bytes;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Entrées au plus, et octets gardés au plus : une page à paramètre de
/// chemin (`/p/{slug}`) ne fait pas grossir la mémoire sans borne.
/// Au-delà, les entrées échues sont retirées, puis une nouvelle page
/// n'est plus gardée (elle est rendue à chaque fois). Les octets comptent
/// tout ce qu'une entrée retient : sa clé, son empreinte, son corps, sa
/// forme compressée et `ENTRY_OVERHEAD` (rapport n° 53, Mo1 : 4 096 clés
/// de 64 Kio, non comptées, tenaient 351 Mio).
pub const MAX_ENTRIES: usize = 4096;
pub const MAX_BYTES: usize = 64 << 20;
/// Clé la plus longue gardée (rang de la page, chemin et requête
/// déclarée) : au-delà, la page est rendue à chaque fois. Une adresse de
/// site tient en moins ; seule une adresse fabriquée la dépasse.
pub const MAX_KEY: usize = 2048;
/// Ce qu'une entrée coûte en plus de ses octets : place dans la table,
/// structure, en-têtes des allocations.
pub const ENTRY_OVERHEAD: usize = 192;

#[derive(Clone)]
pub struct Entry {
    /// Empreinte du corps (20 chiffres hexadécimaux).
    pub hex: String,
    pub body: Bytes,
    /// Le corps compressé par gzip, au niveau le plus haut, fait à la
    /// première demande d'un client qui l'accepte (rapport n° 53, m7) :
    /// un client qui refuse gzip ne paie pas la compression.
    pub gzip: Option<Bytes>,
    /// Suffixe de l'`ETag` de la forme compressée : `-gz` au niveau le
    /// plus haut, `-gz6` pour une réponse compressée au niveau 6 et non
    /// gardée (un `ETag` fort nomme un seul corps).
    pub gz_tag: &'static str,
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
    /// Après une purge qui n'a pas fait de place : la génération et la
    /// plus proche échéance des entrées restées. Tant que ni l'une ni
    /// l'autre n'est passée, une purge ne retirerait rien : elle n'est pas
    /// refaite (sous le verrou, sur 4 096 entrées, à chaque page manquée).
    full: Option<(u64, Instant)>,
}

impl Entry {
    pub fn new(hex: String, body: Bytes, gzip: Option<Bytes>, lang: usize) -> Entry {
        Entry {
            hex,
            body,
            gzip,
            gz_tag: "-gz",
            lang,
            generation: 0,
            until: Instant::now(),
        }
    }

    fn size(&self) -> usize {
        ENTRY_OVERHEAD + self.hex.len() + self.body.len() + self.gzip.as_ref().map_or(0, |g| g.len())
    }
}

/// Octets comptés pour une entrée et sa clé.
fn counted(key: &str, e: &Entry) -> usize {
    key.len() + e.size()
}

impl Inner {
    /// Place pour `size` octets de plus (et une entrée de plus si `new`),
    /// après avoir retiré les entrées échues s'il le faut.
    fn room(&mut self, generation: u64, size: usize, new: bool) -> bool {
        let fits = |i: &Inner| (!new || i.entries.len() < MAX_ENTRIES) && i.bytes + size <= MAX_BYTES;
        if fits(self) {
            return true;
        }
        let now = Instant::now();
        if self.full.is_some_and(|(g, next)| g == generation && now < next) {
            return false;
        }
        self.entries.retain(|_, e| e.generation == generation && now < e.until);
        self.bytes = self.entries.iter().map(|(k, e)| counted(k, e)).sum();
        if fits(self) {
            self.full = None;
            return true;
        }
        let next = self.entries.values().map(|e| e.until).min().unwrap_or(now);
        self.full = Some((generation, next));
        false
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

    /// `put` garderait-il une réponse de `len` octets sous `key` ? Faux
    /// pour une clé trop longue, ou une réserve pleine d'entrées qui
    /// valent encore : la réponse est alors servie sans être gardée, et
    /// compressée pour son seul client (rapport n° 53, m7).
    pub fn would_keep(&self, key: &str, generation: u64, len: usize) -> bool {
        if key.len() > MAX_KEY {
            return false;
        }
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if inner.entries.contains_key(key) {
            return true;
        }
        inner.room(generation, key.len() + ENTRY_OVERHEAD + 20 + len, true)
    }

    /// Garde `body` pour `secs` secondes, ou jusqu'à la prochaine écriture.
    pub fn put(&self, key: String, generation: u64, secs: u32, mut entry: Entry) {
        if key.len() > MAX_KEY {
            return;
        }
        entry.generation = generation;
        entry.until = Instant::now() + Duration::from_secs(u64::from(secs));
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(old) = inner.entries.remove(&key) {
            inner.bytes -= counted(&key, &old);
        }
        let size = counted(&key, &entry);
        if !inner.room(generation, size, true) {
            return;
        }
        inner.bytes += size;
        inner.entries.insert(key, entry);
    }

    /// Ajoute à l'entrée de `key` sa forme compressée, faite à la première
    /// demande d'un client qui accepte gzip, s'il reste de la place.
    pub fn add_gzip(&self, key: &str, generation: u64, gzip: Bytes) {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let fresh = inner
            .entries
            .get(key)
            .is_some_and(|e| e.generation == generation && e.gzip.is_none());
        if !fresh || !inner.room(generation, gzip.len(), false) {
            return;
        }
        // `room` a pu purger : l'entrée, valide, y est restée.
        let len = gzip.len();
        if let Some(e) = inner.entries.get_mut(key) {
            e.gzip = Some(gzip);
            inner.bytes += len;
        }
    }

    /// Nombre d'entrées gardées (tests).
    #[cfg(test)]
    fn count(&self) -> usize {
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).entries.len()
    }

    /// Octets comptés (tests).
    #[cfg(test)]
    fn bytes(&self) -> usize {
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).bytes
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
        assert_eq!(c.count(), MAX_ENTRIES);
        // Une écriture rend tout échu : la place revient.
        c.put(
            "new".into(),
            2,
            60,
            Entry::new("ab".into(), Bytes::from_static(b"x"), None, 0),
        );
        assert_eq!(c.count(), 1);
        let big = Bytes::from(vec![0u8; MAX_BYTES + 1]);
        c.put("big".into(), 2, 60, Entry::new("ab".into(), big, None, 0));
        assert!(c.get("big", 2).is_none());
    }

    fn small() -> Entry {
        Entry::new("0123456789abcdef0123".into(), Bytes::from_static(b"<p>x</p>"), None, 0)
    }

    /// Rapport n° 53, Mo1 : la clé compte dans la borne, et une clé de
    /// plus de 2 Kio n'est pas gardée.
    #[test]
    fn keys_are_counted_and_bounded() {
        let c = PageCache::default();
        let key = format!("3\u{0}/k/{}?", "a".repeat(1000));
        let one = key.len() + ENTRY_OVERHEAD + 20 + 8;
        c.put(key.clone(), 1, 60, small());
        assert_eq!(c.bytes(), one);
        // Remplacée, l'entrée n'est pas comptée deux fois.
        c.put(key.clone(), 1, 60, small());
        assert_eq!(c.bytes(), one);
        // Sa forme compressée, ajoutée ensuite, compte aussi.
        c.add_gzip(&key, 1, Bytes::from_static(b"gz"));
        assert_eq!(c.bytes(), one + 2);
        assert_eq!(c.get(&key, 1).and_then(|e| e.gzip).as_deref(), Some(&b"gz"[..]));
        // Une clé de plus de 2 Kio n'est jamais gardée.
        let long = format!("3\u{0}/k/{}?", "a".repeat(MAX_KEY));
        assert!(!c.would_keep(&long, 1, 8));
        c.put(long.clone(), 1, 60, small());
        assert!(c.get(&long, 1).is_none());
        assert_eq!(c.count(), 1);
        // L'attaque du testeur, au plus long gardé : 4 096 clés de 2 Kio
        // tiennent sous la borne, clés comprises (9 Mio comptés).
        let c = PageCache::default();
        for i in 0..MAX_ENTRIES {
            c.put(format!("{i:08}{}", "a".repeat(MAX_KEY - 8)), 1, 60, small());
        }
        assert_eq!(c.count(), MAX_ENTRIES);
        assert_eq!(c.bytes(), MAX_ENTRIES * (MAX_KEY + ENTRY_OVERHEAD + 20 + 8));
        assert!(c.bytes() <= MAX_BYTES);
    }

    /// Avec des clés comptées, la borne des octets tient : au-delà, rien
    /// n'est gardé, et ce qui est compté ne dépasse jamais 64 Mio.
    #[test]
    fn the_byte_bound_holds_with_keys() {
        let c = PageCache::default();
        let body = Bytes::from(vec![b'x'; 30_000]);
        for i in 0..MAX_ENTRIES {
            let entry = Entry::new("0123456789abcdef0123".into(), body.clone(), None, 0);
            c.put(format!("{i:08}{}", "a".repeat(MAX_KEY - 8)), 1, 60, entry);
            assert!(c.bytes() <= MAX_BYTES);
        }
        assert!(c.count() < MAX_ENTRIES);
        assert!(c.bytes() > MAX_BYTES - (MAX_KEY + ENTRY_OVERHEAD + 20 + 30_000));
        // Pleine d'entrées valides : une nouvelle n'est pas gardée, et la
        // purge n'est pas refaite tant que rien n'échoit.
        assert!(!c.would_keep("nouvelle", 1, 30_000));
        // Une écriture rend tout échu.
        assert!(c.would_keep("nouvelle", 2, 30_000));
    }
}

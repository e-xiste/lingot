//! Index de trigrammes (`contains`, 15 décembre 2026) : deux arbres par
//! index.
//!
//! - **Les textes récents** (`i/<table>/tri(<col>)~new`) : `id` → forme
//!   pliée du texte (`search::gram_fold`). Une écriture n'y pose qu'une
//!   clé : une page, quel que soit le texte.
//! - **Les listes** (`i/<table>/tri(<col>)`) : (tranche d'`id`, trigramme) →
//!   les lignes de la tranche qui portent ce trigramme. Rangées par tranche
//!   d'abord : les listes que touchent des lignes nouvelles sont voisines,
//!   et les verser coûte des pages en proportion des octets écrits, pas du
//!   nombre de trigrammes.
//!
//! Quand `MERGE_AT` textes récents attendent, la transaction qui pose le
//! dernier les verse tous dans les listes. Une mesure (Réservations, 200 000
//! lignes) a donné la raison : tenir les listes à chaque écriture touchait
//! une page par trigramme, vingt à trente par ligne, et divisait le débit
//! des créations par trois.
//!
//! Les listes sont un **sur-ensemble** : une ligne supprimée ou un texte
//! changé y laissent leurs anciennes entrées, que la reconstruction de
//! l'index (`lingot migrate`) retire. Le lecteur relit chaque candidate et
//! lui applique le filtre de la vue : une entrée de trop coûte une lecture,
//! jamais un résultat.

use crate::db::{Reader, StoreError, WriteTx};
use crate::search::{GRAM_LONG, GRAM_TEXT_BYTES, SearchDef, each_gram_folded, gram_fold};
use std::collections::BTreeMap;
use std::ops::Bound;

/// Textes récents au-delà desquels ils sont versés dans les listes.
pub const MERGE_AT: u64 = 1024;

/// Une tranche couvre `1 << SLICE_BITS` identifiants.
pub const SLICE_BITS: u32 = 16;

/// Premier octet d'un texte récent : la forme pliée suit.
const TEXT: u8 = 0;
/// Premier octet d'un texte récent trop long pour être découpé.
const LONG: u8 = 1;

/// L'arbre des textes récents d'un index de trigrammes : celui qui suit
/// l'arbre des listes (`compile::build_searches` les crée ensemble).
pub fn recent_tree(def: &SearchDef) -> usize {
    def.tree + 1
}

pub fn slice_of(id: u64) -> u64 {
    id >> SLICE_BITS
}

/// Clé d'une liste : la tranche (6 octets), puis le trigramme.
pub fn list_key(slice: u64, gram: &str, out: &mut Vec<u8>) {
    out.clear();
    out.extend_from_slice(&slice.to_be_bytes()[2..]);
    out.extend_from_slice(gram.as_bytes());
}

/// Écrit une liste : rangs croissants dans la tranche, le premier puis les
/// écarts, en entiers de longueur variable.
fn encode(lows: &[u16], out: &mut Vec<u8>) {
    out.clear();
    let mut prev = 0u32;
    for (n, &l) in lows.iter().enumerate() {
        let mut gap = if n == 0 { u32::from(l) } else { u32::from(l) - prev };
        prev = u32::from(l);
        while gap >= 0x80 {
            out.push(gap as u8 | 0x80);
            gap >>= 7;
        }
        out.push(gap as u8);
    }
}

/// Relit une liste écrite par `encode`. Une valeur abîmée s'arrête où elle
/// cesse d'être lisible.
pub fn decode(val: &[u8], out: &mut Vec<u16>) {
    out.clear();
    let (mut acc, mut shift, mut at) = (0u32, 0u32, 0u32);
    let mut first = true;
    for &b in val {
        acc |= u32::from(b & 0x7f) << shift;
        if b & 0x80 != 0 {
            shift += 7;
            if shift > 21 {
                return;
            }
            continue;
        }
        at = if first { acc } else { at + acc };
        first = false;
        let Ok(low) = u16::try_from(at) else { return };
        out.push(low);
        (acc, shift) = (0, 0);
    }
}

/// Le texte indexé d'une ligne.
fn text_of<'a>(def: &SearchDef, vals: &'a [crate::Value]) -> Option<&'a str> {
    match def.cols.first().and_then(|&c| vals.get(c)) {
        Some(crate::Value::Text(t)) => Some(t),
        _ => None,
    }
}

/// Pose le texte d'une ligne nouvelle ou modifiée parmi les textes récents ;
/// verse le tout dans les listes quand `MERGE_AT` attendent.
pub fn put_row(w: &WriteTx, def: &SearchDef, vals: &[crate::Value], id: u64) -> Result<(), StoreError> {
    let tree = recent_tree(def);
    let Some(text) = text_of(def, vals) else {
        w.del(tree, &id.to_be_bytes())?;
        return Ok(());
    };
    let folded = gram_fold(text);
    let mut val = Vec::with_capacity(folded.len() + 1);
    if folded.len() > GRAM_TEXT_BYTES {
        val.push(LONG);
    } else {
        val.push(TEXT);
        val.extend_from_slice(folded.as_bytes());
    }
    w.put(tree, &id.to_be_bytes(), &val)?;
    if w.len(tree)? >= MERGE_AT {
        merge(w, def)?;
    }
    Ok(())
}

/// Retire une ligne supprimée des textes récents. Ses entrées dans les
/// listes restent (sur-ensemble).
pub fn drop_row(w: &WriteTx, def: &SearchDef, id: u64) -> Result<(), StoreError> {
    w.del(recent_tree(def), &id.to_be_bytes())?;
    Ok(())
}

/// Listes en mémoire : (tranche, trigramme) → rangs dans la tranche.
type Lists = BTreeMap<(u64, String), Vec<u16>>;

fn add(lists: &mut Lists, id: u64, val: &[u8]) -> usize {
    let mut n = 0;
    let mut push = |g: &str| {
        lists.entry((slice_of(id), g.to_string())).or_default().push(id as u16);
        n += 1;
    };
    match val.split_first() {
        Some((&TEXT, text)) => {
            if let Ok(folded) = std::str::from_utf8(text) {
                each_gram_folded(folded, &mut push);
            }
        }
        Some((&LONG, _)) => push(GRAM_LONG),
        _ => {}
    }
    n
}

/// Ajoute des listes en mémoire à celles de l'arbre, dans l'ordre des clés.
fn write(w: &WriteTx, tree: usize, lists: &mut Lists) -> Result<(), StoreError> {
    let (mut key, mut val, mut old) = (Vec::new(), Vec::new(), Vec::new());
    for ((slice, gram), mut lows) in std::mem::take(lists) {
        list_key(slice, &gram, &mut key);
        if w.get(tree, &key, &mut val)? {
            decode(&val, &mut old);
            lows.extend_from_slice(&old);
        }
        lows.sort_unstable();
        lows.dedup();
        encode(&lows, &mut val);
        w.put(tree, &key, &val)?;
    }
    Ok(())
}

/// Verse les textes récents dans les listes.
pub fn merge(w: &WriteTx, def: &SearchDef) -> Result<(), StoreError> {
    let recent = recent_tree(def);
    let mut lists = Lists::new();
    let mut keys: Vec<Vec<u8>> = Vec::new();
    w.scan(recent, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        if let Ok(id) = <[u8; 8]>::try_from(k) {
            add(&mut lists, u64::from_be_bytes(id), v);
        }
        keys.push(k.to_vec());
        Ok(true)
    })?;
    write(w, def.tree, &mut lists)?;
    // Clé par clé, sous le journal d'annulation : l'action qui verse peut
    // encore échouer et se défaire.
    for k in &keys {
        w.del(recent, k)?;
    }
    Ok(())
}

/// Entrées gardées en mémoire, à la reconstruction, avant d'être écrites.
const REBUILD_CHUNK: usize = 4_000_000;

/// Reconstruit l'index à partir des lignes de la table (`(id, ligne
/// encodée)`) : import et migration. Les listes sont alors exactes, et aucun
/// texte récent n'attend.
pub fn rebuild(
    w: &WriteTx,
    t: &crate::schema::TableDef,
    def: &SearchDef,
    rows: &[(u64, Vec<u8>)],
) -> Result<(), StoreError> {
    w.clear(def.tree)?;
    w.clear(recent_tree(def))?;
    let Some(&col) = def.cols.first() else {
        return Ok(());
    };
    let mut lists = Lists::new();
    let mut held = 0;
    let mut val = Vec::new();
    for (id, row) in rows {
        let crate::Value::Text(text) = t.layout.get(row, *id, col) else {
            continue;
        };
        let folded = gram_fold(&text);
        val.clear();
        if folded.len() > GRAM_TEXT_BYTES {
            val.push(LONG);
        } else {
            val.push(TEXT);
            val.extend_from_slice(folded.as_bytes());
        }
        held += add(&mut lists, *id, &val);
        if held >= REBUILD_CHUNK {
            write(w, def.tree, &mut lists)?;
            held = 0;
        }
    }
    write(w, def.tree, &mut lists)
}

/// Les textes récents qui contiennent `needle` (déjà plié), ou trop longs
/// pour le savoir : leurs `id`, croissants. `seen` reçoit le nombre de textes
/// lus.
pub fn recent_matches<R: Reader>(
    r: &R,
    def: &SearchDef,
    needle: &str,
    out: &mut Vec<u64>,
    seen: &mut u64,
) -> Result<(), StoreError> {
    let finder = Finder::new(needle.as_bytes());
    r.scan(recent_tree(def), Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        *seen += 1;
        let hit = match v.split_first() {
            Some((&TEXT, text)) => finder.is_in(text),
            Some((&LONG, _)) => true,
            _ => false,
        };
        if hit && let Ok(id) = <[u8; 8]>::try_from(k) {
            out.push(u64::from_be_bytes(id));
        }
        Ok(true)
    })
}

/// Recherche d'un motif d'octets, par son octet le plus rare en tête de
/// comparaison : sans dépendance, et assez pour mille textes courts.
struct Finder<'a> {
    needle: &'a [u8],
}

impl<'a> Finder<'a> {
    fn new(needle: &'a [u8]) -> Finder<'a> {
        Finder { needle }
    }

    fn is_in(&self, hay: &[u8]) -> bool {
        let n = self.needle;
        let Some((&first, rest)) = n.split_first() else {
            return true;
        };
        if hay.len() < n.len() {
            return false;
        }
        let last = hay.len() - n.len();
        let mut at = 0;
        while at <= last {
            match hay[at..=last].iter().position(|&b| b == first) {
                Some(p) => {
                    let s = at + p;
                    if &hay[s + 1..s + n.len()] == rest {
                        return true;
                    }
                    at = s + 1;
                }
                None => return false,
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_read_back_as_written() {
        let (mut buf, mut out) = (Vec::new(), Vec::new());
        for lows in [
            vec![],
            vec![0],
            vec![65535],
            vec![0, 1, 2, 127, 128, 129, 16383, 16384, 65534, 65535],
            (0..=65535).collect::<Vec<u16>>(),
            (0..=65535).step_by(257).collect(),
        ] {
            encode(&lows, &mut buf);
            decode(&buf, &mut out);
            assert_eq!(out, lows);
        }
        // Une liste dense tient en un octet par ligne.
        encode(&(0..1000).collect::<Vec<u16>>(), &mut buf);
        assert_eq!(buf.len(), 1000);
    }

    #[test]
    fn a_damaged_list_stops_where_it_cannot_be_read() {
        let mut out = Vec::new();
        decode(&[5, 0xff, 0xff, 0xff, 0xff, 0xff], &mut out);
        assert_eq!(out, [5]);
        decode(&[0xff, 0xff, 0x03, 1], &mut out);
        assert_eq!(out, [65535]);
    }

    #[test]
    fn a_pattern_is_found_anywhere_in_a_text() {
        let f = |n: &str, h: &str| Finder::new(n.as_bytes()).is_in(h.as_bytes());
        assert!(f("", "") && f("", "abc") && f("abc", "abc") && f("c", "abc") && f("bc", "abc"));
        assert!(f("aab", "aaab") && f("été", "un été chaud"));
        assert!(!f("abcd", "abc") && !f("x", "") && !f("ac", "abc") && !f("aab", "abab"));
    }

    #[test]
    fn keys_of_a_slice_are_neighbours() {
        let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
        list_key(1, "zzz", &mut a);
        list_key(2, "aaa", &mut b);
        list_key(2, "aab", &mut c);
        assert!(a < b && b < c);
        assert_eq!(slice_of(65535), 0);
        assert_eq!(slice_of(65536), 1);
    }
}

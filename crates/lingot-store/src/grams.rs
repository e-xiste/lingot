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
//! dernier verse dans les listes ceux de la tranche qui en compte le plus
//! (26 décembre 2026, #42). Une mesure (Réservations, 200 000
//! lignes) a donné la raison : tenir les listes à chaque écriture touchait
//! une page par trigramme, vingt à trente par ligne, et divisait le débit
//! des créations par trois.
//!
//! Une tranche a deux niveaux de listes, dans le même arbre (31 décembre
//! 2026, #42) : les **petites**, sous la clé [`young`] de la tranche, et les
//! **grandes**. Moins de [`DIRECT`] textes d'un coup vont aux petites ; elles
//! passent dans les grandes, toutes ensemble, quand la tranche y compte
//! [`PROMOTE`] textes. Des modifications éparses versaient une soixantaine de
//! textes à la fois dans les grandes listes, et chacune se réécrivait en
//! entier : 270 Kio par modification sur un million de notes.
//!
//! Les trigrammes d'un texte versé sont **tous au même niveau** : le lecteur
//! peut donc chercher un motif dans chaque niveau à part.
//!
//! Les listes sont un **sur-ensemble** : une ligne supprimée ou un texte
//! changé y laissent leurs anciennes entrées, que la reconstruction de
//! l'index (`lingot migrate`) retire. Le lecteur relit chaque candidate et
//! lui applique le filtre de la vue : une entrée de trop coûte une lecture,
//! jamais un résultat.

use crate::db::{Reader, Run, StoreError, WriteTx};
use crate::search::{GRAM_LONG, GRAM_TEXT_BYTES, SearchDef, each_gram_folded, gram_fold};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::hash::BuildHasherDefault;
use std::ops::Bound;

/// Textes récents au-delà desquels ils sont versés dans les listes.
pub const MERGE_AT: u64 = 1024;

/// Textes d'une tranche versés d'un coup à partir desquels ils vont droit aux
/// grandes listes : des créations, voisines, remplissent leur tranche.
pub const DIRECT: usize = 512;

/// Textes versés dans les petites listes d'une tranche au-delà desquels elles
/// passent dans les grandes.
pub const PROMOTE: u64 = 4096;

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

/// La tranche sous laquelle se rangent les petites listes de `slice`. Un `id`
/// est positif sur 63 bits : le bit 47 d'une tranche est toujours libre.
pub fn young(slice: u64) -> u64 {
    slice | 1 << 47
}

/// Clé du compte des textes versés dans les petites listes de `slice` : sans
/// trigramme, elle précède toutes ses listes. Absente : elles sont vides.
pub fn young_count_key(slice: u64, out: &mut Vec<u8>) {
    list_key(young(slice), "", out);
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

fn push_gap(out: &mut Vec<u8>, mut gap: u32) {
    while gap >= 0x80 {
        out.push(gap as u8 | 0x80);
        gap >>= 7;
    }
    out.push(gap as u8);
}

/// Ajoute à la liste encodée `old` les rangs `new` (croissants, doublons
/// permis), dans `out`, en un passage : la partie d'avant la première
/// insertion et celle d'après la dernière sont recopiées telles quelles,
/// sans décoder ni trier (#42 : une liste courante d'une tranche compte des
/// dizaines de milliers de rangs, et une modification en ajoute un ou deux).
/// `Some(false)` : tous y étaient déjà, `out` est sans objet. `None` : liste
/// illisible, à refaire par `decode`.
fn insert(old: &[u8], new: &[u16], out: &mut Vec<u8>) -> Option<bool> {
    out.clear();
    let (mut i, mut at) = (0usize, 0usize);
    // `out` tient déjà le début de `old` et des insertions.
    let mut live = false;
    // Dernier rang de la sortie (ou du début recopié), s'il y en a un.
    let mut tail: Option<u32> = None;
    let mut prev: Option<u32> = None;
    let emit = |out: &mut Vec<u8>, tail: &mut Option<u32>, n: u32| {
        push_gap(out, n - tail.unwrap_or(0));
        *tail = Some(n);
    };
    while at < old.len() {
        let start = at;
        let (mut acc, mut shift) = (0u32, 0u32);
        loop {
            let b = *old.get(at)?;
            at += 1;
            acc |= u32::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                break;
            }
            shift += 7;
            if shift > 21 {
                return None;
            }
        }
        let v = match prev {
            None => acc,
            Some(p) => p.checked_add(acc)?,
        };
        // `encode` n'écrit d'écart nul que pour un premier rang nul.
        if v > u32::from(u16::MAX) || (prev.is_some() && acc == 0) {
            return None;
        }
        prev = Some(v);
        while let Some(&n) = new.get(i)
            && u32::from(n) < v
        {
            let n = u32::from(n);
            if tail != Some(n) {
                if !live {
                    out.extend_from_slice(&old[..start]);
                    live = true;
                }
                emit(out, &mut tail, n);
            }
            i += 1;
        }
        while new.get(i).is_some_and(|&n| u32::from(n) == v) {
            i += 1;
        }
        if live {
            emit(out, &mut tail, v);
            if i == new.len() {
                out.extend_from_slice(&old[at..]);
                return Some(true);
            }
        } else {
            tail = Some(v);
        }
    }
    for &n in &new[i..] {
        let n = u32::from(n);
        if tail != Some(n) {
            if !live {
                out.extend_from_slice(old);
                live = true;
            }
            emit(out, &mut tail, n);
        }
    }
    Some(live)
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

/// Le texte indexé d'une ligne. `col` rend le texte de la n-ième colonne de
/// l'index. Une colonne : le sien, ou rien si elle est nulle. Plusieurs
/// (`n.title || ' ' || n.body`, #47) : leurs textes joints par une espace,
/// une colonne nulle comptant pour vide. Le texte que la vue calcule est
/// alors celui-là, ou `null`, qui ne répond jamais : l'index reste un
/// sur-ensemble.
fn text_of<'a>(n: usize, col: impl Fn(usize) -> Option<Cow<'a, str>>) -> Option<Cow<'a, str>> {
    if n == 1 {
        return col(0);
    }
    let mut out = String::new();
    for i in 0..n {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(col(i).as_deref().unwrap_or(""));
    }
    Some(Cow::Owned(out))
}

/// Pose le texte d'une ligne nouvelle ou modifiée parmi les textes récents ;
/// quand `MERGE_AT` attendent, verse ceux de la tranche la plus fournie.
///
/// Verser une tranche réécrit ses listes, chacune jusqu'à une valeur par
/// ligne de la tranche (dizaines de Kio pour un trigramme courant). Des
/// créations tombent dans une tranche : rien ne change pour elles. Des
/// modifications de lignes éparses touchent toutes les tranches : tout
/// verser d'un coup réécrivait les listes de chacune dans une seule
/// écriture, 250 ms toutes les 1 024 modifications sur 200 000 notes, 0,5 à
/// 1,7 s sur un million (#42). Une tranche à la fois fait le même travail
/// en tout, en arrêts autant de fois plus courts qu'il y a de tranches.
pub fn put_row(w: &WriteTx, def: &SearchDef, vals: &[crate::Value], id: u64) -> Result<(), StoreError> {
    let tree = recent_tree(def);
    let text = text_of(def.cols.len(), |i| match vals.get(def.cols[i]) {
        Some(crate::Value::Text(t)) => Some(Cow::Borrowed(&**t)),
        _ => None,
    });
    let Some(text) = text else {
        w.del(tree, &id.to_be_bytes())?;
        return Ok(());
    };
    let folded = gram_fold(&text);
    let mut val = Vec::with_capacity(folded.len() + 1);
    if folded.len() > GRAM_TEXT_BYTES {
        val.push(LONG);
    } else {
        val.push(TEXT);
        val.extend_from_slice(folded.as_bytes());
    }
    w.put(tree, &id.to_be_bytes(), &val)?;
    if w.len(tree)? >= MERGE_AT {
        merge_slice(w, def, fullest_slice(w, tree)?)?;
    }
    Ok(())
}

/// La tranche qui compte le plus de textes récents (la plus basse à
/// égalité).
fn fullest_slice(w: &WriteTx, tree: usize) -> Result<u64, StoreError> {
    let (mut best, mut best_n) = (0u64, 0u64);
    let (mut cur, mut n) = (u64::MAX, 0u64);
    w.scan(tree, Bound::Unbounded, Bound::Unbounded, &mut |k, _| {
        if let Ok(id) = <[u8; 8]>::try_from(k) {
            let s = slice_of(u64::from_be_bytes(id));
            if s != cur {
                cur = s;
                n = 0;
            }
            n += 1;
            if n > best_n {
                (best, best_n) = (s, n);
            }
        }
        Ok(true)
    })?;
    Ok(best)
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
    let (mut key, mut val, mut old, mut out) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for ((slice, gram), mut lows) in std::mem::take(lists) {
        list_key(slice, &gram, &mut key);
        if w.get(tree, &key, &mut val)? {
            lows.sort_unstable();
            match insert(&val, &lows, &mut out) {
                // Une ligne modifiée qui garde ce trigramme : rien à écrire.
                Some(false) => continue,
                Some(true) => {
                    w.put(tree, &key, &out)?;
                    continue;
                }
                None => {}
            }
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

/// Verse dans les listes les textes récents de la tranche `slice`.
fn merge_slice(w: &WriteTx, def: &SearchDef, slice: u64) -> Result<(), StoreError> {
    let recent = recent_tree(def);
    let mut lists = Lists::new();
    let mut keys: Vec<Vec<u8>> = Vec::new();
    let lo = (slice << SLICE_BITS).to_be_bytes();
    let hi = ((slice + 1) << SLICE_BITS).to_be_bytes();
    w.scan(
        recent,
        Bound::Included(&lo[..]),
        Bound::Excluded(&hi[..]),
        &mut |k, v| {
            if let Ok(id) = <[u8; 8]>::try_from(k) {
                add(&mut lists, u64::from_be_bytes(id), v);
            }
            keys.push(k.to_vec());
            Ok(true)
        },
    )?;
    if keys.len() >= DIRECT {
        write(w, def.tree, &mut lists)?;
    } else {
        write_young(w, def.tree, slice, lists, keys.len() as u64)?;
    }
    // Clé par clé, sous le journal d'annulation : l'action qui verse peut
    // encore échouer et se défaire.
    for k in &keys {
        w.del(recent, k)?;
    }
    Ok(())
}

/// Verse `n` textes de la tranche dans ses petites listes, puis les passe dans
/// les grandes si elles en comptent `PROMOTE`.
fn write_young(w: &WriteTx, tree: usize, slice: u64, lists: Lists, n: u64) -> Result<(), StoreError> {
    let mut small: Lists = lists.into_iter().map(|((s, g), l)| ((young(s), g), l)).collect();
    write(w, tree, &mut small)?;
    let (mut count_key, mut val) = (Vec::new(), Vec::new());
    young_count_key(slice, &mut count_key);
    let before = if w.get(tree, &count_key, &mut val)? {
        // Illisible : passer dans les grandes listes remet tout d'aplomb.
        <[u8; 8]>::try_from(val.as_slice()).map_or(PROMOTE, u64::from_be_bytes)
    } else {
        0
    };
    let total = before.saturating_add(n);
    if total < PROMOTE {
        w.put(tree, &count_key, &total.to_be_bytes())?;
        return Ok(());
    }
    let mut end = Vec::new();
    young_count_key(slice + 1, &mut end);
    let mut big = Lists::new();
    let mut keys: Vec<Vec<u8>> = Vec::new();
    w.scan(
        tree,
        Bound::Included(count_key.as_slice()),
        Bound::Excluded(end.as_slice()),
        &mut |k, v| {
            if let Some(gram) = k.get(count_key.len()..).and_then(|g| std::str::from_utf8(g).ok())
                && !gram.is_empty()
            {
                let mut lows = Vec::new();
                decode(v, &mut lows);
                big.insert((slice, gram.to_string()), lows);
            }
            keys.push(k.to_vec());
            Ok(true)
        },
    )?;
    write(w, tree, &mut big)?;
    for k in &keys {
        w.del(tree, k)?;
    }
    Ok(())
}

/// Fils de la reconstruction : une tranche chacun. Quatre tranches tiennent
/// en mémoire, encodées, sous la centaine de Mio pour des textes de 400
/// caractères.
const REBUILD_THREADS: usize = 4;

/// Un trigramme sur 64 bits : 21 bits par caractère, le premier en tête,
/// zéro pour un caractère absent. L'ordre de ces nombres est celui des
/// clés : l'UTF-8 se range comme ses points de code, et un préfixe passe
/// avant ce qu'il commence.
fn pack(chars: [Option<char>; 3]) -> u64 {
    chars
        .iter()
        .fold(0, |n, c| n << 21 | c.map_or(0, |c| u64::from(u32::from(c)) + 1))
}

fn unpack(n: u64, out: &mut String) {
    out.clear();
    if n == PACKED_LONG {
        out.push_str(GRAM_LONG);
        return;
    }
    for shift in [42, 21, 0] {
        let c = (n >> shift) as u32 & 0x1f_ffff;
        if let Some(c) = c.checked_sub(1).and_then(char::from_u32) {
            out.push(c);
        }
    }
}

/// Hachage d'un trigramme compact : une multiplication, les bits hauts
/// ramenés en bas. Les clés viennent des textes de l'application, lus pendant
/// un import ou une migration, jamais d'une requête.
#[derive(Default)]
struct GramHasher(u64);

impl std::hash::Hasher for GramHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(self.0 ^ u64::from(b));
        }
    }
    fn write_u64(&mut self, n: u64) {
        let h = n.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = h ^ h >> 32;
    }
}

/// Une liste encodée au fil de l'eau (la forme d'`encode`) et son dernier rang.
#[derive(Default)]
struct Packed {
    last: Option<u16>,
    bytes: Vec<u8>,
}

impl Packed {
    /// Ajoute un rang, au moins égal au dernier ; un doublon ne change rien.
    fn push(&mut self, low: u16) {
        if self.last == Some(low) {
            return;
        }
        push_gap(&mut self.bytes, u32::from(low) - u32::from(self.last.unwrap_or(0)));
        self.last = Some(low);
    }
}

type PackedLists = HashMap<u64, Packed, BuildHasherDefault<GramHasher>>;

/// La clé compacte de la marque `GRAM_LONG`, qui a quatre caractères.
const PACKED_LONG: u64 = u64::MAX;

/// Ajoute les trigrammes d'un texte plié, les mêmes qu'`each_gram_folded` : un
/// par caractère, les deux derniers plus courts.
fn add_packed(lists: &mut PackedLists, low: u16, folded: &str) {
    let mut add = |gram| lists.entry(gram).or_default().push(low);
    if folded.len() > GRAM_TEXT_BYTES {
        add(PACKED_LONG);
        return;
    }
    let (mut a, mut b) = (None, None);
    for c in folded.chars() {
        if a.is_some() {
            add(pack([a, b, Some(c)]));
        }
        (a, b) = (b, Some(c));
    }
    if a.is_some() {
        add(pack([a, b, None]));
    }
    if b.is_some() {
        add(pack([b, None, None]));
    }
}

/// Les listes d'une tranche, dans l'ordre des clés. `rows` : ses lignes, par
/// `id` croissant.
fn slice_lists(layout: &crate::codec::RowLayout, cols: &[usize], rows: &[&(u64, Vec<u8>)]) -> Vec<(u64, Vec<u8>)> {
    let mut lists = PackedLists::default();
    for (id, row) in rows {
        let text = text_of(cols.len(), |i| match layout.get(row, *id, cols[i]) {
            crate::Value::Text(t) => Some(Cow::Owned(t.to_string())),
            _ => None,
        });
        if let Some(text) = text {
            add_packed(&mut lists, *id as u16, &gram_fold(&text));
        }
    }
    in_order(lists)
}

fn in_order(lists: PackedLists) -> Vec<(u64, Vec<u8>)> {
    let mut out: Vec<(u64, Vec<u8>)> = lists.into_iter().map(|(g, l)| (g, l.bytes)).collect();
    out.sort_unstable_by_key(|(g, _)| *g);
    out
}

/// Reconstruit l'index à partir des lignes de la table (`(id, ligne
/// encodée)`) : import et migration. Les listes sont alors exactes, et aucun
/// texte récent n'attend.
///
/// Les tranches se calculent à part, une par fil, et s'écrivent dans l'ordre
/// (2 janvier 2027, #47) : un million de notes porte 400 millions de
/// trigrammes, qu'un arbre de chaînes rangeait un à un sur un seul cœur.
pub fn rebuild(
    w: &WriteTx,
    t: &crate::schema::TableDef,
    def: &SearchDef,
    rows: &[(u64, Vec<u8>)],
) -> Result<(), StoreError> {
    w.clear(def.tree)?;
    w.clear(recent_tree(def))?;
    let mut sorted: Vec<&(u64, Vec<u8>)> = rows.iter().collect();
    sorted.sort_by_key(|r| r.0);
    let slices: Vec<&[&(u64, Vec<u8>)]> = sorted.chunk_by(|a, b| slice_of(a.0) == slice_of(b.0)).collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(REBUILD_THREADS));
    let (mut gram, mut key, mut run) = (String::new(), Vec::new(), Run::default());
    for group in slices.chunks(threads) {
        let done: Vec<_> = std::thread::scope(|s| {
            let work: Vec<_> = group
                .iter()
                .map(|rows| s.spawn(move || slice_lists(&t.layout, &def.cols, rows)))
                .collect();
            work.into_iter().map(|h| h.join()).collect()
        });
        for (rows, lists) in group.iter().zip(done) {
            let lists = lists.map_err(|_| StoreError("a thread of the trigram index rebuild stopped".into()))?;
            for (g, val) in lists {
                unpack(g, &mut gram);
                list_key(slice_of(rows[0].0), &gram, &mut key);
                run.push(&key, &val, 0);
            }
            w.put_run(def.tree, &mut run)?;
        }
    }
    Ok(())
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

    /// La reconstruction écrit les mêmes listes que le chemin des écritures.
    #[test]
    fn packed_lists_are_those_of_the_write_path() {
        let words = [
            "",
            "a",
            "é",
            "ab",
            "日本語",
            "\u{1}\u{1}\u{1}",
            "😀x",
            "l'été à Évreux",
            "aaaa aaaa",
            "\u{10ffff}z\u{0}",
        ];
        let mut lists = Lists::new();
        let mut packed = PackedLists::default();
        for id in 0..3000u64 {
            let n = id as usize;
            let mut text = format!("{} {} {n}", words[n % 10], words[n / 7 % 10]);
            if n.is_multiple_of(5) {
                text = words[n / 5 % 10].into();
            }
            if n.is_multiple_of(97) {
                text = text.repeat(400);
            }
            let folded = gram_fold(&text);
            let mut val = vec![if folded.len() > GRAM_TEXT_BYTES { LONG } else { TEXT }];
            val.extend_from_slice(folded.as_bytes());
            add(&mut lists, id, &val);
            add_packed(&mut packed, id as u16, &folded);
        }
        let (mut gram, mut val) = (String::new(), Vec::new());
        let mut got: Vec<(String, Vec<u8>)> = in_order(packed)
            .into_iter()
            .map(|(g, v)| {
                unpack(g, &mut gram);
                (gram.clone(), v)
            })
            .collect();
        // Seule la marque des longs textes sort de l'ordre des clés.
        assert!(got.iter().rev().skip(1).rev().is_sorted_by(|a, b| a.0 < b.0));
        got.sort();
        let want: Vec<(String, Vec<u8>)> = lists
            .into_iter()
            .map(|((_, g), mut lows)| {
                lows.sort_unstable();
                lows.dedup();
                encode(&lows, &mut val);
                (g, val.clone())
            })
            .collect();
        assert!(want.iter().any(|(g, _)| g == GRAM_LONG));
        assert_eq!(got, want);
    }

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

#[cfg(test)]
mod insert_tests {
    use super::*;

    fn reference(old: &[u16], new: &[u16]) -> Vec<u16> {
        let mut all: Vec<u16> = old.iter().chain(new).copied().collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    #[test]
    fn insert_matches_decode_sort_encode() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = |m: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % m
        };
        let (mut enc, mut out, mut back) = (Vec::new(), Vec::new(), Vec::new());
        for round in 0..3000 {
            let span = [8u64, 300, 65_536][round % 3];
            let mut old: Vec<u16> = (0..next(200)).map(|_| next(span) as u16).collect();
            old.sort_unstable();
            old.dedup();
            let mut new: Vec<u16> = (0..next(6)).map(|_| next(span) as u16).collect();
            if round % 5 == 0 && !old.is_empty() {
                new.push(old[next(old.len() as u64) as usize]);
            }
            new.sort_unstable();
            encode(&old, &mut enc);
            let want = reference(&old, &new);
            match insert(&enc, &new, &mut out) {
                Some(true) => {
                    decode(&out, &mut back);
                    assert_eq!(back, want, "old {old:?} new {new:?}");
                    assert_ne!(want, old);
                }
                Some(false) => assert_eq!(want, old, "old {old:?} new {new:?}"),
                None => panic!("readable list refused: {old:?}"),
            }
        }
    }

    #[test]
    fn an_unreadable_list_is_left_to_decode() {
        let mut out = Vec::new();
        assert_eq!(insert(&[0x80, 0x80, 0x80, 0x80], &[1], &mut out), None);
        assert_eq!(insert(&[0x80], &[1], &mut out), None);
    }
}

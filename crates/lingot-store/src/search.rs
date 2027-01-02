//! Recherche plein texte : analyse des textes en mots, index inversé déduit
//! des vues qui cherchent (`matches(n.title, n.body, :q)`).
//!
//! Un index de recherche est un arbre `i/<table>/<nom>`. Une clé regroupe
//! les lignes d'un mot dont les `id` tombent dans un même paquet de 256
//! (`id >> 8`) :
//!
//! ```text
//! clé    = colonnes de partition encodées (comme un index), mot (texte de
//!          clé, fin 00 00), puis le complément du paquet (`!(id >> 8)`) sur
//!          8 octets
//! valeur = deux octets par ligne du paquet qui contient le mot : l'octet
//!          bas de l'`id`, puis le poids du mot dans la ligne ; rangés de
//!          l'`id` le plus grand au plus petit
//! ```
//!
//! Le complément range les lignes d'un mot de la plus récente à la plus
//! ancienne : une recherche les parcourt dans l'ordre de `order by x.id
//! desc`, et l'intersection de plusieurs mots avance par sauts dans cet
//! ordre. Le paquet est fixé par l'`id` seul : le contenu de l'arbre ne
//! dépend que des lignes, pas de l'ordre des écritures, et une
//! reconstruction rend le même arbre, octet pour octet. Regrouper divise le
//! nombre de clés : les lignes écrites ensemble (des `id` voisins) partagent
//! les clés de leurs mots fréquents, et une transaction touche moins de pages
//! (8 décembre 2026, voir `docs/08-decisions.md`).
//!
//! L'analyse est la même à l'écriture et à la lecture : découpage en suites
//! de lettres et de chiffres (Unicode), minuscules, accents retirés (lettres
//! latines et grecques ; marques combinantes ignorées), mots de 2 à 40
//! caractères. Aucune racinisation : `chats` ne trouve pas `chat`, sauf par
//! le préfixe du dernier mot de la requête.

use crate::codec::{KeyCol, encode_key_part, encode_text_prefix, prefix_end};
use crate::db::{Reader, StoreError, WriteTx};
use crate::schema::TableDef;
use crate::value::{ColType, Value};
use std::collections::BTreeMap;

/// Un mot plus court n'est ni indexé ni cherché.
pub const TERM_MIN_CHARS: usize = 2;
/// Un mot plus long (adresse, empreinte, suite sans espace) n'est ni indexé
/// ni cherché.
pub const TERM_MAX_CHARS: usize = 40;
/// Occurrences d'un mot comptées au plus dans une colonne : répéter un mot
/// ne fait pas monter une ligne au-delà.
pub const TF_CAP: u32 = 3;
/// Colonnes au plus dans un `matches(...)`.
pub const SEARCH_COLS_MAX: usize = 8;
/// Mots distincts au plus dans une requête ; au-delà, `too_costly`.
pub const QUERY_TERMS_MAX: usize = 16;

/// Un index de recherche d'une table.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchDef {
    /// `notebook_id+match(title,body)`, ou `match(title)` sans partition.
    pub name: String,
    pub tree: usize,
    /// Colonnes de partition : les égalités de la vue, dans cet ordre.
    pub part: Vec<KeyCol>,
    /// Colonnes `text` analysées, dans l'ordre de `matches(...)` : la
    /// première pèse le plus. Pour un index géographique : latitude, puis
    /// longitude.
    pub cols: Vec<usize>,
    /// Index géographique (`within`, `inside`) : une entrée par ligne, rangée
    /// par cellule (`crate::geo`), et non par mot.
    pub geo: bool,
    /// Index de trigrammes (`contains`, 15 décembre 2026) : les « mots » sont
    /// les suites de trois caractères du texte de `cols`, jointes par une
    /// espace (voir `each_gram`), sans partition ni poids. Il ne mène pas une vue : il
    /// présélectionne les lignes d'un parcours filtré par `contains`.
    pub tri: bool,
}

/// Octets, après `unaccent`, au-delà desquels un texte n'est plus découpé en
/// trigrammes : la ligne porte alors la seule marque `GRAM_LONG`, et toute
/// présélection la retient. Une écriture garde ainsi un coût borné (au plus
/// un trigramme par octet), et un long texte reste trouvé, par le parcours.
pub const GRAM_TEXT_BYTES: usize = 1024;

/// Marque d'une ligne dont le texte dépasse `GRAM_TEXT_BYTES` : quatre
/// caractères, ce qu'aucun trigramme n'est.
pub const GRAM_LONG: &str = "\u{1}\u{1}\u{1}\u{1}";

/// Appelle `f` pour chaque trigramme de `text` : le texte passe par
/// `unaccent` (minuscules, sans accent : la forme que comparent
/// `contains(lower(x), lower(:q))` et `contains(unaccent(x), unaccent(:q))`,
/// et que toute sous-chaîne exacte garde), puis chaque position donne les
/// trois caractères qui y commencent ; les deux dernières positions donnent
/// les deux, puis le seul caractère qui restent. Un motif d'un ou deux
/// caractères est ainsi le début d'un trigramme de chaque texte qui le
/// contient. Rend `false` (et n'appelle `f` que pour `GRAM_LONG`) quand le
/// texte est trop long pour être découpé.
pub fn each_gram(text: &str, mut f: impl FnMut(&str)) -> bool {
    let folded = gram_fold(text);
    if folded.len() > GRAM_TEXT_BYTES {
        f(GRAM_LONG);
        return false;
    }
    each_gram_folded(&folded, &mut f);
    true
}

/// La forme d'un texte dans un index de trigrammes : `unaccent`, puis le `s`
/// long (`ſ`, que `unaccent` rend pour `ẛ`) ramené à `s`. Elle est la même
/// pour un texte, sa minuscule et son `unaccent` (essai
/// `the_folded_form_is_stable_under_lower_and_unaccent`).
pub fn gram_fold(text: &str) -> String {
    let u = unaccent(text);
    if u.contains('ſ') { u.replace('ſ', "s") } else { u }
}

/// Les trigrammes d'un texte déjà passé par `gram_fold`.
pub fn each_gram_folded(folded: &str, f: &mut dyn FnMut(&str)) {
    let starts: Vec<usize> = folded.char_indices().map(|(i, _)| i).collect();
    for (n, &at) in starts.iter().enumerate() {
        let end = starts.get(n + 3).copied().unwrap_or(folded.len());
        f(&folded[at..end]);
    }
}

/// Spécification de clé d'un mot.
const TERM_KEY: KeyCol = KeyCol {
    col: 0,
    ty: ColType::Text,
    nullable: false,
    desc: false,
    nulls_first: false,
};

/// Marque combinante (accent écrit à part, forme NFD) : ignorée, sans
/// couper le mot.
fn combining(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// Lettre minuscule sans son accent, quand elle en a un.
fn strip(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'ǎ' | 'ǻ' => "a",
        'æ' | 'ǽ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' | 'ð' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' | 'ǐ' => "i",
        'ĳ' => "ij",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' | 'ŉ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ǒ' | 'ǿ' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
        'þ' => "th",
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ǔ' | 'ǖ' | 'ǘ' | 'ǚ' | 'ǜ' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        'ά' => "α",
        'έ' => "ε",
        'ή' => "η",
        'ί' | 'ϊ' | 'ΐ' => "ι",
        'ό' => "ο",
        'ύ' | 'ϋ' | 'ΰ' => "υ",
        'ώ' => "ω",
        'ς' => "σ",
        'ё' => "е",
        _ => return None,
    })
}

/// Ajoute à `out` la forme cherchée d'un caractère de mot : minuscule, sans
/// accent.
fn fold(c: char, out: &mut String) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase());
        return;
    }
    for l in c.to_lowercase() {
        if combining(l) {
            continue;
        }
        match strip(l) {
            Some(s) => out.push_str(s),
            None => out.push(l),
        }
    }
}

/// Marque que `unaccent` retire en plus des marques combinantes générales :
/// points et accents hébreux, voyelles brèves arabes (rapport n° 70, A-m7).
fn mark(c: char) -> bool {
    combining(c)
        || matches!(c as u32,
            0x0591..=0x05BD | 0x05BF | 0x05C1..=0x05C2 | 0x05C4..=0x05C5 | 0x05C7
            | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7..=0x06E8 | 0x06EA..=0x06ED)
}

/// Ligatures et digrammes d'un seul caractère : leurs lettres.
fn ligature(c: char) -> Option<&'static str> {
    Some(match c {
        'ﬀ' => "ff",
        'ﬁ' => "fi",
        'ﬂ' => "fl",
        'ﬃ' => "ffi",
        'ﬄ' => "ffl",
        'ﬅ' | 'ﬆ' => "st",
        'ǆ' | 'ǳ' => "dz",
        'ǉ' => "lj",
        'ǌ' => "nj",
        'ſ' => "s",
        'ƒ' => "f",
        _ => return None,
    })
}

/// La clé d'un caractère pour `unaccent` : celle de `fold` (la forme que
/// `matches` cherche), étendue (rapport n° 70, A-m7) aux lettres que
/// Unicode décompose en une lettre et des marques (`ệ`, `ȧ`, `й`, le grec
/// polytonique), aux ligatures et aux formes de pleine chasse. Une lettre
/// précomposée et sa forme décomposée donnent la même clé. L'index de
/// recherche garde `fold` : le changer demanderait de reconstruire les
/// index des fichiers de données.
fn fold_key(c: char, out: &mut String) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase());
        return;
    }
    // Pleine chasse : `Ａ` vaut `a`, `１` vaut `1`.
    if let cp @ 0xFF01..=0xFF5E = c as u32 {
        out.push(((cp - 0xFEE0) as u8 as char).to_ascii_lowercase());
        return;
    }
    for l in c.to_lowercase() {
        if mark(l) {
            continue;
        }
        if let Some(s) = strip(l).or_else(|| ligature(l)) {
            out.push_str(s);
        } else if let Some(b) = crate::unibase::base(l) {
            // La lettre de base peut encore porter un trait : `ǿ` donne `ø`.
            match strip(b) {
                Some(s) => out.push_str(s),
                None => out.push(b),
            }
        } else {
            out.push(l);
        }
    }
}

/// `unaccent(text)` du langage (banc n° 4) : chaque caractère en minuscule
/// et sans accent, le reste (espaces, ponctuation) tel quel. Deux textes qui
/// ne diffèrent que par la casse, les accents ou la forme Unicode
/// (précomposée, décomposée) donnent la même clé.
pub fn unaccent(text: &str) -> String {
    unaccent_within(text, usize::MAX)
}

/// `unaccent`, coupée à `cap` octets sur une limite de caractère (rapport
/// n° 70, A-m6) : c'est une clé de tri ou de comparaison, celle du début
/// d'un texte trop long suffit, et une seule ligne longue ne fait pas
/// échouer la liste qu'elle trie.
pub fn unaccent_within(text: &str, cap: usize) -> String {
    let mut out = String::with_capacity(text.len().min(cap));
    for c in text.chars() {
        if mark(c) {
            continue;
        }
        let before = out.len();
        fold_key(c, &mut out);
        if out.len() > cap {
            out.truncate(before);
            break;
        }
    }
    out
}

/// Appelle `f` pour chaque mot de `text`, dans l'ordre, sous sa forme
/// cherchée. Les mots hors de `TERM_MIN_CHARS..=TERM_MAX_CHARS` caractères
/// (après analyse) sont sautés.
pub fn each_term(text: &str, mut f: impl FnMut(&str)) {
    let mut word = String::new();
    let mut flush = |word: &mut String| {
        let n = word.chars().count();
        if (TERM_MIN_CHARS..=TERM_MAX_CHARS).contains(&n) {
            f(word);
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_alphanumeric() {
            fold(c, &mut word);
        } else if combining(c) {
            // Accent écrit à part : ni lettre gardée, ni séparateur.
        } else if !word.is_empty() {
            flush(&mut word);
        }
    }
    if !word.is_empty() {
        flush(&mut word);
    }
}

/// Les mots d'un texte, dans l'ordre (doublons compris).
pub fn terms(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    each_term(text, |t| out.push(t.to_string()));
    out
}

/// Poids de la colonne de rang `pos` parmi `n` : la première vaut `n`, la
/// dernière 1.
fn weight(pos: usize, n: usize) -> u32 {
    (n - pos) as u32
}

/// Poids de chaque mot d'une ligne : pour chaque colonne, ses occurrences
/// (au plus `TF_CAP`) fois le poids de la colonne, additionnés. Tient dans
/// un octet : au plus 3 × (8 + 7 + ... + 1) = 108.
pub fn row_terms(def: &SearchDef, vals: &[Value]) -> BTreeMap<String, u8> {
    let mut rt = RowTerms::default();
    rt.fill(def, vals);
    rt.iter().map(|(t, w)| (t.to_string(), w)).collect()
}

/// Les mots d'une ligne et leurs poids (ceux de `row_terms`), rangés par
/// octets comme les clés, dans des tampons réutilisés d'une ligne à
/// l'autre : ni arbre ni allocation par mot.
#[derive(Default)]
pub struct RowTerms {
    /// Les mots analysés, bout à bout.
    text: String,
    /// Chaque occurrence : début et fin dans `text`, rang de la colonne.
    seen: Vec<(u32, u32, u32)>,
    /// Chaque mot distinct : début et fin dans `text`, poids.
    terms: Vec<(u32, u32, u8)>,
}

impl RowTerms {
    /// Analyse les colonnes cherchées de `vals`.
    pub fn fill(&mut self, def: &SearchDef, vals: &[Value]) {
        self.text.clear();
        self.seen.clear();
        self.terms.clear();
        let n = def.cols.len();
        for (pos, &c) in def.cols.iter().enumerate() {
            let Value::Text(text) = &vals[c] else { continue };
            let (buf, seen) = (&mut self.text, &mut self.seen);
            each_term(text, |t| {
                let start = buf.len() as u32;
                buf.push_str(t);
                seen.push((start, buf.len() as u32, pos as u32));
            });
        }
        let text = self.text.as_bytes();
        let word = |o: &(u32, u32, u32)| &text[o.0 as usize..o.1 as usize];
        self.seen
            .sort_unstable_by(|a, b| word(a).cmp(word(b)).then(a.2.cmp(&b.2)));
        let mut i = 0;
        while i < self.seen.len() {
            let w = word(&self.seen[i]);
            let mut total = 0u32;
            let mut j = i;
            while j < self.seen.len() && word(&self.seen[j]) == w {
                // Occurrences dans une même colonne : plafonnées.
                let pos = self.seen[j].2;
                let mut k = 0;
                while j < self.seen.len() && self.seen[j].2 == pos && word(&self.seen[j]) == w {
                    k += 1;
                    j += 1;
                }
                total += u32::min(k, TF_CAP) * weight(pos as usize, n);
            }
            self.terms.push((self.seen[i].0, self.seen[i].1, total.min(255) as u8));
            i = j;
        }
    }

    /// Les mots distincts et leurs poids, rangés par octets.
    pub fn iter(&self) -> impl Iterator<Item = (&str, u8)> + '_ {
        self.terms
            .iter()
            .map(|&(s, e, w)| (&self.text[s as usize..e as usize], w))
    }

    pub fn len(&self) -> usize {
        self.terms.len()
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }
}

/// Poids, dans une ligne, des mots qui commencent par `prefix` : la somme
/// des poids de `row_terms` de ces mots. 0 : aucun. `texts` : la valeur de
/// chaque colonne de `matches(...)`, dans l'ordre.
pub fn prefix_weight(texts: &[Option<&str>], prefix: &str) -> u32 {
    let n = texts.len();
    let mut tf: BTreeMap<String, u32> = BTreeMap::new();
    let mut total = 0;
    for (pos, text) in texts.iter().enumerate() {
        let Some(text) = text else { continue };
        tf.clear();
        each_term(text, |t| {
            if t.starts_with(prefix) {
                *tf.entry(t.to_string()).or_insert(0) += 1;
            }
        });
        total += tf.values().map(|k| k.min(&TF_CAP) * weight(pos, n)).sum::<u32>();
    }
    total
}

/// Ce que cherche une requête : des mots entiers, tous présents, et le
/// dernier mot écrit, qui peut n'être qu'un début de mot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    /// Mots entiers, sans doublon, dans l'ordre de la requête.
    pub full: Vec<String>,
    /// Le dernier mot : toute ligne retenue a un mot qui commence par lui.
    pub prefix: String,
}

/// Analyse une requête. `None` : aucun mot cherchable (texte vide, mots trop
/// courts ou trop longs) ; la recherche ne rend alors aucune ligne.
/// `Err(())` : plus de `QUERY_TERMS_MAX` mots distincts.
#[allow(clippy::result_unit_err)]
pub fn parse_query(q: &str) -> Result<Option<Parsed>, ()> {
    let mut words = Vec::new();
    each_term(q, |t| {
        if !words.iter().any(|w: &String| w == t) {
            words.push(t.to_string());
        }
    });
    if words.len() > QUERY_TERMS_MAX {
        return Err(());
    }
    // Le dernier mot écrit, même s'il répète un mot plus tôt dans la requête.
    let mut last = None;
    each_term(q, |t| last = Some(t.to_string()));
    let Some(prefix) = last else {
        return Ok(None);
    };
    words.retain(|w| *w != prefix);
    Ok(Some(Parsed { full: words, prefix }))
}

/// Début de clé d'une partition : les colonnes de partition de la ligne.
pub fn part_key(def: &SearchDef, vals: &[Value], out: &mut Vec<u8>) {
    out.clear();
    for kc in &def.part {
        encode_key_part(out, kc, &vals[kc.col]);
    }
}

/// Ajoute un mot entier à une clé.
pub fn push_term(out: &mut Vec<u8>, term: &str) {
    encode_key_part(out, &TERM_KEY, &Value::text(term));
}

/// Ajoute un début de mot à une clé : toute clé d'un mot qui commence par
/// `prefix` commence par ces octets, et aucune autre (voir
/// `encode_text_prefix`).
pub fn push_prefix(out: &mut Vec<u8>, prefix: &str) {
    encode_text_prefix(out, &TERM_KEY, prefix);
}

/// Bits bas de l'`id` qui ne font pas partie du paquet : 256 lignes par
/// paquet, l'octet bas de l'`id` dans la valeur.
pub const BUCKET_BITS: u32 = 8;

/// Le paquet d'un `id`.
pub fn bucket_of(id: u64) -> u64 {
    id >> BUCKET_BITS
}

/// Ajoute à une clé le paquet de l'`id`, en complément : les paquets les
/// plus récents d'abord.
pub fn push_bucket(out: &mut Vec<u8>, id: u64) {
    out.extend_from_slice(&(!bucket_of(id)).to_be_bytes());
}

/// Le paquet d'une clé d'index de recherche.
pub fn key_bucket(key: &[u8]) -> Option<u64> {
    let tail: [u8; 8] = key.get(key.len().checked_sub(8)?..)?.try_into().ok()?;
    Some(!u64::from_be_bytes(tail))
}

/// Les lignes d'une valeur de paquet : `(id, poids)`, de l'`id` le plus
/// grand au plus petit.
pub fn bucket_entries(bucket: u64, val: &[u8]) -> impl Iterator<Item = (u64, u8)> + '_ {
    val.as_chunks::<2>()
        .0
        .iter()
        .map(move |e| ((bucket << BUCKET_BITS) | u64::from(e[0]), e[1]))
}

/// La première ligne d'une valeur de paquet d'`id` au plus `target`.
pub fn bucket_first_at_most(bucket: u64, val: &[u8], target: u64) -> Option<(u64, u8)> {
    if bucket_of(target) > bucket {
        let e = val.get(..2)?;
        return Some(((bucket << BUCKET_BITS) | u64::from(e[0]), e[1]));
    }
    if bucket_of(target) < bucket {
        return None;
    }
    let low = target as u8;
    bucket_entries(bucket, val).find(|&(id, _)| id as u8 <= low)
}

/// Borne haute exclue des clés qui commencent par `p`.
pub fn end_of(p: &[u8]) -> Option<Vec<u8>> {
    prefix_end(p)
}

/// Place `(octet bas, poids)` dans une valeur de paquet, à son rang, ou
/// remplace le poids. Rend `false` si l'entrée y était déjà, avec ce poids.
fn bucket_put(val: &mut Vec<u8>, low: u8, weight: u8) -> bool {
    let at = val.as_chunks::<2>().0.iter().position(|e| e[0] <= low);
    match at {
        Some(i) if val[2 * i] == low => {
            if val[2 * i + 1] == weight {
                return false;
            }
            val[2 * i + 1] = weight;
        }
        Some(i) => {
            val.splice(2 * i..2 * i, [low, weight]);
        }
        None => val.extend_from_slice(&[low, weight]),
    }
    true
}

/// Retire l'octet bas `low` d'une valeur de paquet. Rend `false` s'il n'y
/// était pas.
fn bucket_del(val: &mut Vec<u8>, low: u8) -> bool {
    match val.as_chunks::<2>().0.iter().position(|e| e[0] == low) {
        Some(i) => {
            val.drain(2 * i..2 * i + 2);
            true
        }
        None => false,
    }
}

/// Tampons d'écriture d'une ligne, réutilisés d'un index à l'autre.
#[derive(Default)]
struct Scratch {
    key: Vec<u8>,
    part: Vec<u8>,
    val: Vec<u8>,
}

impl Scratch {
    /// Clé du paquet de `id` pour `term`, après la partition déjà dans
    /// `part`.
    fn key_for(&mut self, part: &[u8], term: &str, id: u64) {
        self.key.clear();
        self.key.extend_from_slice(part);
        push_term(&mut self.key, term);
        push_bucket(&mut self.key, id);
    }

    /// Ajoute (ou corrige) l'entrée `id` du mot dans son paquet.
    fn put(
        &mut self,
        w: &WriteTx,
        tree: usize,
        part: &[u8],
        term: &str,
        id: u64,
        weight: u8,
    ) -> Result<(), StoreError> {
        self.key_for(part, term, id);
        w.modify_deferred(tree, &self.key, &mut self.val, |v| bucket_put(v, id as u8, weight))
    }

    /// Retire l'entrée `id` du mot de son paquet ; un paquet vide disparaît.
    fn del(&mut self, w: &WriteTx, tree: usize, part: &[u8], term: &str, id: u64) -> Result<(), StoreError> {
        self.key_for(part, term, id);
        w.modify_deferred(tree, &self.key, &mut self.val, |v| bucket_del(v, id as u8))
    }
}

/// Ajoute les entrées de la ligne `vals` (`id` compris) à chaque index de
/// recherche de la table.
pub fn insert_row(w: &WriteTx, t: &TableDef, vals: &[Value], id: u64) -> Result<(), StoreError> {
    if t.searches.is_empty() {
        return Ok(());
    }
    let mut s = Scratch::default();
    let mut rt = RowTerms::default();
    for def in &t.searches {
        if def.geo {
            crate::geo::insert_row(w, t, def, vals, id)?;
            continue;
        }
        if def.tri {
            crate::grams::put_row(w, def, vals, id)?;
            continue;
        }
        part_key(def, vals, &mut s.part);
        let part = std::mem::take(&mut s.part);
        rt.fill(def, vals);
        for (term, weight) in rt.iter() {
            s.put(w, def.tree, &part, term, id, weight)?;
        }
        s.part = part;
    }
    Ok(())
}

/// Retire les entrées de la ligne `vals` de chaque index de recherche.
pub fn delete_row(w: &WriteTx, t: &TableDef, vals: &[Value], id: u64) -> Result<(), StoreError> {
    if t.searches.is_empty() {
        return Ok(());
    }
    let mut s = Scratch::default();
    let mut rt = RowTerms::default();
    for def in &t.searches {
        if def.geo {
            crate::geo::delete_row(w, t, def, vals, id)?;
            continue;
        }
        if def.tri {
            crate::grams::drop_row(w, def, id)?;
            continue;
        }
        part_key(def, vals, &mut s.part);
        let part = std::mem::take(&mut s.part);
        rt.fill(def, vals);
        for (term, _) in rt.iter() {
            s.del(w, def.tree, &part, term, id)?;
        }
        s.part = part;
    }
    Ok(())
}

/// Met les index de recherche à jour pour une ligne modifiée : seules les
/// entrées qui changent sont écrites. Rien si ni une colonne cherchée ni une
/// colonne de partition n'a changé, ni si les mots et leurs poids sont les
/// mêmes.
pub fn update_row(w: &WriteTx, t: &TableDef, old: &[Value], new: &[Value], id: u64) -> Result<(), StoreError> {
    let mut s = Scratch::default();
    let mut pn = Vec::new();
    let (mut to, mut tn) = (RowTerms::default(), RowTerms::default());
    for def in &t.searches {
        if def.geo {
            crate::geo::update_row(w, t, def, old, new, id)?;
            continue;
        }
        if def.tri {
            // Un texte changé rejoint les textes récents ; ses anciennes
            // entrées restent dans les listes (sur-ensemble).
            if def.cols.iter().any(|&c| old[c] != new[c]) {
                crate::grams::put_row(w, def, new, id)?;
            }
            continue;
        }
        let touched = def
            .cols
            .iter()
            .chain(def.part.iter().map(|k| &k.col))
            .any(|&c| old[c] != new[c]);
        if !touched {
            continue;
        }
        part_key(def, old, &mut s.part);
        part_key(def, new, &mut pn);
        let po = std::mem::take(&mut s.part);
        to.fill(def, old);
        tn.fill(def, new);
        let moved = po != pn;
        // Les deux listes sont rangées par octets : une fusion dit ce qui
        // disparaît, ce qui change de poids et ce qui apparaît.
        let (mut a, mut b) = (to.iter().peekable(), tn.iter().peekable());
        loop {
            let ord = match (a.peek(), b.peek()) {
                (None, None) => break,
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (Some(x), Some(y)) => x.0.cmp(y.0),
            };
            match ord {
                std::cmp::Ordering::Less => {
                    let (term, _) = a.next().unwrap_or_default();
                    s.del(w, def.tree, &po, term, id)?;
                }
                std::cmp::Ordering::Greater => {
                    let (term, weight) = b.next().unwrap_or_default();
                    s.put(w, def.tree, &pn, term, id, weight)?;
                }
                std::cmp::Ordering::Equal => {
                    let ((term, wo), (_, wn)) = (a.next().unwrap_or_default(), b.next().unwrap_or_default());
                    if moved {
                        s.del(w, def.tree, &po, term, id)?;
                        s.put(w, def.tree, &pn, term, id, wn)?;
                    } else if wo != wn {
                        s.put(w, def.tree, &pn, term, id, wn)?;
                    }
                }
            }
        }
        s.part = po;
    }
    Ok(())
}

/// Entrées (une par mot et par ligne) gardées en mémoire avant d'être
/// rangées en paquets et écrites, à la reconstruction d'un index : environ
/// 100 Mo.
const REBUILD_CHUNK: usize = 4_000_000;

/// Listes d'une reconstruction : début de clé (partition, mot) → entrées
/// `(id, poids)`.
type Lists = std::collections::HashMap<Vec<u8>, Vec<(u64, u8)>>;

/// Reconstruit les index de recherche d'une table à partir de ses lignes
/// (`(id, ligne encodée)`, dans l'ordre des `id`), sans journal
/// d'annulation : import et migration. Les lignes sont lues par morceaux
/// coupés entre deux paquets ; chaque morceau est rangé en mémoire par mot,
/// puis ses paquets sont écrits dans l'ordre des clés.
pub fn rebuild(w: &WriteTx, t: &TableDef, rows: &[(u64, Vec<u8>)]) -> Result<(), StoreError> {
    // Lignes dans l'ordre des `id` : un paquet n'est jamais coupé entre
    // deux morceaux. Sinon (appelant d'un autre ordre), un paquet déjà écrit
    // est relu et complété.
    let ordered = rows.windows(2).all(|p| p[0].0 < p[1].0);
    let mut rt = RowTerms::default();
    for def in &t.searches {
        if def.geo {
            crate::geo::rebuild(w, t, def, rows)?;
            continue;
        }
        if def.tri {
            crate::grams::rebuild(w, t, def, rows)?;
            continue;
        }
        w.clear(def.tree)?;
        // Début de clé (partition, mot) → entrées `(id, poids)`.
        let mut lists: Lists = Lists::new();
        let mut held = 0usize;
        let mut part = Vec::new();
        let mut base = Vec::new();
        let mut last_bucket = None;
        for (id, row) in rows {
            if held >= REBUILD_CHUNK && last_bucket != Some(bucket_of(*id)) {
                flush(w, def.tree, &mut lists, ordered)?;
                held = 0;
            }
            last_bucket = Some(bucket_of(*id));
            let vals = t.layout.decode(row, *id);
            part_key(def, &vals, &mut part);
            rt.fill(def, &vals);
            for (term, weight) in rt.iter() {
                base.clear();
                base.extend_from_slice(&part);
                push_term(&mut base, term);
                match lists.get_mut(base.as_slice()) {
                    Some(l) => l.push((*id, weight)),
                    None => {
                        lists.insert(base.clone(), vec![(*id, weight)]);
                    }
                }
                held += 1;
            }
        }
        flush(w, def.tree, &mut lists, ordered)?;
    }
    Ok(())
}

/// Écrit les paquets d'un morceau de reconstruction, dans l'ordre des clés,
/// et vide `lists`.
fn flush(w: &WriteTx, tree: usize, lists: &mut Lists, ordered: bool) -> Result<(), StoreError> {
    let mut all: Vec<_> = lists.drain().collect();
    all.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let mut key = Vec::new();
    let mut val = Vec::new();
    for (base, mut list) in all {
        // Les plus récentes d'abord, comme dans un paquet.
        list.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
        let mut i = 0;
        while i < list.len() {
            let bucket = bucket_of(list[i].0);
            key.clear();
            key.extend_from_slice(&base);
            push_bucket(&mut key, list[i].0);
            val.clear();
            if !ordered && w.get(tree, &key, &mut val)? {
                while i < list.len() && bucket_of(list[i].0) == bucket {
                    bucket_put(&mut val, list[i].0 as u8, list[i].1);
                    i += 1;
                }
            } else {
                val.clear();
                while i < list.len() && bucket_of(list[i].0) == bucket {
                    val.extend_from_slice(&[list[i].0 as u8, list[i].1]);
                    i += 1;
                }
            }
            w.put_raw(tree, &key, &val)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rapport n° 70, A-m6 et A-m7.
    #[test]
    fn unaccent_gives_one_key_to_both_unicode_forms_and_cuts_a_long_text() {
        // Précomposé et décomposé : la même clé.
        assert_eq!(unaccent("Việt"), "viet");
        assert_eq!(unaccent("Vie\u{0323}\u{0302}t"), "viet");
        assert_eq!(unaccent("ế ấ ệ ở ữ ṩ ȧ ḉ ḗ ȁ ȑ"), "e a e o u s a c e a r");
        // Cyrillique, grec polytonique, ligatures, pleine chasse.
        assert_eq!(unaccent("Йод їжак ўзбек Ёж"), "иод іжак узбек еж");
        assert_eq!(unaccent("ἀρχή ᾧ"), "αρχη ω");
        assert_eq!(unaccent("ﬁn ﬂot oﬀre ǉ ſ ƒ"), "fin flot offre lj s f");
        assert_eq!(unaccent("ＡＢＣ１２３！"), "abc123!");
        // Marques hébraïques et arabes.
        assert_eq!(unaccent("שָׁלוֹם"), "שלום");
        assert_eq!(unaccent("مُحَمَّد"), "محمد");
        // Ce qui était plié le reste, à l'identique.
        assert_eq!(
            unaccent("Éléonore Œuvre Straße Ǿ İı Łódź Þór"),
            "eleonore oeuvre strasse o ii lodz thor"
        );
        assert_eq!(unaccent("日本語 🙂"), "日本語 🙂");
        // Coupe sur une limite de caractère, sans erreur.
        assert_eq!(unaccent_within("ééé", 2), "ee");
        assert_eq!(unaccent_within("aœb", 2), "a");
        assert_eq!(unaccent_within("日本", 4), "日");
        assert_eq!(unaccent_within(&"é".repeat(100_000), 65_536).len(), 65_536);
    }

    #[test]
    fn words_are_folded() {
        assert_eq!(terms("L'École d'été, À BIENTÔT !"), ["ecole", "ete", "bientot"]);
        assert_eq!(terms("Straße Œuvre Ærø"), ["strasse", "oeuvre", "aero"]);
        assert_eq!(terms("Ελληνικά άλφα"), ["ελληνικα", "αλφα"]);
        // Accent écrit à part (forme NFD) : même mot que la forme composée.
        assert_eq!(terms("e\u{301}te\u{301}"), terms("été"));
        assert_eq!(terms("İstanbul"), ["istanbul"]);
    }

    #[test]
    fn words_are_cut_on_anything_else() {
        assert_eq!(terms("rendez-vous@14h30 #2026"), ["rendez", "vous", "14h30", "2026"]);
        assert_eq!(terms("a b c de"), ["de"]);
        let long = "x".repeat(41);
        assert_eq!(terms(&format!("ok {long} fin")), ["ok", "fin"]);
        assert_eq!(terms(&"y".repeat(40)).len(), 1);
        assert!(terms("").is_empty());
        assert!(terms("  ,;  ").is_empty());
    }

    #[test]
    fn query_keeps_its_last_word_as_prefix() {
        let p = parse_query("Chat noir cha").unwrap().unwrap();
        assert_eq!(p.full, ["chat", "noir"]);
        assert_eq!(p.prefix, "cha");
        let p = parse_query("noir chat chat").unwrap().unwrap();
        assert_eq!(p.full, ["noir"]);
        assert_eq!(p.prefix, "chat");
        assert_eq!(parse_query("a , b").unwrap(), None);
        let many: Vec<String> = (0..17).map(|i| format!("w{i}")).collect();
        assert!(parse_query(&many.join(" ")).is_err());
        assert!(parse_query(&many[..16].join(" ")).unwrap().is_some());
    }

    fn def(cols: Vec<usize>) -> SearchDef {
        SearchDef {
            name: "match".into(),
            tree: 0,
            part: Vec::new(),
            cols,
            geo: false,
            tri: false,
        }
    }

    fn grams(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        each_gram(text, |g| out.push(g.to_string()));
        out
    }

    #[test]
    fn a_text_is_cut_in_trigrams_of_its_folded_form() {
        assert_eq!(grams("Éléa"), ["ele", "lea", "ea", "a"]);
        assert_eq!(grams("ab"), ["ab", "b"]);
        assert!(grams("").is_empty());
        // Sous-chaîne exacte, `lower` et `unaccent` : la même forme.
        assert_eq!(grams("ŒUF"), grams("oeuf"));
        assert_eq!(grams("Σίσυφος"), grams(&"Σίσυφος".to_lowercase()));
        // Trop long : la seule marque.
        let long = "x".repeat(GRAM_TEXT_BYTES + 1);
        assert_eq!(grams(&long), [GRAM_LONG]);
        assert_eq!(grams(&"x".repeat(GRAM_TEXT_BYTES)).len(), GRAM_TEXT_BYTES);
    }

    /// Ce sur quoi repose la présélection : un caractère, sa minuscule et
    /// son `unaccent` ont la même forme. Tous les caractères Unicode.
    #[test]
    fn the_folded_form_is_stable_under_lower_and_unaccent() {
        let mut bad = Vec::new();
        for c in (0..=0x10FFFFu32).filter_map(char::from_u32) {
            let s = c.to_string();
            let g = gram_fold(&s);
            if gram_fold(&unaccent(&s)) != g || gram_fold(&s.to_lowercase()) != g || gram_fold(&g) != g {
                bad.push(c);
            }
        }
        assert!(bad.is_empty(), "{bad:?}");
    }

    #[test]
    fn weights_favour_the_first_column_and_saturate() {
        let d = def(vec![1, 2]);
        let vals = [
            Value::Id(1),
            Value::text("Chat"),
            Value::text("chat chat chat chat chien"),
        ];
        let w = row_terms(&d, &vals);
        // titre : 1 × 2 ; corps : 3 (plafond) × 1.
        assert_eq!(w["chat"], 5);
        assert_eq!(w["chien"], 1);
        let vals = [Value::Id(1), Value::Null, Value::text("Été")];
        assert_eq!(row_terms(&d, &vals)["ete"], 1);
        assert_eq!(prefix_weight(&[Some("Chaton"), Some("chat chaton")], "chat"), 2 + 1 + 1);
        assert_eq!(prefix_weight(&[None, Some("chien")], "chat"), 0);
    }

    #[test]
    fn keys_order_ids_from_the_newest() {
        let mut a = Vec::new();
        push_term(&mut a, "chat");
        let mut b = a.clone();
        // Paquets de 256 : 7 et 300 tombent dans deux paquets, le plus
        // récent d'abord (format du 8 décembre 2026 : une clé par paquet).
        push_bucket(&mut a, 7);
        push_bucket(&mut b, 300);
        assert!(b < a);
        assert_eq!(key_bucket(&a), Some(0));
        assert_eq!(key_bucket(&b), Some(1));
        // Le préfixe d'un mot couvre ses clés, et seulement elles.
        let mut p = Vec::new();
        push_prefix(&mut p, "cha");
        assert!(a.starts_with(&p));
        let mut other = Vec::new();
        push_term(&mut other, "ch");
        assert!(!other.starts_with(&p));
    }

    #[test]
    fn a_bucket_keeps_its_rows_from_the_newest() {
        let mut v = Vec::new();
        for (id, w) in [(512 + 7, 1), (512 + 200, 2), (512, 3), (512 + 255, 4), (512 + 100, 5)] {
            assert!(bucket_put(&mut v, id as u8, w));
        }
        let all: Vec<(u64, u8)> = bucket_entries(2, &v).collect();
        assert_eq!(all, [(767, 4), (712, 2), (612, 5), (519, 1), (512, 3)]);
        // Même poids : rien à écrire ; autre poids : remplacé sur place.
        assert!(!bucket_put(&mut v, 200, 2));
        assert!(bucket_put(&mut v, 200, 9));
        assert_eq!(bucket_entries(2, &v).nth(1), Some((712, 9)));
        assert_eq!(bucket_first_at_most(2, &v, 711), Some((612, 5)));
        assert_eq!(bucket_first_at_most(2, &v, 712), Some((712, 9)));
        assert_eq!(bucket_first_at_most(2, &v, 511), None);
        assert_eq!(bucket_first_at_most(2, &v, 5000), Some((767, 4)));
        assert_eq!(bucket_first_at_most(2, &v, 512 + 6), Some((512, 3)));
        assert!(bucket_del(&mut v, 0));
        assert!(!bucket_del(&mut v, 0));
        assert_eq!(bucket_first_at_most(2, &v, 512 + 6), None);
        for low in [255, 200, 100, 7] {
            assert!(bucket_del(&mut v, low));
        }
        assert!(v.is_empty());
    }

    #[test]
    fn row_terms_sum_columns_in_byte_order() {
        let d = def(vec![1, 2, 3]);
        let vals = [
            Value::Id(1),
            Value::text("Zèbre zebre ZEBRE zebre ane"),
            Value::Null,
            Value::text("âne, zèbre ; été"),
        ];
        let mut rt = RowTerms::default();
        rt.fill(&d, &vals);
        let got: Vec<(&str, u8)> = rt.iter().collect();
        // zebre : 3 (plafond) × 3 + 1 × 1 ; ane : 3 + 1 ; ete : 1.
        assert_eq!(got, [("ane", 4), ("ete", 1), ("zebre", 10)]);
        // Réutilisé : rien ne reste de la ligne d'avant.
        rt.fill(&d, &[Value::Id(2), Value::text(""), Value::Null, Value::Null]);
        assert!(rt.is_empty());
    }
}

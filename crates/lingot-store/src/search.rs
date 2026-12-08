//! Recherche plein texte : analyse des textes en mots, index inversé déduit
//! des vues qui cherchent (`matches(n.title, n.body, :q)`).
//!
//! Un index de recherche est un arbre `i/<table>/<nom>`. Chaque entrée dit
//! qu'un mot figure dans une ligne :
//!
//! ```text
//! clé    = colonnes de partition encodées (comme un index), mot (texte de
//!          clé, fin 00 00), puis le complément de l'`id` sur 8 octets
//! valeur = un octet : le poids du mot dans la ligne
//! ```
//!
//! Le complément de l'`id` range les lignes d'un mot de la plus récente à la
//! plus ancienne : une recherche les parcourt dans l'ordre de `order by
//! x.id desc`, et l'intersection de plusieurs mots avance par sauts dans
//! cet ordre.
//!
//! L'analyse est la même à l'écriture et à la lecture : découpage en suites
//! de lettres et de chiffres (Unicode), minuscules, accents retirés (lettres
//! latines et grecques ; marques combinantes ignorées), mots de 2 à 40
//! caractères. Aucune racinisation : `chats` ne trouve pas `chat`, sauf par
//! le préfixe du dernier mot de la requête.

use crate::codec::{KeyCol, encode_key_part, encode_text_prefix, prefix_end};
use crate::db::{StoreError, WriteTx};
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
    /// première pèse le plus.
    pub cols: Vec<usize>,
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
    let n = def.cols.len();
    let mut out: BTreeMap<String, u8> = BTreeMap::new();
    let mut tf: BTreeMap<String, u32> = BTreeMap::new();
    for (pos, &c) in def.cols.iter().enumerate() {
        let Value::Text(text) = &vals[c] else { continue };
        tf.clear();
        each_term(text, |t| {
            if let Some(k) = tf.get_mut(t) {
                *k += 1;
            } else {
                tf.insert(t.to_string(), 1);
            }
        });
        for (t, k) in &tf {
            let add = k.min(&TF_CAP) * weight(pos, n);
            let e = out.entry(t.clone()).or_insert(0);
            *e = (u32::from(*e) + add).min(255) as u8;
        }
    }
    out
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

/// Ajoute l'`id` à une clé, en complément : ordre décroissant.
pub fn push_id(out: &mut Vec<u8>, id: u64) {
    out.extend_from_slice(&(!id).to_be_bytes());
}

/// L'`id` d'une clé d'index de recherche.
pub fn key_id(key: &[u8]) -> Option<u64> {
    let tail: [u8; 8] = key.get(key.len().checked_sub(8)?..)?.try_into().ok()?;
    Some(!u64::from_be_bytes(tail))
}

/// Borne haute exclue des clés qui commencent par `p`.
pub fn end_of(p: &[u8]) -> Option<Vec<u8>> {
    prefix_end(p)
}

/// Ajoute les entrées de la ligne `vals` (`id` compris) à chaque index de
/// recherche de la table.
pub fn insert_row(w: &WriteTx, t: &TableDef, vals: &[Value], id: u64) -> Result<(), StoreError> {
    let mut key = Vec::new();
    let mut part = Vec::new();
    for def in &t.searches {
        part_key(def, vals, &mut part);
        for (term, weight) in row_terms(def, vals) {
            key.clear();
            key.extend_from_slice(&part);
            push_term(&mut key, &term);
            push_id(&mut key, id);
            w.put(def.tree, &key, &[weight])?;
        }
    }
    Ok(())
}

/// Retire les entrées de la ligne `vals` de chaque index de recherche.
pub fn delete_row(w: &WriteTx, t: &TableDef, vals: &[Value], id: u64) -> Result<(), StoreError> {
    let mut key = Vec::new();
    let mut part = Vec::new();
    for def in &t.searches {
        part_key(def, vals, &mut part);
        for term in row_terms(def, vals).into_keys() {
            key.clear();
            key.extend_from_slice(&part);
            push_term(&mut key, &term);
            push_id(&mut key, id);
            w.del(def.tree, &key)?;
        }
    }
    Ok(())
}

/// Met les index de recherche à jour pour une ligne modifiée : seules les
/// entrées qui changent sont écrites. Rien si ni une colonne cherchée ni une
/// colonne de partition n'a changé.
pub fn update_row(w: &WriteTx, t: &TableDef, old: &[Value], new: &[Value], id: u64) -> Result<(), StoreError> {
    let mut key = Vec::new();
    let (mut po, mut pn) = (Vec::new(), Vec::new());
    for def in &t.searches {
        let touched = def
            .cols
            .iter()
            .chain(def.part.iter().map(|k| &k.col))
            .any(|&c| old[c] != new[c]);
        if !touched {
            continue;
        }
        part_key(def, old, &mut po);
        part_key(def, new, &mut pn);
        let (to, tn) = (row_terms(def, old), row_terms(def, new));
        let moved = po != pn;
        for term in to.keys() {
            if moved || !tn.contains_key(term) {
                key.clear();
                key.extend_from_slice(&po);
                push_term(&mut key, term);
                push_id(&mut key, id);
                w.del(def.tree, &key)?;
            }
        }
        for (term, weight) in &tn {
            if moved || to.get(term) != Some(weight) {
                key.clear();
                key.extend_from_slice(&pn);
                push_term(&mut key, term);
                push_id(&mut key, id);
                w.put(def.tree, &key, &[*weight])?;
            }
        }
    }
    Ok(())
}

/// Entrées gardées en mémoire avant d'être triées et écrites, à la
/// reconstruction d'un index : environ 64 Mo.
const REBUILD_CHUNK: usize = 2_000_000;

/// Reconstruit les index de recherche d'une table à partir de ses lignes
/// (`(id, ligne encodée)`, dans l'ordre des `id`), sans journal
/// d'annulation : import et migration. Les entrées sont écrites par paquets
/// triés.
pub fn rebuild(w: &WriteTx, t: &TableDef, rows: &[(u64, Vec<u8>)]) -> Result<(), StoreError> {
    for def in &t.searches {
        w.clear(def.tree)?;
        let mut buf: Vec<(Vec<u8>, u8)> = Vec::new();
        let mut part = Vec::new();
        let flush = |buf: &mut Vec<(Vec<u8>, u8)>| -> Result<(), StoreError> {
            buf.sort_unstable_by(|a, b| a.0.cmp(&b.0));
            for (k, v) in buf.iter() {
                w.put_raw(def.tree, k, &[*v])?;
            }
            buf.clear();
            Ok(())
        };
        for (id, row) in rows {
            let vals = t.layout.decode(row, *id);
            part_key(def, &vals, &mut part);
            for (term, weight) in row_terms(def, &vals) {
                let mut key = Vec::with_capacity(part.len() + term.len() + 10);
                key.extend_from_slice(&part);
                push_term(&mut key, &term);
                push_id(&mut key, *id);
                buf.push((key, weight));
            }
            if buf.len() >= REBUILD_CHUNK {
                flush(&mut buf)?;
            }
        }
        flush(&mut buf)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        }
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
        push_id(&mut a, 7);
        push_id(&mut b, 9);
        assert!(b < a);
        assert_eq!(key_id(&a), Some(7));
        // Le préfixe d'un mot couvre ses clés, et seulement elles.
        let mut p = Vec::new();
        push_prefix(&mut p, "cha");
        assert!(a.starts_with(&p));
        let mut other = Vec::new();
        push_term(&mut other, "ch");
        assert!(!other.starts_with(&p));
    }
}

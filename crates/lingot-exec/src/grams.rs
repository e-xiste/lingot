//! Présélection par trigrammes (15 décembre 2026) : les lignes d'une table
//! dont une colonne peut contenir un motif, lues dans son index de
//! trigrammes (`lingot_store::grams`).
//!
//! Le résultat est un sur-ensemble : toute ligne dont la colonne contient le
//! motif (tel quel, sous `lower` ou sous `unaccent`) y figure ; l'appelant
//! évalue ensuite le filtre de la vue sur chaque ligne. `None` : le motif ne
//! borne rien (vide) ou trop de lignes peuvent le contenir ; l'appelant lit
//! alors son parcours comme sans présélection.

use crate::eval::{Exec, ExecError};
use lingot_store::Reader;
use lingot_store::grams::{self, SLICE_BITS};
use lingot_store::schema::TableDef;
use lingot_store::search::{self as fts, SearchDef};
use std::ops::Bound;

/// Trigrammes distincts d'un motif suivis au plus.
const GRAMS_MAX: usize = 24;
/// Textes récents lus pour une ligne comptée dans le budget de lecture : ils
/// sont courts et voisins, une page en tient des dizaines.
const RECENT_PER_READ: u64 = 64;

/// Le plus grand `id` de la table, ou `None` si elle est vide.
fn last_id<R: Reader>(ex: &Exec<'_, R>, t: &TableDef) -> Result<Option<u64>, ExecError> {
    let mut last = None;
    ex.r.scan_rev(t.tree, Bound::Unbounded, Bound::Unbounded, &mut |k, _| {
        last = <[u8; 8]>::try_from(k).ok().map(u64::from_be_bytes);
        Ok(false)
    })?;
    Ok(last)
}

/// Intersection de deux listes croissantes, dans `a`.
fn intersect(a: &mut Vec<u16>, b: &[u16]) {
    let mut j = 0;
    a.retain(|x| {
        while j < b.len() && b[j] < *x {
            j += 1;
        }
        j < b.len() && b[j] == *x
    });
}

/// Les lignes de la table `t` dont la colonne de l'index `def` peut contenir
/// `needle`, au plus `cap`, rangées par `id` croissant ; `None` au-delà, ou
/// si le motif est vide.
pub(crate) fn candidates<R: Reader>(
    ex: &Exec<'_, R>,
    t: &TableDef,
    def: &SearchDef,
    needle: &str,
    cap: usize,
) -> Result<Option<Vec<u64>>, ExecError> {
    let folded = fts::gram_fold(needle);
    let chars = folded.chars().count();
    if chars == 0 {
        return Ok(None);
    }
    // Les textes récents, pas encore versés dans les listes : comparés
    // eux-mêmes au motif.
    let mut found = Vec::new();
    let mut seen = 0;
    grams::recent_matches(ex.r, def, &folded, &mut found, &mut seen)?;
    for _ in 0..seen.div_ceil(RECENT_PER_READ) {
        ex.read_one()?;
    }
    if found.len() > cap {
        return Ok(None);
    }
    let Some(last) = last_id(ex, t)? else {
        return Ok(Some(found));
    };
    // Les trigrammes du motif : trois caractères ou plus, chaque suite de
    // trois ; un ou deux, le début de trigrammes à chercher par préfixe.
    let mut wanted: Vec<&str> = Vec::new();
    if chars >= 3 && folded.len() <= fts::GRAM_TEXT_BYTES {
        let starts: Vec<usize> = folded
            .char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(folded.len()))
            .collect();
        for w in starts.windows(4) {
            let g = &folded[w[0]..w[3]];
            if wanted.len() < GRAMS_MAX && !wanted.contains(&g) {
                wanted.push(g);
            }
        }
    }
    let (mut key, mut val) = (Vec::new(), Vec::new());
    let (mut lows, mut other): (Vec<u16>, Vec<u16>) = (Vec::new(), Vec::new());
    let mut lists: Vec<Vec<u8>> = Vec::new();
    // Des lignes les plus récentes aux plus anciennes : un motif fréquent
    // dépasse `cap` dès la première tranche.
    // Deux niveaux de listes par tranche (`lingot_store::grams`) : un texte
    // versé a tous ses trigrammes au même, chacun se lit donc à part.
    for slice in (0..=grams::slice_of(last)).rev().flat_map(|s| [grams::young(s), s]) {
        let base = (slice & !grams::young(0)) << SLICE_BITS;
        if slice & grams::young(0) != 0 {
            grams::list_key(slice, "", &mut key);
            ex.read_one()?;
            if !ex.r.get(def.tree, &key, &mut val)? {
                continue;
            }
        }
        // Les lignes au texte trop long pour être découpé : toujours
        // candidates.
        grams::list_key(slice, fts::GRAM_LONG, &mut key);
        ex.read_one()?;
        if ex.r.get(def.tree, &key, &mut val)? {
            grams::decode(&val, &mut lows);
            found.extend(lows.iter().map(|&l| base | u64::from(l)));
        }
        if chars < 3 {
            // Chaque trigramme de la tranche qui commence par le motif.
            grams::list_key(slice, &folded, &mut key);
            let end = lingot_store::prefix_end(&key);
            let upper = match &end {
                Some(e) => Bound::Excluded(e.as_slice()),
                None => Bound::Unbounded,
            };
            let mut failure = None;
            let mut over = false;
            ex.r.scan(def.tree, Bound::Included(key.as_slice()), upper, &mut |_, v| {
                if let Err(e) = ex.read_one() {
                    failure = Some(e);
                    return Ok(false);
                }
                grams::decode(v, &mut lows);
                found.extend(lows.iter().map(|&l| base | u64::from(l)));
                // Sans doublons retirés, la borne est large : elle arrête
                // une lecture qui ne mènerait à rien.
                over = found.len() > cap.saturating_mul(4);
                Ok(!over)
            })?;
            if let Some(e) = failure {
                return Err(e);
            }
            if over {
                return Ok(None);
            }
        } else if !wanted.is_empty() {
            // La liste de chaque trigramme du motif dans cette tranche ; une
            // seule absente, et aucune ligne de la tranche ne le contient.
            lists.clear();
            let mut all = true;
            for g in &wanted {
                grams::list_key(slice, g, &mut key);
                ex.read_one()?;
                if !ex.r.get(def.tree, &key, &mut val)? {
                    all = false;
                    break;
                }
                lists.push(val.clone());
            }
            if all {
                // La plus courte d'abord.
                lists.sort_by_key(Vec::len);
                grams::decode(&lists[0], &mut lows);
                for l in &lists[1..] {
                    if lows.is_empty() {
                        break;
                    }
                    grams::decode(l, &mut other);
                    intersect(&mut lows, &other);
                }
                found.extend(lows.iter().map(|&l| base | u64::from(l)));
            }
        }
        // Un motif plus long que tout texte découpé : seules les lignes au
        // texte trop long peuvent le contenir.
        if found.len() > cap.saturating_mul(4) {
            return Ok(None);
        }
    }
    found.sort_unstable();
    found.dedup();
    Ok((found.len() <= cap).then_some(found))
}

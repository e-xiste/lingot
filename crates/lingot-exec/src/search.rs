//! Exécution d'une recherche plein texte : intersection des listes de mots
//! de l'index de recherche, par sauts, des lignes les plus récentes aux plus
//! anciennes.
//!
//! Chaque mot entier de la requête est une liste ; le dernier mot, qui peut
//! n'être qu'un début de mot, est l'union des listes des mots qui commencent
//! par lui. L'intersection avance comme un « saute-mouton » : on demande à
//! chaque liste sa première ligne d'`id` inférieur ou égal à la cible ; une
//! réponse plus petite devient la cible ; quand toutes répondent la même
//! ligne, elle est trouvée. Le coût suit la liste la plus courte, pas la plus
//! longue : un mot rare à côté d'un mot fréquent lit peu.
//!
//! Chaque saut, chaque entrée lue d'une liste et chaque ligne relue pour
//! vérifier un début de mot comptent pour une ligne lue dans le budget de
//! l'exécution (`too_costly` au-delà).

use crate::eval::{Exec, ExecError};
use lingot_store::search::{self as fts, Parsed};
use lingot_store::{Reader, TableDef};
use std::ops::Bound;

/// Mots distincts qu'un début de mot peut couvrir pour être suivi comme une
/// liste à côté d'autres mots ; au-delà, il est vérifié sur chaque ligne
/// qu'ils trouvent.
const PREFIX_TERMS_MAX: usize = 32;
/// Même borne pour un début de mot seul dans la requête, lu des plus
/// récentes aux plus anciennes : chaque ligne rendue coûte un saut dans une
/// liste, et un regard sur chacune. Au-delà, ses entrées sont toutes lues.
const PREFIX_TERMS_ALONE_MAX: usize = 1024;

/// Une liste : un mot entier (un membre) ou un début de mot (un membre par
/// mot qui commence par lui).
struct List {
    /// Début de clé de chaque membre : partition, puis le mot.
    bases: Vec<Vec<u8>>,
    /// Dernière réponse de chaque membre : `None` pas encore demandée,
    /// `Some(None)` épuisé, `Some(Some((id, poids)))`.
    cache: Vec<Option<Option<(u64, u8)>>>,
}

/// Recherche en cours.
pub(crate) struct Finder<'t> {
    tree: usize,
    table: &'t TableDef,
    cols: &'t [usize],
    lists: Vec<List>,
    /// Début de mot vérifié sur la ligne (il couvre trop de mots pour être
    /// une liste) : `Some` seulement avec au moins une liste.
    verify: Option<String>,
    /// Début de mot seul dans la requête, couvrant trop de mots : toutes ses
    /// entrées, lues une fois, de la plus récente à la plus ancienne.
    all: Option<Vec<(u64, u32)>>,
}

/// Première entrée d'un membre d'`id` inférieur ou égal à `target`.
fn seek<R: Reader>(ex: &Exec<'_, R>, tree: usize, base: &[u8], target: u64) -> Result<Option<(u64, u8)>, ExecError> {
    ex.read_one()?;
    let mut lo = base.to_vec();
    fts::push_bucket(&mut lo, target);
    let hi = fts::end_of(base);
    let upper = match &hi {
        Some(h) => Bound::Excluded(h.as_slice()),
        None => Bound::Unbounded,
    };
    // Le paquet de la cible, ou le premier plus ancien ; si aucune de ses
    // lignes n'est sous la cible, le suivant.
    let mut found = None;
    ex.r.scan(tree, Bound::Included(&lo), upper, &mut |k, v| {
        found = fts::key_bucket(k).and_then(|b| fts::bucket_first_at_most(b, v, target));
        Ok(found.is_none())
    })?;
    Ok(found)
}

/// Les mots de l'index qui commencent par `start` (partition, puis début de
/// mot), un saut par mot : leurs débuts de clé. `None` s'il y en a plus de
/// `max`.
fn prefix_terms<R: Reader>(
    ex: &Exec<'_, R>,
    tree: usize,
    start: &[u8],
    part_len: usize,
    max: usize,
) -> Result<Option<Vec<Vec<u8>>>, ExecError> {
    let Some(end) = fts::end_of(start) else {
        return Ok(Some(Vec::new()));
    };
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut from = start.to_vec();
    loop {
        if out.len() > max {
            return Ok(None);
        }
        ex.read_one()?;
        let mut base = None;
        ex.r.scan(tree, Bound::Included(&from), Bound::Excluded(&end), &mut |k, _| {
            // Le mot finit par `00 00` : un mot analysé ne contient pas
            // d'octet nul.
            base = k[part_len..]
                .windows(2)
                .position(|w| w == [0, 0])
                .map(|p| k[..part_len + p + 2].to_vec());
            Ok(false)
        })?;
        let Some(b) = base else { break };
        let Some(next) = fts::end_of(&b) else { break };
        out.push(b);
        from = next;
    }
    Ok(Some(out))
}

/// Toutes les entrées des mots qui commencent par `start`, fusionnées par
/// ligne (poids additionnés), de la plus récente à la plus ancienne.
fn read_all<R: Reader>(ex: &Exec<'_, R>, tree: usize, start: &[u8]) -> Result<Vec<(u64, u32)>, ExecError> {
    let end = fts::end_of(start);
    let upper = match &end {
        Some(h) => Bound::Excluded(h.as_slice()),
        None => Bound::Unbounded,
    };
    let mut out: Vec<(u64, u32)> = Vec::new();
    let mut failure = None;
    ex.r.scan(tree, Bound::Included(start), upper, &mut |k, v| {
        let Some(b) = fts::key_bucket(k) else {
            return Ok(true);
        };
        // Chaque ligne du paquet compte pour une entrée lue.
        for (id, w) in fts::bucket_entries(b, v) {
            if let Err(e) = ex.read_one() {
                failure = Some(e);
                return Ok(false);
            }
            out.push((id, u32::from(w)));
        }
        Ok(true)
    })?;
    if let Some(e) = failure {
        return Err(e);
    }
    out.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
    out.dedup_by(|later, kept| {
        if later.0 == kept.0 {
            kept.1 += later.1;
            true
        } else {
            false
        }
    });
    Ok(out)
}

impl<'t> Finder<'t> {
    /// Prépare la recherche de `parsed` dans la partition `part` (clé déjà
    /// encodée) de l'index `def` de `table`. `ranked` : toutes les lignes
    /// seront lues pour être classées ; un début de mot seul est alors lu
    /// d'un trait plutôt que par sauts.
    pub(crate) fn new<R: Reader>(
        ex: &Exec<'_, R>,
        table: &'t TableDef,
        def: &'t fts::SearchDef,
        part: &[u8],
        parsed: &Parsed,
        ranked: bool,
    ) -> Result<Finder<'t>, ExecError> {
        let mut lists: Vec<List> = parsed
            .full
            .iter()
            .map(|t| {
                let mut b = part.to_vec();
                fts::push_term(&mut b, t);
                List {
                    bases: vec![b],
                    cache: vec![None],
                }
            })
            .collect();
        let mut start = part.to_vec();
        fts::push_prefix(&mut start, &parsed.prefix);
        let mut verify = None;
        let mut all = None;
        if lists.is_empty() && ranked {
            all = Some(read_all(ex, def.tree, &start)?);
        } else {
            let max = if lists.is_empty() {
                PREFIX_TERMS_ALONE_MAX
            } else {
                PREFIX_TERMS_MAX
            };
            match prefix_terms(ex, def.tree, &start, part.len(), max)? {
                Some(bases) => {
                    let n = bases.len();
                    lists.push(List {
                        bases,
                        cache: vec![None; n],
                    });
                }
                None if lists.is_empty() => all = Some(read_all(ex, def.tree, &start)?),
                None => verify = Some(parsed.prefix.clone()),
            }
        }
        Ok(Finder {
            tree: def.tree,
            table,
            cols: &def.cols,
            lists,
            verify,
            all,
        })
    }

    /// Réponse d'une liste : sa première ligne d'`id` au plus `target`, et
    /// le poids de ses membres sur cette ligne.
    fn answer<R: Reader>(&mut self, ex: &Exec<'_, R>, li: usize, target: u64) -> Result<Option<(u64, u32)>, ExecError> {
        let list = &mut self.lists[li];
        let mut best: Option<(u64, u32)> = None;
        for m in 0..list.bases.len() {
            let got = match list.cache[m] {
                Some(None) => continue,
                // Les cibles ne font que descendre : une réponse déjà sous la
                // cible reste la première sous elle.
                Some(Some((id, w))) if id <= target => Some((id, w)),
                _ => {
                    let got = seek(ex, self.tree, &list.bases[m], target)?;
                    list.cache[m] = Some(got);
                    got
                }
            };
            if let Some((id, w)) = got {
                best = match best {
                    Some((b, bw)) if b == id => Some((b, bw + u32::from(w))),
                    Some((b, _)) if b > id => best,
                    _ => Some((id, u32::from(w))),
                };
            }
        }
        Ok(best)
    }

    /// La prochaine ligne trouvée d'`id` au plus `target`, la plus récente
    /// d'abord, et son rang. Si une vérification a relu la ligne, elle est
    /// dans `row` et le troisième élément est vrai.
    pub(crate) fn next<R: Reader>(
        &mut self,
        ex: &Exec<'_, R>,
        mut target: u64,
        row: &mut Vec<u8>,
    ) -> Result<Option<(u64, u32, bool)>, ExecError> {
        if let Some(all) = &self.all {
            // Rangée de la plus récente à la plus ancienne.
            let at = all.partition_point(|e| e.0 > target);
            return Ok(all.get(at).map(|&(id, w)| (id, w, false)));
        }
        let k = self.lists.len();
        loop {
            let mut agreed = 0;
            let mut rank = 0u32;
            let mut li = 0;
            let found = loop {
                let Some((id, w)) = self.answer(ex, li, target)? else {
                    return Ok(None);
                };
                if id == target && agreed > 0 {
                    agreed += 1;
                    rank += w;
                } else {
                    target = id;
                    agreed = 1;
                    rank = w;
                }
                if agreed == k {
                    break target;
                }
                li = (li + 1) % k;
            };
            let Some(prefix) = &self.verify else {
                return Ok(Some((found, rank, false)));
            };
            // Le début de mot couvre trop de mots pour être une liste : la
            // ligne le dit.
            ex.read_one()?;
            if ex.r.get(self.table.tree, &found.to_be_bytes(), row)? {
                let texts: Vec<Option<&str>> = self.cols.iter().map(|&c| self.table.layout.text(row, c)).collect();
                let w = fts::prefix_weight(&texts, prefix);
                if w > 0 {
                    return Ok(Some((found, rank + w, true)));
                }
            }
            match found.checked_sub(1) {
                Some(t) => target = t,
                None => return Ok(None),
            }
        }
    }
}

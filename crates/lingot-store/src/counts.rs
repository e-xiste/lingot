//! Index comptés (issue #29, 20 décembre 2026) : une entrée par valeur
//! distincte de leurs colonnes, et pour valeur le nombre de lignes qui la
//! portent.
//!
//! Le compilateur les demande pour un agrégat (`count`, `sum`, `min`, `max`)
//! qui ne lit de sa dernière table que des colonnes de largeur fixe, jamais
//! son `id` (sauf `count(t.id)`) : le parcours lit alors une entrée par
//! valeur distincte au lieu d'une par ligne, et l'agrégat pèse chaque entrée
//! de son nombre. Compter les tâches d'une liste par état ne parcourt plus
//! ses tâches, seulement ses couples (état, échéance) distincts.
//!
//! Clé : les colonnes encodées comme celles d'un index (`encode_key_part`),
//! valeurs nulles comprises, sans `id`. Valeur : le nombre, 8 octets petit
//! boutiste, jamais nul (une entrée à zéro est retirée). Les écritures
//! passent par [`insert_row`], [`update_row`] et [`delete_row`], dans la
//! transaction de la ligne ; [`rebuild`] les recompte depuis les lignes
//! (import, migration).

use crate::codec::encode_key_part;
use crate::db::{Reader, StoreError, WriteTx};
use crate::schema::{IndexDef, TableDef};
use crate::value::Value;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// Clé d'une ligne dans un index compté.
pub fn count_key(idx: &IndexDef, vals: &[Value], out: &mut Vec<u8>) {
    out.clear();
    for kc in &idx.cols {
        encode_key_part(out, kc, &vals[kc.col]);
    }
}

/// Le nombre que porte une valeur d'index compté (0 si elle est illisible).
pub fn decode_count(v: &[u8]) -> u64 {
    <[u8; 8]>::try_from(v).map_or(0, u64::from_le_bytes)
}

/// Un index compté a déjà été trouvé faux depuis le démarrage : l'alerte
/// n'est écrite qu'une fois.
static OUT_OF_STEP: AtomicBool = AtomicBool::new(false);

/// Ajoute `delta` (positif ou négatif) au nombre de la clé ; une entrée qui
/// tombe à zéro est retirée. Un nombre qui passerait sous zéro (index faux :
/// fichier abîmé, défaut) s'arrête à zéro : l'écriture de la ligne passe,
/// une alerte dit de recompter (rapport n° 76, M3 : la refuser figeait la
/// ligne, et le remède annoncé ne faisait rien).
fn bump(w: &WriteTx, tree: usize, key: &[u8], delta: i64, buf: &mut Vec<u8>) -> Result<(), StoreError> {
    let have = if w.get(tree, key, buf)? { decode_count(buf) } else { 0 };
    let n = have.checked_add_signed(delta).unwrap_or_else(|| {
        if !OUT_OF_STEP.swap(true, Ordering::Relaxed) {
            eprintln!(
                "lingot: a counted index holds {have} for a key that loses {}; its counts are wrong. Stop the server, then run `lingot storage <app> verify` and `lingot storage <app> recount`",
                delta.unsigned_abs()
            );
        }
        0
    });
    if n == 0 {
        w.del(tree, key)?;
    } else {
        w.put(tree, key, &n.to_le_bytes())?;
    }
    Ok(())
}

/// Une ligne insérée.
pub fn insert_row(w: &WriteTx, t: &TableDef, vals: &[Value]) -> Result<(), StoreError> {
    let (mut key, mut buf) = (Vec::new(), Vec::new());
    for idx in &t.counts {
        count_key(idx, vals, &mut key);
        bump(w, idx.tree, &key, 1, &mut buf)?;
    }
    Ok(())
}

/// Une ligne retirée.
pub fn delete_row(w: &WriteTx, t: &TableDef, vals: &[Value]) -> Result<(), StoreError> {
    let (mut key, mut buf) = (Vec::new(), Vec::new());
    for idx in &t.counts {
        count_key(idx, vals, &mut key);
        bump(w, idx.tree, &key, -1, &mut buf)?;
    }
    Ok(())
}

/// Une ligne modifiée : seuls les index dont la clé change sont écrits.
pub fn update_row(w: &WriteTx, t: &TableDef, old: &[Value], new: &[Value]) -> Result<(), StoreError> {
    let (mut ko, mut kn, mut buf) = (Vec::new(), Vec::new(), Vec::new());
    for idx in &t.counts {
        count_key(idx, old, &mut ko);
        count_key(idx, new, &mut kn);
        if ko != kn {
            bump(w, idx.tree, &ko, -1, &mut buf)?;
            bump(w, idx.tree, &kn, 1, &mut buf)?;
        }
    }
    Ok(())
}

/// Recompte les index comptés de `t` depuis ses lignes (`id`, ligne encodée).
pub fn rebuild(w: &WriteTx, t: &TableDef, rows: &[(u64, Vec<u8>)]) -> Result<(), StoreError> {
    if t.counts.is_empty() {
        return Ok(());
    }
    let mut maps: Vec<BTreeMap<Vec<u8>, u64>> = t.counts.iter().map(|_| BTreeMap::new()).collect();
    let mut key = Vec::new();
    for (id, row) in rows {
        let vals = t.layout.decode(row, *id);
        for (idx, map) in t.counts.iter().zip(&mut maps) {
            count_key(idx, &vals, &mut key);
            *map.entry(key.clone()).or_insert(0) += 1;
        }
    }
    for (idx, map) in t.counts.iter().zip(maps) {
        w.clear(idx.tree)?;
        for (k, n) in map {
            w.put_raw(idx.tree, &k, &n.to_le_bytes())?;
        }
    }
    Ok(())
}

/// Recompte depuis ses lignes chaque index compté de la table (`lingot
/// storage <app> recount`). Rend le nombre d'index recomptés.
pub fn recount(w: &WriteTx, t: &TableDef) -> Result<usize, StoreError> {
    if t.counts.is_empty() {
        return Ok(0);
    }
    let mut rows: Vec<(u64, Vec<u8>)> = Vec::new();
    w.scan(
        t.tree,
        std::ops::Bound::Unbounded,
        std::ops::Bound::Unbounded,
        &mut |k, v| {
            if let Ok(id) = <[u8; 8]>::try_from(k) {
                rows.push((u64::from_be_bytes(id), v.to_vec()));
            }
            Ok(true)
        },
    )?;
    rebuild(w, t, &rows)?;
    Ok(t.counts.len())
}

/// Contrôle un index compté contre les lignes : rend la première clé dont le
/// nombre diffère (`lingot storage <app> verify`).
pub fn verify(r: &impl Reader, t: &TableDef, idx: &IndexDef) -> Result<Option<String>, StoreError> {
    let mut want: BTreeMap<Vec<u8>, u64> = BTreeMap::new();
    let mut key = Vec::new();
    r.scan(
        t.tree,
        std::ops::Bound::Unbounded,
        std::ops::Bound::Unbounded,
        &mut |k, v| {
            let Ok(id) = <[u8; 8]>::try_from(k) else {
                return Ok(true);
            };
            let vals = t.layout.decode(v, u64::from_be_bytes(id));
            count_key(idx, &vals, &mut key);
            *want.entry(key.clone()).or_insert(0) += 1;
            Ok(true)
        },
    )?;
    let mut have: BTreeMap<Vec<u8>, u64> = BTreeMap::new();
    r.scan(
        idx.tree,
        std::ops::Bound::Unbounded,
        std::ops::Bound::Unbounded,
        &mut |k, v| {
            have.insert(k.to_vec(), decode_count(v));
            Ok(true)
        },
    )?;
    if want == have {
        return Ok(None);
    }
    let first = want
        .iter()
        .find(|(k, n)| have.get(*k) != Some(n))
        .map(|(k, n)| (k.clone(), *n, have.get(k).copied().unwrap_or(0)))
        .or_else(|| {
            have.iter()
                .find(|(k, _)| !want.contains_key(*k))
                .map(|(k, n)| (k.clone(), 0, *n))
        });
    Ok(first.map(|(_, want, have)| {
        format!(
            "counted index `{}` of `{}` holds {have} for a key that {want} row(s) carry",
            idx.name, t.name
        )
    }))
}

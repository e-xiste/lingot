//! Écriture des lignes : index, contraintes `unique`, clés étrangères,
//! suppression en cascade, compteurs d'identifiants.

use crate::codec::{encode_key_part, prefix_end};
use crate::db::{Reader, StoreError, WriteTx};
use crate::objects::{FileRef, LinkError};
use crate::schema::{IndexDef, OnDelete, Schema, TREE_META, TableDef};
use crate::value::{ColType, Value};
use std::ops::Bound;

/// Lignes dépendantes (supprimées par `cascade`, détachées par `set null`)
/// qu'une seule suppression peut entraîner : au-delà, elle retiendrait les
/// autres écritures trop longtemps.
pub const CASCADE_MAX: usize = 100_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteError {
    /// Contrainte `unique` violée (table, index).
    Unique(usize, usize),
    /// Clé étrangère violée (table, colonne).
    ForeignKey(usize, usize),
    /// Valeur nulle dans une colonne `not null` (table, colonne).
    NotNull(usize, usize),
    /// Identifiant hors de [1, [`MAX_ID`]] dans une colonne `id` (table,
    /// colonne) : rapport n° 40, l'export de la ligne serait inimportable.
    BadId(usize, usize),
    /// Une suppression entraîne plus de `CASCADE_MAX` lignes dépendantes.
    TooCostly,
    /// Une valeur dépasse ce qu'une colonne garde (rapport n° 63, m5 et
    /// m6) : `table.colonne`, octets reçus, octets admis ; vrai pour une
    /// colonne `text`, dont la limite se relève par `max_bytes` (13 décembre
    /// 2026). Code `too_costly`.
    TooLarge(Box<str>, usize, usize, bool),
    /// Un fichier dépasserait un quota du magasin (`[storage] max_bytes`,
    /// `max_account_bytes`) : code `quota_exceeded`.
    Quota,
    Store(StoreError),
}

impl From<StoreError> for WriteError {
    fn from(e: StoreError) -> Self {
        WriteError::Store(e)
    }
}

/// Les tables de `s` écrites dans `w` depuis le dernier appel, dans l'ordre
/// du schéma : celles dont l'arbre des lignes ou un index a reçu une
/// écriture qui n'a pas été défaite. C'est le journal de la transaction qui
/// le dit, pas l'instruction : une insertion ignorée, un `update` ou un
/// `delete` sans ligne n'écrivent rien ; une cascade et un `set null`
/// comptent pour la table enfant. Les arbres système (sessions, files de
/// travaux, journal) ne sont d'aucune table.
pub fn take_written(w: &WriteTx, s: &Schema) -> Vec<usize> {
    let trees = w.take_written();
    let hit = |tree: usize| trees.binary_search(&tree).is_ok();
    (0..s.tables.len())
        .filter(|&ti| {
            let t = &s.tables[ti];
            hit(t.tree) || t.indexes.iter().any(|i| hit(i.tree)) || t.searches.iter().any(|x| hit(x.tree))
        })
        .collect()
}

pub fn id_key(id: u64) -> [u8; 8] {
    id.to_be_bytes()
}

/// Clé d'un index pour une ligne. `None` pour un index `unique` dont une
/// colonne est nulle : la ligne n'y figure pas.
pub fn index_key(idx: &IndexDef, vals: &[Value], id: u64, out: &mut Vec<u8>) -> bool {
    out.clear();
    for kc in &idx.cols {
        let v = &vals[kc.col];
        if idx.unique && v.is_null() {
            return false;
        }
        encode_key_part(out, kc, v);
    }
    if !idx.unique {
        out.extend_from_slice(&id_key(id));
    }
    true
}

pub(crate) fn counter_key(t: &TableDef) -> Vec<u8> {
    format!("seq:{}", t.name).into_bytes()
}

/// Le prochain identifiant que la table attribuera, sans le prendre. Toute
/// ligne insérée ensuite par la source porte un identifiant au moins égal :
/// le compteur ne recule jamais (`next_id`, `bump_counter`), et la source ne
/// choisit pas ses identifiants. Seul un import à identifiants fournis,
/// serveur arrêté, peut encore remplir un trou en dessous.
pub fn peek_id(r: &impl Reader, t: &TableDef) -> Result<u64, StoreError> {
    let mut buf = Vec::new();
    Ok(match r.get(TREE_META, &counter_key(t), &mut buf)? {
        true => <[u8; 8]>::try_from(buf.as_slice()).map_or(1, u64::from_le_bytes),
        false => 1,
    })
}

/// Le plus grand identifiant de ligne : 2^53 - 1 (rapport n° 39). L'API
/// rend un identifiant comme un nombre JSON, qu'un client JavaScript ne lit
/// exactement que jusqu'à `Number.MAX_SAFE_INTEGER` ; au-delà, deux lignes
/// voisines y deviennent la même. Un compteur qui part de 1 n'y arrive pas :
/// seul un import peut l'approcher, et il refuse tout identifiant au-delà.
pub const MAX_ID: u64 = (1 << 53) - 1;

/// Prochain identifiant libre d'une table. Au-delà de [`MAX_ID`], une
/// erreur, ni débordement ni panique.
pub fn next_id(w: &WriteTx, t: &TableDef) -> Result<u64, StoreError> {
    let next = peek_id(w, t)?;
    if next > MAX_ID {
        return Err(StoreError(format!("table `{}` has no identifier left", t.name)));
    }
    w.put(TREE_META, &counter_key(t), &(next + 1).to_le_bytes())?;
    Ok(next)
}

/// Relève le compteur pour qu'il dépasse `id` (import avec identifiants
/// fournis).
pub fn bump_counter(w: &WriteTx, t: &TableDef, max_id: u64) -> Result<(), StoreError> {
    let mut buf = Vec::new();
    let key = counter_key(t);
    let cur = if w.get(TREE_META, &key, &mut buf)? && buf.len() == 8 {
        let mut a = [0u8; 8];
        a.copy_from_slice(&buf);
        u64::from_le_bytes(a)
    } else {
        1
    };
    if max_id >= cur {
        w.put(TREE_META, &key, &max_id.saturating_add(1).to_le_bytes())?;
    }
    Ok(())
}

/// Octets qu'une colonne `text` garde par défaut : 1 Mio, la borne par
/// défaut du résultat `text` d'une fonction d'extension (rapport n° 63, m6).
/// Une colonne le relève par `max_bytes <n>` (`ColumnDef::max_bytes`).
pub const TEXT_MAX_BYTES: usize = 1 << 20;

/// Plafond de `max_bytes` : 16 Mio. Voir `docs/08-decisions.md`, 13 décembre
/// 2026, pour la mesure (une ligne est lue et écrite entière ; au-delà, le
/// contenu est un `file`, rangé hors de la ligne).
pub const TEXT_LIMIT_BYTES: usize = 16 << 20;

fn check_not_null(t: &TableDef, ti: usize, vals: &[Value], old: Option<&[Value]>) -> Result<(), WriteError> {
    for (c, col) in t.cols.iter().enumerate().skip(1) {
        if col.not_null && vals[c].is_null() {
            return Err(WriteError::NotNull(ti, c));
        }
        // Rapport n° 40 : une colonne `id` ne reçoit qu'un identifiant de
        // [1, `MAX_ID`], comme `lingot import` l'exige de l'export.
        if let Value::Id(n) = vals[c]
            && col.ty == ColType::Id
            && (n == 0 || n > MAX_ID)
        {
            return Err(WriteError::BadId(ti, c));
        }
        // 11 décembre 2026 : une colonne `json` ne garde qu'un document de
        // `DOC_MAX_BYTES` octets. Tout document reçu ou lu tient déjà cette
        // borne ; seul le résultat d'une fonction d'extension dont
        // l'application a relevé `[extensions] json_bytes` peut la passer.
        if let Value::Text(doc) = &vals[c]
            && col.ty == ColType::Json
            && doc.len() > lingot_syntax::json::DOC_MAX_BYTES
        {
            return Err(WriteError::TooLarge(
                format!("{}.{}", t.name, col.name).into(),
                doc.len(),
                lingot_syntax::json::DOC_MAX_BYTES,
                false,
            ));
        }
        // Rapport n° 63, m6 : même garde pour `text`. Un appelant n'envoie
        // jamais plus de 64 Kio ; le résultat d'une fonction d'extension va
        // jusqu'à `[extensions] text_bytes`, 64 Mio au plafond. Une ligne
        // garde au plus `TEXT_MAX_BYTES` par colonne (la borne par défaut
        // d'un résultat) : au-delà, le contenu est un fichier.
        //
        // 13 décembre 2026 : la borne est celle de la colonne (`max_bytes`).
        // `old` : la ligne d'avant, pour un `update`. Une valeur inchangée
        // n'est pas rejugée : après une limite rabaissée, une ligne qui la
        // dépasse se lit toujours et ses autres colonnes s'écrivent ; seule
        // une nouvelle valeur doit tenir la limite.
        if let Value::Text(text) = &vals[c]
            && col.ty == ColType::Text
            && text.len() > col.text_limit()
            && old.is_none_or(|o| o.get(c) != Some(&vals[c]))
        {
            return Err(WriteError::TooLarge(
                format!("{}.{}", t.name, col.name).into(),
                text.len(),
                col.text_limit(),
                true,
            ));
        }
    }
    Ok(())
}

fn check_fk(w: &WriteTx, s: &Schema, ti: usize, c: usize, v: &Value) -> Result<(), WriteError> {
    if let (Some((rt, _)), Value::Id(id)) = (s.tables[ti].cols[c].references, v)
        && !w.contains(s.tables[rt].tree, &id_key(*id))?
    {
        return Err(WriteError::ForeignKey(ti, c));
    }
    Ok(())
}

/// Clé du compteur des références de fichiers dans `meta`. Sans `:` après
/// `seq` : aucun nom de table ne peut la prendre.
pub(crate) const FILE_COUNTER: &[u8] = b"seq.files";

/// Référence chaque fichier reçu de `vals` dans le magasin d'objets, et le
/// remplace par sa référence. Un fichier reçu en mémoire (import, image
/// réduite, essais) est d'abord rangé ; un fichier reçu en flux l'est déjà
/// (`FileValue::object`). Un fichier qui porte déjà une référence
/// appartient à une autre ligne : jamais deux lignes pour une référence (deux
/// références peuvent nommer le même objet). Le compte de l'auteur de
/// l'écriture porte la taille du fichier (quota).
fn store_files(w: &WriteTx, t: &TableDef, vals: &mut [Value], only: Option<&[bool]>) -> Result<(), WriteError> {
    for &c in t.layout.file_cols() {
        if only.is_some_and(|o| !o[c]) {
            continue;
        }
        let Value::File(f) = &mut vals[c] else { continue };
        let (sha, size) = match (f.object.take(), f.content.take()) {
            (Some(sha), _) => (sha, f.size),
            (None, Some(content)) => {
                let sha = crate::objects::sha256(&content);
                w.put_object(&sha, &content).map_err(StoreError::from)?;
                (sha, content.len() as u64)
            }
            (None, None) => {
                return Err(StoreError("a stored file cannot be copied to another row".into()).into());
            }
        };
        let mut buf = Vec::new();
        let next = if w.get(TREE_META, FILE_COUNTER, &mut buf)? && buf.len() == 8 {
            let mut a = [0u8; 8];
            a.copy_from_slice(&buf);
            u64::from_le_bytes(a)
        } else {
            1
        };
        w.put(TREE_META, FILE_COUNTER, &(next + 1).to_le_bytes())?;
        let owner = w.author().as_ref().and_then(|a| a.user).unwrap_or(0);
        let r = FileRef { sha, size, owner };
        crate::objects::link(w, next, r, &w.quota(), false).map_err(|e| match e {
            LinkError::Store(e) => WriteError::Store(e),
            LinkError::AppFull | LinkError::AccountFull => WriteError::Quota,
        })?;
        f.blob = next;
        f.size = size;
    }
    Ok(())
}

/// Retire la référence d'un fichier avec la ligne qui le portait.
fn drop_file(w: &WriteTx, v: &Value) -> Result<(), StoreError> {
    if let Value::File(f) = v
        && f.content.is_none()
        && f.object.is_none()
        && f.blob != 0
    {
        crate::objects::unlink(w, f.blob)?;
    }
    Ok(())
}

/// Sorte d'une entrée d'historique.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Insert,
    Update,
    Delete,
}

impl Change {
    pub fn word(self) -> &'static str {
        match self {
            Change::Insert => "insert",
            Change::Update => "update",
            Change::Delete => "delete",
        }
    }
}

/// Ajoute à l'historique de la table `ti`, si elle en a un, l'entrée d'une
/// écriture de la ligne `vals` (`id` compris) : valeurs après l'écriture,
/// avant pour `delete`. Un fichier n'y laisse que son nom, sa taille et son
/// type : sa référence est mise à 0, son contenu n'est jamais copié. Écrite
/// par la même transaction que la ligne, défaite avec elle. Sans auteur
/// (`WriteTx::set_author`), l'écriture est refusée : une entrée sans auteur
/// connu serait fausse.
fn record_history(w: &WriteTx, s: &Schema, ti: usize, change: Change, vals: &[Value]) -> Result<(), StoreError> {
    let Some(hi) = s.tables[ti].history else {
        return Ok(());
    };
    let h = &s.tables[hi];
    let mut row: Vec<Value> = Vec::with_capacity(h.cols.len());
    {
        let author = w.author();
        let Some(a) = author.as_ref() else {
            return Err(StoreError(format!(
                "table `{}` keeps a history, but this write has no author",
                s.tables[ti].name
            )));
        };
        row.push(Value::Null);
        row.push(vals[0].clone());
        row.push(Value::Ts(a.at));
        row.push(a.user.map_or(Value::Null, Value::Id));
        row.push(Value::Text(a.action.clone()));
        row.push(Value::text(change.word()));
    }
    for v in &vals[1..] {
        row.push(match v {
            Value::File(f) => Value::File(Box::new(crate::value::FileValue {
                blob: 0,
                name: f.name.clone(),
                size: f.size,
                kind: f.kind,
                content: None,
                object: None,
            })),
            v => v.clone(),
        });
    }
    // Une colonne retirée de la table et pas encore de son historique (ou
    // l'inverse) ne se produit pas : les deux viennent de la même source.
    row.resize(h.cols.len(), Value::Null);
    let id = next_id(w, h)?;
    row[0] = Value::Id(id);
    let mut buf = Vec::new();
    h.layout.encode(&row, &mut buf);
    w.put(h.tree, &id_key(id), &buf)?;
    let mut key = Vec::new();
    for idx in &h.indexes {
        if index_key(idx, &row, id, &mut key) {
            if idx.unique {
                w.put(idx.tree, &key, &id_key(id))?;
            } else {
                w.put(idx.tree, &key, &[])?;
            }
        }
    }
    crate::counts::insert_row(w, h, &row)?;
    Ok(())
}

/// Entrées d'historique qu'une tranche de purge retire au plus : la
/// transaction qui les retire reste courte (quelques millisecondes), et les
/// écritures en attente passent entre deux tranches.
pub const PURGE_SLICE: usize = 250;

/// Bilan d'une tranche de purge d'un historique.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Purge {
    /// Entrées retirées.
    pub removed: usize,
    /// La tranche s'est arrêtée sur une entrée trop récente, ou au bout de
    /// l'historique : rien de plus n'est à retirer à cet instant.
    pub done: bool,
}

/// Retire de l'historique `hi` (`history(<t>)`) au plus `budget` entrées dont
/// l'instant `at` précède `cutoff`, dans l'ordre des entrées (`id`
/// croissant), avec leurs clés d'index. S'arrête à la première entrée qui
/// n'est pas plus ancienne que `cutoff` : les entrées s'écrivent dans
/// l'ordre de l'horloge de la source, et une horloge qu'on a fait reculer
/// ne fait que garder plus longtemps les entrées suivantes. Rien n'est donc
/// jamais retiré qui soit plus récent que `cutoff`, et une tranche ne lit
/// que ce qu'elle retire, plus une entrée. L'historique d'une ligne
/// supprimée suit la même règle.
pub fn purge_history(w: &WriteTx, s: &Schema, hi: usize, cutoff: i64, budget: usize) -> Result<Purge, StoreError> {
    let h = &s.tables[hi];
    // `at` : la troisième colonne propre (`HISTORY_COLS`).
    const AT: usize = 2;
    let mut gone: Vec<(u64, Vec<Value>)> = Vec::new();
    let mut done = true;
    w.scan(h.tree, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        if gone.len() >= budget {
            done = false;
            return Ok(false);
        }
        let Ok(key) = <[u8; 8]>::try_from(k) else {
            return Ok(false);
        };
        let id = u64::from_be_bytes(key);
        let vals = h.layout.decode(v, id);
        match vals.get(AT) {
            Some(Value::Ts(at)) if *at < cutoff => {
                gone.push((id, vals));
                Ok(true)
            }
            _ => Ok(false),
        }
    })?;
    let mut key = Vec::new();
    for (id, vals) in &gone {
        for idx in &h.indexes {
            if index_key(idx, vals, *id, &mut key) {
                w.del(idx.tree, &key)?;
            }
        }
        crate::counts::delete_row(w, h, vals)?;
        w.del(h.tree, &id_key(*id))?;
    }
    Ok(Purge {
        removed: gone.len(),
        done,
    })
}

/// Insère une ligne. `vals[0]` est l'identifiant, ou `Null` pour en attribuer
/// un. Rend l'identifiant, ou `None` si un conflit `unique` a été ignoré
/// (`on conflict do nothing`).
pub fn insert_row(
    w: &WriteTx,
    s: &Schema,
    ti: usize,
    vals: &mut [Value],
    on_conflict_nothing: bool,
) -> Result<Option<u64>, WriteError> {
    let t = &s.tables[ti];
    check_not_null(t, ti, vals, None)?;
    for (c, v) in vals.iter().enumerate().skip(1) {
        check_fk(w, s, ti, c, v)?;
    }
    let mut key = Vec::new();
    for (ii, idx) in t.indexes.iter().enumerate() {
        if idx.unique && index_key(idx, vals, 0, &mut key) && w.contains(idx.tree, &key)? {
            if on_conflict_nothing {
                return Ok(None);
            }
            return Err(WriteError::Unique(ti, ii));
        }
    }
    let id = match vals[0] {
        Value::Id(id) => {
            if w.contains(t.tree, &id_key(id))? {
                if on_conflict_nothing {
                    return Ok(None);
                }
                return Err(WriteError::Unique(ti, usize::MAX));
            }
            bump_counter(w, t, id)?;
            id
        }
        _ => {
            let id = next_id(w, t)?;
            // Défense (rapport n° 40) : un compteur en retard sur les lignes
            // (fichier abîmé) ne fait jamais écraser une ligne.
            if w.contains(t.tree, &id_key(id))? {
                return Err(WriteError::Store(StoreError(format!(
                    "table `{}`: its identifier counter ({id}) is behind its rows; restore a sound backup or re-import the data",
                    t.name
                ))));
            }
            id
        }
    };
    vals[0] = Value::Id(id);
    // Contraintes passées : la ligne existera, son contenu aussi.
    if !t.layout.file_cols().is_empty() {
        store_files(w, t, vals, None)?;
    }
    let mut row = Vec::new();
    t.layout.encode(vals, &mut row);
    w.put(t.tree, &id_key(id), &row)?;
    for idx in &t.indexes {
        if index_key(idx, vals, id, &mut key) {
            if idx.unique {
                w.put(idx.tree, &key, &id_key(id))?;
            } else {
                w.put(idx.tree, &key, &[])?;
            }
        }
    }
    crate::search::insert_row(w, t, vals, id)?;
    crate::counts::insert_row(w, t, vals)?;
    record_history(w, s, ti, Change::Insert, vals)?;
    Ok(Some(id))
}

/// La ligne qui porte déjà, dans la contrainte `unique` `index`, la clé des
/// valeurs `vals` : son identifiant, ou `None` (aucune, ou une colonne de la
/// clé est nulle : une clé nulle n'entre jamais en conflit).
pub fn conflict_id(
    r: &impl Reader,
    s: &Schema,
    ti: usize,
    index: usize,
    vals: &[Value],
) -> Result<Option<u64>, StoreError> {
    let idx = &s.tables[ti].indexes[index];
    let mut key = Vec::new();
    if !idx.unique || !index_key(idx, vals, 0, &mut key) {
        return Ok(None);
    }
    let mut buf = Vec::new();
    if !r.get(idx.tree, &key, &mut buf)? {
        return Ok(None);
    }
    Ok(<[u8; 8]>::try_from(buf.get(..8).unwrap_or_default())
        .ok()
        .map(u64::from_be_bytes))
}

/// Contrôle une ligne proposée sans l'écrire : `not null` et clés
/// étrangères, comme `insert_row` avant toute écriture.
pub fn check_row(w: &WriteTx, s: &Schema, ti: usize, vals: &[Value]) -> Result<(), WriteError> {
    check_not_null(&s.tables[ti], ti, vals, None)?;
    for (c, v) in vals.iter().enumerate().skip(1) {
        check_fk(w, s, ti, c, v)?;
    }
    Ok(())
}

/// Remplace une ligne. `old` et `new` sont les valeurs décodées, `id` compris.
pub fn update_row(w: &WriteTx, s: &Schema, ti: usize, id: u64, old: &[Value], new: &[Value]) -> Result<(), WriteError> {
    let t = &s.tables[ti];
    check_not_null(t, ti, new, Some(old))?;
    for c in 1..t.cols.len() {
        if old[c] != new[c] {
            check_fk(w, s, ti, c, &new[c])?;
        }
    }
    let (mut ko, mut kn) = (Vec::new(), Vec::new());
    // Contraintes d'abord, écritures ensuite.
    for (ii, idx) in t.indexes.iter().enumerate() {
        if !idx.unique {
            continue;
        }
        let has_old = index_key(idx, old, id, &mut ko);
        let has_new = index_key(idx, new, id, &mut kn);
        if has_new && (!has_old || ko != kn) && w.contains(idx.tree, &kn)? {
            return Err(WriteError::Unique(ti, ii));
        }
    }
    for idx in &t.indexes {
        let has_old = index_key(idx, old, id, &mut ko);
        let has_new = index_key(idx, new, id, &mut kn);
        if has_old == has_new && ko == kn {
            continue;
        }
        if has_old {
            w.del(idx.tree, &ko)?;
        }
        if has_new {
            if idx.unique {
                w.put(idx.tree, &kn, &id_key(id))?;
            } else {
                w.put(idx.tree, &kn, &[])?;
            }
        }
    }
    crate::search::update_row(w, t, old, new, id)?;
    crate::counts::update_row(w, t, old, new)?;
    let mut row = Vec::new();
    if t.layout.file_cols().iter().any(|&c| old[c] != new[c]) {
        // Colonne `file` remplacée : le nouveau contenu est rangé, l'ancien
        // disparaît dans la même transaction. L'ancien d'abord (rapport
        // n° 59, m3) : sa taille est rendue aux quotas avant que le nouveau
        // y soit compté, et un remplacement à taille égale passe toujours.
        let changed: Vec<bool> = old.iter().zip(new).map(|(o, n)| o != n).collect();
        for &c in t.layout.file_cols() {
            if changed[c] {
                drop_file(w, &old[c])?;
            }
        }
        let mut stored = new.to_vec();
        store_files(w, t, &mut stored, Some(&changed))?;
        t.layout.encode(&stored, &mut row);
        w.put(t.tree, &id_key(id), &row)?;
        record_history(w, s, ti, Change::Update, &stored)?;
        return Ok(());
    }
    t.layout.encode(new, &mut row);
    w.put(t.tree, &id_key(id), &row)?;
    // Une ligne récrite à l'identique n'est pas une modification.
    if old != new {
        record_history(w, s, ti, Change::Update, new)?;
    }
    Ok(())
}

/// Identifiants des lignes d'une table enfant qui référencent `id`.
fn child_ids(w: &WriteTx, s: &Schema, table: usize, index: usize, id: u64) -> Result<Vec<u64>, StoreError> {
    let idx = &s.tables[table].indexes[index];
    let mut prefix = Vec::new();
    encode_key_part(&mut prefix, &idx.cols[0], &Value::Id(id));
    let end = prefix_end(&prefix);
    let hi = match &end {
        Some(e) => Bound::Excluded(e.as_slice()),
        None => Bound::Unbounded,
    };
    let mut ids = Vec::new();
    w.scan(idx.tree, Bound::Included(&prefix), hi, &mut |k, v| {
        let src = if idx.unique { v } else { &k[k.len() - 8..] };
        let mut a = [0u8; 8];
        a.copy_from_slice(&src[..8]);
        ids.push(u64::from_be_bytes(a));
        Ok(true)
    })?;
    Ok(ids)
}

/// Supprime une ligne et, selon les clés étrangères, ses dépendances : les
/// lignes enfants sont supprimées (`cascade`), détachées (`set null` : leur
/// colonne passe à `null`, leurs index suivent) ou font refuser la
/// suppression (`restrict`). Rend `false` si la ligne n'existe pas.
pub fn delete_row(w: &WriteTx, s: &Schema, ti: usize, id: u64) -> Result<bool, WriteError> {
    if !w.get(s.tables[ti].tree, &id_key(id), &mut Vec::new())? {
        return Ok(false);
    }
    // Parcours sans récursion : une chaîne de lignes aussi longue qu'on veut
    // ne descend pas dans la pile. `seen` : une ligne n'est prise qu'une
    // fois, même atteinte par deux chemins ou par un cycle.
    let mut seen = std::collections::HashSet::from([(ti, id)]);
    let mut stack = vec![(ti, id, false)];
    let mut touched = 0usize;
    let mut row = Vec::new();
    let mut buf = Vec::new();
    let mut key = Vec::new();
    while let Some((ti, id, expanded)) = stack.pop() {
        let t = &s.tables[ti];
        if !expanded {
            stack.push((ti, id, true));
            for child in &t.children {
                let ids = child_ids(w, s, child.table, child.index, id)?;
                if ids.is_empty() {
                    continue;
                }
                touched += ids.len();
                if touched > CASCADE_MAX {
                    return Err(WriteError::TooCostly);
                }
                match child.on_delete {
                    OnDelete::Restrict => return Err(WriteError::ForeignKey(child.table, child.col)),
                    OnDelete::Cascade => {
                        for cid in ids {
                            if seen.insert((child.table, cid)) {
                                stack.push((child.table, cid, false));
                            }
                        }
                    }
                    OnDelete::SetNull => {
                        let ct = &s.tables[child.table];
                        for cid in ids {
                            if !w.get(ct.tree, &id_key(cid), &mut buf)? {
                                continue;
                            }
                            let old = ct.layout.decode(&buf, cid);
                            let mut new = old.clone();
                            new[child.col] = Value::Null;
                            update_row(w, s, child.table, cid, &old, &new)?;
                        }
                    }
                }
            }
            continue;
        }
        // Les dépendances sont traitées : la ligne est relue (un `set null`
        // a pu la changer) et ses index se retirent d'après ses valeurs
        // courantes.
        if !w.get(t.tree, &id_key(id), &mut row)? {
            continue;
        }
        let vals = t.layout.decode(&row, id);
        for idx in &t.indexes {
            if index_key(idx, &vals, id, &mut key) {
                w.del(idx.tree, &key)?;
            }
        }
        crate::search::delete_row(w, t, &vals, id)?;
        crate::counts::delete_row(w, t, &vals)?;
        for &c in t.layout.file_cols() {
            drop_file(w, &vals[c])?;
        }
        w.del(t.tree, &id_key(id))?;
        record_history(w, s, ti, Change::Delete, &vals)?;
    }
    Ok(true)
}

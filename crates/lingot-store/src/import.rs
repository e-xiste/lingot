//! Import CSV : un fichier `<table>.csv` par table, avec en-tête. Les lignes
//! sont écrites par lots, les index construits à la fin, triés.

use crate::codec::encode_key_part;
use crate::db::{Reader, Store, StoreError, WriteTx};
use crate::export::{MANIFEST, MANIFEST_HEADER};
use crate::rows::{bump_counter, id_key, index_key};
use crate::schema::{Schema, TABLE_AUTH_USER, TREE_AUTH_PW, TREE_META, TableDef};
use crate::value::{ColType, Value, now_micros, parse_text};
use std::ops::Bound;
use std::path::Path;

#[derive(Debug)]
pub struct ImportError(pub String);

impl From<StoreError> for ImportError {
    fn from(e: StoreError) -> Self {
        ImportError(e.to_string())
    }
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Lit un fichier CSV entier : virgule, guillemets doubles facultatifs,
/// `""` pour un guillemet. Appelle `f` pour chaque enregistrement.
pub fn parse_csv(
    text: &str,
    mut f: impl FnMut(usize, &[String]) -> Result<(), ImportError>,
) -> Result<(), ImportError> {
    parse_csv_quoted(text, |line, rec, _| f(line, rec))
}

/// Comme `parse_csv`, et dit pour chaque champ s'il était écrit entre
/// guillemets : `""` (texte vide) se distingue alors d'un champ vide.
pub fn parse_csv_quoted(
    text: &str,
    mut f: impl FnMut(usize, &[String], &[bool]) -> Result<(), ImportError>,
) -> Result<(), ImportError> {
    let b = text.as_bytes();
    let mut i = 0;
    let mut line = 1;
    let mut rec: Vec<String> = Vec::new();
    let mut quoted: Vec<bool> = Vec::new();
    let mut nfields = 0;
    let mut field: Vec<u8> = Vec::new();
    let mut in_quotes = false;
    let finish_field = |rec: &mut Vec<String>,
                        quoted: &mut Vec<bool>,
                        nfields: &mut usize,
                        field: &mut Vec<u8>,
                        q: &mut bool|
     -> Result<(), ImportError> {
        let s = std::str::from_utf8(field).map_err(|_| ImportError("invalid UTF-8".into()))?;
        if *nfields < rec.len() {
            rec[*nfields].clear();
            rec[*nfields].push_str(s);
            quoted[*nfields] = *q;
        } else {
            rec.push(s.to_string());
            quoted.push(*q);
        }
        *nfields += 1;
        field.clear();
        *q = false;
        Ok(())
    };
    while i < b.len() {
        match b[i] {
            b'"' if field.is_empty() => {
                in_quotes = true;
                i += 1;
                loop {
                    if i >= b.len() {
                        return Err(ImportError(format!("line {line}: unterminated quoted field")));
                    }
                    if b[i] == b'"' {
                        if b.get(i + 1) == Some(&b'"') {
                            field.push(b'"');
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    if b[i] == b'\n' {
                        line += 1;
                    }
                    field.push(b[i]);
                    i += 1;
                }
            }
            b',' => {
                finish_field(&mut rec, &mut quoted, &mut nfields, &mut field, &mut in_quotes)?;
                i += 1;
            }
            b'\r' => i += 1,
            b'\n' => {
                finish_field(&mut rec, &mut quoted, &mut nfields, &mut field, &mut in_quotes)?;
                f(line, &rec[..nfields], &quoted[..nfields])?;
                nfields = 0;
                line += 1;
                i += 1;
            }
            c => {
                field.push(c);
                i += 1;
            }
        }
    }
    if !field.is_empty() || nfields > 0 || in_quotes {
        finish_field(&mut rec, &mut quoted, &mut nfields, &mut field, &mut in_quotes)?;
        f(line, &rec[..nfields], &quoted[..nfields])?;
    }
    Ok(())
}

/// Hache des mots de passe en lot (fourni par l'appelant, en parallèle).
pub type HashFn<'a> = dyn Fn(&[String]) -> Vec<String> + 'a;

/// Ce que le manifeste d'un export dit d'une table : lignes, prochain
/// identifiant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Expected {
    rows: u64,
    next_id: u64,
}

/// Lit le manifeste d'un export (`lingot-export.csv`), s'il y en a un :
/// pour chaque table du schéma, ce qu'il en dit.
fn read_manifest(schema: &Schema, dir: &Path) -> Result<Option<Vec<Option<Expected>>>, ImportError> {
    let path = dir.join(MANIFEST);
    let text = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ImportError(format!("{}: {e}", path.display()))),
    };
    let mut out: Vec<Option<Expected>> = vec![None; schema.tables.len()];
    let mut header = true;
    parse_csv(&text, |line, rec| {
        if header {
            header = false;
            if rec.join(",") != MANIFEST_HEADER {
                return Err(ImportError(format!(
                    "{MANIFEST}:{line}: expected the header `{MANIFEST_HEADER}`; this file is written by `lingot export`, do not edit it"
                )));
            }
            return Ok(());
        }
        let bad = || ImportError(format!("{MANIFEST}:{line}: expected `<table>,<rows>,<next_id>`"));
        let [table, rows, next] = rec else { return Err(bad()) };
        let Some(ti) = schema.table(table) else {
            return Err(ImportError(format!(
                "{MANIFEST}:{line}: no table named `{table}` in the source; import the export with the source it was exported from"
            )));
        };
        let (Ok(rows), Ok(next_id)) = (rows.parse::<u64>(), next.parse::<u64>()) else {
            return Err(bad());
        };
        if out[ti].replace(Expected { rows, next_id }).is_some() {
            return Err(ImportError(format!(
                "{MANIFEST}:{line}: table `{table}` is listed twice"
            )));
        }
        Ok(())
    })?;
    Ok(Some(out))
}

/// Importe les fichiers CSV d'un dossier. Rend le nombre de lignes par table.
///
/// Un dossier écrit par `lingot export` porte un manifeste
/// (`lingot-export.csv`) : il est alors lu de façon exacte. Un champ vide
/// est `null` (le défaut ne vaut que pour une colonne absente du fichier),
/// `""` est le texte vide, chaque table doit avoir le nombre de lignes que
/// dit le manifeste, et le compteur d'identifiants reprend sa valeur.
pub fn import_dir(
    store: &Store,
    schema: &Schema,
    dir: &Path,
    hash: &HashFn,
) -> Result<Vec<(String, u64)>, ImportError> {
    let enums = schema.enum_values();
    let mut stats = Vec::new();
    let manifest = read_manifest(schema, dir)?;
    // Un fichier qui ne correspond à aucune table est une erreur, pas un oubli silencieux.
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name == MANIFEST {
                continue;
            }
            if let (Some(m), Some(ti)) = (&manifest, name.strip_suffix(".csv").and_then(|t| schema.table(t)))
                && m[ti].is_none()
            {
                return Err(ImportError(format!(
                    "{name}: table `{}` is not listed in {MANIFEST}; an export is imported as written",
                    schema.tables[ti].name
                )));
            }
            if let Some(table) = name.strip_suffix(".csv")
                && !schema.tables.iter().any(|t| t.name == table)
            {
                let known: Vec<&str> = schema.tables.iter().map(|t| t.name.as_str()).collect();
                return Err(ImportError(format!(
                    "{name}: no table named `{table}` (tables: {})",
                    known.join(", ")
                )));
            }
        }
    }
    for (ti, t) in schema.tables.iter().enumerate() {
        let path = dir.join(format!("{}.csv", t.name));
        let expected = manifest.as_ref().and_then(|m| m[ti]);
        let text = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if expected.is_some() {
                    return Err(ImportError(format!(
                        "{}.csv is missing, but {MANIFEST} lists it; the export is incomplete: export again",
                        t.name
                    )));
                }
                continue;
            }
            Err(e) => return Err(ImportError(format!("{}: {e}", path.display()))),
        };
        let file = format!("{}.csv", t.name);
        let exact = Exact {
            on: manifest.is_some(),
            expected,
        };
        let n = store.write(false, |w| {
            import_table(w, schema, ti, &file, &text, &enums, hash, exact)
        })?;
        stats.push((t.name.clone(), n));
    }
    // Contrôle des clés étrangères, par valeurs distinctes de l'index.
    {
        let r = store.read()?;
        for t in &schema.tables {
            for (ci, col) in t.cols.iter().enumerate() {
                let Some((parent, _)) = col.references else { continue };
                let Some(ix) = t.indexes.iter().find(|ix| ix.cols[0].col == ci) else {
                    continue;
                };
                let skip = if ix.cols[0].nullable { 1 } else { 0 };
                let mut last: Option<[u8; 8]> = None;
                let mut bad: Option<u64> = None;
                let ptree = schema.tables[parent].tree;
                r.scan(ix.tree, Bound::Unbounded, Bound::Unbounded, &mut |k, _| {
                    if ix.cols[0].nullable && k[0] != u8::from(ix.cols[0].nulls_first) {
                        return Ok(true);
                    }
                    let mut a = [0u8; 8];
                    a.copy_from_slice(&k[skip..skip + 8]);
                    if last != Some(a) {
                        last = Some(a);
                        if !r.contains(ptree, &a)? {
                            bad = Some(u64::from_be_bytes(a));
                            return Ok(false);
                        }
                    }
                    Ok(true)
                })?;
                if let Some(id) = bad {
                    return Err(ImportError(format!(
                        "{}.csv: column `{}` references missing {} id {id}",
                        t.name, col.name, schema.tables[parent].name
                    )));
                }
            }
        }
    }
    // Validation durable finale.
    store.write(true, |w| w.put(TREE_META, b"imported_at", &now_micros().to_le_bytes()))?;
    Ok(stats)
}

/// Lecture exacte d'un export : `on` quand le dossier a un manifeste.
#[derive(Clone, Copy)]
struct Exact {
    on: bool,
    expected: Option<Expected>,
}

#[allow(clippy::too_many_arguments)]
fn import_table(
    w: &WriteTx,
    schema: &Schema,
    ti: usize,
    file: &str,
    text: &str,
    enums: &[Vec<String>],
    hash: &HashFn,
    exact: Exact,
) -> Result<u64, ImportError> {
    let t = &schema.tables[ti];
    let is_auth = ti == TABLE_AUTH_USER;
    // Colonne de la table pour chaque colonne du fichier ; `usize::MAX` = mot de passe.
    let mut map: Vec<usize> = Vec::new();
    let mut count = 0u64;
    let mut max_id = 0u64;
    let mut keys: Vec<Vec<(Vec<u8>, u64)>> = t.indexes.iter().map(|_| Vec::new()).collect();
    let mut passwords: Vec<String> = Vec::new();
    let mut pw_ids: Vec<u64> = Vec::new();
    let mut row = Vec::new();
    let mut key = Vec::new();
    let now = now_micros().div_euclid(1_000_000) * 1_000_000;
    let mut vals: Vec<Value> = vec![Value::Null; t.cols.len()];
    // Colonnes qui prennent leur défaut quand elles sont nulles : toutes,
    // sauf dans un export, où seules les colonnes absentes du fichier le
    // prennent (un `null` exporté reste `null`).
    let mut fill: Vec<bool> = vec![true; t.cols.len()];
    parse_csv_quoted(text, |line, rec, quoted| {
        if map.is_empty() {
            for name in rec {
                match t.col(name) {
                    Some(c) => map.push(c),
                    None if is_auth && name == "password" => map.push(usize::MAX),
                    None => return Err(ImportError(format!("{file}: unknown column `{name}`"))),
                }
            }
            if !map.contains(&0) {
                return Err(ImportError(format!("{file}: column `id` is missing")));
            }
            // Un fichier ne s'importe pas : sa colonne reste hors du CSV, et
            // doit alors pouvoir être nulle.
            for (c, col) in t.cols.iter().enumerate() {
                if col.ty != ColType::File {
                    continue;
                }
                if map.contains(&c) {
                    return Err(ImportError(format!(
                        "{file}: column `{}` is a `file`, which `lingot import` cannot load; remove it from the CSV (files are uploaded through a form)",
                        col.name
                    )));
                }
                if col.not_null {
                    return Err(ImportError(format!(
                        "{file}: table `{}` has the column `{} file not null`, which `lingot import` cannot fill; import this table through its upload form, or declare the column without `not null`",
                        t.name, col.name
                    )));
                }
            }
            if exact.on {
                for (c, f) in fill.iter_mut().enumerate() {
                    *f = !map.contains(&c);
                }
            }
            return Ok(());
        }
        if rec.len() != map.len() {
            return Err(ImportError(format!(
                "{file}:{line}: expected {} fields, found {}",
                map.len(),
                rec.len()
            )));
        }
        for v in vals.iter_mut() {
            *v = Value::Null;
        }
        let mut password = None;
        for ((field, &c), &q) in rec.iter().zip(&map).zip(quoted) {
            if c == usize::MAX {
                password = Some(field.clone());
                continue;
            }
            let col = &t.cols[c];
            // Dans un export, `""` est le texte vide, et un champ vide `null`.
            let empty_text = if exact.on { q } else { col.not_null };
            vals[c] = if field.is_empty() && !(col.ty == ColType::Text && empty_text) {
                Value::Null
            } else {
                match parse_text(col.ty, field, enums) {
                    Some(v) => v,
                    None => {
                        return Err(ImportError(format!(
                            "{file}:{line}: invalid value `{field}` for column `{}`",
                            col.name
                        )));
                    }
                }
            };
        }
        if is_auth {
            if let Value::Text(e) = &vals[1] {
                vals[1] = Value::Text(e.to_lowercase().into());
            }
            if vals[2].is_null() && fill[2] {
                vals[2] = Value::Ts(now);
            }
        }
        for (c, col) in t.cols.iter().enumerate() {
            if vals[c].is_null() && fill[c] {
                match &col.default {
                    crate::schema::DefaultKind::Const(v) => vals[c] = v.clone(),
                    crate::schema::DefaultKind::Now => vals[c] = Value::Ts(now),
                    crate::schema::DefaultKind::Today => vals[c] = Value::Date(crate::value::day_of(now)),
                    _ => {}
                }
            }
            if col.not_null && vals[c].is_null() {
                return Err(ImportError(format!(
                    "{file}:{line}: column `{}` is empty but `not null`",
                    col.name
                )));
            }
        }
        let Value::Id(id) = vals[0] else {
            return Err(ImportError(format!("{file}:{line}: missing id")));
        };
        t.layout.encode(&vals, &mut row);
        if w.put_raw(t.tree, &id_key(id), &row)? {
            return Err(ImportError(format!("{file}:{line}: duplicate id {id}")));
        }
        for (ii, idx) in t.indexes.iter().enumerate() {
            if index_key(idx, &vals, id, &mut key) {
                keys[ii].push((key.clone(), id));
            }
        }
        if let Some(p) = password {
            passwords.push(p);
            pw_ids.push(id);
        }
        max_id = max_id.max(id);
        count += 1;
        Ok(())
    })?;
    for (ii, idx) in t.indexes.iter().enumerate() {
        let list = &mut keys[ii];
        list.sort_unstable();
        for pair in list.windows(2) {
            if idx.unique && pair[0].0 == pair[1].0 {
                let cols: Vec<&str> = idx.cols.iter().map(|k| t.cols[k.col].name.as_str()).collect();
                return Err(ImportError(format!(
                    "{file}: rows {} and {} violate unique ({})",
                    pair[0].1,
                    pair[1].1,
                    cols.join(", ")
                )));
            }
        }
        for (k, id) in list.iter() {
            let existed = if idx.unique {
                w.put_raw(idx.tree, k, &id_key(*id))?
            } else {
                w.put_raw(idx.tree, k, &[])?
            };
            if existed && idx.unique {
                return Err(ImportError(format!(
                    "{file}: row {id} violates a unique constraint with existing data"
                )));
            }
        }
        list.clear();
        list.shrink_to_fit();
    }
    // Les index de recherche se reconstruisent sur la table chargée.
    if !t.searches.is_empty() {
        crate::search::rebuild(w, t, &table_rows(w, t)?)?;
    }
    if !passwords.is_empty() {
        let hashes = hash(&passwords);
        for (id, h) in pw_ids.iter().zip(&hashes) {
            w.put_raw(TREE_AUTH_PW, &id_key(*id), h.as_bytes())?;
        }
    }
    if let Some(e) = exact.expected {
        if e.rows != count {
            return Err(ImportError(format!(
                "{file}: {count} rows, but {MANIFEST} says {}; the export is incomplete or was changed: export again",
                e.rows
            )));
        }
        // Le compteur reprend sa valeur : les identifiants des lignes
        // supprimées avant l'export ne reviennent pas.
        max_id = max_id.max(e.next_id.saturating_sub(1));
    }
    if max_id > 0 {
        bump_counter(w, t, max_id)?;
        w.forget_undo();
    }
    Ok(count)
}

/// Reconstruit tous les index à partir des lignes (mode `dev`, après un
/// changement de la liste des index).
pub fn rebuild_indexes(w: &WriteTx, schema: &Schema) -> Result<(), StoreError> {
    for t in &schema.tables {
        rebuild_table_indexes(w, t).map_err(|e| match e {
            IndexError::Store(e) => e,
            IndexError::Duplicate { cols, id } => StoreError(format!(
                "existing rows of `{}` violate unique ({cols}), for example id {id}.\n  fix: remove the duplicates or drop the constraint",
                t.name
            )),
        })?;
    }
    Ok(())
}

/// Échec de la reconstruction des index d'une table.
#[derive(Debug)]
pub enum IndexError {
    Store(StoreError),
    /// Deux lignes pour une même clé `unique` : les colonnes de la
    /// contrainte et l'identifiant d'une des lignes.
    Duplicate {
        cols: String,
        id: u64,
    },
}

impl From<StoreError> for IndexError {
    fn from(e: StoreError) -> Self {
        IndexError::Store(e)
    }
}

/// Reconstruit les index d'une table à partir de ses lignes.
/// Toutes les lignes d'une table : (`id`, ligne codée).
fn table_rows(w: &WriteTx, t: &TableDef) -> Result<Vec<(u64, Vec<u8>)>, StoreError> {
    let mut rows: Vec<(u64, Vec<u8>)> = Vec::new();
    w.scan(t.tree, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        let mut a = [0u8; 8];
        a.copy_from_slice(&k[..8]);
        rows.push((u64::from_be_bytes(a), v.to_vec()));
        Ok(true)
    })?;
    Ok(rows)
}

pub fn rebuild_table_indexes(w: &WriteTx, t: &TableDef) -> Result<(), IndexError> {
    for idx in &t.indexes {
        w.clear(idx.tree)?;
    }
    if t.indexes.is_empty() && t.searches.is_empty() {
        return Ok(());
    }
    let rows = table_rows(w, t)?;
    let mut key = Vec::new();
    for (id, row) in &rows {
        let vals = t.layout.decode(row, *id);
        for idx in &t.indexes {
            if index_key(idx, &vals, *id, &mut key) {
                if idx.unique {
                    if w.put_raw(idx.tree, &key, &id_key(*id))? {
                        let cols: Vec<&str> = idx.cols.iter().map(|k| t.cols[k.col].name.as_str()).collect();
                        return Err(IndexError::Duplicate {
                            cols: cols.join(", "),
                            id: *id,
                        });
                    }
                } else {
                    w.put_raw(idx.tree, &key, &[])?;
                }
            }
        }
    }
    crate::search::rebuild(w, t, &rows)?;
    Ok(())
}

/// Clé d'une valeur seule dans un index à une colonne (recherche par e-mail).
pub fn single_key(spec: &crate::codec::KeyCol, v: &Value) -> Vec<u8> {
    let mut k = Vec::new();
    encode_key_part(&mut k, spec, v);
    k
}

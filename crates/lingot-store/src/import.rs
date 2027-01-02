//! Import CSV : un fichier `<table>.csv` par table, avec en-tête. Les lignes
//! sont écrites par lots, les index construits à la fin, triés.

use crate::codec::encode_key_part;
use crate::db::{Reader, Run, Store, StoreError, WriteTx};
use crate::export::{MANIFEST, MANIFEST_HEADER};
use crate::filedir::{self, MANIFEST_FILES};
use crate::rows::{FILE_COUNTER, bump_counter, id_key, index_key};
use crate::schema::{IndexDef, Schema, TABLE_AUTH_USER, TREE_AUTH_PW, TREE_FILES, TREE_META, TableDef, history_base};
use crate::value::{ColType, FileValue, Value, now_micros, parse_text};
use std::collections::HashSet;
use std::ops::Bound;
use std::path::{Path, PathBuf};

/// Taille maximale d'un fichier importé par `import_dir` : le défaut de
/// `[uploads] max_file_bytes`. `lingot import` passe celle de l'application
/// (`import_dir_limited`).
pub const DEFAULT_MAX_FILE_BYTES: usize = 2 << 20;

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

/// Ce que dit le manifeste d'un export : par table, et pour les fichiers
/// (ligne `lingot-files` : nombre de fichiers, prochaine référence).
struct Manifest {
    tables: Vec<Option<Expected>>,
    files: Option<Expected>,
}

/// Lit le manifeste d'un export (`lingot-export.csv`), s'il y en a un :
/// pour chaque table du schéma, ce qu'il en dit.
fn read_manifest(schema: &Schema, dir: &Path) -> Result<Option<Manifest>, ImportError> {
    let path = dir.join(MANIFEST);
    let text = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ImportError(format!("{}: {e}", path.display()))),
    };
    let mut out: Vec<Option<Expected>> = vec![None; schema.tables.len()];
    let mut files: Option<Expected> = None;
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
        if table == MANIFEST_FILES {
            let (Ok(rows), Ok(next_id)) = (rows.parse::<u64>(), next.parse::<u64>()) else {
                return Err(bad());
            };
            if files.replace(Expected { rows, next_id }).is_some() {
                return Err(ImportError(format!(
                    "{MANIFEST}:{line}: `{MANIFEST_FILES}` is listed twice"
                )));
            }
            return Ok(());
        }
        let Some(ti) = schema.table(table) else {
            return Err(ImportError(format!(
                "{MANIFEST}:{line}: no table named `{table}` in the source; import the export with the source it was exported from"
            )));
        };
        let (Ok(rows), Ok(next_id)) = (rows.parse::<u64>(), next.parse::<u64>()) else {
            return Err(bad());
        };
        // Rapport n° 39 : le compteur ne dépasse pas la borne des identifiants.
        if next_id > crate::rows::MAX_ID + 1 {
            return Err(ImportError(format!(
                "{MANIFEST}:{line}: next_id {next_id} of table `{table}` is past the largest identifier {}",
                crate::rows::MAX_ID
            )));
        }
        if out[ti].replace(Expected { rows, next_id }).is_some() {
            return Err(ImportError(format!(
                "{MANIFEST}:{line}: table `{table}` is listed twice"
            )));
        }
        Ok(())
    })?;
    Ok(Some(Manifest { tables: out, files }))
}

/// Fichiers chargés par un import : dossier, taille maximale, références.
struct Files {
    dir: PathBuf,
    max: usize,
    /// Le dossier est un export qui compte ses fichiers : chaque chemin est
    /// `files/<référence>/<nom>`, et la référence est reprise.
    exact: bool,
    /// Prochaine référence libre (compteur `seq.files`).
    next: u64,
    loaded: u64,
    used: HashSet<u64>,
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
    import_dir_limited(store, schema, dir, hash, DEFAULT_MAX_FILE_BYTES)
}

/// `import_dir`, avec la taille maximale d'un fichier de l'application
/// (`[uploads] max_file_bytes`). Une colonne `file` d'un CSV donne le
/// chemin d'un fichier sous `files/` (module `filedir`).
pub fn import_dir_limited(
    store: &Store,
    schema: &Schema,
    dir: &Path,
    hash: &HashFn,
    max_file_bytes: usize,
) -> Result<Vec<(String, u64)>, ImportError> {
    let enums = schema.enum_values();
    let mut stats = Vec::new();
    let manifest = read_manifest(schema, dir)?;
    let mut files = Files {
        dir: dir.to_path_buf(),
        max: max_file_bytes,
        exact: manifest.as_ref().is_some_and(|m| m.files.is_some()),
        next: {
            let r = store.read()?;
            let mut buf = Vec::new();
            if crate::db::Reader::get(&r, TREE_META, FILE_COUNTER, &mut buf)? && buf.len() == 8 {
                u64::from_le_bytes(buf.as_slice().try_into().unwrap_or([0; 8])).max(1)
            } else {
                1
            }
        },
        loaded: 0,
        used: HashSet::new(),
    };
    // Un fichier qui ne correspond à aucune table est une erreur, pas un oubli silencieux.
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name == MANIFEST {
                continue;
            }
            if let (Some(m), Some(ti)) = (&manifest, name.strip_suffix(".csv").and_then(|t| schema.table(t)))
                && m.tables[ti].is_none()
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
    // Une seule transaction (rapport n° 38) : tout refus, jusqu'au contrôle
    // des clés étrangères et au compte des fichiers, laisse la base telle
    // qu'avant l'import. Les écritures passent sans journal d'annulation
    // (`put_raw`) : un fichier à la fois est en mémoire, puis les clés de ses
    // index, puis les lignes d'une table à index de recherche.
    let mut ids: Vec<Vec<u64>> = vec![Vec::new(); schema.tables.len()];
    store.write(true, |w| {
        for (ti, t) in schema.tables.iter().enumerate() {
            let path = dir.join(format!("{}.csv", t.name));
            let expected = manifest.as_ref().and_then(|m| m.tables[ti]);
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
            let n = import_table(
                w,
                schema,
                ti,
                &file,
                text,
                &enums,
                hash,
                exact,
                &mut files,
                &mut ids[ti],
            )?;
            ids[ti].sort_unstable();
            w.flush_all()?;
            stats.push((t.name.clone(), n));
        }
        check_references(w, schema, &ids)?;
        // Un export compte ses fichiers : tous chargés, et le compteur reprend.
        if let Some(e) = manifest.as_ref().and_then(|m| m.files) {
            if e.rows != files.loaded {
                return Err(ImportError(format!(
                    "{MANIFEST}: import_file_count: {} file(s) loaded, but `{MANIFEST_FILES}` says {}; the export is incomplete or was changed: export again",
                    files.loaded, e.rows
                )));
            }
            files.next = files.next.max(e.next_id);
        }
        if files.loaded > 0 || files.exact {
            w.put_raw(TREE_META, FILE_COUNTER, &files.next.to_le_bytes())?;
        }
        w.put(TREE_META, b"imported_at", &now_micros().to_le_bytes())?;
        Ok(())
    })
    .inspect_err(|_: &ImportError| {
        // Import refusé : ses objets ne restent pas dans le magasin.
        let objects = store.objects();
        if let Err(e) = crate::objects::reap(store, &*objects) {
            eprintln!("lingot: cannot remove the objects of the refused import: {e}");
        }
    })?;
    Ok(stats)
}

/// Contrôle des clés étrangères, par valeurs distinctes de l'index. `ids` :
/// les identifiants importés de chaque table, croissants ; l'arbre du parent
/// n'est lu que pour un autre (#47 : une descente par note, 6 s sur un
/// million).
fn check_references(r: &WriteTx, schema: &Schema, ids: &[Vec<u64>]) -> Result<(), ImportError> {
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
                    if ids[parent].binary_search(&u64::from_be_bytes(a)).is_err() && !r.contains(ptree, &a)? {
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
    Ok(())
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
    text: String,
    enums: &[Vec<String>],
    hash: &HashFn,
    exact: Exact,
    files: &mut Files,
    ids: &mut Vec<u64>,
) -> Result<u64, ImportError> {
    let t = &schema.tables[ti];
    let is_history = history_base(&t.name).is_some();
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
    let mut lines = Run::default();
    let now = now_micros().div_euclid(1_000_000) * 1_000_000;
    let mut vals: Vec<Value> = vec![Value::Null; t.cols.len()];
    // Colonnes qui prennent leur défaut quand elles sont nulles : toutes,
    // sauf dans un export, où seules les colonnes absentes du fichier le
    // prennent (un `null` exporté reste `null`).
    let mut fill: Vec<bool> = vec![true; t.cols.len()];
    parse_csv_quoted(&text, |line, rec, quoted| {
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
            // Une colonne `file` donne le chemin d'un fichier sous `files/`.
            // Absente du CSV, elle est nulle : elle doit pouvoir l'être.
            // L'historique ne garde aucun contenu.
            for (c, col) in t.cols.iter().enumerate() {
                if col.ty != ColType::File {
                    continue;
                }
                if is_history && map.contains(&c) {
                    return Err(ImportError(format!(
                        "{file}: import_file_column: column `{}` is a `file`, and a history keeps no file content; remove the column from the CSV",
                        col.name
                    )));
                }
                if !map.contains(&c) && col.not_null {
                    return Err(ImportError(format!(
                        "{file}: import_file_column: table `{}` has the column `{} file not null`, missing from the CSV; add the column `{}` with the path of each file under `files/` (like `files/a.png`)",
                        t.name, col.name, col.name
                    )));
                }
                if map.contains(&c) && exact.on && !files.exact {
                    return Err(ImportError(format!(
                        "{file}: import_file_count: column `{}` names files, but {MANIFEST} has no `{MANIFEST_FILES}` line; the export is incomplete or was changed: export again",
                        col.name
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
            if col.ty == ColType::File {
                vals[c] = if field.is_empty() {
                    Value::Null
                } else {
                    load_file(w, files, file, line, &col.name, field)?
                };
                continue;
            }
            // Dans un export, `""` est le texte vide, et un champ vide `null`.
            let empty_text = if exact.on { q } else { col.not_null };
            vals[c] = if field.is_empty() && !(col.ty == ColType::Text && empty_text) {
                Value::Null
            } else {
                match parse_text(col.ty, field, enums) {
                    // Rapport n° 39 : un identifiant au-delà de `MAX_ID`
                    // ferait déborder le compteur de la table, ou se lirait
                    // faux dans un client JavaScript.
                    Some(Value::Id(n)) if n > crate::rows::MAX_ID => {
                        return Err(ImportError(format!(
                            "{file}:{line}: invalid value `{field}` for column `{}`: an identifier is at most {}",
                            col.name,
                            crate::rows::MAX_ID
                        )));
                    }
                    // Rapport n° 40 : `0` n'est l'identifiant d'aucune ligne
                    // (les travaux par lots et les effets le lisent comme
                    // « sans compte ») ; un compte `0` y perdrait son identité.
                    Some(Value::Id(0)) => {
                        return Err(ImportError(format!(
                            "{file}:{line}: invalid value `{field}` for column `{}`: an identifier is at least 1",
                            col.name
                        )));
                    }
                    // 13 décembre 2026 : un `text` importé tient la limite
                    // de sa colonne, comme celui qu'une action écrit.
                    Some(Value::Text(t)) if col.ty == ColType::Text && t.len() > col.text_limit() => {
                        // Rapport n° 67 (m3) : au-delà du plafond, relever
                        // la colonne ne sert à rien ; la sortie est `file`.
                        let limit = crate::rows::TEXT_LIMIT_BYTES;
                        let way = if t.len() > limit {
                            format!(
                                "a `text` column never keeps more than {limit} bytes (`max_bytes`): keep the content as a `file` column"
                            )
                        } else {
                            format!(
                                "raise the limit in the schema with `{} text max_bytes <n>` (at most {limit}), or keep the content as a `file`",
                                col.name
                            )
                        };
                        return Err(ImportError(format!(
                            "{file}:{line}: a value of {} bytes does not fit the column `{}`, which keeps {} bytes at most: {way}; nothing was imported",
                            t.len(),
                            col.name,
                            col.text_limit(),
                        )));
                    }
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
        lines.push(&id_key(id), &row, line as u64);
        if lines.is_full() {
            write_lines(w, t, file, &mut lines)?;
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
        ids.push(id);
        count += 1;
        Ok(())
    })?;
    write_lines(w, t, file, &mut lines)?;
    // Le fichier ne sert plus : les index se construisent sans lui (#47).
    drop(text);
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
            let val = id_key(*id);
            lines.push(k, if idx.unique { &val } else { &[] }, *id);
            if lines.is_full() {
                write_keys(w, idx, file, &mut lines)?;
            }
        }
        write_keys(w, idx, file, &mut lines)?;
        list.clear();
        list.shrink_to_fit();
    }
    // Les index de recherche et les index comptés se reconstruisent sur la
    // table chargée.
    if !t.searches.is_empty() || !t.counts.is_empty() {
        let rows = table_rows(w, t)?;
        crate::search::rebuild(w, t, &rows)?;
        crate::counts::rebuild(w, t, &rows)?;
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

/// Écrit les lignes en attente ; un `id` déjà pris refuse l'import.
fn write_lines(w: &WriteTx, t: &TableDef, file: &str, lines: &mut Run) -> Result<(), ImportError> {
    match w.put_run(t.tree, lines)? {
        Some((key, line)) => {
            let id = <[u8; 8]>::try_from(key.as_slice()).map_or(0, u64::from_be_bytes);
            Err(ImportError(format!("{file}:{line}: duplicate id {id}")))
        }
        None => Ok(()),
    }
}

/// Écrit les clés d'index en attente ; une clé `unique` déjà prise refuse
/// l'import.
fn write_keys(w: &WriteTx, idx: &IndexDef, file: &str, keys: &mut Run) -> Result<(), ImportError> {
    match w.put_run(idx.tree, keys)? {
        Some((_, id)) if idx.unique => Err(ImportError(format!(
            "{file}: row {id} violates a unique constraint with existing data"
        ))),
        _ => Ok(()),
    }
}

/// Charge le fichier qu'une colonne `file` nomme, range son contenu sous une
/// référence neuve (ou celle de l'export), et rend la valeur de la colonne.
fn load_file(
    w: &WriteTx,
    files: &mut Files,
    file: &str,
    line: usize,
    col: &str,
    path: &str,
) -> Result<Value, ImportError> {
    let at = |code: &str, why: &str, fix: &str| {
        ImportError(format!("{file}:{line}: {code}: column `{col}`, `{path}`: {why}; {fix}"))
    };
    let objects = w.objects();
    let loaded = filedir::load(&files.dir, path, files.exact, files.max, objects.spool_dir())
        .map_err(|f| at(f.code, &f.why, &f.fix))?;
    let reference = match loaded.reference {
        Some(r) => {
            if files.used.contains(&r)
                || w.contains(TREE_FILES, &id_key(r))?
                || w.contains(crate::schema::TREE_FILE_REFS, &id_key(r))?
            {
                return Err(at(
                    "import_file_ref",
                    &format!("the reference {r} is named twice, or is already in the data file"),
                    "import an export, as written, into an empty data file",
                ));
            }
            r
        }
        None => files.next,
    };
    files.next = files.next.max(reference.saturating_add(1));
    files.used.insert(reference);
    files.loaded += 1;
    // Le contenu va au magasin d'objets, puis sa référence dans la
    // transaction de l'import : un import refusé retire à sa sortie les
    // objets qu'il a rangés et que rien ne référence (rapport n° 60, m12).
    let spooled = &loaded.spooled;
    w.placed(spooled.sha);
    spooled.place(objects).map_err(|e| {
        at(
            "import_file_store",
            &format!(
                "cannot store the file in the object store ({}): {e}",
                objects.describe()
            ),
            "check that the object store is writable and not full",
        )
    })?;
    let f = crate::objects::FileRef {
        sha: spooled.sha,
        size: spooled.size,
        owner: 0,
    };
    // Rapport n° 59, m4 : le quota de l'application vaut aussi pour un
    // import (celui d'un compte, non : un fichier importé n'est à personne).
    let quota = crate::objects::Quota {
        max_bytes: w.quota().max_bytes,
        max_account_bytes: None,
    };
    crate::objects::link(w, reference, f, &quota, true).map_err(|e| match e {
        crate::objects::LinkError::Store(e) => ImportError(e.0),
        _ => at(
            "import_quota",
            &format!(
                "the imported files exceed `[storage] max_bytes` ({} bytes)",
                quota.max_bytes.unwrap_or(0)
            ),
            "raise `[storage] max_bytes` in `lingot.toml`, or import fewer files; nothing was imported",
        ),
    })?;
    w.put_raw(TREE_META, FILE_COUNTER, &files.next.to_le_bytes())?;
    Ok(Value::File(Box::new(FileValue {
        blob: reference,
        name: loaded.name.into(),
        size: spooled.size,
        kind: loaded.kind,
        content: None,
        object: None,
    })))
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
    if t.indexes.is_empty() && t.searches.is_empty() && t.counts.is_empty() {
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
    crate::counts::rebuild(w, t, &rows)?;
    Ok(())
}

/// Clé d'une valeur seule dans un index à une colonne (recherche par e-mail).
pub fn single_key(spec: &crate::codec::KeyCol, v: &Value) -> Vec<u8> {
    let mut k = Vec::new();
    encode_key_part(&mut k, spec, v);
    k
}

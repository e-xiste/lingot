//! Export des données : le contenu d'une base, écrit dans le format que lit
//! `lingot import` (un fichier `<table>.csv` par table), plus un manifeste
//! (`lingot-export.csv`) qui donne, par table, le nombre de lignes et le
//! prochain identifiant. Le manifeste fait lire le dossier à l'import de
//! façon exacte : un champ vide est `null` (aucun défaut appliqué), `""` est
//! le texte vide, et les compteurs d'identifiants sont rétablis.
//!
//! Ce qui n'est jamais exporté : les arbres système (hachages des mots de
//! passe, sessions, jetons, clé du serveur, journal, travaux en attente,
//! contenu des fichiers téléversés). Une colonne `file` est laissée hors du
//! CSV, comme `lingot import` l'exige.
//!
//! L'export lit un seul instantané (une transaction de lecture de redb) :
//! toutes les tables sont celles d'un même instant. Il s'écrit dans un
//! dossier temporaire neuf (`0700`), fichiers en `0600` synchronisés, puis
//! le dossier est renommé sous le nom demandé : jamais de dossier partiel.

use crate::backup::{BackupError, IN_USE, Summary, hold, storage, summarize, sync_dir};
use crate::format::DATA_FORMAT;
use crate::rows::counter_key;
use crate::schema::{SYS_TREES, Schema, TREE_META, TableDef};
use crate::value::{ColType, Value, write_text};
use redb::{ReadTransaction, ReadableTable, ReadableTableMetadata, TableDefinition};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

type Bytes = &'static [u8];

/// Nom du manifeste d'un export. Un nom de table ne porte jamais de `-` :
/// il ne peut pas désigner une table.
pub const MANIFEST: &str = "lingot-export.csv";

/// En-tête du manifeste.
pub const MANIFEST_HEADER: &str = "table,rows,next_id";

/// Ce qu'un export a écrit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exported {
    /// Par table, dans l'ordre du schéma : nom, lignes, prochain identifiant.
    pub tables: Vec<(String, u64, u64)>,
    /// Colonnes `file` (sans `not null`) laissées hors de l'export : table,
    /// colonne, nombre de fichiers non nuls.
    pub files_left: Vec<(String, String, u64)>,
    /// Tables laissées entières hors de l'export, parce qu'une colonne
    /// `file not null` les rend impossibles à importer : nom, lignes.
    pub tables_left: Vec<(String, u64)>,
    /// Format de données de la base lue.
    pub format: u64,
}

/// Contrôle le dossier de sortie avant tout travail : son dossier parent
/// existe, et lui n'existe pas ou est un dossier vide (pas un lien).
pub fn check_out_dir(out: &Path) -> Result<(), BackupError> {
    match out.symlink_metadata() {
        Ok(m) if m.file_type().is_symlink() || !m.is_dir() => {
            return Err(BackupError::new(
                "export_not_a_folder",
                format!("`{}` exists and is not a folder; nothing was written", out.display()),
                "give the path of a folder that does not exist yet, or of an empty folder",
            ));
        }
        Ok(_) => {
            let mut entries = std::fs::read_dir(out)?;
            if entries.next().is_some() {
                return Err(not_empty(out));
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(storage(e)),
    }
    let parent = parent_of(out);
    if !parent.is_dir() {
        return Err(BackupError::new(
            "export_folder_missing",
            format!("the folder `{}` does not exist; nothing was written", parent.display()),
            format!(
                "create it (`mkdir -p {}`), or export into a folder whose parent exists",
                parent.display()
            ),
        ));
    }
    Ok(())
}

fn not_empty(out: &Path) -> BackupError {
    BackupError::new(
        "export_folder_not_empty",
        format!(
            "`{}` is not empty; an export never mixes its files with others",
            out.display()
        ),
        "give the path of a folder that does not exist yet, or of an empty folder",
    )
}

fn parent_of(p: &Path) -> &Path {
    match p.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    }
}

/// Exporte la base `data`, qu'aucun autre processus ne tient, dans `out`.
/// `IN_USE` si un serveur la tient : l'export passe alors par une
/// sauvegarde à chaud.
pub fn export_closed(data: &Path, schema: &Schema, out: &Path) -> Result<Exported, BackupError> {
    if !data.exists() {
        return Err(BackupError::new(
            "data_file_missing",
            format!("there is no data file at `{}`", data.display()),
            "run the command from the folder the server runs from: `[data] path` is relative to it",
        ));
    }
    check_out_dir(out)?;
    let db = hold(data)?;
    let done = {
        let txn = db.begin_read()?;
        export_snapshot(&txn, schema, out)
    };
    db.close().map_err(storage)?;
    done
}

/// Le code d'un refus d'export : base tenue par un serveur.
pub fn is_in_use(e: &BackupError) -> bool {
    e.code == IN_USE
}

/// Dossier temporaire d'un export : retiré, avec ses fichiers, s'il n'a
/// pas été renommé.
struct Staging(Option<PathBuf>);

impl Drop for Staging {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for e in entries.flatten() {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            let _ = std::fs::remove_dir(&dir);
        }
    }
}

static NONCE: AtomicU64 = AtomicU64::new(0);

/// Crée le dossier temporaire, à côté de `out` (même système de fichiers :
/// le renommage final ne recopie rien), en `0700` dès sa création.
fn staging_beside(out: &Path) -> Result<Staging, BackupError> {
    let name = out
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "export".into());
    let n = NONCE.fetch_add(1, Ordering::Relaxed);
    let dir = parent_of(out).join(format!(".{name}.export-{}-{n}", std::process::id()));
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(&dir)?;
    Ok(Staging(Some(dir)))
}

/// Exporte l'instantané `txn` dans `out`. Le schéma enregistré dans la base
/// doit être celui de la source.
pub fn export_snapshot(txn: &ReadTransaction, schema: &Schema, out: &Path) -> Result<Exported, BackupError> {
    let summary: Summary = summarize(txn)?;
    if summary.format > DATA_FORMAT {
        return Err(BackupError::new(
            "export_format",
            crate::format::too_new(summary.format),
            format!(
                "export it with a lingot binary of data format {} or newer",
                summary.format
            ),
        ));
    }
    if !summary.same_schema(schema) {
        return Err(BackupError::new(
            "export_schema",
            "the tables or indexes recorded in the data file are not those of the source; nothing was written",
            "export with the source the data file was last served with, or bring the data file to this source first (`lingot migrate <app>`, server stopped)",
        ));
    }
    check_out_dir(out)?;
    let mut staging = staging_beside(out)?;
    let dir = staging.0.clone().unwrap_or_default();
    let enums = schema.enum_values();
    let meta = txn.open_table(TableDefinition::<Bytes, Bytes>::new(SYS_TREES[TREE_META]))?;
    let mut done = Exported {
        format: summary.format,
        ..Exported::default()
    };
    for t in &schema.tables {
        // `lingot import` refuse une table qui a une colonne `file not
        // null` : elle n'est pas écrite, et son absence est dite.
        if t.cols.iter().any(|c| c.ty == ColType::File && c.not_null) {
            let tree = txn.open_table(TableDefinition::<Bytes, Bytes>::new(&schema.trees[t.tree]))?;
            done.tables_left.push((t.name.clone(), tree.len()?));
            continue;
        }
        let rows = write_table(txn, schema, t, &enums, &dir.join(format!("{}.csv", t.name)), &mut done)?;
        let next = match meta.get(counter_key(t).as_slice())? {
            Some(v) => <[u8; 8]>::try_from(v.value()).map_or(1, u64::from_le_bytes),
            None => 1,
        };
        done.tables.push((t.name.clone(), rows, next));
    }
    // Le manifeste en dernier : il ne nomme que des fichiers complets.
    let mut m = String::from(MANIFEST_HEADER);
    m.push('\n');
    for (name, rows, next) in &done.tables {
        m.push_str(&format!("{name},{rows},{next}\n"));
    }
    let mut f = crate::backup::create_private(&dir.join(MANIFEST))?;
    f.write_all(m.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::File::open(&dir)?.sync_all()?;
    publish_dir(&dir, out)?;
    staging.0 = None;
    Ok(done)
}

/// Met le dossier complet `dir` sous le nom `out` : un renommage, qui
/// remplace au plus un dossier vide.
fn publish_dir(dir: &Path, out: &Path) -> Result<(), BackupError> {
    match std::fs::rename(dir, out) {
        Ok(()) => sync_dir(out),
        Err(e) => {
            // Un dossier ou un fichier apparu entre-temps : le refus dit lequel.
            if out.symlink_metadata().is_ok() {
                check_out_dir(out)?;
            }
            Err(storage(e))
        }
    }
}

/// Doit-on écrire ce champ entre guillemets ?
fn needs_quotes(s: &str) -> bool {
    s.bytes().any(|b| matches!(b, b',' | b'"' | b'\n' | b'\r'))
}

fn push_field(line: &mut String, s: &str) {
    if needs_quotes(s) {
        line.push('"');
        for c in s.chars() {
            if c == '"' {
                line.push('"');
            }
            line.push(c);
        }
        line.push('"');
    } else {
        line.push_str(s);
    }
}

/// Écrit une table ; rend son nombre de lignes.
fn write_table(
    txn: &ReadTransaction,
    schema: &Schema,
    t: &TableDef,
    enums: &[Vec<String>],
    path: &Path,
    done: &mut Exported,
) -> Result<u64, BackupError> {
    let cols: Vec<usize> = (0..t.cols.len()).filter(|c| t.cols[*c].ty != ColType::File).collect();
    let mut files: Vec<u64> = vec![0; t.cols.len()];
    let file = crate::backup::create_private(path)?;
    let mut w = std::io::BufWriter::with_capacity(1 << 20, file);
    let mut line = String::new();
    for (i, &c) in cols.iter().enumerate() {
        if i > 0 {
            line.push(',');
        }
        line.push_str(&t.cols[c].name);
    }
    line.push('\n');
    w.write_all(line.as_bytes())?;
    let table = txn.open_table(TableDefinition::<Bytes, Bytes>::new(&schema.trees[t.tree]))?;
    let mut count = 0u64;
    let mut text = String::new();
    for item in table.iter()? {
        let (k, v) = item?;
        let (key, row) = (k.value(), v.value());
        let id = <[u8; 8]>::try_from(key).map(u64::from_be_bytes).ok();
        let Some(id) = id.filter(|_| t.layout.is_well_formed(row)) else {
            return Err(BackupError::new(
                "export_unreadable",
                format!(
                    "a row of `{}` is not one that lingot writes; nothing was written",
                    t.name
                ),
                "check the data file with `lingot backup` then `lingot verify-backup`, or restore a backup",
            ));
        };
        line.clear();
        for (i, &c) in cols.iter().enumerate() {
            if i > 0 {
                line.push(',');
            }
            let ty = t.cols[c].ty;
            if matches!(ty, ColType::Text | ColType::Json) {
                match t.layout.text(row, c) {
                    // Le texte vide s'écrit `""` : un champ vide est `null`.
                    Some("") => line.push_str("\"\""),
                    Some(s) => push_field(&mut line, s),
                    None => {}
                }
                continue;
            }
            let v = t.layout.get(row, id, c);
            if v.is_null() {
                continue;
            }
            if let (Value::Enum(r), ColType::Enum(e)) = (&v, ty)
                && enums.get(e as usize).is_none_or(|vs| usize::from(*r) >= vs.len())
            {
                return Err(BackupError::new(
                    "export_unreadable",
                    format!(
                        "row {id} of `{}` holds a value outside the enumeration of `{}`; nothing was written",
                        t.name, t.cols[c].name
                    ),
                    "check the data file with `lingot backup` then `lingot verify-backup`, or restore a backup",
                ));
            }
            text.clear();
            write_text(&v, ty, enums, &mut text);
            push_field(&mut line, &text);
        }
        for &c in t.layout.file_cols() {
            if !t.layout.is_null(row, c) {
                files[c] += 1;
            }
        }
        line.push('\n');
        w.write_all(line.as_bytes())?;
        count += 1;
    }
    let file = w.into_inner().map_err(|e| storage(e.error()))?;
    file.sync_all()?;
    for &c in t.layout.file_cols() {
        done.files_left.push((t.name.clone(), t.cols[c].name.clone(), files[c]));
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_are_quoted_only_when_the_csv_reader_needs_it() {
        let mut l = String::new();
        push_field(&mut l, "plain text");
        l.push('|');
        push_field(&mut l, "a,b");
        l.push('|');
        push_field(&mut l, "say \"hi\"\r\nbye");
        assert_eq!(l, "plain text|\"a,b\"|\"say \"\"hi\"\"\r\nbye\"");
    }

    #[test]
    fn the_output_folder_must_be_new_or_empty() {
        let d = std::env::temp_dir().join(format!("lingot-export-unit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(check_out_dir(&d.join("new")).is_ok());
        std::fs::create_dir(d.join("empty")).unwrap();
        assert!(check_out_dir(&d.join("empty")).is_ok());
        std::fs::create_dir(d.join("full")).unwrap();
        std::fs::write(d.join("full/x"), "x").unwrap();
        assert_eq!(
            check_out_dir(&d.join("full")).unwrap_err().code,
            "export_folder_not_empty"
        );
        std::fs::write(d.join("file"), "x").unwrap();
        assert_eq!(check_out_dir(&d.join("file")).unwrap_err().code, "export_not_a_folder");
        assert_eq!(
            check_out_dir(&d.join("missing/out")).unwrap_err().code,
            "export_folder_missing"
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}

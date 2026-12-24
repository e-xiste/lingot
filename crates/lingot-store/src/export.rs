//! Export des données : le contenu d'une base, écrit dans le format que lit
//! `lingot import` (un fichier `<table>.csv` par table), plus un manifeste
//! (`lingot-export.csv`) qui donne, par table, le nombre de lignes et le
//! prochain identifiant. Le manifeste fait lire le dossier à l'import de
//! façon exacte : un champ vide est `null` (aucun défaut appliqué), `""` est
//! le texte vide, et les compteurs d'identifiants sont rétablis.
//!
//! Ce qui n'est jamais exporté : les arbres système (hachages des mots de
//! passe, sessions, jetons, clé du serveur, journal, travaux en attente).
//! Les fichiers téléversés sont écrits sous `files/<référence>/<nom>`, et la
//! colonne `file` du CSV porte ce chemin, que `lingot import` relit (module
//! `filedir`) ; le manifeste compte les fichiers (`lingot-files`).
//!
//! L'export lit un seul instantané (une transaction de lecture de redb) :
//! toutes les tables sont celles d'un même instant. Il s'écrit dans un
//! dossier temporaire neuf (`0700`), fichiers en `0600` synchronisés, puis
//! le dossier est renommé sous le nom demandé : jamais de dossier partiel.

use crate::backup::{BackupError, IN_USE, Summary, hold, storage, summarize, sync_dir};
use crate::filedir::{FALLBACK_NAME, FILES_DIR, MANIFEST_FILES, export_segment};
use crate::format::DATA_FORMAT;
use crate::objects::ObjectStore;
use crate::rows::{FILE_COUNTER, counter_key, id_key};
use crate::schema::{SYS_TREES, Schema, TREE_FILE_REFS, TREE_FILES, TREE_META, TableDef, history_base};
use crate::value::{ColType, Value, write_text};
use redb::{ReadTransaction, ReadableTable, TableDefinition};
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
    /// Fichiers téléversés écrits sous `files/`.
    pub files: u64,
    /// Parmi eux, ceux dont le nom d'origine ne pouvait pas être un nom de
    /// fichier, écrits sous le nom `file`.
    pub renamed: u64,
    /// Ceux dont le nom dépassait 255 octets, écrits raccourcis, extension
    /// gardée (issue #11).
    pub shortened: u64,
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
/// sauvegarde à chaud. Les fichiers se lisent dans le magasin local, à côté
/// de `data`.
pub fn export_closed(data: &Path, schema: &Schema, out: &Path) -> Result<Exported, BackupError> {
    export_closed_with(data, schema, &crate::objects::LocalObjects::beside(data), out)
}

/// `export_closed`, les fichiers lus dans le magasin `objects`.
pub fn export_closed_with(
    data: &Path,
    schema: &Schema,
    objects: &dyn ObjectStore,
    out: &Path,
) -> Result<Exported, BackupError> {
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
        export_snapshot(&txn, schema, objects, out)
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
        // Le dossier temporaire que `staging_beside` a créé, et lui seul
        // (`.<nom>.export-<pid>-<n>`) : jamais `.` ni le dossier demandé.
        if let Some(dir) = self.0.take() {
            let _ = std::fs::remove_dir_all(&dir);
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
pub fn export_snapshot(
    txn: &ReadTransaction,
    schema: &Schema,
    objects: &dyn ObjectStore,
    out: &Path,
) -> Result<Exported, BackupError> {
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
        let rows = write_table(txn, schema, objects, t, &enums, &dir, &mut done)?;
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
    // Les fichiers, quand une table peut en porter : leur nombre et la
    // prochaine référence, que l'import reprend.
    if schema.tables.iter().any(exports_files) {
        let next = match meta.get(FILE_COUNTER)? {
            Some(v) => <[u8; 8]>::try_from(v.value()).map_or(1, u64::from_le_bytes),
            None => 1,
        };
        m.push_str(&format!("{MANIFEST_FILES},{},{next}\n", done.files));
    }
    if done.files > 0 {
        std::fs::File::open(dir.join(FILES_DIR))?.sync_all()?;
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

/// Une table dont les colonnes `file` sont exportées : toutes, sauf un
/// historique, qui ne garde que le nom, la taille et le type d'un fichier.
fn exports_files(t: &TableDef) -> bool {
    history_base(&t.name).is_none() && t.cols.iter().any(|c| c.ty == ColType::File)
}

/// Crée un dossier en `0700`.
fn private_dir(path: &Path) -> Result<(), BackupError> {
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    match b.create(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(storage(e)),
    }
}

/// Écrit le contenu d'un fichier sous `files/<référence>/<nom>` ; rend le
/// chemin relatif que porte le CSV.
fn write_file(
    dir: &Path,
    blob: u64,
    name: &str,
    content: Content<'_>,
    done: &mut Exported,
) -> Result<String, BackupError> {
    let short;
    let seg = match export_segment(name) {
        Some(s) => s,
        None => match crate::filedir::shortened_segment(name) {
            Some(s) => {
                done.shortened += 1;
                short = s;
                short.as_str()
            }
            None => {
                done.renamed += 1;
                FALLBACK_NAME
            }
        },
    };
    let files = dir.join(FILES_DIR);
    if done.files == 0 {
        private_dir(&files)?;
    }
    let holder = files.join(blob.to_string());
    private_dir(&holder)?;
    let mut f = crate::backup::create_private(&holder.join(seg))?;
    match content {
        Content::Bytes(b) => f.write_all(b)?,
        // Copié en flux depuis le magasin, empreinte vérifiée : un objet
        // abîmé arrête l'export.
        Content::Object(objects, r) => {
            // Rapport n° 60, m11 : un objet que le magasin n'a pas est
            // nommé, avec sa référence, comme le fait `lingot backup`.
            let mut src = objects.read(&r.sha, 0, r.size).map_err(|e| {
                BackupError::new(
                    "export_unreadable",
                    format!(
                        "object {} (file reference {blob}, `{name}`) cannot be read from the object store ({}): {e}",
                        crate::objects::hex(&r.sha),
                        objects.describe()
                    ),
                    "run `lingot storage <app> verify` to find the row; `lingot restore <app> <backup>` puts the object back, or delete the row, then export again; nothing usable was exported",
                )
            })?;
            let mut h = crate::objects::Hasher::new();
            let mut buf = vec![0u8; 1 << 16];
            let mut n_total = 0u64;
            loop {
                let n = src.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
                f.write_all(&buf[..n])?;
                n_total += n as u64;
            }
            if n_total != r.size || h.finish() != r.sha {
                return Err(BackupError::new(
                    "export_unreadable",
                    format!(
                        "object {} does not match its SHA-256 fingerprint; nothing was written",
                        crate::objects::hex(&r.sha)
                    ),
                    "the object store is damaged: restore it from a backup",
                ));
            }
        }
    }
    f.sync_all()?;
    drop(f);
    std::fs::File::open(&holder)?.sync_all()?;
    done.files += 1;
    Ok(format!("{FILES_DIR}/{blob}/{seg}"))
}

/// Contenu d'un fichier exporté : encore dans la base, ou dans le magasin.
enum Content<'a> {
    Bytes(&'a [u8]),
    Object(&'a dyn ObjectStore, crate::objects::FileRef),
}

/// Écrit une table ; rend son nombre de lignes.
fn write_table(
    txn: &ReadTransaction,
    schema: &Schema,
    objects: &dyn ObjectStore,
    t: &TableDef,
    enums: &[Vec<String>],
    dir: &Path,
    done: &mut Exported,
) -> Result<u64, BackupError> {
    let with_files = exports_files(t);
    let cols: Vec<usize> = (0..t.cols.len())
        .filter(|c| with_files || t.cols[*c].ty != ColType::File)
        .collect();
    // L'arbre des fichiers naît avec le premier fichier rangé.
    let blobs = match txn.open_table(TableDefinition::<Bytes, Bytes>::new(SYS_TREES[TREE_FILES])) {
        Ok(b) => Some(b),
        Err(redb::TableError::TableDoesNotExist(_)) => None,
        Err(e) => return Err(e.into()),
    };
    let refs = match txn.open_table(TableDefinition::<Bytes, Bytes>::new(SYS_TREES[TREE_FILE_REFS])) {
        Ok(b) => Some(b),
        Err(redb::TableError::TableDoesNotExist(_)) => None,
        Err(e) => return Err(e.into()),
    };
    let file = crate::backup::create_private(&dir.join(format!("{}.csv", t.name)))?;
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
            if let Value::File(f) = &v {
                let key = id_key(f.blob);
                let in_store = match &refs {
                    Some(r) => r
                        .get(key.as_slice())?
                        .and_then(|v| crate::objects::FileRef::decode(v.value())),
                    None => None,
                };
                if let Some(r) = in_store {
                    let rel = write_file(dir, f.blob, &f.name, Content::Object(objects, r), done)?;
                    push_field(&mut line, &rel);
                    continue;
                }
                let found = match &blobs {
                    Some(b) => b.get(key.as_slice())?,
                    None => None,
                };
                let Some(content) = found else {
                    return Err(BackupError::new(
                        "export_unreadable",
                        format!(
                            "row {id} of `{}` names a file whose content is missing from the data file; nothing was written",
                            t.name
                        ),
                        "check the data file with `lingot backup` then `lingot verify-backup`, or restore a backup",
                    ));
                };
                let rel = write_file(dir, f.blob, &f.name, Content::Bytes(content.value()), done)?;
                push_field(&mut line, &rel);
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
        line.push('\n');
        w.write_all(line.as_bytes())?;
        count += 1;
    }
    let file = w.into_inner().map_err(|e| storage(e.error()))?;
    file.sync_all()?;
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

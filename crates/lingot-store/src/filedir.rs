//! Fichiers téléversés dans un dossier d'import ou d'export : la colonne
//! `file` d'un CSV donne un chemin relatif au dossier, sous `files/`.
//!
//! L'import lit ce chemin sans jamais en sortir : segments sans `.` ni `..`,
//! sans `\`, jamais absolu, chaque segment ouvert sans suivre de lien
//! symbolique, contenu lu sans dépasser `[uploads] max_file_bytes`. Le type
//! est reconnu au contenu et le nom d'origine est le dernier segment,
//! nettoyé comme à l'envoi.
//!
//! L'export écrit `files/<référence>/<nom d'origine>` : la référence rend le
//! chemin unique et se reprend à l'import d'un export (même `ETag`).

use crate::value::{FileKind, clean_file_name};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Dossier des fichiers, dans un dossier importé ou exporté.
pub const FILES_DIR: &str = "files";

/// Ligne du manifeste d'un export qui compte les fichiers : nombre de
/// fichiers, prochaine référence. Porte un `-` : ce n'est jamais une table.
pub const MANIFEST_FILES: &str = "lingot-files";

/// Nom écrit à la place d'un nom d'origine qui ne peut pas être un nom de
/// fichier (vide, `.`, `..`, plus de 255 octets).
pub const FALLBACK_NAME: &str = "file";

/// Un refus : son code (`import_file_*`), ce qui ne va pas, la correction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFault {
    pub code: &'static str,
    pub why: String,
    pub fix: String,
}

fn fault(code: &'static str, why: impl Into<String>, fix: impl Into<String>) -> FileFault {
    FileFault {
        code,
        why: why.into(),
        fix: fix.into(),
    }
}

/// Un fichier lu : son contenu, copié en flux dans un fichier d'attente du
/// magasin d'objets (jamais en mémoire), son nom d'origine, son type, et la
/// référence que donne le chemin d'un export (`files/<référence>/<nom>`).
#[derive(Debug)]
pub struct Loaded {
    pub spooled: crate::objects::Spooled,
    pub name: String,
    pub kind: FileKind,
    pub reference: Option<u64>,
}

/// Les segments d'un chemin de fichier, contrôlés sans toucher au disque.
/// `exact` : la forme d'un export, `files/<référence>/<nom>`.
pub fn segments(rel: &str, exact: bool) -> Result<(Vec<&str>, Option<u64>), FileFault> {
    let fix = "write a path relative to the imported folder, under `files/`, like `files/avatars/a.png`";
    if rel.starts_with('/') || rel.contains('\\') || rel.contains('\0') {
        return Err(fault(
            "import_file_path",
            "a file path is relative to the imported folder: no leading `/`, no `\\`",
            fix,
        ));
    }
    let segs: Vec<&str> = rel.split('/').collect();
    if segs[0] != FILES_DIR || segs.len() < 2 {
        return Err(fault(
            "import_file_path",
            "a file path starts with `files/` and names a file in that folder",
            fix,
        ));
    }
    if segs.iter().any(|s| s.is_empty() || *s == "." || *s == "..") {
        return Err(fault(
            "import_file_path",
            "a file path has no empty, `.` or `..` segment",
            fix,
        ));
    }
    if !exact {
        return Ok((segs, None));
    }
    let reference = match segs.as_slice() {
        [_, r, _] if !r.starts_with('0') && r.bytes().all(|b| b.is_ascii_digit()) => {
            // `u64::MAX` n'a pas de suivante : le compteur déborderait
            // (rapport n° 38).
            r.parse::<u64>().ok().filter(|r| *r < u64::MAX)
        }
        _ => None,
    };
    match reference {
        Some(r) => Ok((segs, Some(r))),
        None => Err(fault(
            "import_file_path",
            "an export names each file `files/<reference>/<name>`, the reference a number from 1",
            "import the export as `lingot export` wrote it, or remove `lingot-export.csv` to import the folder as plain CSV files",
        )),
    }
}

/// Lit le fichier `rel` du dossier `dir` : chaque segment sans suivre de
/// lien symbolique, un dossier puis un fichier ordinaire ; de 1 à `max`
/// octets, copiés dans un fichier d'attente de `spool`.
pub fn load(dir: &Path, rel: &str, exact: bool, max: usize, spool: &Path) -> Result<Loaded, FileFault> {
    let (segs, reference) = segments(rel, exact)?;
    let mut path = PathBuf::from(dir);
    let last = segs.len() - 1;
    let mut meta = None;
    for (i, seg) in segs.iter().enumerate() {
        path.push(seg);
        let m = match path.symlink_metadata() {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(fault(
                    "import_file_missing",
                    format!("there is no `{}` in the imported folder", segs[..=i].join("/")),
                    "check the path, relative to the imported folder, and that the file is under `files/`",
                ));
            }
            Err(e) => {
                return Err(fault(
                    "import_file_missing",
                    e.to_string(),
                    "check the file and its rights",
                ));
            }
        };
        let fine = if i == last {
            m.file_type().is_file()
        } else {
            m.file_type().is_dir()
        };
        if m.file_type().is_symlink() || !fine {
            let what = if m.file_type().is_symlink() {
                "is a symbolic link: an import never follows a link, even into the folder"
            } else if i == last {
                "is not a regular file"
            } else {
                "is not a folder"
            };
            return Err(fault(
                "import_file_link",
                format!("`{}` {what}", segs[..=i].join("/")),
                "copy the file itself under `files/`",
            ));
        }
        meta = Some(m);
    }
    let meta = meta.ok_or_else(|| fault("import_file_path", "empty path", "write a path under `files/`"))?;
    let too_large = |n: u64| {
        fault(
            "import_file_too_large",
            format!("{n} bytes, more than `[uploads] max_file_bytes` ({max})"),
            "make the file smaller, or raise `[uploads] max_file_bytes` in lingot.toml (4 GiB at most)",
        )
    };
    if meta.len() > max as u64 {
        return Err(too_large(meta.len()));
    }
    let file = std::fs::File::open(&path)
        .map_err(|e| fault("import_file_missing", e.to_string(), "check the file and its rights"))?;
    // Le fichier ouvert est celui qui a été contrôlé, pas un lien posé entre-temps.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let opened = file
            .metadata()
            .map_err(|e| fault("import_file_missing", e.to_string(), "check the file and its rights"))?;
        if opened.dev() != meta.dev() || opened.ino() != meta.ino() {
            return Err(fault(
                "import_file_link",
                format!("`{rel}` changed while it was read"),
                "import a folder that nothing else writes",
            ));
        }
    }
    let store_fault = |e: std::io::Error| {
        fault(
            "import_file_store",
            format!("cannot copy the file into the object store: {e}"),
            "check that the folder of the data file is writable and that the disk is not full",
        )
    };
    let mut out = crate::objects::Spool::create(spool, max as u64).map_err(store_fault)?;
    let mut src = file.take(max as u64 + 1);
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = src
            .read(&mut buf)
            .map_err(|e| fault("import_file_missing", e.to_string(), "check the file and its rights"))?;
        if n == 0 {
            break;
        }
        out.write(&buf[..n]).map_err(store_fault)?;
    }
    if out.over() {
        return Err(too_large(out.size()));
    }
    if out.size() == 0 {
        return Err(fault(
            "import_file_empty",
            "the file is empty",
            "an uploaded file has at least one byte: leave the field empty for `null`",
        ));
    }
    let spooled = out.finish().map_err(store_fault)?;
    Ok(Loaded {
        kind: spooled.kind,
        name: clean_file_name(segs[last]),
        spooled,
        reference,
    })
}

/// Le segment qu'un export écrit pour un nom d'origine : le nom lui-même
/// s'il peut être un nom de fichier, sinon `FALLBACK_NAME` (`None` dit que
/// le nom change).
pub fn export_segment(name: &str) -> Option<&str> {
    let plain =
        !name.is_empty() && name != "." && name != ".." && name.len() <= 255 && !name.contains(['/', '\\', '\0']);
    plain.then_some(name)
}

/// Un nom trop long pour un disque (plus de 255 octets), sinon valable :
/// raccourci à 255 octets, extension gardée quand elle est courte (issue #11).
pub fn shortened_segment(name: &str) -> Option<String> {
    if name.len() <= 255 || name.contains(['/', '\\', '\0']) {
        return None;
    }
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e)
        .filter(|e| !e.is_empty() && e.len() <= 16);
    let room = 255 - ext.map_or(0, |e| e.len() + 1);
    let mut out = String::new();
    for ch in name.chars() {
        if out.len() + ch.len_utf8() > room {
            break;
        }
        out.push(ch);
    }
    if let Some(e) = ext {
        out.push('.');
        out.push_str(e);
    }
    (export_segment(&out) == Some(out.as_str())).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_paths_are_refused_before_touching_the_disk() {
        for bad in [
            "/etc/passwd",
            "files/../lingot.toml",
            "files/./a.png",
            "files//a.png",
            "files/a/",
            "files",
            "files/",
            "avatars/a.png",
            "./files/a.png",
            "files\\a.png",
            "files/a\0.png",
            "",
            "..",
            "files/..",
            "Files/a.png",
        ] {
            let e = segments(bad, false).unwrap_err();
            assert_eq!(e.code, "import_file_path", "{bad}");
            assert!(!e.fix.is_empty());
        }
        assert_eq!(segments("files/a.png", false).unwrap().0, ["files", "a.png"]);
        assert_eq!(
            segments("files/avatars/star one.png", false).unwrap().0,
            ["files", "avatars", "star one.png"]
        );
        // Un export : `files/<référence>/<nom>`, référence sans zéro en tête.
        assert_eq!(segments("files/12/a.png", true).unwrap().1, Some(12));
        for bad in [
            "files/a.png",
            "files/0/a.png",
            "files/012/a.png",
            "files/x/a.png",
            "files/1/2/a.png",
            "files/-1/a.png",
            "files/99999999999999999999/a.png",
        ] {
            assert_eq!(segments(bad, true).unwrap_err().code, "import_file_path", "{bad}");
        }
    }

    #[test]
    fn names_that_cannot_be_file_names_are_replaced() {
        assert_eq!(export_segment("photo.png"), Some("photo.png"));
        assert_eq!(export_segment("été 2026.jpg"), Some("été 2026.jpg"));
        assert_eq!(export_segment(".htaccess"), Some(".htaccess"));
        for bad in ["", ".", ".."] {
            assert_eq!(export_segment(bad), None, "{bad:?}");
        }
        assert_eq!(export_segment(&"é".repeat(128)), None);
        assert!(export_segment(&"e".repeat(255)).is_some());
        let long = format!("{}.pdf", "é".repeat(300));
        let short = shortened_segment(&long).unwrap();
        assert!(short.len() <= 255 && short.ends_with("é.pdf"), "{short}");
        assert_eq!(shortened_segment("a.pdf"), None);
    }
}

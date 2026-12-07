//! `lingot backup`, `lingot restore`, `lingot verify-backup`.
//!
//! redb n'admet qu'un processus par fichier. Serveur arrêté, `lingot backup`
//! copie la base lui-même. Serveur en marche, il ne peut pas l'ouvrir : il
//! demande la sauvegarde au serveur sur sa socket Unix, à côté de la base
//! (`<dossier>/.<fichier>.sock`, `0600` : les droits du système de fichiers
//! authentifient, aucun secret ne circule). Le serveur l'écrit dans
//! `[data] backup_dir` et en rend le nom ; la commande vérifie que ce nom
//! est bien celui d'une sauvegarde, dans ce dossier, avant de la déplacer
//! sous le nom demandé.

use lingot_store::backup::{self, BackupError, Summary};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

fn fail(e: &BackupError) -> ExitCode {
    eprintln!("lingot: {e}");
    ExitCode::from(1)
}

fn print_tables(s: &Summary) {
    for (table, rows) in s.table_rows() {
        println!("  {table}: {rows} rows");
    }
}

fn load(app: &str) -> Result<lingot_check::ir::Program, ExitCode> {
    lingot_web::load_program(Path::new(app)).map_err(|e| {
        eprintln!("{e}");
        ExitCode::from(1)
    })
}

/// `dest` peut-il recevoir une sauvegarde : il n'existe pas, et son dossier
/// existe. Contrôlé avant toute copie : un refus ne laisse aucun fichier.
fn check_dest(dest: &Path) -> Result<(), BackupError> {
    if dest.symlink_metadata().is_ok() {
        return Err(BackupError::new(
            "backup_exists",
            format!("`{}` already exists; a backup never replaces a file", dest.display()),
            "give the name of a file that does not exist yet, or move the old one away first",
        ));
    }
    let dir = match dest.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    if !dir.is_dir() {
        return Err(BackupError::new(
            "backup_folder_missing",
            format!("the folder `{}` does not exist; nothing was written", dir.display()),
            format!(
                "create it (`mkdir -p {}`), or give a file in an existing folder",
                dir.display()
            ),
        ));
    }
    Ok(())
}

pub fn backup(app: &str, file: &str) -> ExitCode {
    let program = match load(app) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let started = Instant::now();
    let data = Path::new(&program.config.data_path);
    let dest = Path::new(file);
    if let Err(e) = check_dest(dest) {
        return fail(&e);
    }
    let backup_dir = &program.config.backup_dir;
    for name in backup::sweep_orphans(Path::new(backup_dir)) {
        eprintln!("lingot: removed `{name}` from `{backup_dir}`, left by an interrupted backup");
    }
    let (s, how) = match backup::backup_closed(data, dest) {
        Ok(s) => (s, "server stopped".to_string()),
        Err(e) if e.code == backup::IN_USE => match through_server(&program, dest) {
            Ok(s) => (
                s,
                format!(
                    "hot, through the server's socket `{}`",
                    lingot_web::backup_socket_path(&program.config.data_path).display()
                ),
            ),
            Err(e) => return fail(&e),
        },
        Err(e) => return fail(&e),
    };
    println!(
        "backup of `{}` written to `{}` ({how}): {} bytes, data format {}, in {:.2} s",
        data.display(),
        dest.display(),
        s.bytes,
        s.format,
        started.elapsed().as_secs_f64()
    );
    print_tables(&s);
    ExitCode::SUCCESS
}

/// Code des réponses que la commande ne comprend pas, ou qu'elle refuse.
const FAILED: &str = "backup_failed";

/// Demande la sauvegarde au serveur en marche par sa socket, contrôle le
/// nom rendu, puis déplace le fichier sous `dest`.
#[cfg(unix)]
fn through_server(program: &lingot_check::ir::Program, dest: &Path) -> Result<Summary, BackupError> {
    use std::io::{Read, Write};
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let config = &program.config;
    let socket = lingot_web::backup_socket_path(&config.data_path);
    let unreachable = |why: &dyn std::fmt::Display| {
        BackupError::new(
            "server_unreachable",
            format!(
                "the data file is held by another process, and no lingot server answers on its backup socket `{}`: {why}",
                socket.display()
            ),
            "if `lingot serve` is starting (it checks a data file that was not closed cleanly), wait until it prints `serving`; if `lingot migrate`, `import` or `restore` holds the file, wait for it to finish; then retry",
        )
    };
    // Une socket, du compte qui possède la base : jamais un lien, jamais
    // un fichier d'un autre compte.
    let meta = socket.symlink_metadata().map_err(|e| unreachable(&e))?;
    let owner = std::fs::metadata(&config.data_path).map(|m| m.uid()).ok();
    if !meta.file_type().is_socket() || Some(meta.uid()) != owner {
        return Err(unreachable(
            &"it is not a socket of the account that owns the data file",
        ));
    }
    let mut conn = std::os::unix::net::UnixStream::connect(&socket).map_err(|e| unreachable(&e))?;
    conn.set_write_timeout(Some(std::time::Duration::from_secs(5)))
        .map_err(|e| unreachable(&e))?;
    conn.write_all(format!("{}\n", lingot_web::BACKUP_REQUEST).as_bytes())
        .map_err(|e| unreachable(&e))?;
    let mut raw = Vec::new();
    conn.take(512).read_to_end(&mut raw).map_err(|e| unreachable(&e))?;
    let text = String::from_utf8_lossy(&raw);
    let line = text.strip_suffix('\n').unwrap_or(&text);
    let file = match line.split_once(' ') {
        Some(("ok", file)) => file,
        Some(("err", "backup_in_progress")) => {
            return Err(BackupError::new(
                "backup_in_progress",
                "the server is already writing a backup",
                "wait for it to finish, then retry",
            ));
        }
        _ => {
            return Err(BackupError::new(
                FAILED,
                format!("the server answered `{}`", line.escape_debug()),
                "read the error output of the server, fix the cause (disk full, rights on `[data] backup_dir`), then retry",
            ));
        }
    };
    let written = served_file(&config.name, &config.backup_dir, file)?;
    backup::move_into(&written, dest).map_err(|e| BackupError {
        message: format!("{}; the backup stays at `{}`", e.message, written.display()),
        ..e
    })?;
    // Le fichier a été contrôlé à l'écriture ; on le relit pour le résumé.
    backup::inspect(dest)
}

/// Le fichier que le serveur dit avoir écrit : un nom de sauvegarde de
/// cette application, fichier ordinaire (pas un lien) dont le dossier
/// canonique est `[data] backup_dir` canonique. Sinon, refus : rien n'est
/// déplacé.
#[cfg(unix)]
fn served_file(app: &str, backup_dir: &str, file: &str) -> Result<PathBuf, BackupError> {
    let refused = |why: &str| {
        BackupError::new(
            FAILED,
            format!("the server named `{}`, {why}; nothing was moved", file.escape_debug()),
            "check which process listens on the backup socket next to the data file, then retry",
        )
    };
    if !backup::is_backup_name(app, file) {
        return Err(refused("which is not the name of a backup of this application"));
    }
    let dir =
        std::fs::canonicalize(backup_dir).map_err(|e| refused(&format!("but `{backup_dir}` cannot be read: {e}")))?;
    let path = dir.join(file);
    let meta = path
        .symlink_metadata()
        .map_err(|e| refused(&format!("but `{}` cannot be read: {e}", path.display())))?;
    if !meta.file_type().is_file() {
        return Err(refused("which is not a regular file"));
    }
    match std::fs::canonicalize(&path) {
        Ok(real) if real.parent() == Some(dir.as_path()) => Ok(real),
        _ => Err(refused(&format!("which is not in `{}`", dir.display()))),
    }
}

/// Hors Unix : pas de socket, pas de sauvegarde à chaud.
#[cfg(not(unix))]
fn through_server(_program: &lingot_check::ir::Program, _dest: &Path) -> Result<Summary, BackupError> {
    Err(BackupError::new(
        "backup_unsupported",
        "the data file is held by a running server, and a hot backup needs a Unix socket, which this system does not have",
        "stop the server (SIGTERM), run `lingot backup` again, then restart it",
    ))
}

pub fn restore(app: &str, file: &str) -> ExitCode {
    let program = match load(app) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let data = Path::new(&program.config.data_path);
    match backup::restore(Path::new(file), data, &program.schema) {
        Ok(done) => {
            println!(
                "restored `{file}` into `{}`: data format {}, {} bytes",
                data.display(),
                done.summary.format,
                done.summary.bytes
            );
            print_tables(&done.summary);
            if let Some(real) = &done.target {
                println!(
                    "`{}` is a symbolic link: the file it points to, `{}`, was replaced",
                    data.display(),
                    real.display()
                );
            }
            match &done.kept {
                Some(old) => println!("the previous data file is kept as `{}`", old.display()),
                None => println!("there was no previous data file"),
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

pub fn verify(file: &str) -> ExitCode {
    let s = match backup::inspect(Path::new(file)) {
        Ok(s) => s,
        Err(e) => return fail(&e),
    };
    let tables = s.table_rows().count();
    let indexes = s.indexes_fp.as_deref().map_or(0, |f| f.lines().count());
    println!(
        "ok: `{file}` is intact: {} bytes, data format {}, {tables} tables, {indexes} indexes, {} trees",
        s.bytes,
        s.format,
        s.trees.len()
    );
    print_tables(&s);
    if s.format > lingot_store::DATA_FORMAT {
        eprintln!(
            "lingot: error[backup_format]: this backup has data format {}, newer than this lingot binary ({})\n  fix: restore it with a lingot binary of data format {} or newer",
            s.format,
            lingot_store::DATA_FORMAT,
            s.format
        );
        return ExitCode::from(1);
    }
    if s.tables_fp.is_none() {
        eprintln!(
            "lingot: error[backup_schema]: this backup records no schema; `lingot restore` will refuse it\n  fix: back up a data file that a lingot server has opened"
        );
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

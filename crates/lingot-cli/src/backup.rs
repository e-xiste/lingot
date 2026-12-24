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
//!
//! Rapport n° 55, G1 : la commande prend d'abord le verrou de service de la
//! base (`lingot_store::lock`). Tenu, un serveur sert la base, ou la passe à
//! un nouveau processus : la sauvegarde passe par sa socket, sans jamais
//! ouvrir le fichier, et attend la fin d'une passation (`HANDOVER_WAIT`).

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

/// Temps laissé à un serveur qui démarre ou passe la main (mise à jour sans
/// coupure) pour rouvrir sa socket : la passation attend les téléversements
/// et les requêtes en cours (`LINGOT_STOP_SECONDS`, 10 s chacun par défaut).
const HANDOVER_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// La base lue seule (`closed`) si aucun serveur ne la tient, sinon par la
/// socket du serveur (`hot`). Le verrou de service est pris d'abord, et
/// gardé pendant `closed` : aucun serveur ne démarre entre-temps. Tenu, et la
/// socket muette (une passation en cours), la commande réessaie
/// `HANDOVER_WAIT` au plus. `in_use` : l'erreur de `closed` qui dit que redb
/// est tenu sans verrou (un binaire plus ancien) ; on passe alors par la
/// socket. Rend aussi vrai si la socket a servi.
fn closed_or_hot<T>(
    program: &lingot_check::ir::Program,
    closed: impl Fn() -> Result<T, BackupError>,
    in_use: impl Fn(&BackupError) -> bool,
    hot: impl Fn() -> Result<T, BackupError>,
) -> Result<(T, bool), BackupError> {
    let data = Path::new(&program.config.data_path);
    let until = Instant::now() + HANDOVER_WAIT;
    let (mut said, mut waited_backup) = (false, false);
    loop {
        let lock = lingot_store::lock::take(data, false)?;
        let Some(lock) = lock else {
            match hot() {
                // Rapport n° 56, m8 : une autre sauvegarde à chaud est en
                // cours ; on attend sa fin au lieu d'abandonner.
                Err(e) if e.code == "backup_in_progress" && Instant::now() < until => {
                    if !waited_backup {
                        eprintln!(
                            "lingot: the server is already writing a backup; waiting up to {} s for it to finish",
                            HANDOVER_WAIT.as_secs()
                        );
                        waited_backup = true;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    continue;
                }
                Err(e) if e.code == "server_unreachable" => {
                    if Instant::now() >= until {
                        let busy = lingot_store::lock::busy(data, false);
                        return Err(BackupError::new(
                            "server_unreachable",
                            format!(
                                "{}, and its socket did not answer for {} s",
                                busy.message,
                                HANDOVER_WAIT.as_secs()
                            ),
                            busy.fix,
                        ));
                    }
                    if !said {
                        eprintln!(
                            "lingot: the server is starting or handing over to a new process (upgrade in progress); waiting up to {} s for its socket",
                            HANDOVER_WAIT.as_secs()
                        );
                        said = true;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    continue;
                }
                other => return other.map(|v| (v, true)),
            }
        };
        let done = match closed() {
            Err(e) if in_use(&e) => hot().map(|v| (v, true)),
            other => other.map(|v| (v, false)),
        };
        drop(lock);
        return done;
    }
}

fn hot_how(program: &lingot_check::ir::Program, what: &str) -> String {
    format!(
        "hot, {what} the server's socket `{}`",
        lingot_web::backup_socket_path(&program.config.data_path).display()
    )
}

/// Les lignes qui portent `sha`, pour un message : ` (table `t`, row 3,
/// column `c`, file `n`)`, ou rien.
pub fn held_by(list: &[lingot_store::objects::Holder]) -> String {
    if list.is_empty() {
        return " (no row holds it)".to_string();
    }
    let mut out = String::new();
    for (i, h) in list.iter().enumerate() {
        // Un nom de fichier vient d'un visiteur : échappé, et borné.
        if i == 8 {
            out.push_str(&format!("; and {} more row(s)", list.len() - 8));
            break;
        }
        out.push_str(if i == 0 { " (" } else { "; " });
        out.push_str(&format!(
            "table `{}`, row {}, column `{}`, file \"{}\"",
            h.table,
            h.id,
            h.column,
            h.name.escape_debug()
        ));
    }
    out.push(')');
    out
}

/// `lingot backup <app> <file> [--skip-damaged]`. Avec `--skip-damaged`
/// (rapport n° 59, M2), un objet manquant ou altéré n'arrête plus la
/// sauvegarde : il en est laissé hors, nommé avec sa ligne, et la commande
/// sort avec le code 2.
pub fn backup(app: &str, file: &str, skip_damaged: bool) -> ExitCode {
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
    let objects = match lingot_web::object_store(&program) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let done = closed_or_hot(
        &program,
        || backup::backup_closed_skipping(data, dest, &*objects, skip_damaged),
        |e| e.code == backup::IN_USE,
        || through_server(&program, dest, skip_damaged),
    );
    let (s, how) = match done {
        Ok((s, false)) => (s, "server stopped".to_string()),
        Ok((s, true)) => (s, hot_how(&program, "through")),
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
    if !skip_damaged || objects.local_root().is_none() {
        return ExitCode::SUCCESS;
    }
    // Ce qui a été laissé hors de la sauvegarde, lu dans la sauvegarde
    // elle-même : la même réponse à chaud et serveur arrêté.
    let left = match backup::left_out(dest, &program.schema) {
        Ok(l) => l,
        Err(e) => return fail(&e),
    };
    if left.is_empty() {
        return ExitCode::SUCCESS;
    }
    for (sha, holders) in &left {
        eprintln!(
            "lingot: object {} is missing or damaged and is NOT in this backup{}",
            lingot_store::objects::hex(sha),
            held_by(holders)
        );
    }
    eprintln!(
        "lingot: error[backup_partial]: the backup was written without {} damaged object(s)\n  fix: `lingot restore {app} <backup>` of an earlier backup puts them back (stop the server first); or delete the rows named above, then back up again",
        left.len()
    );
    ExitCode::from(2)
}

/// Code des réponses que la commande ne comprend pas, ou qu'elle refuse.
const FAILED: &str = "backup_failed";

/// Demande la sauvegarde au serveur en marche par sa socket, contrôle le
/// nom rendu, puis déplace le fichier sous `dest`.
#[cfg(unix)]
fn through_server(
    program: &lingot_check::ir::Program,
    dest: &Path,
    skip_damaged: bool,
) -> Result<Summary, BackupError> {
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
    let conn = std::os::unix::net::UnixStream::connect(&socket).map_err(|e| unreachable(&e))?;
    let request = if skip_damaged {
        lingot_web::BACKUP_REQUEST_SKIP
    } else {
        lingot_web::BACKUP_REQUEST
    };
    let line = exchange(conn, &socket, SILENCE, request)?;
    // Fermée sans un mot : le serveur s'arrête ou passe la main (rapport
    // n° 55) ; la commande réessaie tant que le verrou est tenu.
    if line.is_empty() {
        return Err(unreachable(&"the socket closed without an answer"));
    }
    let line = line.as_str();
    let file = match line.split_once(' ') {
        Some(("ok", file)) => file,
        Some(("err", "backup_in_progress")) => {
            return Err(BackupError::new(
                "backup_in_progress",
                "the server is already writing a backup",
                "wait for it to finish, then retry",
            ));
        }
        Some(("err", "backup_object")) => {
            return Err(BackupError::new(
                "backup_object",
                "an object of the object store is missing or does not match its SHA-256 fingerprint (the error output of the server names it); nothing was written",
                "stop the server and run `lingot storage <app> verify --deep`: it names the row of each damaged object. `lingot restore <app> <backup>` of an earlier backup puts the object back; `lingot backup <app> <file> --skip-damaged` writes a backup without it",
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

/// Silence le plus long admis sur la socket, dans chaque sens (après le
/// rapport n° 35 : une socket muette bloquait la commande sans fin). Le
/// serveur envoie `wait` toutes les dix secondes pendant la copie : une
/// longue sauvegarde n'est jamais prise pour un silence.
#[cfg(unix)]
const SILENCE: std::time::Duration = std::time::Duration::from_secs(30);

/// Longueur maximale d'une ligne de réponse.
#[cfg(unix)]
const LINE_MAX: usize = 512;

/// Envoie la demande et rend la ligne finale de la réponse, sans sa fin de
/// ligne (`ok <fichier>` ou `err <code>`, ou ce qu'une autre socket a dit),
/// après avoir sauté les `wait`. Chaque ligne doit arriver **entière** en
/// `silence` (rapport n° 36, BD : avant, le délai valait par octet, et une
/// socket qui envoyait un octet toutes les 20 s tenait la commande sans
/// fin) ; la demande aussi doit partir en `silence`. Sinon :
/// `server_timeout`.
#[cfg(unix)]
fn exchange(
    mut conn: std::os::unix::net::UnixStream,
    socket: &Path,
    silence: std::time::Duration,
    request: &str,
) -> Result<String, BackupError> {
    use std::io::{Read, Write};
    let timeout = || {
        BackupError::new(
            "server_timeout",
            format!(
                "the backup socket `{}` sent no complete line for {} s; nothing was written",
                socket.display(),
                silence.as_secs_f64()
            ),
            "check that the lingot server is running and answering (its error output, an HTTP request), restart it if it is stuck, then retry",
        )
    };
    let io = |e: std::io::Error| {
        if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) {
            timeout()
        } else {
            BackupError::new(
                "server_unreachable",
                format!("the backup socket `{}` failed: {e}", socket.display()),
                "check that the lingot server is running, then retry",
            )
        }
    };
    conn.set_write_timeout(Some(silence)).map_err(io)?;
    conn.write_all(format!("{request}\n").as_bytes()).map_err(io)?;
    let mut line: Vec<u8> = Vec::new();
    let mut byte = [0u8; 1];
    // Échéance de la ligne en cours : remise à neuf à chaque ligne reçue.
    let mut deadline = std::time::Instant::now() + silence;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Err(timeout());
        }
        conn.set_read_timeout(Some(left)).map_err(io)?;
        let n = conn.read(&mut byte).map_err(io)?;
        if n == 0 || byte[0] == b'\n' {
            if n == 1 && line == b"wait" {
                line.clear();
                deadline = std::time::Instant::now() + silence;
                continue;
            }
            return Ok(String::from_utf8_lossy(&line).into_owned());
        }
        line.push(byte[0]);
        if line.len() >= LINE_MAX {
            return Ok(String::from_utf8_lossy(&line).into_owned());
        }
    }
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
fn through_server(
    _program: &lingot_check::ir::Program,
    _dest: &Path,
    _skip_damaged: bool,
) -> Result<Summary, BackupError> {
    Err(BackupError::new(
        "backup_unsupported",
        "the data file is held by a running server, and a hot backup needs a Unix socket, which this system does not have",
        "stop the server (SIGTERM), run `lingot backup` again, then restart it",
    ))
}

/// Instantané d'un export à chaud : retiré à la fin, quoi qu'il arrive. Son
/// nom, `.<nom>-export.redb.backup-<pid>-<n>`, est celui d'un fichier
/// temporaire de sauvegarde : si la commande est tuée, le serveur ou le
/// prochain `lingot backup` le retire (`sweep_orphans`).
struct Snapshot(PathBuf);

impl Drop for Snapshot {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// `lingot export <app> <dossier>` : les lignes de toutes les tables, dans
/// le format que lit `lingot import`, sans aucun secret. Serveur en marche,
/// l'export lit une sauvegarde à chaud prise par sa socket, puis la retire.
pub fn export(app: &str, folder: &str) -> ExitCode {
    use lingot_store::export;
    let program = match load(app) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let started = Instant::now();
    let data = Path::new(&program.config.data_path);
    let out = Path::new(folder);
    if let Err(e) = export::check_out_dir(out) {
        return fail(&e);
    }
    let backup_dir = &program.config.backup_dir;
    for name in backup::sweep_orphans(Path::new(backup_dir)) {
        eprintln!("lingot: removed `{name}` from `{backup_dir}`, left by an interrupted backup");
    }
    let objects = match lingot_web::object_store(&program) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let hot = || {
        let snap = Snapshot(Path::new(backup_dir).join(format!(
            ".{}-export.redb.backup-{}-{}",
            program.config.name,
            std::process::id(),
            lingot_store::value::now_micros()
        )));
        through_server(&program, &snap.0, false)
            .and_then(|_| export::export_closed_with(&snap.0, &program.schema, &*objects, out))
    };
    let done = closed_or_hot(
        &program,
        || export::export_closed_with(data, &program.schema, &*objects, out),
        export::is_in_use,
        hot,
    );
    let (done, how) = match done {
        Ok((d, false)) => (d, "server stopped".to_string()),
        Ok((d, true)) => (d, hot_how(&program, "from a snapshot taken through")),
        Err(e) => return fail(&e),
    };
    let rows: u64 = done.tables.iter().map(|t| t.1).sum();
    println!(
        "exported `{}` to `{}` ({how}): {rows} rows, data format {}, in {:.2} s",
        data.display(),
        out.display(),
        done.format,
        started.elapsed().as_secs_f64()
    );
    for (table, n, next) in &done.tables {
        println!("  {table}: {n} rows, next id {next}");
    }
    println!(
        "not exported: password hashes, sessions, API tokens, the server key, the journal, pending jobs; accounts imported from this export have no password and must set a new one"
    );
    if done.files > 0 {
        println!(
            "  uploaded files: {} under `files/<reference>/<name>`, imported back under the same references",
            done.files
        );
    }
    if done.shortened > 0 {
        eprintln!(
            "lingot: warning: {} uploaded file name(s) are longer than 255 bytes, the limit of a file name on disk: written shortened to 255 bytes (extension kept), and imported back under the shortened name",
            done.shortened
        );
    }
    if done.renamed > 0 {
        eprintln!(
            "lingot: warning: {} uploaded file name(s) cannot be a file name on disk (empty, `.` or `..`): written as `file`, and imported back under that name",
            done.renamed
        );
    }
    ExitCode::SUCCESS
}

pub fn restore(app: &str, file: &str) -> ExitCode {
    let program = match load(app) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let data = Path::new(&program.config.data_path);
    // Le verrou de service, tenu pendant la restauration : ni un serveur ni
    // une passation ne l'ouvrent entre-temps (rapport n° 55, G1).
    let lock = match lingot_store::lock::take(data, false) {
        Ok(Some(l)) => l,
        Ok(None) => {
            let socket = lingot_web::backup_socket_path(&program.config.data_path);
            #[cfg(unix)]
            let answering = std::os::unix::net::UnixStream::connect(&socket).is_ok();
            #[cfg(not(unix))]
            let answering = socket.exists();
            return fail(&lingot_store::lock::busy(data, answering));
        }
        Err(e) => return fail(&e),
    };
    let objects = match lingot_web::object_store(&program) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let restored = backup::restore_into(Path::new(file), data, &program.schema, &*objects);
    drop(lock);
    match restored {
        Ok(done) => {
            // Rapport n° 59, m7 : la taille annoncée était celle de la
            // sauvegarde, objets compris, prise pour celle de la base.
            println!(
                "restored `{file}` ({} bytes, data format {}) into `{}`: the data file is {} bytes, {} of {} object(s) written to the object store",
                done.summary.bytes,
                done.summary.format,
                data.display(),
                std::fs::metadata(data).map_or(0, |m| m.len()),
                done.objects_written,
                done.summary.objects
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
            // Rapport n° 60, m10 : une sauvegarde écrite avec
            // `--skip-damaged` ne porte pas tous ses objets. La restaurer
            // sans un mot laissait des lignes sans fichier.
            if objects.local_root().is_none() {
                return ExitCode::SUCCESS;
            }
            let left = match backup::left_out(Path::new(file), &program.schema) {
                Ok(l) => l,
                Err(e) => return fail(&e),
            };
            // Ceux que le magasin a déjà (restauration par-dessus un
            // magasin sain) ne manquent pas.
            let left: Vec<_> = left
                .into_iter()
                .filter(|(sha, _)| !matches!(objects.size(sha), Ok(Some(_))))
                .collect();
            if left.is_empty() {
                return ExitCode::SUCCESS;
            }
            for (sha, holders) in &left {
                eprintln!(
                    "lingot: object {} is NOT in this backup and not in the object store{}",
                    lingot_store::objects::hex(sha),
                    held_by(holders)
                );
            }
            eprintln!(
                "lingot: error[backup_partial]: the data file was restored, but {} object(s) are missing: this backup was written with `--skip-damaged`\n  fix: `lingot restore {app} <backup>` of an earlier backup puts them back; or delete the rows named above; `lingot storage {app} verify` lists what is still missing",
                left.len()
            );
            ExitCode::from(2)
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
    let missing = match backup::missing_objects(Path::new(file)) {
        Ok(m) => m.unwrap_or_default(),
        Err(e) => return fail(&e),
    };
    let state = if missing.is_empty() {
        "is intact"
    } else {
        "is readable but partial"
    };
    println!(
        "ok: `{file}` {state}: {} bytes, data format {}, {tables} tables, {indexes} indexes, {} trees",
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
    // Rapport n° 60, m10 : une sauvegarde écrite avec `--skip-damaged` se
    // lit bien, mais elle ne porte pas tous les objets que ses lignes
    // référencent.
    if missing.is_empty() {
        return ExitCode::SUCCESS;
    }
    for sha in &missing {
        eprintln!(
            "lingot: object {} is referenced by this backup and NOT in it",
            lingot_store::objects::hex(sha)
        );
    }
    eprintln!(
        "lingot: error[backup_partial]: this backup was written without {} object(s) (`--skip-damaged`): restoring it leaves rows without their file\n  fix: keep an earlier backup that holds them; `lingot restore` names the rows",
        missing.len()
    );
    ExitCode::from(2)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::time::Duration;

    /// Une paire de sockets : la commande d'un côté, une fausse socket de
    /// serveur de l'autre, qui lit la demande puis joue `play`.
    fn talk(silence: Duration, play: impl FnOnce(UnixStream) + Send + 'static) -> Result<String, BackupError> {
        let dir = std::env::temp_dir().join(format!(
            "lingot-cli-exchange-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 64];
            let _ = s.read(&mut buf);
            play(s);
        });
        let conn = UnixStream::connect(&path).unwrap();
        let got = exchange(conn, &path, silence, lingot_web::BACKUP_REQUEST);
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        got
    }

    #[test]
    fn a_silent_socket_ends_in_a_clear_error() {
        let started = std::time::Instant::now();
        // Muette jusqu'à ce que la commande abandonne (fin de lecture quand
        // elle ferme), comme `fakesock.py silent` du testeur.
        let got = talk(Duration::from_millis(300), |mut s| {
            let _ = s.read(&mut [0u8; 1]);
        });
        let e = got.unwrap_err();
        assert_eq!(e.code, "server_timeout", "{e}");
        assert!(e.message.contains("sent no complete line"), "{e}");
        assert!(!e.fix.is_empty());
        assert!(started.elapsed() < Duration::from_millis(850));
    }

    #[test]
    fn a_line_must_arrive_whole_within_the_delay() {
        // Rapport n° 36, BD : un octet tous les 100 ms, sans fin de ligne,
        // avec un délai de 300 ms : abandon à 300 ms, pas à la fermeture.
        let started = std::time::Instant::now();
        let got = talk(Duration::from_millis(300), |mut s| {
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(100));
                if s.write_all(b"x").is_err() {
                    return;
                }
            }
        });
        let e = got.unwrap_err();
        assert_eq!(e.code, "server_timeout", "{e}");
        assert!(
            started.elapsed() < Duration::from_millis(1200),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn wait_lines_keep_a_long_backup_alive() {
        // Trois `wait` espacés de moins que le silence admis, mais dont la
        // somme le dépasse : la réponse finale arrive.
        let got = talk(Duration::from_millis(400), |mut s| {
            for _ in 0..3 {
                std::thread::sleep(Duration::from_millis(200));
                s.write_all(b"wait\n").unwrap();
            }
            s.write_all(b"ok bk-x.redb\n").unwrap();
        });
        assert_eq!(got.unwrap(), "ok bk-x.redb");
    }

    #[test]
    fn a_long_line_is_cut_and_an_unfinished_one_is_kept() {
        let got = talk(Duration::from_secs(5), |mut s| {
            let _ = s.write_all(&[b'x'; 2000]);
        });
        assert_eq!(got.unwrap().len(), LINE_MAX);
        let got = talk(Duration::from_secs(5), |mut s| {
            s.write_all(b"HTTP/1.1 200 OK").unwrap();
        });
        assert_eq!(got.unwrap(), "HTTP/1.1 200 OK");
    }
}

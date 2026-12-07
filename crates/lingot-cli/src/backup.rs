//! `lingot backup`, `lingot restore`, `lingot verify-backup`.
//!
//! redb n'admet qu'un processus par fichier. Serveur arrêté, `lingot backup`
//! copie la base lui-même. Serveur en marche, il ne peut pas l'ouvrir : il
//! demande la sauvegarde au serveur (`POST /_lingot/backup`, secret de
//! l'opérateur), qui l'écrit dans son dossier `[data] backup_dir`, puis la
//! déplace sous le nom demandé.

use lingot_store::backup::{self, BackupError, Summary};
use std::io::{Read, Write};
use std::path::Path;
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

pub fn backup(app: &str, file: &str) -> ExitCode {
    let program = match load(app) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let started = Instant::now();
    let data = Path::new(&program.config.data_path);
    let dest = Path::new(file);
    let (s, how) = match backup::backup_closed(data, dest) {
        Ok(s) => (s, "server stopped".to_string()),
        Err(e) if e.code == backup::IN_USE => match through_server(&program, dest) {
            Ok(s) => (s, format!("hot, through the server on port {}", program.config.port)),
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

/// Demande la sauvegarde au serveur en marche, puis la déplace sous `dest`.
fn through_server(program: &lingot_check::ir::Program, dest: &Path) -> Result<Summary, BackupError> {
    if dest.exists() {
        return Err(BackupError::new(
            "backup_exists",
            format!("`{}` already exists; a backup never replaces a file", dest.display()),
            "give the name of a file that does not exist yet, or move the old one away first",
        ));
    }
    let Some(op) = &program.config.operator else {
        return Err(BackupError::new(
            "operator_missing",
            "the data file is held by a running server, and a hot backup is asked through its operator route, but lingot.toml has no `[operator]` section",
            "stop the server and retry, or add `[operator]`, `token_env = \"OPERATOR_TOKEN\"`, `header = \"X-Operator-Token\"` to lingot.toml and restart the server with that variable set",
        ));
    };
    let Some(token) = lingot_web::operator_token(program) else {
        return Err(BackupError::new(
            "operator_token_missing",
            format!(
                "the data file is held by a running server; asking it for a backup needs its operator token, and the environment variable `{}` is not set",
                op.token_env
            ),
            format!(
                "set `{}` to the value the server was started with, then retry",
                op.token_env
            ),
        ));
    };
    let port = program.config.port;
    let unreachable = |e: &dyn std::fmt::Display| {
        BackupError::new(
            "server_unreachable",
            format!("the data file is held by another process, and no lingot server answers on port {port}: {e}"),
            "stop the process that holds the data file, or run this command where the server listens on the port of lingot.toml",
        )
    };
    let mut conn = std::net::TcpStream::connect(("127.0.0.1", port)).map_err(|e| unreachable(&e))?;
    let request = format!(
        "POST /_lingot/backup HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n{}: {token}\r\ncontent-length: 0\r\n\r\n",
        op.header
    );
    conn.write_all(request.as_bytes()).map_err(|e| unreachable(&e))?;
    let mut raw = Vec::new();
    conn.read_to_end(&mut raw).map_err(|e| unreachable(&e))?;
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status: u16 = head.get(9..12).and_then(|c| c.parse().ok()).unwrap_or(0);
    match status {
        200 => {}
        404 => {
            return Err(BackupError::new(
                "operator_refused",
                "the server did not accept the operator token (or predates `POST /_lingot/backup`)",
                format!(
                    "set `{}` to the value the running server was started with",
                    op.token_env
                ),
            ));
        }
        409 => {
            return Err(BackupError::new(
                "backup_in_progress",
                "the server is already writing a backup",
                "wait for it to finish, then retry",
            ));
        }
        _ => {
            return Err(BackupError::new(
                "backup_failed",
                format!("the server answered {status}: {body}"),
                "read the error output of the server, fix the cause (disk full, rights on `[data] backup_dir`), then retry",
            ));
        }
    }
    let doc = lingot_syntax::json::parse(body.as_bytes());
    let written = doc
        .as_ref()
        .and_then(|d| d.get("path"))
        .and_then(|p| p.as_str())
        .ok_or_else(|| BackupError::new("backup_failed", format!("unexpected answer: {body}"), "retry"))?;
    backup::move_into(Path::new(written), dest)?;
    // Le fichier a été contrôlé à l'écriture ; on le relit pour le résumé.
    backup::inspect(dest)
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

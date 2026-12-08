//! `lingot monitor <app>` et `lingot logs <app>`.
//!
//! `monitor` demande au serveur en marche, sur sa socket Unix (celle de
//! `lingot backup`, `0600` : les droits du système de fichiers
//! authentifient), ses mesures et un ticket du tableau de bord. Il affiche
//! un résumé et l'adresse à ouvrir, valable une fois pendant une minute.
//!
//! `logs` lit le journal sur disque, à côté de la base
//! (`<dossier>/.<fichier>.logs/`) : le compte du serveur le lit, serveur en
//! marche ou arrêté. `--follow` suit les nouvelles lignes.

use lingot_web::monitor::journal::{self, Filter};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

fn load(app: &str) -> Result<lingot_check::ir::Program, ExitCode> {
    lingot_web::load_program(Path::new(app)).map_err(|e| {
        eprintln!("{e}");
        ExitCode::from(1)
    })
}

/// Une ligne de réponse du serveur, pour `request`.
#[cfg(unix)]
fn ask(program: &lingot_check::ir::Program, request: &str) -> Result<String, String> {
    use std::io::{BufRead, Write};
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let socket = lingot_web::backup_socket_path(&program.config.data_path);
    let unreachable = |why: &dyn std::fmt::Display| {
        format!(
            "error[server_unreachable]: no lingot server answers on `{}`: {why}\n  fix: start the server (`lingot serve <app>`) from the same folder, as the account that owns the data file",
            socket.display()
        )
    };
    let meta = socket.symlink_metadata().map_err(|e| unreachable(&e))?;
    let owner = std::fs::metadata(&program.config.data_path).map(|m| m.uid()).ok();
    if !meta.file_type().is_socket() || Some(meta.uid()) != owner {
        return Err(unreachable(
            &"it is not a socket of the account that owns the data file",
        ));
    }
    let mut conn = std::os::unix::net::UnixStream::connect(&socket).map_err(|e| unreachable(&e))?;
    let _ = conn.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = conn.set_write_timeout(Some(Duration::from_secs(10)));
    conn.write_all(format!("{request}\n").as_bytes())
        .map_err(|e| unreachable(&e))?;
    let mut line = String::new();
    // Le JSON des mesures tient en une ligne ; borné à 8 Mio.
    std::io::BufReader::new(std::io::Read::take(conn, 8 << 20))
        .read_line(&mut line)
        .map_err(|e| unreachable(&e))?;
    match line.trim_end().split_once(' ') {
        Some(("ok", rest)) => Ok(rest.to_string()),
        _ => Err(format!(
            "error[server_refused]: the server answered `{}`\n  fix: run the same version of lingot as the server",
            line.trim_end().escape_debug()
        )),
    }
}

#[cfg(not(unix))]
fn ask(_: &lingot_check::ir::Program, _: &str) -> Result<String, String> {
    Err("error[server_unreachable]: `lingot monitor` needs a Unix socket\n  fix: read `/_lingot/monitor.json` with the operator header".into())
}

pub fn monitor(app: &str, json: bool) -> ExitCode {
    let program = match load(app) {
        Ok(p) => p,
        Err(c) => return c,
    };
    let doc = match ask(&program, lingot_web::MONITOR_REQUEST) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    if json {
        println!("{doc}");
        return ExitCode::SUCCESS;
    }
    match lingot_web::monitor::page::summary_text(&doc) {
        Some(t) => print!("{t}"),
        None => {
            eprintln!("lingot: the server sent unreadable measures");
            return ExitCode::from(1);
        }
    }
    match ask(&program, lingot_web::TICKET_REQUEST) {
        Ok(rest) => {
            let (ticket, port) = rest.split_once(' ').unwrap_or((rest.as_str(), "8080"));
            println!(
                "\ndashboard: http://localhost:{port}/_lingot/monitor?ticket={ticket}\n  one use, within 60 s; it sets a cookie for 12 h. From another machine: `ssh -L {port}:localhost:{port} <server>` first, or put your HTTPS host in place of `localhost:{port}`."
            );
        }
        Err(e) => eprintln!("{e}"),
    }
    ExitCode::SUCCESS
}

/// La valeur d'une option `--nom=valeur`.
fn opt<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().find_map(|a| a.strip_prefix(&format!("--{name}=")))
}

fn print(e: &journal::Found, json: bool, line: &str) {
    if json {
        println!("{line}");
        return;
    }
    let mut out = format!(
        "{} {:<5} {:<7} {:<16} {}",
        e.time.get(..23).unwrap_or(&e.time),
        e.level,
        e.kind,
        if e.id.is_empty() { "-" } else { &e.id },
        e.route
    );
    if e.status > 0 {
        out.push_str(&format!(" {}", e.status));
    }
    if e.kind == "request" {
        out.push_str(&format!(" {}us db={}us", e.dur_us, e.db_us));
    }
    if let Some(u) = e.user {
        out.push_str(&format!(" user={u}"));
    }
    if !e.code.is_empty() {
        out.push_str(&format!(" code={}", e.code));
    }
    if !e.msg.is_empty() {
        out.push_str(&format!(" {:?}", e.msg));
    }
    println!("{out}");
}

pub fn logs(app: &str, args: &[String]) -> ExitCode {
    let program = match load(app) {
        Ok(p) => p,
        Err(c) => return c,
    };
    let dir = journal::dir_path(&program.config.data_path);
    if !dir.is_dir() {
        eprintln!(
            "error[no_journal]: there is no journal at `{}`\n  fix: run this command from the folder the server runs from; the journal is written by `lingot serve` and `lingot dev`",
            dir.display()
        );
        return ExitCode::from(1);
    }
    let json = args.iter().any(|a| a == "--json");
    let follow = args.iter().any(|a| a == "--follow");
    let pairs: Vec<(String, String)> = ["level", "kind", "route", "status", "since", "id", "q", "limit"]
        .iter()
        .filter_map(|k| opt(args, k).map(|v| (k.to_string(), v.to_string())))
        .collect();
    let mut filter = Filter::from_pairs(&pairs, lingot_store::value::now_micros());
    if opt(args, "limit").is_none() {
        filter.limit = 50;
    }
    // Les plus récentes, affichées dans l'ordre du temps.
    let found = journal::query(&dir, &filter);
    for e in found.iter().rev() {
        let mut line = String::new();
        if json {
            line = to_json(e);
        }
        print(e, json, &line);
    }
    if !follow {
        return ExitCode::SUCCESS;
    }
    // Suivi : le segment le plus récent, à partir de sa fin ; un segment
    // neuf (rotation, redémarrage) est pris dès qu'il paraît.
    let mut current = journal::segments(&dir).pop();
    let mut offset = current.as_ref().and_then(|p| p.metadata().ok()).map_or(0, |m| m.len());
    let mut partial = String::new();
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let newest = journal::segments(&dir).pop();
        if newest != current {
            // Le reste de l'ancien segment, puis le nouveau depuis le début.
            if let Some(p) = &current {
                emit(p, &mut offset, &mut partial, &filter, json);
            }
            current = newest;
            offset = 0;
            partial.clear();
        }
        if let Some(p) = &current {
            emit(p, &mut offset, &mut partial, &filter, json);
        }
    }
}

/// Affiche les lignes complètes écrites après `offset`.
fn emit(path: &Path, offset: &mut u64, partial: &mut String, filter: &Filter, json: bool) {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return };
    if f.seek(SeekFrom::Start(*offset)).is_err() {
        return;
    }
    let mut buf = Vec::new();
    if let Ok(n) = f.read_to_end(&mut buf) {
        *offset += n as u64;
    }
    partial.push_str(&String::from_utf8_lossy(&buf));
    while let Some(i) = partial.find('\n') {
        let line: String = partial.drain(..=i).collect();
        let line = line.trim_end();
        if let Some(e) = filter.accept(line) {
            print(&e, json, line);
        }
    }
}

fn to_json(e: &journal::Found) -> String {
    use lingot_syntax::diag::json_str;
    let mut o = format!(
        "{{\"time\":{},\"ts\":{},\"level\":{},\"kind\":{}",
        json_str(&e.time),
        e.ts,
        json_str(&e.level),
        json_str(&e.kind)
    );
    if !e.id.is_empty() {
        o.push_str(&format!(",\"id\":{}", json_str(&e.id)));
    }
    o.push_str(&format!(",\"route\":{}", json_str(&e.route)));
    if !e.method.is_empty() {
        o.push_str(&format!(",\"method\":{}", json_str(&e.method)));
    }
    if e.status > 0 {
        o.push_str(&format!(",\"status\":{}", e.status));
    }
    if e.kind == "request" {
        o.push_str(&format!(",\"dur_us\":{},\"db_us\":{}", e.dur_us, e.db_us));
    }
    if let Some(u) = e.user {
        o.push_str(&format!(",\"user\":{u}"));
    }
    if !e.code.is_empty() {
        o.push_str(&format!(",\"code\":{}", json_str(&e.code)));
    }
    if !e.msg.is_empty() {
        o.push_str(&format!(",\"msg\":{}", json_str(&e.msg)));
    }
    o.push('}');
    o
}

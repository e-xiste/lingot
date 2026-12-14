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
                "\ndashboard: http://localhost:{port}/_lingot/monitor?ticket={ticket}\n  valid 60 s: the page asks you to confirm, then sets a cookie for 12 h and the link stops working. From another machine: `ssh -L {port}:localhost:{port} <server>` first, or put your HTTPS host in place of `localhost:{port}` (plain http works on localhost only)."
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
    if e.ext_fuel > 0 {
        out.push_str(&format!(" ext_fuel={}", e.ext_fuel));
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
    // Une valeur illisible est refusée, nommée, plutôt qu'ignorée.
    if let Some(bad) = Filter::invalid_pair(&pairs) {
        eprintln!(
            "error[invalid_option]: `--{bad}` has a value lingot cannot read\n  fix: {}",
            match bad {
                "level" => "--level=info|warn|error",
                "kind" => "--kind=request|job|server",
                "status" => "a status (`404`) or a class (`5xx`)",
                "since" => "a number and a unit: `30s`, `15m`, `1h`, `7d`",
                "id" => "the 16 hexadecimal digits of `X-Request-Id`",
                _ => "--limit=1 to --limit=1000",
            }
        );
        return ExitCode::from(2);
    }
    let mut filter = Filter::from_pairs(&pairs, lingot_store::value::now_micros());
    if opt(args, "limit").is_none() {
        filter.limit = 50;
    }
    // Les plus récentes, affichées dans l'ordre du temps.
    let results = journal::search(&dir, &filter, None);
    for e in results.found.iter().rev() {
        let mut line = String::new();
        if json {
            line = to_json(e);
        }
        print(e, json, &line);
    }
    if results.unreadable > 0 {
        eprintln!(
            "lingot: {} unreadable line(s) skipped (not UTF-8: a line cut by a crash, or a damaged disk)",
            results.unreadable
        );
    }
    if !follow {
        return ExitCode::SUCCESS;
    }
    // Suivi : le segment le plus récent de chaque suite (requêtes, puis
    // part réservée), à partir de sa fin ; un segment neuf (rotation) est
    // pris dès qu'il paraît.
    let mut tails = [
        Tail::new(journal::segments(&dir).pop()),
        Tail::new(journal::event_segments(&dir).pop()),
    ];
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let newest = [journal::segments(&dir).pop(), journal::event_segments(&dir).pop()];
        for (t, newest) in tails.iter_mut().zip(newest) {
            t.follow(newest, &filter, json);
        }
    }
}

/// Le segment suivi d'une suite, et ce qui en est déjà lu.
struct Tail {
    current: Option<std::path::PathBuf>,
    offset: u64,
    partial: Vec<u8>,
}

impl Tail {
    fn new(current: Option<std::path::PathBuf>) -> Tail {
        let offset = current.as_ref().and_then(|p| p.metadata().ok()).map_or(0, |m| m.len());
        Tail {
            current,
            offset,
            partial: Vec::new(),
        }
    }

    fn follow(&mut self, newest: Option<std::path::PathBuf>, filter: &Filter, json: bool) {
        if newest != self.current {
            // Le reste de l'ancien segment, puis le nouveau depuis le début.
            if let Some(p) = self.current.clone() {
                emit(&p, &mut self.offset, &mut self.partial, filter, json);
            }
            self.current = newest;
            self.offset = 0;
            self.partial.clear();
        }
        if let Some(p) = self.current.clone() {
            emit(&p, &mut self.offset, &mut self.partial, filter, json);
        }
    }
}

/// Affiche les lignes complètes écrites après `offset`. Une ligne qui
/// n'est pas de l'UTF-8 est sautée et signalée ; les suivantes s'affichent.
fn emit(path: &Path, offset: &mut u64, partial: &mut Vec<u8>, filter: &Filter, json: bool) {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return };
    if f.seek(SeekFrom::Start(*offset)).is_err() {
        return;
    }
    let mut buf = Vec::new();
    if let Ok(n) = f.read_to_end(&mut buf) {
        *offset += n as u64;
    }
    partial.extend_from_slice(&buf);
    while let Some(i) = partial.iter().position(|b| *b == b'\n') {
        let raw: Vec<u8> = partial.drain(..=i).collect();
        match std::str::from_utf8(&raw) {
            Ok(line) => {
                let line = line.trim_end();
                if let Some(e) = filter.accept(line) {
                    print(&e, json, line);
                }
            }
            Err(_) => eprintln!("lingot: an unreadable line (not UTF-8) was skipped"),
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
    if e.ext_fuel > 0 {
        o.push_str(&format!(",\"ext_fuel\":{}", e.ext_fuel));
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

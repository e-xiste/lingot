//! Binaire `lingot`.

mod backup;
mod ext;
mod monitor;

use lingot_check::{check_dir, report};
use std::path::Path;
use std::process::ExitCode;

/// Allocateur du binaire : voir la dépendance `mimalloc` (issue #2).
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  lingot check <app> [--json]\n  lingot explain <app> <view|action> [--json]\n  lingot access <app> [--json]\n  lingot dev <app> [--host=<address>] [--port <port>]\n  lingot try <app> <action> [--as <email>] [name=value ...]\n  lingot test <app> [<name>] [--json]\n  lingot ext new <app> <module>\n  lingot ext build <app> <module>\n  lingot serve <app> [--host=<address>] [--takeover] [--port <port>]\n  lingot migrate <app> [--dry-run]\n  lingot compact <app>\n  lingot import <app> --dir <folder>\n  lingot export <app> <folder>\n  lingot backup <app> <file> [--skip-damaged]\n  lingot restore <app> <file>\n  lingot verify-backup <file>\n  lingot storage <app> [gc|verify|recount] [--deep]\n  lingot monitor <app> [--json]\n  lingot logs <app> [--follow] [--json] [--level=warn] [--kind=request|job|server] [--route=..] [--status=5xx] [--since=1h] [--id=..] [--q=..] [--limit=50]\n  lingot upgrade <app> [--dry-run]\n  lingot version\n  lingot mcp [--lang en]"
    );
    ExitCode::from(2)
}

/// `lingot try <app> <action> [--as <email>] [name=value ...]` (banc n° 2,
/// 11 décembre 2026) : exécute une action sur le serveur `lingot dev` de
/// l'application, au nom d'un compte, et imprime le JSON de sa réponse.
/// Même chemin qu'un formulaire : règle d'accès, `check`, contraintes. Le
/// serveur n'ouvre cette route qu'en mode `dev`, à la machine elle-même.
fn try_action(args: &[String]) -> ExitCode {
    let mut who: Option<&str> = None;
    let mut pos: Vec<&str> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--as" {
            match it.next() {
                Some(e) => who = Some(e),
                None => return usage(),
            }
        } else if let Some(e) = a.strip_prefix("--as=") {
            who = Some(e);
        } else {
            pos.push(a);
        }
    }
    let [app, action, pairs @ ..] = pos.as_slice() else {
        return usage();
    };
    let mut body = String::new();
    for p in pairs {
        let Some((k, v)) = p.split_once('=') else {
            eprintln!(
                "lingot: error[bad_argument]: `{p}` is not `name=value`\n  fix: write each parameter as `name=value`, quoted if the value has spaces: `lingot try {app} {action} 'body=hello there'`"
            );
            return ExitCode::from(2);
        };
        if !body.is_empty() {
            body.push('&');
        }
        body.push_str(&pct(k));
        body.push('=');
        body.push_str(&pct(v));
    }
    let program = match lingot_web::load_program(Path::new(app)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    let port = program.config.port;
    let query = who.map(|e| format!("?as={}", pct(e))).unwrap_or_default();
    // Le dossier de l'application : un autre `lingot dev` qui tiendrait ce
    // port refuse (`other_app`) au lieu d'exécuter son action de même nom.
    let folder = std::fs::canonicalize(app)
        .map(|d| lingot_web::app::pct_path(&d.to_string_lossy()))
        .unwrap_or_default();
    let request = format!(
        "POST /_lingot/dev/try/{}{query} HTTP/1.1\r\nHost: localhost:{port}\r\nX-Lingot-Try: 1\r\nX-Lingot-App: {folder}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        pct(action),
        body.len()
    );
    let answer = (|| -> std::io::Result<Vec<u8>> {
        use std::io::{Read, Write};
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port))?;
        s.set_read_timeout(Some(std::time::Duration::from_secs(30)))?;
        s.write_all(request.as_bytes())?;
        let mut out = Vec::new();
        s.read_to_end(&mut out)?;
        Ok(out)
    })();
    // Rapport n° 63, m12 : depuis que la route ne répond qu'à la machine
    // du serveur (rapport n° 62, G1), deux situations donnaient un message
    // qui envoyait ailleurs : un serveur lancé avec `--host=<adresse>`
    // n'écoute plus la boucle locale, et un serveur dans un conteneur ne
    // voit pas l'hôte comme sa propre machine.
    let no_dev = |why: &str, fix: &str| {
        eprintln!("lingot: error[no_dev_server]: {why}\n  fix: {fix}");
        ExitCode::from(1)
    };
    let start =
        format!("start `lingot dev {app}` (not `lingot serve`: the route exists in dev only), wait for it, then retry");
    let answer = match answer {
        Ok(a) => String::from_utf8_lossy(&a).into_owned(),
        Err(e) => {
            return no_dev(
                &format!("nothing answers on 127.0.0.1:{port} ({e})"),
                &format!(
                    "{start}; a server started with `--host=<address>` listens on that address only, not on the loopback `lingot try` calls: start it without `--host`, or with `--host=0.0.0.0`"
                ),
            );
        }
    };
    let Some((head, text)) = answer.split_once("\r\n\r\n") else {
        return no_dev(&format!("the server on port {port} did not answer HTTP"), &start);
    };
    if !text.starts_with("{\"ok\":") {
        return no_dev(
            &format!(
                "the server on port {port} does not answer the try route ({})",
                head.lines().next().unwrap_or("")
            ),
            &format!(
                "the route answers `lingot dev` only, and only a call from the machine of the server itself: if the server is `lingot serve` or another program, {start}; if `lingot dev` runs in a container, on another machine or behind a proxy, run `lingot try` there (for a container: `docker exec <container> lingot try ...`)"
            ),
        );
    }
    println!("{text}");
    if text.starts_with("{\"ok\":true") {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// `lingot test <app> [<nom>] [--json]` (issue #15) : vérifie l'application,
/// puis joue ses essais déclarés (`test`), chacun sur une base neuve. Code
/// de sortie 1 au premier essai en échec ou si le nom ne désigne aucun essai.
fn run_tests(app: &str, name: Option<&str>, json: bool) -> ExitCode {
    use lingot_syntax::json::Json;
    let program = match checked(app, json) {
        Ok(p) => p,
        Err(code) => return code,
    };
    if program.tests.is_empty() {
        eprintln!(
            "lingot: `{app}` declares no test\n  fix: write `test \"<what it proves>\" as begin as 'ana@example.com'; do <action>(...) expect ok; end;` in a `.lingot` file of the application"
        );
        return ExitCode::from(1);
    }
    let started = std::time::Instant::now();
    let outcomes = match lingot_web::app::testing::run_tests(Path::new(app), &program, name) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    if outcomes.is_empty() {
        let names: Vec<&str> = program.tests.iter().map(|t| t.name.as_str()).collect();
        eprintln!(
            "lingot: no test name contains `{}`\n  fix: name part of one of: {}",
            name.unwrap_or_default(),
            names.join(" | ")
        );
        return ExitCode::from(1);
    }
    let failed = outcomes.iter().filter(|o| o.failure.is_some()).count();
    let passed = outcomes.len() - failed;
    if json {
        let num = |n: u64| Json::Num(n.to_string());
        let tests = outcomes
            .iter()
            .map(|o| {
                let mut items = vec![
                    ("name".to_string(), Json::Str(o.name.clone())),
                    ("file".to_string(), Json::Str(o.file.clone())),
                    ("line".to_string(), num(u64::from(o.line))),
                    ("ms".to_string(), num(o.micros / 1000)),
                    ("ok".to_string(), Json::Bool(o.failure.is_none())),
                ];
                if let Some(f) = &o.failure {
                    items.push((
                        "failure".to_string(),
                        Json::Obj(vec![
                            ("line".to_string(), num(u64::from(f.line))),
                            ("column".to_string(), num(u64::from(f.col))),
                            ("step".to_string(), Json::Str(f.step.clone())),
                            ("expected".to_string(), Json::Str(f.expected.clone())),
                            ("got".to_string(), Json::Str(f.got.clone())),
                        ]),
                    ));
                }
                Json::Obj(items)
            })
            .collect();
        let doc = Json::Obj(vec![
            ("passed".to_string(), num(passed as u64)),
            ("failed".to_string(), num(failed as u64)),
            ("tests".to_string(), Json::Arr(tests)),
        ]);
        let mut out = String::new();
        doc.write(&mut out);
        println!("{out}");
    } else {
        for o in &outcomes {
            match &o.failure {
                None => println!("ok    {} ({} ms)", o.name, o.micros / 1000),
                Some(f) => println!(
                    "FAIL  {}\n      {}:{}:{} {}\n      expected: {}\n      got:      {}",
                    o.name, o.file, f.line, f.col, f.step, f.expected, f.got
                ),
            }
        }
        println!(
            "{passed} passed, {failed} failed ({:.1} s)",
            started.elapsed().as_secs_f64()
        );
    }
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// Encodage pour-cent d'une valeur de formulaire ou d'un segment de chemin.
fn pct(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Vérifie l'application ; imprime les erreurs. Rend le programme s'il est valide.
/// `lingot version` : la version du binaire et celles du langage qu'il lit
/// (issue #14).
fn version() -> ExitCode {
    use lingot_check::language::{CURRENT, OLDEST};
    println!(
        "lingot {}\nlanguage {CURRENT} (reads {OLDEST} to {CURRENT})",
        env!("CARGO_PKG_VERSION")
    );
    ExitCode::SUCCESS
}

/// `lingot upgrade <app> [--dry-run]` (issue #14) : réécrit l'application
/// de la version de langage qu'elle déclare jusqu'à celle du binaire, par
/// les étapes connues, puis la vérifie. `--dry-run` dit ce qui changerait
/// et n'écrit rien. Sortie 0 si l'application se vérifie ensuite, 1 sinon
/// (les erreurs désignent ce qu'aucune étape n'a pu réécrire seule), 2 pour
/// un refus (version illisible, plus récente que le binaire, sans étape).
fn upgrade(app: &str, dry_run: bool) -> ExitCode {
    use lingot_check::language::{Files, upgrade};
    let dir = Path::new(app);
    // Les fichiers texte de la source : configuration, `.lingot`, gabarits,
    // catalogues de messages.
    let mut paths: Vec<String> = vec!["lingot.toml".into()];
    for (sub, ext) in [("", "lingot"), ("templates", "html"), ("messages", "toml")] {
        let Ok(rd) = std::fs::read_dir(dir.join(sub)) else {
            continue;
        };
        let mut found: Vec<String> = rd
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == ext))
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .map(|n| if sub.is_empty() { n } else { format!("{sub}/{n}") })
            .collect();
        found.sort();
        paths.extend(found);
    }
    let mut files = Files(Vec::new());
    for p in &paths {
        match std::fs::read_to_string(dir.join(p)) {
            Ok(t) => files.0.push((p.clone(), t)),
            Err(e) if p == "lingot.toml" && e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                eprintln!("lingot: cannot read `{app}/{p}`: {e}");
                return ExitCode::from(2);
            }
        }
    }
    let before = files.clone();
    let done = match upgrade(&mut files) {
        Ok(u) => u,
        Err(e) => {
            let (msg, fix) = e.text();
            eprintln!("lingot: error[upgrade]: {msg}\n  fix: {fix}");
            return ExitCode::from(2);
        }
    };
    let changed: Vec<&(String, String)> = files.0.iter().filter(|f| !before.0.contains(f)).collect();
    if done.notes.is_empty() {
        println!("{app}: already in Lingot language {}", done.to);
    } else if done.from == done.to {
        println!("{app}: Lingot language {}", done.to);
        for n in &done.notes {
            println!("  {n}");
        }
    } else {
        println!("{app}: Lingot language {} to {}", done.from, done.to);
        for n in &done.notes {
            println!("  {n}");
        }
    }
    if dry_run {
        if !changed.is_empty() {
            println!("dry run: nothing written; {} file(s) would change", changed.len());
        }
        return ExitCode::SUCCESS;
    }
    for (p, t) in &changed {
        if let Err(e) = std::fs::write(dir.join(p), t) {
            eprintln!("lingot: cannot write `{app}/{p}`: {e}");
            return ExitCode::from(2);
        }
    }
    match checked(app, false) {
        Ok(_) => {
            println!("ok: `lingot check` passes");
            ExitCode::SUCCESS
        }
        Err(code) => code,
    }
}

fn checked(app: &str, json: bool) -> Result<lingot_check::ir::Program, ExitCode> {
    let res = match check_dir(Path::new(app)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("lingot: cannot read `{app}`: {e}");
            return Err(ExitCode::from(2));
        }
    };
    match res.program {
        Some(p) => Ok(p),
        None => {
            if json {
                println!("{}", lingot_syntax::diag::errors_json(&res.errors, usize::MAX));
            } else {
                eprintln!("{}", lingot_syntax::diag::errors_text(&res.errors));
            }
            Err(ExitCode::from(1))
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Le processus de réduction d'une image, lancé par le serveur : rien
    // d'autre, ni configuration, ni base, ni sortie d'erreur.
    if let [cmd, rest @ ..] = args.as_slice()
        && cmd == "__reduce-image"
    {
        return ExitCode::from(lingot_web::images::run_worker(rest) as u8);
    }
    if let [cmd, rest @ ..] = args.as_slice()
        && cmd == "try"
    {
        return try_action(rest);
    }
    let mut args = args;
    match take_port(&mut args) {
        Ok(Some(port)) => lingot_web::listen_on(port),
        Ok(None) => {}
        Err(code) => return code,
    }
    let json = args.iter().any(|a| a == "--json");
    let pos: Vec<&str> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .map(|s| s.as_str())
        .collect();
    match pos.as_slice() {
        ["test", app] => run_tests(app, None, json),
        ["test", app, name] => run_tests(app, Some(name), json),
        ["check", app] => match checked(app, json) {
            Ok(p) => {
                // Les tables déclarées : ni `auth_user`, ni les historiques.
                let histories = p.schema.tables.iter().filter(|t| t.history.is_some()).count();
                let tables = p.schema.tables.len() - 1 - histories;
                let with = match histories {
                    0 => String::new(),
                    n => format!(" ({n} with history)"),
                };
                // Application `[ui]` : le poids de sa feuille, brute et
                // compressée (budget E0521).
                let (mut sheet_json, mut sheet_text) = match &p.stylesheet {
                    Some(s) => (
                        format!(",\"css_bytes\":{},\"css_gzip_bytes\":{}", s.css.len(), s.gzip.len()),
                        format!(", stylesheet {} B ({} B gzip)", s.css.len(), s.gzip.len()),
                    ),
                    None => (String::new(), String::new()),
                };
                // Tranche 4 : la feuille de chaque thème offert en plus.
                if let Some(s) = p.stylesheet.as_ref().filter(|s| !s.themes.is_empty()) {
                    let each: Vec<String> = s
                        .themes
                        .iter()
                        .map(|t| {
                            format!(
                                "{{\"theme\":\"{}\",\"css_bytes\":{},\"css_gzip_bytes\":{}}}",
                                t.name,
                                t.css.len(),
                                t.gzip.len()
                            )
                        })
                        .collect();
                    sheet_json.push_str(&format!(",\"themes\":[{}]", each.join(",")));
                    for t in &s.themes {
                        sheet_text.push_str(&format!(", {} {} B ({} B gzip)", t.name, t.css.len(), t.gzip.len()));
                    }
                }
                // Le JavaScript de la page qui en charge le plus (budget
                // E0521, tranche 2).
                if let Some((page, raw, gz)) = p.stylesheet.as_ref().and_then(|s| s.heaviest_page_js.as_ref()) {
                    sheet_json.push_str(&format!(
                        ",\"js_page\":\"{}\",\"js_bytes\":{raw},\"js_gzip_bytes\":{gz}",
                        page.replace('\\', "\\\\").replace('"', "\\\"")
                    ));
                    sheet_text.push_str(&format!(", JavaScript at most {raw} B ({gz} B gzip) on \"{page}\""));
                }
                // Modules client et bibliothèques embarquées (10 décembre
                // 2026) : le poids de chaque page qui en charge.
                let heavy: Vec<_> = p
                    .page_js
                    .iter()
                    .filter(|j| !j.modules.is_empty() || !j.libraries.is_empty())
                    .collect();
                let mut client_text = String::new();
                // Rapport n° 66 : les rôles globaux prouvés, en une ligne.
                if let Some(line) = report::global_roles_line(&p) {
                    let each: Vec<String> = p
                        .global_roles
                        .iter()
                        .map(|(role, actions)| {
                            format!(
                                "{{\"role\":{},\"actions\":{}}}",
                                lingot_syntax::diag::json_str(role),
                                actions.len()
                            )
                        })
                        .collect();
                    sheet_json.push_str(&format!(",\"global_roles\":[{}]", each.join(",")));
                    client_text.push_str(&format!("\n{line}"));
                }
                if !heavy.is_empty() {
                    let q = lingot_syntax::diag::json_str;
                    let list = |v: &[String]| v.iter().map(|s| q(s)).collect::<Vec<_>>().join(",");
                    let each: Vec<String> = heavy
                        .iter()
                        .map(|j| {
                            format!(
                                "{{\"page\":{},\"js_bytes\":{},\"js_gzip_bytes\":{},\"modules\":[{}],\"libraries\":[{}]}}",
                                q(&j.page),
                                j.bytes,
                                j.gzip_bytes,
                                list(&j.modules),
                                list(&j.libraries)
                            )
                        })
                        .collect();
                    sheet_json.push_str(&format!(",\"client\":[{}]", each.join(",")));
                    for j in &heavy {
                        client_text.push_str(&format!(
                            "\n  page \"{}\": {} B ({} B gzip) of JavaScript ({})",
                            j.page,
                            j.bytes,
                            j.gzip_bytes,
                            j.names.join(", ")
                        ));
                    }
                }
                // Rapport n° 60, M4 : ce que la politique des pages bloquera
                // dans un module, sans refus.
                let notes = p.client.as_ref().map_or(&[][..], |c| &c.notes[..]);
                if !notes.is_empty() {
                    let q = lingot_syntax::diag::json_str;
                    let each: Vec<String> = notes
                        .iter()
                        .map(|n| {
                            format!(
                                "{{\"file\":{},\"line\":{},\"column\":{},\"message\":{}}}",
                                q(&n.file),
                                n.line,
                                n.column,
                                q(&n.message)
                            )
                        })
                        .collect();
                    sheet_json.push_str(&format!(",\"notes\":[{}]", each.join(",")));
                    for n in notes {
                        client_text.push_str(&format!("\nnote: {}:{}:{}: {}", n.file, n.line, n.column, n.message));
                    }
                }
                // Banc n° 2 (11 décembre 2026) : une vue qui lit une table
                // sans le prédicat que la plupart des autres lui appliquent
                // est rappelée ici, en une ligne chacune. Une note, pas un
                // refus : la vue peut être voulue ; `lingot access` dit le
                // reste.
                if !p.unguarded.is_empty() {
                    let q = lingot_syntax::diag::json_str;
                    let each: Vec<String> = p
                        .unguarded
                        .iter()
                        .map(|u| {
                            format!(
                                "{{\"view\":{},\"table\":{},\"predicate\":{},\"applied_by\":{}{}}}",
                                q(&u.view),
                                q(&u.table),
                                q(&u.predicate),
                                u.by,
                                u.tie.as_ref().map(|t| format!(",\"tie\":{}", q(t))).unwrap_or_default()
                            )
                        })
                        .collect();
                    sheet_json.push_str(&format!(",\"unguarded\":[{}]", each.join(",")));
                    for u in &p.unguarded {
                        client_text.push_str(&format!("\nnote: {}", report::unguarded_note(u)));
                    }
                }
                // Rapport n° 63, m7 : bornes `[extensions]` incohérentes
                // entre elles ; m13 : `unguarded` déclaré sans besoin.
                let mut ext_notes = report::extension_notes(&p);
                ext_notes.extend(report::unneeded_unguarded_notes(&p));
                // 13 décembre 2026 : les vues qui appellent un module par
                // ligne, et le nombre d'appels d'une lecture au plus.
                ext_notes.extend(report::view_call_lines(&p));
                // Banc n° 4 : action `public` sans débit déclaré.
                ext_notes.extend(report::unlimited_public_notes(&p));
                // Rapport n° 70 : débit compté par périodes, `failures` sans
                // objet, borne de suite laissée à l'appelant.
                ext_notes.extend(report::declared_notes(&p));
                if !ext_notes.is_empty() {
                    let each: Vec<String> = ext_notes.iter().map(|n| lingot_syntax::diag::json_str(n)).collect();
                    sheet_json.push_str(&format!(",\"check_notes\":[{}]", each.join(",")));
                    for n in &ext_notes {
                        client_text.push_str(&format!("\nnote: {n}"));
                    }
                }
                // Rapport n° 62, m6 et m7 : le poids des feuilles de
                // l'application liées par la page qui en lie le plus, et
                // les classes de Lingot qu'une feuille redéfinit.
                if let Some((page, bytes, gzip)) = &p.app_css.heaviest_page {
                    sheet_json.push_str(&format!(
                        ",\"app_css_bytes\":{bytes},\"app_css_gzip_bytes\":{gzip},\"app_css_page\":{}",
                        lingot_syntax::diag::json_str(page)
                    ));
                    sheet_text.push_str(&format!(
                        ", application stylesheets at most {bytes} B ({gzip} B gzip) on \"{page}\""
                    ));
                }
                if !p.app_css.notes.is_empty() {
                    let each: Vec<String> = p
                        .app_css
                        .notes
                        .iter()
                        .map(|n| lingot_syntax::diag::json_str(n))
                        .collect();
                    sheet_json.push_str(&format!(",\"css_notes\":[{}]", each.join(",")));
                    for n in &p.app_css.notes {
                        client_text.push_str(&format!("\nnote: {n}"));
                    }
                }
                let sheet_text = sheet_text + &client_text;
                // Modules d'extension : leur empreinte est enregistrée,
                // `lingot serve` ne sert que ceux-là (E0554).
                let modules = match lingot_check::ext::record_lock(Path::new(app), &p) {
                    Ok(n) => n,
                    Err(e) => {
                        eprintln!(
                            "lingot: cannot record the extension modules in `{}`: {e}\n  fix: make the `ext/` folder writable; `lingot serve` refuses a module whose fingerprint is not recorded",
                            lingot_check::ext::LOCK_FILE
                        );
                        return ExitCode::from(2);
                    }
                };
                let sheet_text = match modules {
                    0 => sheet_text,
                    n => {
                        sheet_json.push_str(&format!(",\"extension_modules\":{n}"));
                        format!(
                            "{sheet_text}, {n} extension module(s) recorded in {}",
                            lingot_check::ext::LOCK_FILE
                        )
                    }
                };
                // Issue #15 : les essais déclarés, que `lingot test` joue.
                let (sheet_text, sheet_json) = match p.tests.len() {
                    0 => (sheet_text, sheet_json),
                    n => (
                        format!(", {n} test(s){sheet_text}"),
                        format!(",\"tests\":{n}{sheet_json}"),
                    ),
                };
                if json {
                    println!(
                        "{{\"ok\":true,\"total\":0,\"errors\":[],\"tables\":{},\"views\":{},\"actions\":{},\"pages\":{},\"routes\":{}{sheet_json}}}",
                        tables,
                        p.views.len(),
                        p.declared_actions(),
                        p.pages.len(),
                        p.apis.len()
                    );
                } else {
                    println!(
                        "ok: {} tables{with}, {} views, {} actions, {} pages, {} API routes{sheet_text}",
                        tables,
                        p.views.len(),
                        p.declared_actions(),
                        p.pages.len(),
                        p.apis.len()
                    );
                }
                ExitCode::SUCCESS
            }
            Err(code) => code,
        },
        ["access", app] => match checked(app, json) {
            Ok(p) => {
                if json {
                    println!("{}", report::access_json(&p));
                } else {
                    print!("{}", report::access_text(&p));
                }
                ExitCode::SUCCESS
            }
            Err(code) => code,
        },
        ["explain", app, view] => match checked(app, json) {
            // Une vue, sinon une action de ce nom.
            Ok(p) => match report::explain(&p, view).or_else(|| report::explain_action(&p, view)) {
                Some(e) => {
                    if json {
                        println!("{}", report::explain_json(&e));
                    } else {
                        print!("{}", report::explain_text(&e));
                    }
                    ExitCode::SUCCESS
                }
                None => {
                    let names: Vec<&str> = p.views.iter().map(|v| v.name.as_str()).collect();
                    let actions: Vec<&str> = p
                        .actions
                        .iter()
                        .filter(|a| a.builtin.is_none())
                        .map(|a| a.name.as_str())
                        .collect();
                    eprintln!(
                        "lingot: unknown view or action `{view}`; views: {}; actions: {}",
                        names.join(", "),
                        actions.join(", ")
                    );
                    ExitCode::from(1)
                }
            },
            Err(code) => code,
        },
        ["ext", "new", app, name] => ext::new(app, name),
        ["ext", "build", app, name] => ext::build(app, name),
        ["mcp"] | ["mcp", _] => mcp(&args),
        ["serve", app] => match listen_host(&args, "serve") {
            Ok(host) => serve_on(
                app,
                lingot_web::Mode::Serve,
                args.iter().any(|a| a == "--takeover"),
                host,
            ),
            Err(code) => code,
        },
        ["dev", app] => match listen_host(&args, "dev") {
            Ok(host) => serve_on(app, lingot_web::Mode::Dev, false, host),
            Err(code) => code,
        },
        ["migrate", app] => migrate(app, args.iter().any(|a| a == "--dry-run")),
        ["upgrade", app] => upgrade(app, args.iter().any(|a| a == "--dry-run")),
        ["version"] => version(),
        [] if args.iter().any(|a| a == "--version") => version(),
        ["compact", app] => compact(app),
        ["import", app, dir] if args.iter().any(|a| a == "--dir") => import(app, dir),
        ["export", app, folder] => backup::export(app, folder),
        ["backup", app, file] => backup::backup(app, file, args.iter().any(|a| a == "--skip-damaged")),
        ["restore", app, file] => backup::restore(app, file),
        ["verify-backup", file] => backup::verify(file),
        ["storage", app] => storage(app, "", false),
        ["storage", app, what] => storage(app, what, args.iter().any(|a| a == "--deep")),
        ["monitor", app] => monitor::monitor(app, json),
        ["logs", app] => monitor::logs(app, &args),
        _ => usage(),
    }
}

/// `--port N` ou `--port=N` de `lingot serve` et `lingot dev` (15 décembre
/// 2026) : le port d'écoute de ce lancement, à la place de `[server] port`.
/// Retire l'option de `args`. Deux serveurs de la même source (essais,
/// mesures) n'ont plus à copier l'application pour changer une ligne.
fn take_port(args: &mut Vec<String>) -> Result<Option<u16>, ExitCode> {
    let Some(at) = args.iter().position(|a| a == "--port" || a.starts_with("--port=")) else {
        return Ok(None);
    };
    let (value, taken) = match args[at].strip_prefix("--port=") {
        Some(v) => (Some(v.to_string()), 1),
        None => (args.get(at + 1).cloned(), 2),
    };
    let serves = matches!(args.first().map(String::as_str), Some("serve" | "dev"));
    match value.as_deref().map(str::parse::<u16>) {
        Some(Ok(port)) if port > 0 && serves => {
            args.drain(at..at + taken);
            Ok(Some(port))
        }
        _ if !serves => {
            eprintln!(
                "lingot: error[bad_argument]: `--port` is an option of `lingot serve` and `lingot dev` only\n  fix: write `lingot serve <app> --port 8081`; every other command reads `[server] port` and `[data] path` from lingot.toml"
            );
            Err(ExitCode::from(2))
        }
        _ => {
            eprintln!(
                "lingot: error[bad_argument]: `--port` takes a port number between 1 and 65535, found `{}`\n  fix: write `lingot serve <app> --port 8081` (or `--port=8081`); without the option the server listens on `[server] port` of lingot.toml",
                value.unwrap_or_default()
            );
            Err(ExitCode::from(2))
        }
    }
}

/// `lingot serve` et `lingot dev`. `takeover` : prendre la main sur le
/// serveur en marche de la même base, sans coupure (aussi lancé par ce
/// serveur au signal SIGUSR2).
/// `lingot mcp [--lang en]` (#16) : `--lang en` ou `--lang=en` ; le
/// découpage commun retire les mots en `--`, la langue se lit donc ici sur
/// les arguments bruts.
fn mcp(args: &[String]) -> ExitCode {
    let rest: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    let lang = match rest.as_slice() {
        [] => Some("fr"),
        ["--lang", l] => Some(*l),
        [one] => one.strip_prefix("--lang="),
        _ => None,
    };
    match lang.and_then(lingot_mcp::resources::Lang::parse) {
        Some(l) => {
            lingot_mcp::run(l);
            ExitCode::SUCCESS
        }
        None => {
            eprintln!(
                "error: `lingot mcp {}` is not understood\n  fix: write `lingot mcp --lang en`, or `lingot mcp` for French (the default)",
                rest.join(" ")
            );
            ExitCode::from(2)
        }
    }
}

/// `--host=<adresse>` de `lingot dev` (rapport n° 62, G1) et de `lingot
/// serve` (30 décembre 2026, retour du site zockerfux). `lingot dev`
/// n'écoute que la boucle locale et `--host=0.0.0.0` l'ouvre au réseau ;
/// `lingot serve` écoute toutes les adresses IPv4 et `--host=127.0.0.1`
/// le garde derrière un mandataire de la même machine. Une adresse IPv4 ou
/// IPv6 (`--host=::1`).
fn listen_host(args: &[String], cmd: &str) -> Result<Option<std::net::IpAddr>, ExitCode> {
    let mut host = None;
    for a in args.iter().filter(|a| a.starts_with("--")) {
        if cmd == "serve" && a == "--takeover" {
            continue;
        }
        match a.strip_prefix("--host=").map(|v| v.parse::<std::net::IpAddr>()) {
            Some(Ok(ip)) => host = Some(ip),
            _ => {
                let fix = if cmd == "dev" {
                    "`lingot dev <app>` listens on 127.0.0.1 only; `lingot dev <app> --host=0.0.0.0` listens on every IPv4 address of the machine (or `--host=<address of one interface>`)"
                } else {
                    "`lingot serve <app>` listens on every IPv4 address; `lingot serve <app> --host=127.0.0.1` listens on the loopback only, behind a proxy of the same machine (or `--host=<address of one interface>`, `--host=::` for IPv6); other options: `--port <port>`, `--takeover`"
                };
                eprintln!("lingot: error[bad_argument]: `{a}` is not an option of `lingot {cmd}`\n  fix: {fix}");
                return Err(ExitCode::from(2));
            }
        }
    }
    Ok(host)
}

fn serve_on(app: &str, mode: lingot_web::Mode, takeover: bool, host: Option<std::net::IpAddr>) -> ExitCode {
    match lingot_web::run_on(Path::new(app), mode, takeover, host) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("lingot: {e}");
            ExitCode::from(1)
        }
    }
}

/// `lingot compact <app>` (rapport n° 67, m7) : serveur arrêté, rend au
/// système les pages libres du fichier de données. Une ligne réécrite laisse
/// sa version d'avant en pages libres, que redb réemploie sans jamais
/// raccourcir le fichier : après des réécritures de valeurs larges
/// (`max_bytes`), il pèse plusieurs fois ses données.
fn compact(app: &str) -> ExitCode {
    let started = std::time::Instant::now();
    let program = match lingot_web::load_program(Path::new(app)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    // Rapport n° 68 (m2) : sans fichier, rien à compacter. Ouvrir la base
    // la créerait, vide, et la commande annoncerait un succès. `[data] path`
    // se lit depuis le dossier de lancement, pas depuis celui de
    // l'application : l'erreur le rappelle.
    let data = Path::new(&program.config.data_path);
    if !data.is_file() {
        let cwd = std::env::current_dir()
            .map(|d| d.display().to_string())
            .unwrap_or_else(|_| ".".into());
        eprintln!(
            "lingot: error[no_data_file]: there is no data file `{}` to compact (looked for from `{cwd}`); nothing was created\n  fix: `[data] path` is read from the directory the command runs in: run `lingot compact {app}` from the directory `lingot serve` runs in",
            data.display()
        );
        return ExitCode::from(1);
    }
    // Le verrou de service : un serveur qui tient la base fait refuser la
    // commande avant qu'elle ne l'ouvre.
    let _lock = match lingot_web::data_lock(&program) {
        Ok(l) => l,
        Err(e) if e.contains("\n  fix: ") => {
            eprintln!("lingot: {e}");
            return ExitCode::from(1);
        }
        Err(e) => {
            eprintln!("lingot: {e}\n  fix: stop the server, run `lingot compact {app}`, start it again");
            return ExitCode::from(1);
        }
    };
    let store = match lingot_web::open_store(&program) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("lingot: {e}");
            return ExitCode::from(1);
        }
    };
    let size = || std::fs::metadata(data).map(|m| m.len()).unwrap_or(0);
    let before = size();
    if let Err(e) = store.compact() {
        eprintln!(
            "lingot: error[compact]: the data file was not compacted: {e}\n  fix: nothing is lost; check the free space of the disk (a compaction rewrites pages), then run `lingot compact {app}` again"
        );
        return ExitCode::from(1);
    }
    drop(store);
    let after = size();
    println!(
        "data file `{}`: {before} bytes before, {after} after ({} freed), in {:.2} s",
        data.display(),
        before.saturating_sub(after),
        started.elapsed().as_secs_f64()
    );
    ExitCode::SUCCESS
}

/// `lingot migrate <app> [--dry-run]` : affiche le plan qui mène la base au
/// schéma de la source, et l'applique. `--dry-run` déroule le plan sur les
/// lignes sans rien écrire. Interrompue par SIGTERM ou SIGINT avant sa
/// validation, la commande n'a rien écrit : elle le dit et sort avec le code
/// 143 ou 130.
fn migrate(app: &str, dry_run: bool) -> ExitCode {
    let started = std::time::Instant::now();
    // SIGTERM ou SIGINT avant la validation : rien n'est écrit, et la
    // commande le dit.
    let interrupt = lingot_web::Interrupt::watch();
    let program = match lingot_web::load_program(Path::new(app)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    // Le verrou de service d'abord (rapport n° 55, G1) : tenu par un serveur
    // ou une passation, la commande refuse sans ouvrir la base.
    // Déclaré avant la base : lâché après sa fermeture.
    let _lock = match lingot_web::data_lock(&program) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("lingot: {e}");
            return ExitCode::from(1);
        }
    };
    let store = match lingot_web::open_store(&program) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("lingot: {e}");
            return ExitCode::from(1);
        }
    };
    let mode = if dry_run {
        lingot_web::SchemaMode::DryRun
    } else {
        lingot_web::SchemaMode::Apply
    };
    let seconds = |started: std::time::Instant| started.elapsed().as_secs_f64();
    // Les fichiers qu'une base d'avant le magasin d'objets garde encore
    // (10 décembre 2026) : une ligne du plan, puis le déplacement, après le
    // schéma.
    let legacy = match store.read().and_then(|r| lingot_store::objects::usage(&r)) {
        Ok(u) => u.legacy,
        Err(e) => {
            eprintln!("lingot: {e}");
            return ExitCode::from(1);
        }
    };
    match lingot_web::migrate_schema_gated(&store, &program, mode, &|| interrupt.committing()) {
        Ok(mut done) => {
            if legacy > 0 {
                done.plan.push(format!(
                    "move {legacy} file(s) from the data file to the object store ({})",
                    store.objects().describe()
                ));
            }
            for line in &done.plan {
                println!("{line}");
            }
            if legacy > 0 && !dry_run {
                let data = Path::new(&program.config.data_path);
                let before = std::fs::metadata(data).map(|m| m.len()).unwrap_or(0);
                let objects = store.objects();
                // Par paquets durables : un signal ne coupe plus la commande,
                // qui finit le déplacement (une reprise le finirait aussi).
                interrupt.committing();
                let moved = lingot_store::objects::migrate_legacy(&store, &*objects, 256, &|| false);
                match moved {
                    Ok(m) => {
                        if let Err(e) = store.compact() {
                            eprintln!("lingot: files moved, but the data file was not compacted: {e}");
                        }
                        let after = std::fs::metadata(data).map(|m| m.len()).unwrap_or(0);
                        println!(
                            "moved {} file(s), {} bytes, to the object store; data file: {before} bytes before, {after} after",
                            m.files, m.bytes
                        );
                        if m.files < legacy {
                            eprintln!("lingot: interrupted: run `lingot migrate` again to move the other files");
                            return ExitCode::from(1);
                        }
                    }
                    Err(e) => {
                        eprintln!(
                            "lingot: error[storage_migrate]: cannot move the files to the object store: {e}\n  fix: check that the store is writable, then run `lingot migrate` again: the files moved so far stay moved"
                        );
                        return ExitCode::from(1);
                    }
                }
            }
            if done.plan.is_empty() {
                println!("nothing to migrate: the data file has the schema of the source");
            } else if dry_run {
                println!("dry run: checked in {:.2} s, nothing written", seconds(started));
            } else {
                println!("migrated in {:.2} s", seconds(started));
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            for line in &e.plan {
                println!("{line}");
            }
            eprintln!("lingot: migration refused, nothing written: {e}");
            ExitCode::from(1)
        }
    }
}

/// `lingot storage <app> [gc|verify|recount] [--deep]` : l'état du magasin
/// d'objets, son ramasse-miettes, son contrôle. Serveur arrêté (le verrou de
/// service est pris) ; un serveur en marche ramasse lui-même, toutes les
/// heures.
fn storage(app: &str, what: &str, deep: bool) -> ExitCode {
    let run = || -> Result<bool, String> {
        let program = lingot_web::load_program(Path::new(app))?;
        // Rapport n° 63, m2 : `[data] path` se lit depuis le dossier
        // courant. Lancée d'ailleurs, la commande créait une base vide et
        // annonçait « 0 file reference(s) » : elle ne crée plus rien.
        let data = Path::new(&program.config.data_path);
        if !data.is_file() {
            let here = std::env::current_dir().map_or_else(|_| ".".to_string(), |d| d.display().to_string());
            return Err(format!(
                "error[no_data_file]: no data file `{}` from the current folder `{here}`\n  fix: `[data] path` in lingot.toml is read from the current folder: run `lingot storage` from the folder where `lingot serve` runs; nothing was created",
                data.display()
            ));
        }
        let _lock = lingot_web::data_lock(&program)?;
        // L'usage se lit dans la base : les clés d'un seau ne sont exigées
        // que pour ce qui lui parle (`gc`, `verify`).
        let (store, keyed) = if what.is_empty() {
            match lingot_web::open_store(&program) {
                Ok(s) => (s, true),
                Err(_) => (lingot_web::open_store_unkeyed(&program)?, false),
            }
        } else {
            (lingot_web::open_store(&program)?, true)
        };
        let objects = store.objects();
        match what {
            "" => {
                let r = store.read().map_err(|e| e.to_string())?;
                let u = lingot_store::objects::usage(&r).map_err(|e| e.to_string())?;
                let q = store.quota();
                println!("store: {}", objects.describe());
                println!(
                    "{} file reference(s), {} distinct object(s), {} bytes",
                    u.refs, u.objects, u.bytes
                );
                if u.legacy > 0 {
                    println!(
                        "{} file(s) still in the data file: run `lingot migrate {app}`",
                        u.legacy
                    );
                }
                // Rapport n° 63, G1 et m2 : ce que le magasin porte en plus,
                // lu dans le magasin. Sans cette ligne, un disque plein se
                // lisait « 4,5 Mo ».
                if keyed {
                    match lingot_store::objects::unreferenced(&r, &*objects) {
                        Ok(x) => println!(
                            "{} object(s) in the store attached to no row, {} bytes{}",
                            x.objects,
                            x.bytes,
                            if x.objects > 0 {
                                format!(
                                    ": left by a server stopped abruptly; `lingot storage {app} gc` removes those older than one hour"
                                )
                            } else {
                                String::new()
                            }
                        ),
                        Err(e) => println!("objects attached to no row: not counted ({e})"),
                    }
                } else {
                    println!("objects attached to no row: not counted (the bucket keys are not in the environment)");
                }
                // Rapport n° 61, G1 : les lignes ci-dessus viennent de la
                // base ; le préfixe d'attente du seau se lit dans le seau.
                if let Some(d) = objects.direct() {
                    match d.pending_usage() {
                        Ok((n, bytes)) if keyed => println!(
                            "pending uploads in the bucket (not attached to any row): {n} object(s), {bytes} bytes; `lingot storage {app} gc` removes them"
                        ),
                        Ok(_) | Err(_) if !keyed => println!(
                            "pending uploads in the bucket: not counted (the bucket keys are not in the environment)"
                        ),
                        Ok(_) => {}
                        Err(e) => println!("pending uploads in the bucket: not counted ({e})"),
                    }
                }
                let limit = |v: Option<u64>| v.map_or("none".to_string(), |n| format!("{n} bytes"));
                println!(
                    "quota: {} for the application, {} per account",
                    limit(q.max_bytes),
                    limit(q.max_account_bytes)
                );
                Ok(true)
            }
            "gc" => {
                let c = lingot_store::objects::collect(
                    &store,
                    &*objects,
                    &store.inflight(),
                    lingot_store::objects::GC_GRACE,
                    std::time::SystemTime::now(),
                )
                .map_err(|e| e.to_string())?;
                // Rapport n° 61, G1 : serveur arrêté, aucun envoi direct
                // n'est en cours ; tout le préfixe d'attente est un reste.
                let swept = match objects.direct() {
                    Some(d) => d.sweep_pending(&|_| false).map_err(|e| e.to_string())?,
                    None => 0,
                };
                println!(
                    "{} object(s) seen, {} unreferenced removed, {} kept (younger than one hour), {} abandoned upload(s) removed",
                    c.seen,
                    c.deleted,
                    c.kept,
                    c.spools + swept
                );
                // Rapport n° 63, m2 : parmi ceux qui restent, ceux qu'aucune
                // ligne ne référence.
                let r = store.read().map_err(|e| e.to_string())?;
                let left = lingot_store::objects::unreferenced(&r, &*objects).map_err(|e| e.to_string())?;
                if left.objects > 0 {
                    println!(
                        "{} of the kept object(s) are attached to no row ({} bytes): they are removed once older than one hour",
                        left.objects, left.bytes
                    );
                }
                Ok(true)
            }
            "verify" => {
                let r = store.read().map_err(|e| e.to_string())?;
                // Rapport n° 76, m2 : les index comptés, recomptés depuis les
                // lignes.
                let mut counted = 0usize;
                let mut wrong = 0usize;
                for t in &program.schema.tables {
                    for idx in &t.counts {
                        counted += 1;
                        if let Some(why) = lingot_store::counts::verify(&r, t, idx).map_err(|e| e.to_string())? {
                            wrong += 1;
                            eprintln!("lingot: {why}");
                        }
                    }
                }
                if wrong > 0 {
                    eprintln!("  fix: `lingot storage {app} recount` recounts them from the rows (server stopped)");
                }
                if counted > 0 {
                    println!("{counted} counted index(es) checked, {wrong} wrong");
                }
                let (n, damaged) = lingot_store::objects::verify(&r, &*objects, deep).map_err(|e| e.to_string())?;
                // Rapport n° 59, M2 : la table et la ligne de chaque objet,
                // pour que l'exploitant sache quoi restaurer ou retirer.
                let shas: Vec<_> = damaged.iter().map(|d| d.sha).collect();
                let holders = lingot_store::objects::holders(&r, &program.schema, &shas).map_err(|e| e.to_string())?;
                for d in &damaged {
                    eprintln!(
                        "lingot: object {} is {}{}",
                        lingot_store::objects::hex(&d.sha),
                        if d.missing {
                            "missing"
                        } else {
                            "damaged (size or SHA-256 differs)"
                        },
                        backup::held_by(holders.get(&d.sha).map_or(&[][..], |h| h.as_slice()))
                    );
                }
                if !damaged.is_empty() {
                    eprintln!(
                        "  fix: `lingot restore {app} <backup>` of an earlier backup puts a damaged object back; `lingot backup {app} <file> --skip-damaged` writes a backup without it"
                    );
                }
                println!(
                    "{n} object(s) checked{}, {} damaged",
                    if deep {
                        " (SHA-256 recomputed)"
                    } else {
                        " (presence and size)"
                    },
                    damaged.len()
                );
                Ok(damaged.is_empty() && wrong == 0)
            }
            "recount" => {
                let n = store
                    .write(true, |w| -> Result<usize, lingot_store::StoreError> {
                        let mut n = 0;
                        for t in &program.schema.tables {
                            n += lingot_store::counts::recount(w, t)?;
                        }
                        Ok(n)
                    })
                    .map_err(|e| e.to_string())?;
                println!("{n} counted index(es) recounted from the rows");
                Ok(true)
            }
            _ => Err(format!(
                "unknown storage command `{what}`: use `gc`, `verify` or `recount`"
            )),
        }
    };
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("lingot: {e}");
            ExitCode::from(1)
        }
    }
}

/// Hache les mots de passe d'un import, répartis sur tous les cœurs.
fn hash_all(passwords: &[String]) -> Vec<String> {
    hash_all_with(passwords, lingot_exec::auth::hash_password)
}

/// Comme `hash_all`, au coût réduit d'un import déclaré (`[auth]
/// import_password_cost = "reduced"`).
fn hash_all_reduced(passwords: &[String]) -> Vec<String> {
    hash_all_with(passwords, lingot_exec::auth::hash_password_for_import)
}

fn hash_all_with(passwords: &[String], hash: fn(&str) -> String) -> Vec<String> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let chunk = passwords.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        let handles: Vec<_> = passwords
            .chunks(chunk)
            .map(|part| s.spawn(move || part.iter().map(|p| hash(p)).collect::<Vec<_>>()))
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    })
}

/// Un import fini : lignes par table, mots de passe hachés et secondes
/// passées à les hacher, et vrai si ce fut au coût réduit.
type Imported = (Vec<(String, u64)>, (usize, f64), bool);

fn import(app: &str, dir: &str) -> ExitCode {
    let started = std::time::Instant::now();
    let run = || -> Result<Imported, String> {
        let program = lingot_web::load_program(Path::new(app))?;
        // Le verrou de service (rapport n° 55, G1) : jamais d'import dans
        // une base servie, même pendant une passation. Un serveur qui
        // s'arrête est attendu (banc n° 2).
        let _lock = lingot_web::data_lock_within(&program, lingot_web::LOCK_PATIENCE)?;
        let store = lingot_web::open_store(&program)?;
        lingot_web::sync_schema(&store, &program, false)?;
        // Les mots de passe : au coût nominal, sauf import déclaré à coût
        // réduit (15 décembre 2026). Le temps passé se dit, avec la ligne à
        // écrire quand il pèse.
        let reduced = program.config.import_reduced_cost;
        let hashed = std::cell::Cell::new((0usize, 0f64));
        let hash = |passwords: &[String]| {
            let at = std::time::Instant::now();
            let out = if reduced {
                hash_all_reduced(passwords)
            } else {
                hash_all(passwords)
            };
            let (n, secs) = hashed.get();
            hashed.set((n + passwords.len(), secs + at.elapsed().as_secs_f64()));
            out
        };
        let stats = lingot_store::import::import_dir_limited(
            &store,
            &program.schema,
            Path::new(dir),
            &hash,
            program.config.max_file_bytes,
        )
        .map_err(|e| e.to_string())?;
        // L'import libère des pages au fil des index, et le fichier grandit par
        // paliers : la fin libre se rend. Les pages, elles, sortent pleines de
        // `put_run` ; les retasser comme `lingot compact` prenait un tiers de
        // l'import pour 1 % de place (#47).
        if let Err(e) = store.trim() {
            eprintln!("lingot: imported, but the data file was not compacted: {e}");
        }
        Ok((stats, hashed.get(), reduced))
    };
    match run() {
        Ok((stats, (passwords, secs), reduced)) => {
            for (table, rows) in &stats {
                println!("{table}: {rows} rows");
            }
            if passwords > 0 && reduced {
                println!(
                    "{passwords} passwords hashed at the reduced import cost in {secs:.1} s (`[auth] import_password_cost = \"reduced\"`): each is hashed again at full cost at the first successful login of its account"
                );
            } else if passwords > 0 {
                println!("{passwords} passwords hashed at full cost in {secs:.1} s");
                if secs >= 5.0 {
                    println!(
                        "note: hashing took {secs:.0} s of this import; add `import_password_cost = \"reduced\"` under `[auth]` in lingot.toml to hash imported passwords about 40 times faster: an imported hash is then cheaper to guess for whoever steals the data file, until the first successful login of its account replaces it by a full-cost hash (`lingot access` lists the setting)"
                    );
                }
            }
            println!("imported in {:.1} s", started.elapsed().as_secs_f64());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("lingot: {e}");
            ExitCode::from(1)
        }
    }
}

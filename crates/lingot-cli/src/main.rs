//! Binaire `lingot`.

mod backup;
mod monitor;

use lingot_check::{check_dir, report};
use std::path::Path;
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  lingot check <app> [--json]\n  lingot explain <app> <view|action> [--json]\n  lingot access <app> [--json]\n  lingot dev <app>\n  lingot serve <app> [--takeover]\n  lingot migrate <app> [--dry-run]\n  lingot import <app> --dir <folder>\n  lingot export <app> <folder>\n  lingot backup <app> <file>\n  lingot restore <app> <file>\n  lingot verify-backup <file>\n  lingot monitor <app> [--json]\n  lingot logs <app> [--follow] [--json] [--level=warn] [--kind=request|job|server] [--route=..] [--status=5xx] [--since=1h] [--id=..] [--q=..] [--limit=50]\n  lingot mcp"
    );
    ExitCode::from(2)
}

/// Vérifie l'application ; imprime les erreurs. Rend le programme s'il est valide.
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
                let errs: Vec<String> = res.errors.iter().map(|e| e.to_json()).collect();
                println!(
                    "{{\"ok\":false,\"total\":{},\"errors\":[{}]}}",
                    errs.len(),
                    errs.join(",")
                );
            } else {
                for e in &res.errors {
                    eprintln!("{}\n", e.to_text());
                }
                eprintln!("{} error(s)", res.errors.len());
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
    let json = args.iter().any(|a| a == "--json");
    let pos: Vec<&str> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .map(|s| s.as_str())
        .collect();
    match pos.as_slice() {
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
        ["mcp"] => {
            lingot_mcp::run();
            ExitCode::SUCCESS
        }
        ["serve", app] => serve(app, lingot_web::Mode::Serve, args.iter().any(|a| a == "--takeover")),
        ["dev", app] => serve(app, lingot_web::Mode::Dev, false),
        ["migrate", app] => migrate(app, args.iter().any(|a| a == "--dry-run")),
        ["import", app, dir] if args.iter().any(|a| a == "--dir") => import(app, dir),
        ["export", app, folder] => backup::export(app, folder),
        ["backup", app, file] => backup::backup(app, file),
        ["restore", app, file] => backup::restore(app, file),
        ["verify-backup", file] => backup::verify(file),
        ["monitor", app] => monitor::monitor(app, json),
        ["logs", app] => monitor::logs(app, &args),
        _ => usage(),
    }
}

/// `lingot serve` et `lingot dev`. `takeover` : prendre la main sur le
/// serveur en marche de la même base, sans coupure (aussi lancé par ce
/// serveur au signal SIGUSR2).
fn serve(app: &str, mode: lingot_web::Mode, takeover: bool) -> ExitCode {
    match lingot_web::run_with(Path::new(app), mode, takeover) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("lingot: {e}");
            ExitCode::from(1)
        }
    }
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
    match lingot_web::migrate_schema_gated(&store, &program, mode, &|| interrupt.committing()) {
        Ok(done) => {
            for line in &done.plan {
                println!("{line}");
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

/// Hache les mots de passe d'un import, répartis sur tous les cœurs.
fn hash_all(passwords: &[String]) -> Vec<String> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let chunk = passwords.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        let handles: Vec<_> = passwords
            .chunks(chunk)
            .map(|part| {
                s.spawn(move || {
                    part.iter()
                        .map(|p| lingot_exec::auth::hash_password(p))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    })
}

fn import(app: &str, dir: &str) -> ExitCode {
    let started = std::time::Instant::now();
    let run = || -> Result<Vec<(String, u64)>, String> {
        let program = lingot_web::load_program(Path::new(app))?;
        // Le verrou de service (rapport n° 55, G1) : jamais d'import dans
        // une base servie, même pendant une passation.
        let _lock = lingot_web::data_lock(&program)?;
        let store = lingot_web::open_store(&program)?;
        lingot_web::sync_schema(&store, &program, false)?;
        lingot_store::import::import_dir_limited(
            &store,
            &program.schema,
            Path::new(dir),
            &hash_all,
            program.config.max_file_bytes,
        )
        .map_err(|e| e.to_string())
    };
    match run() {
        Ok(stats) => {
            for (table, rows) in &stats {
                println!("{table}: {rows} rows");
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

//! Binaire `lingot`.

use lingot_check::{check_dir, report};
use std::path::Path;
use std::process::ExitCode;

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  lingot check <app> [--json]\n  lingot explain <app> <view> [--json]\n  lingot access <app> [--json]\n  lingot dev <app>\n  lingot serve <app>\n  lingot import <app> --dir <folder>\n  lingot mcp"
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
    let json = args.iter().any(|a| a == "--json");
    let pos: Vec<&str> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .map(|s| s.as_str())
        .collect();
    match pos.as_slice() {
        ["check", app] => match checked(app, json) {
            Ok(p) => {
                if json {
                    println!("{{\"ok\":true,\"total\":0,\"errors\":[]}}");
                } else {
                    println!(
                        "ok: {} tables, {} views, {} actions, {} pages, {} API routes",
                        p.schema.tables.len() - 1,
                        p.views.len(),
                        p.actions.len() - 4,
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
            Ok(p) => match report::explain(&p, view) {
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
                    eprintln!("lingot: unknown view `{view}`; views: {}", names.join(", "));
                    ExitCode::from(1)
                }
            },
            Err(code) => code,
        },
        _ => usage(),
    }
}

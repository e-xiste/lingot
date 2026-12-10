//! Modules client déclarés (10 décembre 2026).
//!
//! Une application livre son propre JavaScript sous une seule forme : un
//! fichier `client/<nom>.js` (module ES, une fonction par défaut) et, dans
//! un gabarit, un hôte `lingot-module="<nom>"`. Lingot sert le fichier sous
//! un nom à empreinte, aux seules pages qui portent l'hôte.
//!
//! - Chaque hôte nomme un fichier (E0540) ; chaque fichier est nommé par un
//!   hôte, porte un nom de module et un `export default` (E0541).
//! - Un module est un seul fichier, sans `import`, `eval` ni `new
//!   Function` : la politique des pages (`script-src 'self'`) refuserait le
//!   code tiers, et l'adresse à empreinte casserait un import relatif
//!   (E0547).
//! - `lingot-data` et `lingot-actions` sont jugés avec la page
//!   (`pages.rs` : E0542, E0543).

use crate::ir::{ClientAssets, Script};
use lingot_syntax::template::Template;
use lingot_syntax::{Diagnostic, Span};
use lingot_ui::sheet::fnv1a;
use std::collections::HashMap;

/// Préfixe des modules de l'application.
pub const MODULE_PREFIX: &str = "/_lingot/client/";
/// Taille d'un module : 1 Mio au plus ; 32 modules au plus.
pub const MODULE_MAX_BYTES: usize = 1 << 20;
pub const MODULE_MAX_FILES: usize = 32;

/// Nom d'un module : celui d'un identifiant du langage.
pub fn is_name(s: &str) -> bool {
    s.len() <= 40
        && s.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Ce que la politique des pages refuserait à l'exécution, trouvé ici :
/// (ce qui est écrit, pourquoi).
fn forbidden(js: &str) -> Option<(&'static str, &'static str)> {
    for (needle, what) in [
        ("eval(", "`eval`"),
        ("new Function", "`new Function`"),
        ("import(", "a dynamic `import()`"),
    ] {
        if js.contains(needle) {
            return Some((needle, what));
        }
    }
    for line in js.lines() {
        let l = line.trim_start();
        let import = l
            .strip_prefix("import")
            .is_some_and(|r| r.starts_with([' ', '{', '"', '\'', '*']));
        let reexport = l.starts_with("export ") && (l.contains(" from \"") || l.contains(" from '"));
        if import || reexport {
            return Some(("import", "an `import`"));
        }
    }
    None
}

/// Juge les fichiers de `client/` contre les hôtes des gabarits et prépare
/// ce que le serveur sert. `None` sans hôte ni fichier.
pub fn assets(
    client: &[(String, Vec<u8>)],
    templates: &HashMap<String, (Template, u32)>,
    files: &[String],
    errs: &mut Vec<Diagnostic>,
) -> Option<ClientAssets> {
    let before = errs.len();
    let mut refuse = |code: &'static str, name: &str, msg: String, fix: String| {
        errs.push(Diagnostic::new(
            code,
            &format!("client/{name}"),
            Span::new(0, 1, 1),
            msg,
            fix,
        ));
    };
    let mut names: Vec<&String> = templates.keys().collect();
    names.sort();
    let used = |module: &str| {
        templates
            .values()
            .any(|(t, _)| t.modules.iter().any(|m| m.name == module))
    };
    let mut modules: Vec<Script> = Vec::new();
    if client.len() > MODULE_MAX_FILES {
        refuse(
            "E0541",
            "",
            format!("`client/` holds {} files, more than {MODULE_MAX_FILES}", client.len()),
            "keep one file per module a template names with `lingot-module`".into(),
        );
    }
    for (file, body) in client.iter().take(MODULE_MAX_FILES) {
        let stem = file.strip_suffix(".js");
        let Some(name) = stem.filter(|s| is_name(s)) else {
            refuse(
                "E0541",
                file,
                if file.ends_with('/') || file.ends_with('@') {
                    format!("`client/{}` is not a file", file.trim_end_matches(['/', '@']))
                } else {
                    format!("`client/{file}` is not named like a module")
                },
                "a client module is one file `client/<name>.js`, its name in lowercase letters, digits and `_` (40 at most), starting with a letter: `client/chart.js`, named by `<div lingot-module=\"chart\">`; no folder, no other file".into(),
            );
            continue;
        };
        let Ok(js) = std::str::from_utf8(body) else {
            refuse(
                "E0541",
                file,
                format!("`client/{file}` is not valid UTF-8"),
                "save the module as UTF-8 text".into(),
            );
            continue;
        };
        if body.len() > MODULE_MAX_BYTES {
            refuse(
                "E0541",
                file,
                format!("`client/{file}` weighs more than {MODULE_MAX_BYTES} bytes"),
                "a module is at most 1 MiB: ship the minified build of a library, or split the behavior between two modules".into(),
            );
            continue;
        }
        if !js.contains("export default") {
            refuse(
                "E0541",
                file,
                format!("`client/{file}` has no default export"),
                format!(
                    "export one function, called once per host: `export default function (host, data, lingot) {{ ... }}`; `host` is the element that carries `lingot-module=\"{name}\"`, `data` the JSON of its `lingot-data` load, `lingot.read(params)` reads that load again, `lingot.act(action, params)` calls an action of `lingot-actions`"
                ),
            );
            continue;
        }
        if let Some((_, what)) = forbidden(js) {
            refuse(
                "E0547",
                file,
                format!("`client/{file}` uses {what}"),
                "a client module is one self-contained file: the page policy (`script-src 'self'`, no `unsafe-eval`) blocks `eval` and `new Function`, and a module is served under a hashed name that a relative `import` cannot follow; paste the code the module needs into the file (a bundled, minified library is fine)".into(),
            );
            continue;
        }
        if !used(name) {
            refuse(
                "E0541",
                file,
                format!("module `{name}` is used by no template"),
                format!(
                    "name it on the element it drives, `<div lingot-module=\"{name}\">...</div>`, or delete `client/{file}`: Lingot serves a module only to the pages that hold its host"
                ),
            );
            continue;
        }
        let hash = format!("{:016x}", fnv1a(body));
        modules.push(Script {
            name: name.to_string(),
            class: String::new(),
            path: format!("{MODULE_PREFIX}{name}.{hash}.js"),
            gzip: lingot_ui::gzip::gzip(body),
            js: body.clone(),
            etag: format!("\"{hash}\""),
        });
    }
    let known: Vec<String> = client
        .iter()
        .filter_map(|(f, _)| f.strip_suffix(".js").filter(|s| is_name(s)))
        .map(|n| format!("`{n}`"))
        .collect();
    let mut any = false;
    for name in names {
        let (t, f) = &templates[name];
        for m in &t.modules {
            any = true;
            if client
                .iter()
                .any(|(file, _)| file.strip_suffix(".js") == Some(m.name.as_str()))
            {
                continue;
            }
            errs.push(Diagnostic::new(
                "E0540",
                files.get(*f as usize).map_or("", |s| s.as_str()),
                m.span,
                format!("`lingot-module=\"{}\"` names no file of `client/`", m.name),
                if known.is_empty() {
                    format!("create `client/{}.js`, an ES module: `export default function (host, data, lingot) {{ ... }}`", m.name)
                } else {
                    format!("create `client/{}.js` (`export default function (host, data, lingot) {{ ... }}`), or name a module that exists: {}", m.name, known.join(", "))
                },
            ));
        }
    }
    if errs.len() > before || !any {
        return None;
    }
    let loader = lingot_ui::scripts::CLIENT.as_bytes().to_vec();
    let hash = format!("{:016x}", fnv1a(&loader));
    Some(ClientAssets {
        loader: Script {
            name: "client".into(),
            class: String::new(),
            path: format!("/_lingot/client.{hash}.js"),
            gzip: lingot_ui::gzip::gzip(&loader),
            js: loader,
            etag: format!("\"{hash}\""),
        },
        modules,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_forbidden_code() {
        assert!(is_name("chart") && is_name("a_2"));
        assert!(!is_name("Chart") && !is_name("2a") && !is_name("a-b") && !is_name(""));
        assert_eq!(forbidden("export default function () {}"), None);
        assert_eq!(forbidden("x = eval(y)").map(|f| f.1), Some("`eval`"));
        assert_eq!(forbidden("import x from \"./x.js\";").map(|f| f.1), Some("an `import`"));
        assert_eq!(forbidden("  import{a}from'./a.js'").map(|f| f.1), Some("an `import`"));
        assert_eq!(
            forbidden("export { a } from './a.js'").map(|f| f.1),
            Some("an `import`")
        );
        assert_eq!(
            forbidden("const m = await import(u)").map(|f| f.1),
            Some("a dynamic `import()`")
        );
        // Un mot qui commence par `import` n'en est pas un.
        assert_eq!(forbidden("important = 1; // import nothing"), None);
    }
}

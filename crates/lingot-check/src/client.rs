//! Modules client déclarés (10 décembre 2026).
//!
//! Une application livre son propre JavaScript sous une seule forme : un
//! fichier `client/<nom>.js` (module ES, une fonction par défaut) et, dans
//! un gabarit, un hôte `lingot-module="<nom>"`. Lingot sert le fichier sous
//! un nom à empreinte, aux seules pages qui portent l'hôte.
//!
//! - Chaque hôte nomme un fichier (E0540) ; chaque fichier est nommé par un
//!   hôte, porte un nom de module et un `export default` (E0541).
//! - Un module est un seul fichier : un `import` d'un autre fichier ne
//!   peut pas aboutir (adresse à empreinte, politique `script-src 'self'`),
//!   il est refusé (E0547). Rapport n° 60, M4 : le fichier est lu comme du
//!   JavaScript (commentaires, chaînes, gabarits et expressions régulières
//!   sautés), plus comme un texte ; `eval`, `Function(...)` et `import()`
//!   ne sont plus refusés (une bibliothèque éprouvée en contient sans les
//!   exécuter, et la politique des pages les bloque de toute façon) : ils
//!   donnent une note, avec leur position.
//! - `lingot-data` et `lingot-actions` sont jugés avec la page
//!   (`pages.rs` : E0542, E0543).

use crate::ir::{ClientAssets, ClientNote, Script};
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

/// Un mot ou un signe du code d'un module, hors commentaires.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tok<'a> {
    Word(&'a str),
    /// Chaîne, gabarit sans `${`, nombre ou expression régulière.
    Value,
    /// Chaîne entre guillemets ou apostrophes.
    Str,
    Sign(u8),
}

/// Ce que la lecture d'un module a trouvé.
#[derive(Debug, Default, PartialEq, Eq)]
struct Read {
    /// La lecture est allée au bout sans se perdre (chaîne ou commentaire
    /// jamais fermés) : sinon rien n'est refusé sur sa foi.
    sure: bool,
    /// `export default`, ou `export { f as default }`.
    default_export: bool,
    /// Premier `import ... from`, `import "x"` ou `export ... from` : octet.
    import: Option<usize>,
    /// Ce que la politique des pages bloquera si le code y passe :
    /// (octet, ce qui est écrit).
    blocked: Vec<(usize, &'static str)>,
}

/// Mots après lesquels un `/` ouvre une expression régulière.
const BEFORE_REGEX: [&str; 13] = [
    "return",
    "typeof",
    "instanceof",
    "in",
    "of",
    "new",
    "delete",
    "void",
    "throw",
    "case",
    "do",
    "else",
    "yield",
];

/// Découpe le code d'un module : (octet, mot ou signe). `None` si la
/// lecture se perd.
fn tokens(js: &str) -> Option<Vec<(usize, Tok<'_>)>> {
    let b = js.as_bytes();
    let mut out: Vec<(usize, Tok)> = Vec::new();
    // Gabarits ouverts : profondeur d'accolades à laquelle chacun reprend.
    let mut templates: Vec<usize> = Vec::new();
    let mut depth = 0usize;
    let mut i = 0;
    // Lit le texte d'un gabarit depuis `i` ; rend vrai s'il s'arrête sur `${`.
    let template_text = |i: &mut usize| -> Option<bool> {
        loop {
            match b.get(*i)? {
                b'\\' => *i += 2,
                b'`' => {
                    *i += 1;
                    return Some(false);
                }
                b'$' if b.get(*i + 1) == Some(&b'{') => {
                    *i += 2;
                    return Some(true);
                }
                _ => *i += 1,
            }
        }
    };
    while i < b.len() {
        let c = b[i];
        match c {
            _ if c.is_ascii_whitespace() => i += 1,
            // Marque d'ordre des octets, en tête d'un fichier enregistré ainsi.
            0xEF if js[i..].starts_with('\u{feff}') => i += 3,
            b'/' if b.get(i + 1) == Some(&b'/') => {
                i += js[i..].find('\n').unwrap_or(js.len() - i);
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += js[i + 2..].find("*/")? + 4;
            }
            b'"' | b'\'' => {
                let start = i;
                i += 1;
                loop {
                    match b.get(i)? {
                        b'\\' => i += 2,
                        b'\n' => return None,
                        q if *q == c => break,
                        _ => i += 1,
                    }
                }
                i += 1;
                out.push((start, Tok::Str));
            }
            b'`' => {
                let start = i;
                i += 1;
                if template_text(&mut i)? {
                    templates.push(depth);
                    out.push((start, Tok::Sign(b'(')));
                } else {
                    out.push((start, Tok::Value));
                }
            }
            b'{' => {
                depth += 1;
                out.push((i, Tok::Sign(c)));
                i += 1;
            }
            b'}' if templates.last() == Some(&depth) => {
                // Fin d'un `${...}` : le texte du gabarit reprend.
                i += 1;
                if !template_text(&mut i)? {
                    templates.pop();
                    out.push((i - 1, Tok::Sign(b')')));
                }
            }
            b'}' => {
                depth = depth.checked_sub(1)?;
                out.push((i, Tok::Sign(c)));
                i += 1;
            }
            b'/' => {
                let regex = match out.last().map(|t| t.1) {
                    None => true,
                    Some(Tok::Word(w)) => BEFORE_REGEX.contains(&w),
                    Some(Tok::Value | Tok::Str) => false,
                    Some(Tok::Sign(s)) => !matches!(s, b')' | b']' | b'}'),
                };
                let start = i;
                i += 1;
                if regex {
                    let mut class = false;
                    loop {
                        match b.get(i)? {
                            b'\\' => i += 1,
                            b'\n' => return None,
                            b'[' => class = true,
                            b']' => class = false,
                            b'/' if !class => break,
                            _ => {}
                        }
                        i += 1;
                    }
                    i += 1;
                    while b.get(i).is_some_and(|f| f.is_ascii_alphabetic()) {
                        i += 1;
                    }
                    out.push((start, Tok::Value));
                } else {
                    out.push((start, Tok::Sign(c)));
                }
            }
            _ if c.is_ascii_digit() => {
                let start = i;
                while b
                    .get(i)
                    .is_some_and(|d| d.is_ascii_alphanumeric() || matches!(d, b'.' | b'_'))
                {
                    i += 1;
                }
                out.push((start, Tok::Value));
            }
            _ if c.is_ascii_alphabetic() || matches!(c, b'_' | b'$') || c >= 0x80 => {
                let start = i;
                while b
                    .get(i)
                    .is_some_and(|d| d.is_ascii_alphanumeric() || matches!(d, b'_' | b'$') || *d >= 0x80)
                {
                    i += 1;
                }
                out.push((start, Tok::Word(&js[start..i])));
            }
            _ => {
                out.push((i, Tok::Sign(c)));
                i += 1;
            }
        }
    }
    (templates.is_empty() && depth == 0 && i == b.len()).then_some(out)
}

/// Lit le code d'un module : son `export default`, ses `import`, et ce que
/// la politique des pages bloquerait à l'exécution.
fn read(js: &str) -> Read {
    let Some(toks) = tokens(js) else {
        // Lecture perdue : la forme de l'export se cherche dans le texte,
        // rien n'est refusé ni noté.
        return Read {
            sure: false,
            default_export: js.contains("export default") || js.contains(" as default"),
            ..Read::default()
        };
    };
    let mut r = Read {
        sure: true,
        ..Read::default()
    };
    let at = |k: usize| toks.get(k).map(|t| t.1);
    let word = |k: usize, w: &str| at(k) == Some(Tok::Word(w));
    let sign = |k: usize, c: u8| at(k) == Some(Tok::Sign(c));
    // `from "x"` avant la fin de l'instruction.
    let from_file = |from: usize| {
        (from..toks.len().min(from + 4000))
            .take_while(|k| !sign(*k, b';'))
            .any(|k| word(k, "from") && at(k + 1) == Some(Tok::Str))
    };
    for (k, (pos, tok)) in toks.iter().enumerate() {
        let Tok::Word(w) = tok else { continue };
        // `a.eval`, `x.import` : une propriété, pas le mot du langage.
        let member = k > 0 && sign(k - 1, b'.') && !(k > 1 && sign(k - 2, b'.'));
        if member {
            continue;
        }
        match *w {
            "export" if word(k + 1, "default") => r.default_export = true,
            "export" if sign(k + 1, b'{') || sign(k + 1, b'*') => {
                let end = (k + 1..toks.len()).find(|j| sign(*j, b'}') || sign(*j, b';'));
                if sign(k + 1, b'{')
                    && let Some(end) = end
                    && (k + 2..end).any(|j| word(j, "as") && word(j + 1, "default"))
                {
                    r.default_export = true;
                }
                if r.import.is_none() && from_file(k + 1) {
                    r.import = Some(*pos);
                }
            }
            "import" if sign(k + 1, b'(') => r.blocked.push((*pos, "a dynamic `import()`")),
            "import" if r.import.is_none() => {
                let named = matches!(at(k + 1), Some(Tok::Word(_))) || sign(k + 1, b'{') || sign(k + 1, b'*');
                if at(k + 1) == Some(Tok::Str) || (named && from_file(k + 1)) {
                    r.import = Some(*pos);
                }
            }
            "eval" if sign(k + 1, b'(') => r.blocked.push((*pos, "`eval(...)`")),
            "Function" if sign(k + 1, b'(') => r.blocked.push((*pos, "`Function(...)`")),
            "setTimeout" | "setInterval" if sign(k + 1, b'(') && at(k + 2) == Some(Tok::Str) => {
                r.blocked.push((*pos, "a timer given a string of code"));
            }
            _ => {}
        }
    }
    r
}

/// Ligne et colonne (à partir de 1) d'un octet du fichier.
fn place(js: &str, pos: usize) -> (u32, u32) {
    let before = &js[..pos.min(js.len())];
    let line = before.bytes().filter(|b| *b == b'\n').count() as u32 + 1;
    let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) as u32 + 1;
    (line, col)
}

/// Origine (`https://hôte[:port]`) ou schéma (`mailto:`) de la cible
/// littérale d'un formulaire, telle qu'une directive `form-action` l'écrit.
fn form_source(target: &str) -> Option<String> {
    let lower = target.to_ascii_lowercase();
    for scheme in ["mailto:", "tel:"] {
        if lower.starts_with(scheme) {
            return Some(scheme.to_string());
        }
    }
    let (scheme, rest) = lower.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let ok = !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'));
    ok.then(|| format!("{scheme}://{host}"))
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
    let mut notes: Vec<ClientNote> = Vec::new();
    macro_rules! refuse {
        ($code:expr, $name:expr, $msg:expr, $fix:expr $(,)?) => {{
            let (msg, fix): (String, String) = ($msg, $fix);
            errs.push(Diagnostic::new(
                $code,
                &format!("client/{}", $name),
                Span::new(0, 1, 1),
                msg,
                fix,
            ))
        }};
    }
    let mut names: Vec<&String> = templates.keys().collect();
    names.sort();
    let used = |module: &str| {
        templates
            .values()
            .any(|(t, _)| t.modules.iter().any(|m| m.name == module))
    };
    let mut modules: Vec<Script> = Vec::new();
    if client.len() > MODULE_MAX_FILES {
        refuse!(
            "E0541",
            "",
            format!("`client/` holds {} files, more than {MODULE_MAX_FILES}", client.len()),
            "keep one file per module a template names with `lingot-module`".into(),
        );
    }
    for (file, body) in client.iter().take(MODULE_MAX_FILES) {
        let stem = file.strip_suffix(".js");
        let Some(name) = stem.filter(|s| is_name(s)) else {
            refuse!(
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
            refuse!(
                "E0541",
                file,
                format!("`client/{file}` is not valid UTF-8"),
                "save the module as UTF-8 text".into(),
            );
            continue;
        };
        if body.len() > MODULE_MAX_BYTES {
            refuse!(
                "E0541",
                file,
                format!("`client/{file}` weighs more than {MODULE_MAX_BYTES} bytes"),
                "a module is at most 1 MiB: ship the minified build of a library, or split the behavior between two modules".into(),
            );
            continue;
        }
        let code = read(js);
        if !code.default_export {
            refuse!(
                "E0541",
                file,
                format!("`client/{file}` has no default export"),
                format!(
                    "export one function, called once per host: `export default function (host, data, lingot) {{ ... }}` (or `export {{ start as default }};` after the code of a library); `host` is the element that carries `lingot-module=\"{name}\"`, `data` the JSON of its `lingot-data` load, `lingot.read(params)` reads that load again, `lingot.act(action, params)` calls an action of `lingot-actions`"
                ),
            );
            continue;
        }
        if let Some(pos) = code.import {
            let (line, col) = place(js, pos);
            errs.push(Diagnostic::new(
                "E0547",
                &format!("client/{file}"),
                Span::new(0, line, col),
                format!("`client/{file}` uses an `import`"),
                "a client module is one self-contained file, served under a hashed name: a relative `import` finds no file, and the page policy (`script-src 'self'`) blocks another host; paste the code this line imports into the file (the bundled build of a library, minified or not), then remove the `import` or `export ... from`",
            ));
            continue;
        }
        if !code.sure {
            notes.push(ClientNote {
                file: format!("client/{file}"),
                line: 1,
                column: 1,
                message: "Lingot could not read this file to its end as JavaScript (a string, a comment or a template is never closed, or the file is not a script): it was not checked for `import`, which a module cannot use".into(),
            });
        }
        // Les trois premières occurrences suffisent à situer le code.
        for (pos, what) in code.blocked.iter().take(3) {
            let (line, column) = place(js, *pos);
            notes.push(ClientNote {
                file: format!("client/{file}"),
                line,
                column,
                message: format!(
                    "{what}: the page policy (`script-src 'self'`, no `unsafe-eval`) blocks it in the browser, with an error if this line runs; nothing to do if it never runs (code of a bundled library), otherwise remove the call"
                ),
            });
        }
        if !used(name) {
            refuse!(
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
    // Rapport n° 60, m2 : ce que `form-action` et `base-uri` doivent
    // laisser passer sur une page à module.
    let mut form_targets: Vec<String> = templates
        .values()
        .flat_map(|(t, _)| t.form_targets.iter())
        .filter_map(|t| form_source(t))
        .collect();
    form_targets.sort();
    form_targets.dedup();
    let base_tag = templates.values().any(|(t, _)| t.base_tag);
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
        notes,
        form_targets,
        base_tag,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(is_name("chart") && is_name("a_2"));
        assert!(!is_name("Chart") && !is_name("2a") && !is_name("a-b") && !is_name(""));
    }

    const OK: &str = "export default function (host, data, lingot) {}\n";

    #[test]
    fn an_import_of_another_file_is_found_wherever_it_is_written() {
        for js in [
            "import x from \"./x.js\";",
            "  import{a}from'./a.js'",
            "export { a } from './a.js'",
            "export{a}from'./x.js'",
            "export * from './a.js';",
            "import './side.js';",
            "const a=1;import x from 'https://evil.example/x.js'",
            "import\n{ x } from './x.js';",
            "import\tx from './x.js';",
            "import * as d3 from \"d3\";",
            "/* c */ import d, { e } from './x.js'",
        ] {
            let r = read(&format!("{js}\n{OK}"));
            assert!(r.sure && r.import.is_some(), "{js}: {r:?}");
        }
    }

    #[test]
    fn words_in_comments_strings_and_names_are_not_code() {
        for js in [
            "function retrieval(x) {}",
            "// never call eval(x) here, nor import x from 'y'",
            "/* import x from 'y'; new Function('a') */",
            "const help = 'do not use new Function, eval(x) or import(\"x\")';",
            "const t = `\nimport x from 'y'\n${ 1 + `eval(${2})` }\n`;",
            "const re = /import x from 'y'|eval\\(/;",
            "important = 1; a.eval(1); a.import('x'); o = { import: 1, eval: 2 };",
            "const meta = import.meta.url;",
            "x = a / b / c; y = (a) / 2; s = 'it''s';",
        ] {
            let r = read(&format!("{js}\n{OK}"));
            assert!(r.sure, "{js}");
            assert_eq!((r.import, r.blocked.len()), (None, 0), "{js}: {r:?}");
            assert!(r.default_export, "{js}");
        }
    }

    #[test]
    fn what_the_policy_blocks_is_noted_with_its_place() {
        for (js, what) in [
            ("x = eval(y)", "`eval(...)`"),
            ("eval ('1')", "`eval(...)`"),
            ("(0,eval)('1')", ""),
            ("new  Function('return 1')()", "`Function(...)`"),
            ("Function('return 1')()", "`Function(...)`"),
            ("const m = await import(u)", "a dynamic `import()`"),
            ("import/**/('/x.js')", "a dynamic `import()`"),
            ("setTimeout('alert(1)', 0)", "a timer given a string of code"),
        ] {
            let r = read(&format!("{OK}{js}\n"));
            assert!(r.sure && r.import.is_none(), "{js}: {r:?}");
            let found: Vec<&str> = r.blocked.iter().map(|b| b.1).collect();
            if what.is_empty() {
                assert!(found.is_empty(), "{js}: {found:?}");
            } else {
                assert_eq!(found, [what], "{js}");
                assert_eq!(place(&format!("{OK}{js}\n"), r.blocked[0].0).0, 2, "{js}");
            }
        }
    }

    #[test]
    fn the_default_export_is_read_as_code() {
        assert!(read("function f(){}\nexport { f as default };").default_export);
        assert!(read("export{f as default}").default_export);
        assert!(read("export default class {}").default_export);
        assert!(!read("// export default\nalert(1);").default_export);
        assert!(!read("const s = 'export default'; window.x = 1;").default_export);
        assert!(!read("export { f as g };").default_export);
        // Lecture perdue : rien n'est refusé sur sa foi.
        let lost = read("export default function () {}\nconst s = 'never closed\n;import x from 'y'");
        assert!(!lost.sure && lost.default_export && lost.import.is_none());
    }

    /// Une vraie bibliothèque minifiée se lit jusqu'au bout : Leaflet, que
    /// Lingot embarque, et le chargeur de Lingot.
    #[test]
    fn a_real_library_is_read_to_its_end() {
        for l in lingot_ui::scripts::LIBRARIES {
            let r = read(&format!("{}\n{OK}", l.js));
            assert!(
                r.sure && r.default_export && r.import.is_none(),
                "{}: {:?}",
                l.name,
                r.blocked
            );
        }
        let r = read(lingot_ui::scripts::CLIENT);
        assert!(r.sure && r.import.is_none());
        // Son `import(link.href)` est ce qu'une note signalerait.
        assert_eq!(
            r.blocked.iter().map(|b| b.1).collect::<Vec<_>>(),
            ["a dynamic `import()`"]
        );
    }

    #[test]
    fn a_form_target_gives_its_origin() {
        assert_eq!(
            form_source("https://Pay.example.org/checkout?x=1").as_deref(),
            Some("https://pay.example.org")
        );
        assert_eq!(
            form_source("http://localhost:8080/x").as_deref(),
            Some("http://localhost:8080")
        );
        assert_eq!(form_source("mailto:a@example.org").as_deref(), Some("mailto:"));
        assert_eq!(form_source("https://a b/"), None);
    }
}

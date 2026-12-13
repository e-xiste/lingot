//! Fonctions d'extension (`extern function`, 10 décembre 2026, prototype ;
//! voir `docs/09-point-d-extension.md`).
//!
//! ```lingot
//! extern function quote(base_cents int, nights int, season text) returns int
//!   from "tarifs.wasm";
//! ```
//!
//! Le module `ext/tarifs.wasm` porte le code. La vérification le charge
//! (E0550 : absent, invalide, ou qui importe quoi que ce soit), contrôle que
//! la fonction y est exportée avec les types déclarés (E0551) et que la
//! déclaration ne passe à la frontière que des types admis (E0552). L'appel
//! n'a qu'une place : toute la valeur d'un `let` d'une action (E0553).

use crate::compile::{Compiler, type_name};
use crate::ir::ExtFn;
use lingot_ext::{ExportError, Limits, LoadError, Module, Sig, Wire};
use lingot_store::value::ColType;
use lingot_syntax::ast;
use std::collections::HashMap;
use std::sync::Arc;

const TYPES: &str = "`int`, `decimal(s)`, `bool`, `text`, `json` and `file`";

/// Forme d'un type à la frontière ; `None` : non admis.
fn wire(ty: ColType) -> Option<Wire> {
    match ty {
        ColType::Int | ColType::Decimal(_) => Some(Wire::Int),
        ColType::Bool => Some(Wire::Bool),
        ColType::Text | ColType::Json | ColType::File => Some(Wire::Bytes),
        _ => None,
    }
}

/// Le type Rust d'un paramètre ou d'un résultat, pour les corrections.
fn rust_params(params: &[(String, ColType)]) -> String {
    let mut out = Vec::new();
    for (name, ty) in params {
        match wire(*ty) {
            Some(Wire::Int) => out.push(format!("{name}: i64")),
            Some(Wire::Bool) => out.push(format!("{name}: i32")),
            None => {}
            _ => {
                out.push(format!("{name}_ptr: u32"));
                out.push(format!("{name}_len: u32"));
            }
        }
    }
    out.join(", ")
}

fn rust_ret(ty: ColType) -> &'static str {
    match wire(ty) {
        Some(Wire::Bool) => "i32",
        _ => "i64",
    }
}

/// Un nom de fichier simple : lettres minuscules, chiffres, `_`, `-`, puis
/// `.wasm`. Jamais un chemin.
fn module_name_ok(name: &str) -> bool {
    name.strip_suffix(".wasm").is_some_and(|stem| {
        !stem.is_empty()
            && stem
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    })
}

/// Charge les modules nommés, contrôle chaque déclaration et rend les
/// fonctions utilisables, dans l'ordre de la source.
pub(crate) fn signatures(
    c: &mut Compiler,
    decls: &[&ast::ExternDecl],
    files: &[(String, Vec<u8>)],
    bounds: &crate::ir::ExtBounds,
) -> Vec<Arc<ExtFn>> {
    let base = Limits {
        fuel: bounds.fuel,
        memory_bytes: bounds.memory_bytes,
        result_bytes: bounds.text_bytes,
    };
    let mut out: Vec<Arc<ExtFn>> = Vec::new();
    // Un module est chargé une fois, et son refus signalé une fois.
    let mut modules: HashMap<String, Option<Arc<Module>>> = HashMap::new();
    for d in decls {
        let name = &d.name.name;
        crate::reserved_prefix(c, &d.name, "extension function");
        if out.iter().any(|f| f.name == *name) || c.predicates.contains_key(name) {
            c.err(
                "E0207",
                d.name.span,
                format!("function `{name}` is declared twice"),
                "keep one, or choose another function name",
            );
            continue;
        }
        if crate::BUILTIN_FUNCS.contains(&name.as_str()) || name == "decimal" {
            c.err(
                "E0207",
                d.name.span,
                format!("`{name}` is a built-in function"),
                format!("choose another name, for example `app_{name}`"),
            );
            continue;
        }
        // Types de la déclaration.
        let mut ok = true;
        let mut params: Vec<(String, ColType)> = Vec::new();
        for p in &d.params {
            if params.iter().any(|x| x.0 == p.name.name) {
                c.err(
                    "E0207",
                    p.name.span,
                    format!("parameter `{}` is declared twice", p.name.name),
                    "choose another parameter name",
                );
                ok = false;
            }
            if let Some(def) = &p.default {
                c.err(
                    "E0552",
                    def.span,
                    format!(
                        "parameter `{}` of extension function `{name}` has a default value",
                        p.name.name
                    ),
                    format!(
                        "write `{} {}` and pass every argument at the call",
                        p.name.name, p.ty.name
                    ),
                );
                ok = false;
            }
            if let Some((_, span)) = &p.image {
                c.err(
                    "E0552",
                    *span,
                    "`as image(n)` belongs to a `file` parameter of an action",
                    format!("an extension function takes {TYPES}"),
                );
                ok = false;
            }
            if let Some((_, span)) = &p.else_code {
                c.err(
                    "E0510",
                    *span,
                    "`else` belongs to a page parameter",
                    "remove `else '...'`",
                );
                ok = false;
            }
            let Some(ty) = c.resolve_type(&p.ty) else {
                c.err(
                    "E0208",
                    p.ty.span,
                    format!("unknown type `{}`", p.ty.name),
                    format!("an extension function takes {TYPES}"),
                );
                ok = false;
                continue;
            };
            if wire(ty).is_none() {
                let shown = type_name(&c.schema, ty);
                c.err(
                    "E0552",
                    p.ty.span,
                    format!(
                        "parameter `{}` of extension function `{name}` is a `{shown}`, which does not cross the extension boundary",
                        p.name.name
                    ),
                    boundary_fix(ty),
                );
                ok = false;
            }
            params.push((p.name.name.clone(), ty));
        }
        let ret = match c.resolve_type(&d.returns) {
            Some(ty) if wire(ty).is_some() => Some(ty),
            Some(ty) => {
                let shown = type_name(&c.schema, ty);
                c.err(
                    "E0552",
                    d.returns.span,
                    format!("extension function `{name}` returns a `{shown}`, which does not cross the extension boundary"),
                    match ty {
                        ColType::Id => format!(
                            "a module never names a row: return {TYPES}; to point at a row, return its natural key as `text` and read the row with `let r = select x.id from t x where x.<key> = :k;`"
                        ),
                        _ => boundary_fix(ty),
                    },
                );
                None
            }
            None => {
                c.err(
                    "E0208",
                    d.returns.span,
                    format!("unknown type `{}`", d.returns.name),
                    format!("an extension function returns {TYPES}"),
                );
                None
            }
        };
        // Le module.
        let (file, fspan) = (&d.module.0, d.module.1);
        if !module_name_ok(file) {
            c.err(
                "E0550",
                fspan,
                format!("`{file}` is not an extension module name"),
                "name a file of the `ext/` folder, without a path: lowercase letters, digits, `_` or `-`, then `.wasm`, for example `from \"pricing.wasm\"`",
            );
            continue;
        }
        if !modules.contains_key(file) {
            let loaded = match files.iter().find(|f| f.0 == *file) {
                // Rapport n° 61, m1 : un lien symbolique n'est pas suivi
                // (noté `nom@` par la lecture du dossier). Le fichier
                // existe : le dire, et ne pas envoyer reconstruire.
                None if files.iter().any(|f| f.0.strip_suffix('@') == Some(file.as_str())) => {
                    c.err(
                        "E0550",
                        fspan,
                        format!("extension module `ext/{file}` is a symbolic link or a special file, which is not read"),
                        format!(
                            "copy the built file itself: `cp --remove-destination <target>/wasm32-unknown-unknown/release/<crate>.wasm ext/{file}`; the module is part of the application, its fingerprint goes to `ext/modules.lock`"
                        ),
                    );
                    None
                }
                None => {
                    let known: Vec<String> = files
                        .iter()
                        .filter(|f| !f.0.ends_with('@'))
                        .map(|f| format!("`{}`", f.0))
                        .collect();
                    c.err(
                        "E0550",
                        fspan,
                        format!("extension module `ext/{file}` does not exist"),
                        if known.is_empty() {
                            format!(
                                "build the module and copy it to `ext/{file}`, next to `lingot.toml`: `cargo build --release --target wasm32-unknown-unknown`, then copy `target/wasm32-unknown-unknown/release/<crate>.wasm`"
                            )
                        } else {
                            format!("copy the built module to `ext/{file}`, or name an existing one: {}", known.join(", "))
                        },
                    );
                    None
                }
                Some((_, bytes)) => match Module::load_within(bytes, &base) {
                    Ok(m) => Some(Arc::new(m)),
                    Err(e) => {
                        let (msg, fix) = load_refusal(file, &e, &base);
                        c.err("E0550", fspan, msg, fix);
                        None
                    }
                },
            };
            modules.insert(file.clone(), loaded);
        }
        let (Some(module), Some(ret), true) = (modules[file].clone(), ret, ok) else {
            continue;
        };
        let sig = Sig {
            params: params.iter().filter_map(|p| wire(p.1)).collect(),
            ret: wire(ret).unwrap_or(Wire::Int),
        };
        let rust = format!(
            "#[unsafe(no_mangle)] pub extern \"C\" fn {name}({}) -> {}",
            rust_params(&params),
            rust_ret(ret)
        );
        // Rapport n° 63, m14 : un module écrit avec le kit (`lingot ext
        // new`) exporte par sa liste `export!` ; lui proposer la convention
        // nue lui faisait écrire l'`unsafe` que le kit épargne.
        let kit_word = |ty: ColType| match ty {
            ColType::Int => "int",
            ColType::Decimal(_) => "decimal",
            ColType::Bool => "bool",
            ColType::Json => "json",
            ColType::File => "file",
            _ => "text",
        };
        let kit = format!(
            "with the kit (`lingot ext new`), write the Rust function `{name}` in `ext-src/<module>/src/lib.rs`, add `fn {name}({}) -> {};` to its `lingot_kit::export! {{ ... }}` list, then `lingot ext build <app> <module>`; without the kit",
            params
                .iter()
                .map(|p| format!("{}: {}", p.0, kit_word(p.1)))
                .collect::<Vec<_>>()
                .join(", "),
            kit_word(ret)
        );
        match module.check_export(name, &sig) {
            Ok(()) => {}
            Err(ExportError::Missing { available }) => {
                c.err(
                    "E0551",
                    d.name.span,
                    format!("module `ext/{file}` exports no function `{name}`"),
                    if available.is_empty() {
                        format!("export it from the module and rebuild: {kit}, `{rust}`")
                    } else {
                        format!(
                            "name an exported function ({}), or export this one from the module and rebuild: {kit}, `{rust}`",
                            available
                                .iter()
                                .map(|a| format!("`{a}`"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    },
                );
                continue;
            }
            Err(ExportError::Mismatch { found, expected }) => {
                c.err(
                    "E0551",
                    d.name.span,
                    format!(
                        "module `ext/{file}` exports `{name}` as `{found}`, and the declaration needs `{expected}`"
                    ),
                    format!(
                        "make both sides agree: the declared types give `{rust}` (`int` and `decimal(s)` are an `i64`, `bool` an `i32`, `text`, `json` and `file` an address and a length; a `text`, `json` or `file` result is an `i64`, address << 32 | length); then rebuild the module; with the kit, the `export!` list of the module repeats the declaration"
                    ),
                );
                continue;
            }
            Err(ExportError::NoAlloc) => {
                c.err(
                    "E0551",
                    d.name.span,
                    format!(
                        "`{name}` takes a `text`, a `json` or a `file`, and module `ext/{file}` does not export `lingot_alloc(i32) -> i32`"
                    ),
                    "export the allocator Lingot writes arguments with: `#[unsafe(no_mangle)] pub extern \"C\" fn lingot_alloc(len: u32) -> u32` returning the address of `len` writable bytes; then rebuild the module",
                );
                continue;
            }
        }
        out.push(Arc::new(ExtFn {
            name: name.clone(),
            module_name: file.clone(),
            module,
            params,
            ret,
            sig,
            limits: Limits {
                // Un résultat `json` est lu avant d'être rendu compact : un
                // texte de plus de quatre fois la borne ne tiendrait pas.
                // Un `file` : son contenu, plus la ligne de son nom.
                result_bytes: match ret {
                    ColType::Json => bounds.json_bytes.saturating_mul(4),
                    ColType::File => bounds.file_bytes + lingot_ext::FILE_NAME_LINE_MAX + 1,
                    _ => bounds.text_bytes,
                },
                ..base
            },
            tx_fuel: bounds.transaction_fuel,
            view_fuel: bounds.view_fuel,
            file_bytes: bounds.file_bytes,
            json_bytes: bounds.json_bytes,
            at: (
                c.files.get(fspan.file as usize).cloned().unwrap_or_default(),
                fspan.line,
                fspan.col,
            ),
        }));
    }
    // Rapport n° 61, m2 : une fonction déclarée dont le module ou la
    // signature est refusé reste connue par son nom ; ses appels ne
    // reçoivent pas en plus « unknown function ».
    for d in decls {
        let name = &d.name.name;
        let taken =
            crate::BUILTIN_FUNCS.contains(&name.as_str()) || name == "decimal" || c.predicates.contains_key(name);
        if !taken && !out.iter().any(|f| f.name == *name) {
            let ret = c.resolve_type(&d.returns);
            c.broken_externs.insert(name.clone(), ret);
        }
    }
    out
}

/// Le fichier où `lingot check` enregistre l'empreinte des modules.
pub const LOCK_FILE: &str = "ext/modules.lock";

/// Le contenu de `ext/modules.lock` pour ce programme : une ligne par module,
/// triée, au format de `sha256sum` (`sha256sum -c` le relit). Vide sans
/// module.
pub fn lock_text(p: &crate::ir::Program) -> String {
    let mut lines: Vec<String> = p
        .externs
        .iter()
        .map(|f| format!("{}  {}\n", f.module.sha256_hex(), f.module_name))
        .collect();
    lines.sort();
    lines.dedup();
    lines.concat()
}

/// Enregistre l'empreinte des modules dans `ext/modules.lock`, à la fin d'une
/// vérification réussie (`lingot check`, outil `lingot_check`). N'écrit que
/// si le contenu change. Rend le nombre de modules ; 0 : rien à écrire.
pub fn record_lock(app_dir: &std::path::Path, p: &crate::ir::Program) -> std::io::Result<usize> {
    let lock = lock_text(p);
    if lock.is_empty() {
        return Ok(0);
    }
    let path = app_dir.join(LOCK_FILE);
    if std::fs::read_to_string(&path).ok().as_deref() != Some(lock.as_str()) {
        std::fs::write(&path, &lock)?;
    }
    Ok(lock.lines().count())
}

/// `lingot serve` : chaque module est celui que `lingot check` a enregistré
/// (E0554). `lock` : le contenu de `ext/modules.lock`, `None` s'il manque.
/// Un module construit ou remplacé après la vérification ne se sert pas.
pub fn lock_errors(p: &crate::ir::Program, lock: Option<&str>) -> Vec<lingot_syntax::diag::Diagnostic> {
    let recorded = |name: &str| {
        lock.and_then(|l| {
            l.lines()
                .filter_map(|line| line.split_once("  "))
                .find(|(_, n)| *n == name)
                .map(|(sha, _)| sha.to_string())
        })
    };
    let mut out = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for f in &p.externs {
        if seen.contains(&f.module_name.as_str()) {
            continue;
        }
        seen.push(&f.module_name);
        let found = f.module.sha256_hex();
        let msg = match recorded(&f.module_name) {
            Some(sha) if sha == found => continue,
            Some(sha) => format!(
                "extension module `ext/{}` is not the one `lingot check` recorded: sha256 {found}, recorded {sha}",
                f.module_name
            ),
            None => format!(
                "no fingerprint is recorded for extension module `ext/{}` (sha256 {found})",
                f.module_name
            ),
        };
        out.push(lingot_syntax::diag::Diagnostic::new(
            "E0554",
            &f.at.0,
            lingot_syntax::diag::Span::new(0, f.at.1, f.at.2),
            msg,
            format!(
                "run `lingot check <app>` after each build of the module: it verifies the module and records its fingerprint in `{LOCK_FILE}`; deploy that file with the module"
            ),
        ));
    }
    out
}

fn boundary_fix(ty: ColType) -> String {
    match ty {
        ColType::Id => format!(
            "a module never receives or names a row: pass the values it computes with ({TYPES}), read by `let v = select x.col from t x where x.id = :id;`"
        ),
        ColType::Date | ColType::Timestamp => format!(
            "pass a number instead, for example `extract(epoch from :at)` as an `int`; an extension function takes {TYPES}"
        ),
        ColType::Enum(_) => format!(
            "declare the parameter as `text` in the `extern function` and pass the value: an enum value is its name; an extension function takes {TYPES}"
        ),
        _ => format!("an extension function takes {TYPES}"),
    }
}

fn load_refusal(file: &str, e: &LoadError, limits: &Limits) -> (String, String) {
    match e {
        LoadError::TooBig(n) => (
            format!("extension module `ext/{file}` weighs {n} bytes, over the {} bytes allowed", lingot_ext::MODULE_MAX_BYTES),
            "build it in release mode with `opt-level = \"s\"`, `lto = true`, `panic = \"abort\"` and `strip = true`, and drop unused dependencies".into(),
        ),
        LoadError::Invalid(why) => (
            format!("`ext/{file}` is not a valid WebAssembly module: {why}"),
            "rebuild it for the plain target, without threads or SIMD: `cargo build --release --target wasm32-unknown-unknown`, then copy the `.wasm` file to `ext/`".into(),
        ),
        LoadError::Imports(names) => (
            format!(
                "extension module `ext/{file}` imports {}: a module has no clock, no randomness, no file and no network",
                names.iter().take(6).map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")
            ),
            "build for `wasm32-unknown-unknown` (not `wasm32-wasip1`), without `wasm-bindgen`, and keep input and output in the source: values come in as arguments, an outside call is an `effect`, a stored file is a `file` column".into(),
        ),
        LoadError::Start => (
            format!("extension module `ext/{file}` has a start function, which would run outside any call"),
            "remove the start function (`#[wasm_bindgen(start)]`, a `main`): build a library, `crate-type = [\"cdylib\"]`".into(),
        ),
        LoadError::Bounds(why) => (
            format!("no call can run extension module `ext/{file}`: {why}"),
            format!(
                "a call gets {} MiB of memory and {} tables of {} elements, whatever the module declares: lower the initial memory (`-C link-arg=--initial-memory=...`, 17 pages by default in Rust) and the table sizes, or raise `memory_bytes` in `[extensions]` of `lingot.toml` (up to 1073741824)",
                limits.memory_bytes >> 20,
                lingot_ext::TABLES_MAX,
                lingot_ext::TABLE_ELEMENTS_MAX
            ),
        ),
        LoadError::NoMemory => (
            format!("extension module `ext/{file}` does not export its memory as `memory`"),
            "build a Rust library with `crate-type = [\"cdylib\"]` for `wasm32-unknown-unknown`: it exports `memory` by default".into(),
        ),
    }
}

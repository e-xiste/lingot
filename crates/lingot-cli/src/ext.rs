//! `lingot ext new <app> <nom>` et `lingot ext build <app> <nom>` (11
//! décembre 2026) : le squelette d'un module d'extension, et sa
//! construction.
//!
//! Un agent qui écrit une application n'a que le binaire : le kit (la colle
//! de la convention d'appel, `kit/lingot-kit/` dans le dépôt) est embarqué
//! ici et recopié à côté du module. Le module reste du Rust ordinaire, que
//! `cargo test` essaie en natif ; l'artefact est `ext/<nom>.wasm`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Le manifeste de la copie du kit : celui du dépôt sans sa section
/// `[workspace]` (la copie appartient à l'espace de travail du module).
const KIT_MANIFEST: &str = r#"# lingot-kit: the glue of a Lingot extension module, without dependency.
# Written by `lingot ext new`; not meant to be edited.
[package]
name = "lingot-kit"
version = "0.0.1"
edition = "2024"
license = "MIT"
publish = false

[lib]
path = "src/lib.rs"
"#;
const KIT_LIB: &str = include_str!("../../../kit/lingot-kit/src/lib.rs");
const KIT_JSON: &str = include_str!("../../../kit/lingot-kit/src/json.rs");
const KIT_CSV: &str = include_str!("../../../kit/lingot-kit/src/csv.rs");

const TARGET: &str = "wasm32-unknown-unknown";

/// Les fichiers du kit, tels que `lingot ext new` les écrit sous `kit/`.
pub fn kit_files() -> [(&'static str, &'static str); 4] {
    [
        ("Cargo.toml", KIT_MANIFEST),
        ("src/lib.rs", KIT_LIB),
        ("src/json.rs", KIT_JSON),
        ("src/csv.rs", KIT_CSV),
    ]
}

/// Un nom de module : une lettre minuscule, puis lettres minuscules,
/// chiffres ou `_`. C'est aussi le nom du crate et du fichier `.wasm`.
fn name_ok(name: &str) -> bool {
    name.len() <= 48
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && name != "kit"
}

fn manifest(name: &str) -> String {
    format!(
        r#"# Extension module `{name}`: business code the Lingot source does not
# describe, compiled to WebAssembly and run in a sandbox.
#
#   lingot ext build <app> {name}     builds it and copies it to ext/{name}.wasm
#   lingot check <app>                verifies it and records its fingerprint
#   cargo test                        runs its tests natively, here
[package]
name = "{name}"
version = "0.0.1"
edition = "2024"
publish = false

[workspace]

[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
lingot-kit = {{ path = "kit" }}

[profile.release]
opt-level = 3
lto = "fat"
codegen-units = 1
panic = "abort"
strip = true
"#
    )
}

/// Pile de 64 Kio au lieu de 1 Mio : chaque appel reçoit une mémoire neuve,
/// et la mettre à zéro est le premier coût d'un appel court.
const CARGO_CONFIG: &str = r#"[target.wasm32-unknown-unknown]
rustflags = ["-C", "link-arg=-zstack-size=65536"]
"#;

fn skeleton(name: &str) -> String {
    format!(
        r#"//! Extension module `{name}`. Ordinary Rust: no clock, no randomness, no
//! file, no network; every call gets a fresh instance and only its
//! arguments. Built by `lingot ext build <app> {name}` into
//! `ext/{name}.wasm`; `cargo test` here runs the tests natively. `export!`
//! at the bottom lists the functions the application declares, with the
//! same names and types:
//!
//!   extern function slug(title text) returns text from "{name}.wasm";
//!
//! and calls in an action, `let s = slug(:title);`, or in a view, once per
//! rendered row: `select slug(p.title) as slug from posts p ...` (plain
//! values, no `file`; all the calls of one read share `[extensions]
//! view_fuel`). Every function is pure, with nothing to declare: a `static`
//! keeps nothing from a call to the next.
//!
//! | Lingot      | argument | result                              |
//! |-------------|----------|-------------------------------------|
//! | int, decimal| i64      | i64                                 |
//! | bool        | bool     | bool                                |
//! | text        | &str     | String or Option<String>            |
//! | json        | &str     | lingot_kit::Json or Option<Json>    |
//! | file        | &[u8]    | lingot_kit::File or Option<File>    |
//!
//! `None` is `null`. Helpers: `lingot_kit::json` (parse, build),
//! `lingot_kit::csv` (parse, write).

/// Example: a URL slug. Replace it with the code of the application.
fn slug(title: &str) -> String {{
    let mut out = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {{
        if c.is_ascii_alphanumeric() {{
            out.push(c);
        }} else if !out.is_empty() && !out.ends_with('-') {{
            out.push('-');
        }}
    }}
    out.trim_end_matches('-').to_string()
}}

lingot_kit::export! {{
    fn slug(title: text) -> text;
}}

#[cfg(test)]
mod tests {{
    use super::*;

    #[test]
    fn a_title_becomes_a_slug() {{
        assert_eq!(slug("Hello, World!"), "hello-world");
    }}
}}
"#
    )
}

fn fail(msg: &str, fix: &str) -> ExitCode {
    use std::io::Write;
    // Sans panique si la sortie est fermée (`... 2>&1 | head -1`).
    let _ = writeln!(std::io::stderr(), "lingot: error[ext]: {msg}\n  fix: {fix}");
    ExitCode::from(2)
}

/// Écrit sur la sortie standard. Rapport n° 63, m11 : une sortie fermée
/// par le lecteur (`lingot ext build app m 2>&1 | head -1`) faisait
/// paniquer `println!` après la copie du module, et la commande rendait
/// 134 alors que le module était en place.
fn say(text: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{text}");
}

/// Vrai si `path` est un lien symbolique (suivi ou pendant).
fn is_link(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink())
}

/// Rapport n° 63, m8 : `lingot ext` n'écrit que dans le dossier de
/// l'application. Un dossier remplacé par un lien l'en ferait sortir.
fn no_link(path: &Path) -> Result<(), ExitCode> {
    if is_link(path) {
        return Err(fail(
            &format!("`{}` is a symbolic link", path.display()),
            "replace it with a real folder of the application: `lingot ext` writes nowhere else",
        ));
    }
    Ok(())
}

fn module_dir(app: &str, name: &str) -> Result<PathBuf, ExitCode> {
    let app_dir = Path::new(app);
    if !app_dir.join("lingot.toml").is_file() {
        return Err(fail(
            &format!("`{app}` is not an application folder: it has no `lingot.toml`"),
            "pass the folder that holds `lingot.toml` and `app.lingot`",
        ));
    }
    if !name_ok(name) {
        return Err(fail(
            &format!("`{name}` is not a module name"),
            "use a lowercase letter, then lowercase letters, digits or `_`, for example `pricing`: it names the folder `ext-src/pricing/` and the module `ext/pricing.wasm`",
        ));
    }
    no_link(&app_dir.join(SOURCES))?;
    no_link(&app_dir.join(SOURCES).join(name))?;
    Ok(app_dir.join(SOURCES).join(name))
}

/// Le dossier des sources des modules, dans l'application : à côté de
/// `ext/`, qui ne garde que les modules construits et leur empreinte.
pub const SOURCES: &str = "ext-src";

/// `lingot ext new <app> <nom>` : écrit `ext-src/<nom>/`, un crate Rust qui
/// compile tel quel, avec sa copie du kit.
pub fn new(app: &str, name: &str) -> ExitCode {
    let dir = match module_dir(app, name) {
        Ok(d) => d,
        Err(code) => return code,
    };
    if dir.exists() {
        return fail(
            &format!("`{}` already exists", dir.display()),
            "choose another module name, or edit the existing module",
        );
    }
    let mut files: Vec<(PathBuf, String)> = vec![
        (dir.join("Cargo.toml"), manifest(name)),
        (dir.join(".cargo/config.toml"), CARGO_CONFIG.to_string()),
        (dir.join(".gitignore"), "target/\nCargo.lock\n".to_string()),
        (dir.join("src/lib.rs"), skeleton(name)),
    ];
    for (path, text) in kit_files() {
        files.push((dir.join("kit").join(path), text.to_string()));
    }
    for (path, text) in &files {
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|_| std::fs::write(path, text));
        if let Err(e) = written {
            return fail(
                &format!("cannot write `{}`: {e}", path.display()),
                "make the application folder writable",
            );
        }
    }
    say(&format!(
        "ok: wrote {dir}/ (src/lib.rs, Cargo.toml, kit/)\n  1. write the functions in {dir}/src/lib.rs and list them in `lingot_kit::export! {{ ... }}`\n  2. declare each one in app.lingot: `extern function slug(title text) returns text from \"{name}.wasm\";`\n  3. lingot ext build {app} {name}\n  4. lingot check {app}",
        dir = dir.display()
    ));
    ExitCode::SUCCESS
}

/// Mots réservés de Rust, édition 2024 comprise (`gen`) : aucun ne nomme une
/// fonction ni un paramètre.
const RUST_RESERVED: [&str; 52] = [
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for", "if", "impl", "in",
    "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super",
    "trait", "true", "type", "unsafe", "use", "where", "while", "async", "await", "dyn", "abstract", "become", "box",
    "do", "final", "macro", "override", "priv", "typeof", "unsized", "virtual", "yield", "try", "gen",
];

/// Noms que le kit exporte lui-même (rapport n° 68, m5) : une fonction de ce
/// nom entre en conflit avec lui, et `cargo` ou `lingot check` le disaient
/// sans correction.
const KIT_EXPORTS: [&str; 2] = ["memory", "lingot_alloc"];

/// `src` sans ses commentaires (`// ...` et `/* ... */`, imbriqués compris),
/// chacun remplacé par une espace. Les chaînes ne sont pas lues : le bloc
/// `export!` n'en porte pas.
fn without_comments(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let (mut i, mut depth, mut from) = (0, 0usize, 0);
    while i < b.len() {
        if depth == 0 && b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            out.push_str(&src[from..i]);
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            from = i;
        } else if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            if depth == 0 {
                out.push_str(&src[from..i]);
            }
            depth += 1;
            i += 2;
        } else if depth > 0 && b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
            depth -= 1;
            i += 2;
            if depth == 0 {
                out.push(' ');
                from = i;
            }
        } else {
            i += 1;
        }
    }
    if depth == 0 {
        out.push_str(&src[from..]);
    }
    out
}

/// Le premier nom de fonction ou de paramètre du bloc `export! { ... }` qui
/// est un mot réservé de Rust : (mot, « a function » ou « a parameter »).
fn reserved_in_export(src: &str) -> Option<(String, &'static str)> {
    // Rapport n° 68 (m5) : `/* c */ fn match(...)` cachait le mot.
    let src = &without_comments(src);
    // L'appel de la macro, pas sa mention dans un commentaire : `export!`
    // suivi de son accolade.
    let body = src
        .match_indices("export!")
        .find_map(|(at, m)| src[at + m.len()..].trim_start().strip_prefix('{'))?;
    let body = &body[..body.find('}').unwrap_or(body.len())];
    for decl in body.split(';') {
        let Some(rest) = decl.trim_start().strip_prefix("fn ") else {
            continue;
        };
        let (name, params) = rest.split_once('(')?;
        let name = name.trim();
        if RUST_RESERVED.contains(&name) {
            return Some((name.to_string(), "a function"));
        }
        if KIT_EXPORTS.contains(&name) {
            return Some((name.to_string(), "a function"));
        }
        let params = params.split(')').next().unwrap_or("");
        for p in params.split(',') {
            let p = p.split(':').next().unwrap_or("").trim();
            if RUST_RESERVED.contains(&p) {
                return Some((p.to_string(), "a parameter"));
            }
        }
    }
    None
}

/// `lingot ext build <app> <nom>` : `cargo build --release` pour
/// `wasm32-unknown-unknown` dans `ext-src/<nom>/`, puis copie du module dans
/// `ext/<nom>.wasm`. `lingot check` le vérifie ensuite et note son empreinte.
pub fn build(app: &str, name: &str) -> ExitCode {
    let dir = match module_dir(app, name) {
        Ok(d) => d,
        Err(code) => return code,
    };
    if !dir.join("Cargo.toml").is_file() {
        return fail(
            &format!("`{}` has no `Cargo.toml`", dir.display()),
            &format!("create the module first: `lingot ext new {app} {name}`"),
        );
    }
    // Rapport n° 67 (m11) : une fonction ou un paramètre nommé par un mot
    // réservé de Rust. `cargo` le disait trois fois, dans la macro, sans
    // correction.
    if let Ok(src) = std::fs::read_to_string(dir.join("src/lib.rs"))
        && let Some((word, what)) = reserved_in_export(&src)
    {
        // Un paramètre ne se renomme que dans le module ; `make_` n'a de
        // sens que pour une fonction.
        let (why, fix) = if what == "a parameter" {
            (
                "a reserved word of Rust",
                format!(
                    "rename the parameter in `src/lib.rs` (the function and its line in `export!`): `{word}_` or a fuller name such as `{word}_value`, then `lingot ext build {app} {name}`"
                ),
            )
        } else {
            (
                if KIT_EXPORTS.contains(&word.as_str()) {
                    "a name every module already exports for Lingot (its memory, its allocator)"
                } else {
                    "a reserved word of Rust"
                },
                format!(
                    "rename it in `src/lib.rs` (the function and its line in `export!`) and in the declaration of the application: `{word}_` or a fuller name such as `make_{word}`, then `lingot ext build {app} {name}`"
                ),
            )
        };
        return fail(
            &format!(
                "`{}/src/lib.rs` exports {what} named `{word}`, {why}: `lingot_kit::export!` cannot declare it",
                dir.display()
            ),
            &fix,
        );
    }
    let ext = Path::new(app).join("ext");
    if let Err(code) = no_link(&ext) {
        return code;
    }
    // Depuis le dossier du module : `.cargo/config.toml` y est lu. Le
    // dossier de sortie est imposé (rapport n° 63, M4) : un poste ou une
    // intégration continue qui règle `CARGO_TARGET_DIR` ou
    // `build.target-dir` construisait ailleurs, et la copie échouait en
    // accusant le nom du paquet.
    let status = std::process::Command::new("cargo")
        .args(["build", "--release", "--target", TARGET, "--target-dir", "target"])
        .current_dir(&dir)
        .status();
    match status {
        Ok(s) if s.success() => {}
        Ok(_) => {
            return fail(
                &format!(
                    "`cargo build --release --target {TARGET} --target-dir target` failed in `{}`",
                    dir.display()
                ),
                &format!(
                    "fix the errors above; if the target is missing, install it once: `rustup target add {TARGET}`"
                ),
            );
        }
        Err(e) => {
            return fail(
                &format!("cannot run `cargo`: {e}"),
                &format!("install Rust (https://rustup.rs), then `rustup target add {TARGET}`"),
            );
        }
    }
    let built = dir.join(format!("target/{TARGET}/release/{name}.wasm"));
    let dest = ext.join(format!("{name}.wasm"));
    if !built.is_file() {
        return fail(
            &format!("the build wrote no `{}`", built.display()),
            &format!(
                "the package name in `{}/Cargo.toml` must be `{name}`, with `crate-type = [\"cdylib\", \"rlib\"]`",
                dir.display()
            ),
        );
    }
    // Par un fichier voisin puis un renommage : jamais un module à moitié
    // écrit sous son nom. Jamais un lien suivi non plus (rapport n° 63,
    // m8) : le voisin est retiré s'il existe, lien compris, puis créé par
    // cette commande seulement (`create_new`) ; le renommage remplace le
    // nom final, qu'il soit un fichier ou un lien.
    let tmp = ext.join(format!("{name}.wasm.part"));
    let copy = || -> std::io::Result<u64> {
        std::fs::create_dir_all(&ext)?;
        if tmp.symlink_metadata().is_ok() {
            std::fs::remove_file(&tmp)?;
        }
        let mut from = std::fs::File::open(&built)?;
        let mut to = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        let bytes = std::io::copy(&mut from, &mut to)?;
        to.sync_all()?;
        std::fs::rename(&tmp, &dest)?;
        Ok(bytes)
    };
    match copy() {
        Ok(bytes) => {
            say(&format!(
                "ok: {} ({bytes} bytes)\n  next: `lingot check {app}` verifies the module and records its fingerprint in ext/modules.lock",
                dest.display()
            ));
            ExitCode::SUCCESS
        }
        Err(e) => {
            if !is_link(&tmp) {
                let _ = std::fs::remove_file(&tmp);
            }
            fail(
                &format!("cannot copy `{}` to `{}`: {e}", built.display(), dest.display()),
                &format!("make `{}` a writable folder of the application", ext.display()),
            )
        }
    }
}

#[cfg(test)]
mod reserved_tests {
    use super::reserved_in_export;

    /// Rapport n° 68 (m5).
    #[test]
    fn a_block_comment_does_not_hide_a_reserved_word() {
        let src = "lingot_kit::export! {\n    /* c */ fn match(n: int) -> int;\n}\n";
        assert_eq!(reserved_in_export(src), Some(("match".to_string(), "a function")));
        let src = "/* export! { fn gen(n: int) -> int; } */\nlingot_kit::export! {\n    fn ok(n: int) -> int; // fn type(n: int)\n}\n";
        assert_eq!(reserved_in_export(src), None);
        let src = "lingot_kit::export! {\n    fn /* a /* nested */ b */ gen(n: int) -> int;\n}\n";
        assert_eq!(reserved_in_export(src), Some(("gen".to_string(), "a function")));
    }

    #[test]
    fn a_name_the_kit_exports_itself_is_found() {
        for name in ["memory", "lingot_alloc"] {
            let src = format!("lingot_kit::export! {{\n    fn {name}(n: int) -> int;\n}}\n");
            assert_eq!(reserved_in_export(&src), Some((name.to_string(), "a function")));
        }
    }

    /// Rapport n° 67 (m11) : `gen` est réservé depuis l'édition 2024.
    #[test]
    fn a_function_named_by_a_reserved_word_is_found() {
        let src = "fn gen(n: i64) -> String { String::new() }\nlingot_kit::export! {\n    fn slug(title: text) -> text;\n    fn gen(n: int) -> text;\n}\n";
        assert_eq!(reserved_in_export(src), Some(("gen".to_string(), "a function")));
    }

    #[test]
    fn a_parameter_named_by_a_reserved_word_is_found() {
        let src = "lingot_kit::export! {\n    fn kind(type: text, n: int) -> text;\n}\n";
        assert_eq!(reserved_in_export(src), Some(("type".to_string(), "a parameter")));
    }

    #[test]
    fn ordinary_names_pass() {
        let src = "lingot_kit::export! {\n    fn slug(title: text) -> text;\n    fn generate(n: int) -> text;\n}\n";
        assert_eq!(reserved_in_export(src), None);
        assert_eq!(reserved_in_export("fn gen() {}"), None);
        // La mention de la macro dans un commentaire n'est pas son appel.
        let src = "//! `export!` lists { them }.\nlingot_kit::export! {\n    fn gen(n: int) -> text;\n}\n";
        assert_eq!(reserved_in_export(src), Some(("gen".to_string(), "a function")));
    }
}

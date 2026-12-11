//! `lingot ext new` et `lingot ext build` (11 décembre 2026) : le squelette
//! d'un module d'extension, avec sa copie du kit, et sa construction.

use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_lingot");

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn app(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-cli-extkit-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lingot.toml"), "name = \"x\"\n").unwrap();
    dir
}

fn run(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(BIN).args(args).output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

/// Les fichiers d'un dossier, chemins relatifs triés.
fn files(dir: &Path) -> Vec<String> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                out.push(p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

#[test]
fn ext_new_writes_a_module_with_its_copy_of_the_kit() {
    let dir = app("new");
    let (code, out, err) = run(&["ext", "new", dir.to_str().unwrap(), "pricing"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.starts_with("ok: wrote "), "{out}");
    // Les étapes suivantes sont dites.
    assert!(
        out.contains("lingot ext build") && out.contains("lingot check"),
        "{out}"
    );
    let module = dir.join("ext-src/pricing");
    assert_eq!(
        files(&module),
        [
            ".cargo/config.toml",
            ".gitignore",
            "Cargo.toml",
            "kit/Cargo.toml",
            "kit/src/csv.rs",
            "kit/src/json.rs",
            "kit/src/lib.rs",
            "src/lib.rs",
        ]
    );
    // La copie du kit est celle du dépôt, octet pour octet.
    for f in ["lib.rs", "json.rs", "csv.rs"] {
        assert_eq!(
            std::fs::read(module.join("kit/src").join(f)).unwrap(),
            std::fs::read(root().join("kit/lingot-kit/src").join(f)).unwrap(),
            "{f}"
        );
    }
    // Aucune dépendance hors du dossier.
    let manifest = std::fs::read_to_string(module.join("Cargo.toml")).unwrap();
    assert!(manifest.contains("lingot-kit = { path = \"kit\" }"), "{manifest}");
    assert!(manifest.contains("name = \"pricing\""), "{manifest}");
    let kit = std::fs::read_to_string(module.join("kit/Cargo.toml")).unwrap();
    assert!(!kit.contains("[dependencies]"), "{kit}");
    // Le squelette déclare sa fonction comme la source Lingot la déclarera.
    let lib = std::fs::read_to_string(module.join("src/lib.rs")).unwrap();
    assert!(
        lib.contains("lingot_kit::export! {\n    fn slug(title: text) -> text;\n}"),
        "{lib}"
    );
    assert!(
        lib.contains("extern function slug(title text) returns text from \"pricing.wasm\";"),
        "{lib}"
    );
    // `ext/` ne reçoit rien tant que rien n'est construit.
    assert!(!dir.join("ext").exists());

    // Un module qui existe n'est pas écrasé.
    std::fs::write(module.join("src/lib.rs"), "// mine\n").unwrap();
    let (code, _, err) = run(&["ext", "new", dir.to_str().unwrap(), "pricing"]);
    assert_eq!(code, 2);
    assert!(err.contains("already exists") && err.contains("\n  fix: "), "{err}");
    assert_eq!(std::fs::read_to_string(module.join("src/lib.rs")).unwrap(), "// mine\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ext_new_refuses_a_bad_name_or_a_folder_that_is_not_an_application() {
    let dir = app("refused");
    for name in ["Pricing", "9lives", "a-b", "../x", "kit", ""] {
        let (code, _, err) = run(&["ext", "new", dir.to_str().unwrap(), name]);
        assert_eq!(code, 2, "{name}: {err}");
        assert!(
            err.contains("is not a module name") && err.contains("\n  fix: "),
            "{name}: {err}"
        );
    }
    assert!(!dir.join("ext-src").exists());
    let empty = dir.join("nowhere");
    let (code, _, err) = run(&["ext", "new", empty.to_str().unwrap(), "pricing"]);
    assert_eq!(code, 2);
    assert!(err.contains("is not an application folder"), "{err}");
    // Construire un module qui n'existe pas : la commande qui le crée.
    let (code, _, err) = run(&["ext", "build", dir.to_str().unwrap(), "pricing"]);
    assert_eq!(code, 2);
    assert!(err.contains("lingot ext new"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// L'exemple embarque la même copie du kit : `lingot ext new` l'a écrite.
#[test]
fn the_example_module_carries_the_kit_of_the_repository() {
    let module = root().join("examples/extension/app/ext-src/tarifs");
    for f in ["lib.rs", "json.rs", "csv.rs"] {
        assert_eq!(
            std::fs::read(module.join("kit/src").join(f)).unwrap(),
            std::fs::read(root().join("kit/lingot-kit/src").join(f)).unwrap(),
            "{f}: copy kit/lingot-kit/src/{f} to examples/extension/app/ext-src/tarifs/kit/src/"
        );
    }
}

/// Le squelette compile tel quel et `lingot check` accepte le module. Demande
/// `cargo` et la cible `wasm32-unknown-unknown` : sans elle, l'erreur dit
/// comment l'installer, et l'essai s'arrête là.
#[test]
fn the_skeleton_builds_and_its_function_is_declared() {
    let dir = app("build");
    let at = dir.to_str().unwrap();
    assert_eq!(run(&["ext", "new", at, "pricing"]).0, 0);
    let (code, out, err) = run(&["ext", "build", at, "pricing"]);
    if code != 0 {
        assert!(err.contains("rustup target add wasm32-unknown-unknown"), "{err}");
        let installed = Command::new("rustup").args(["target", "list", "--installed"]).output();
        let has_target = installed.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("wasm32-unknown-unknown"));
        assert!(!has_target, "the target is installed and the build failed: {err}");
        return;
    }
    assert!(out.contains("ext/pricing.wasm"), "{out}");
    let wasm = std::fs::read(dir.join("ext/pricing.wasm")).unwrap();
    assert!(
        wasm.starts_with(b"\0asm") && wasm.len() < 100_000,
        "{} bytes",
        wasm.len()
    );
    assert!(!dir.join("ext/pricing.wasm.part").exists());

    // L'application qui déclare la fonction du squelette passe `check`.
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(
        dir.join("lingot.toml"),
        "name = \"x\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/x.redb\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("templates/login.html"),
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    )
    .unwrap();
    std::fs::write(
        dir.join("app.lingot"),
        "table posts (id id primary key, slug text not null);
extern function slug(title text) returns text from \"pricing.wasm\";
action post(title text) as
begin
  let s = slug(:title);
  check :s is not null else 'bad_title';
  insert into posts (slug) values (:s);
end;
policy post: authenticated;
page \"/login\" () render \"login.html\";
",
    )
    .unwrap();
    let (code, out, err) = run(&["check", at]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.contains("1 extension module(s) recorded in ext/modules.lock"),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

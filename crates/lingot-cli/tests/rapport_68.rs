//! Rapport n° 68 (14 décembre 2026), sur le vrai binaire.
//!
//! m2 : `lingot compact` sur un fichier de données absent ne crée rien et
//! le dit, au lieu de créer une base vide et d'annoncer un succès.
//! m5 : `lingot ext build` lit le bloc `export!` sans ses commentaires
//! (`/* c */ fn match` passait), refuse les deux noms que le kit exporte
//! lui-même (`memory`, `lingot_alloc`), et ne propose plus `make_<mot>` pour
//! un paramètre.

#![cfg(unix)]

use std::path::PathBuf;
use std::process::{Command, Output};

fn bin() -> String {
    std::env::var("LINGOT_BIN_UNDER_TEST").unwrap_or_else(|_| env!("CARGO_BIN_EXE_lingot").to_string())
}

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn app(name: &str) -> Dir {
    let dir = std::env::temp_dir().join(format!("lingot-cli-r68-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::write(
        dir.join("app/lingot.toml"),
        "name = \"r68\"\n[data]\npath = \"data/r.redb\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("app/app.lingot"), "table t (id id primary key);\n").unwrap();
    Dir(dir)
}

fn run(dir: &Dir, args: &[&str]) -> Output {
    Command::new(bin()).args(args).current_dir(&dir.0).output().unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn compact_without_a_data_file_creates_nothing_and_says_so() {
    let dir = app("compact");
    let o = run(&dir, &["compact", "app"]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o));
    let said = text(&o);
    assert!(
        said.contains("error[no_data_file]: there is no data file `data/r.redb` to compact"),
        "{said}"
    );
    assert!(said.contains("nothing was created"), "{said}");
    assert_eq!(said.matches("\n  fix: ").count(), 1, "{said}");
    assert!(
        said.contains("run `lingot compact app` from the directory `lingot serve` runs in"),
        "{said}"
    );
    // Rien n'est créé : ni la base, ni son dossier.
    assert!(!dir.0.join("data").exists());
}

/// Le module de `lingot ext new`, sa ligne d'export remplacée par `line`.
fn build_with(name: &str, line: &str) -> (Dir, Output) {
    let dir = app(name);
    let o = run(&dir, &["ext", "new", "app", "mb"]);
    assert!(o.status.success(), "{}", text(&o));
    let lib = dir.0.join("app/ext-src/mb/src/lib.rs");
    let src = std::fs::read_to_string(&lib).unwrap();
    let old = "fn slug(title: text) -> text;";
    assert!(src.contains(old), "{src}");
    std::fs::write(&lib, src.replace(old, &format!("{old}\n    {line}"))).unwrap();
    let o = run(&dir, &["ext", "build", "app", "mb"]);
    // `cargo` n'a pas tourné.
    assert!(!dir.0.join("app/ext-src/mb/target").exists());
    (dir, o)
}

#[test]
fn ext_build_reads_the_export_block_without_its_comments() {
    let (_dir, o) = build_with("comment", "/* c */ fn match(n: int) -> text;");
    assert!(!o.status.success());
    let said = text(&o);
    assert!(
        said.contains("exports a function named `match`, a reserved word of Rust"),
        "{said}"
    );
    assert!(said.contains("`make_match`"), "{said}");
}

#[test]
fn ext_build_refuses_the_names_the_kit_exports_itself() {
    for name in ["memory", "lingot_alloc"] {
        let (_dir, o) = build_with(name, &format!("fn {name}(n: int) -> text;"));
        assert!(!o.status.success(), "{name}");
        let said = text(&o);
        assert!(
            said.contains(&format!(
                "exports a function named `{name}`, a name every module already exports for Lingot"
            )),
            "{said}"
        );
        assert!(said.contains(&format!("`make_{name}`")), "{said}");
    }
}

#[test]
fn ext_build_proposes_a_parameter_name_for_a_parameter() {
    let (_dir, o) = build_with("param", "fn pick(type: int) -> text;");
    assert!(!o.status.success());
    let said = text(&o);
    assert!(
        said.contains("exports a parameter named `type`, a reserved word of Rust"),
        "{said}"
    );
    assert!(said.contains("rename the parameter in `src/lib.rs`"), "{said}");
    assert!(said.contains("`type_`") && said.contains("`type_value`"), "{said}");
    assert!(!said.contains("make_type"), "{said}");
    assert!(!said.contains("declaration of the application"), "{said}");
}

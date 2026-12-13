//! Rapport n° 67 (13 décembre 2026), sur le vrai binaire.
//!
//! m7 : `lingot compact <app>` rend au système les pages libres du fichier
//! de données, serveur arrêté ; les lignes restent.
//! m3 : à l'import, une valeur au-delà du plafond d'un `text` ne se voit pas
//! proposer de relever une colonne déjà au plafond.
//! m11 : `lingot ext build` nomme la fonction qui porte un mot réservé de
//! Rust, avant `cargo`.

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

fn app(name: &str, source: &str) -> Dir {
    let dir = std::env::temp_dir().join(format!("lingot-cli-r67-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::create_dir_all(dir.join("seed")).unwrap();
    std::fs::write(
        dir.join("app/lingot.toml"),
        "name = \"r67\"\n[data]\npath = \"data/r.redb\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("app/app.lingot"), source).unwrap();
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

const DOCS: &str = "table docs (id id primary key, title text not null, body text max_bytes 16777216);\n";

fn seed(dir: &Dir, rows: usize, bytes: usize) {
    let mut csv = String::from("id,title,body\n");
    for i in 1..=rows {
        csv.push_str(&format!("{i},t{i},{}\n", "a".repeat(bytes)));
    }
    std::fs::write(dir.0.join("seed/docs.csv"), csv).unwrap();
}

#[test]
fn compact_returns_the_free_pages_and_keeps_the_rows() {
    let dir = app("compact", DOCS);
    seed(&dir, 6, 1 << 20);
    let o = run(&dir, &["import", "app", "--dir", "seed"]);
    assert!(o.status.success(), "{}", text(&o));
    let export = |to: &str| {
        let o = run(&dir, &["export", "app", to]);
        assert!(o.status.success(), "{}", text(&o));
        std::fs::read(dir.0.join(to).join("docs.csv")).unwrap()
    };
    let before = export("out-before");
    let size = || std::fs::metadata(dir.0.join("data/r.redb")).unwrap().len();
    let had = size();
    let o = run(&dir, &["compact", "app"]);
    assert!(o.status.success(), "{}", text(&o));
    let said = text(&o);
    assert!(
        said.starts_with("data file `data/r.redb`: ")
            && said.contains(" bytes before, ")
            && said.contains(" freed), in "),
        "{said}"
    );
    assert!(said.contains(&format!("{had} bytes before")), "{said}");
    assert!(size() <= had, "{} > {had}", size());
    assert!(said.contains(&format!("{} after", size())), "{said}");
    // Les lignes sont là, octet pour octet.
    assert!(before == export("out-after"));
    // La commande est dans l'usage.
    let o = run(&dir, &[]);
    assert!(text(&o).contains("lingot compact <app>"), "{}", text(&o));
}

#[test]
fn an_import_over_the_ceiling_names_the_file_column() {
    let dir = app("import", DOCS);
    // Sous le plafond d'une colonne plus petite : relever se propose.
    std::fs::write(
        dir.0.join("app/app.lingot"),
        "table docs (id id primary key, title text not null, body text max_bytes 100000);\n",
    )
    .unwrap();
    seed(&dir, 1, 100_001);
    let o = run(&dir, &["import", "app", "--dir", "seed"]);
    assert!(!o.status.success());
    let said = text(&o);
    assert!(
        said.contains("raise the limit in the schema with `body text max_bytes <n>` (at most 16777216)"),
        "{said}"
    );
    // Au plafond + 1 : plus rien à relever, la sortie est `file`.
    std::fs::write(dir.0.join("app/app.lingot"), DOCS).unwrap();
    seed(&dir, 1, 16_777_217);
    let o = run(&dir, &["import", "app", "--dir", "seed"]);
    assert!(!o.status.success());
    let said = text(&o);
    assert!(
        said.contains("a value of 16777217 bytes does not fit the column `body`, which keeps 16777216 bytes at most: a `text` column never keeps more than 16777216 bytes (`max_bytes`): keep the content as a `file` column; nothing was imported"),
        "{said}"
    );
    assert!(!said.contains("raise the limit"), "{said}");
}

#[test]
fn ext_build_names_a_function_called_by_a_reserved_word() {
    let dir = app("ext", "table t (id id primary key);\n");
    let o = run(&dir, &["ext", "new", "app", "mb"]);
    assert!(o.status.success(), "{}", text(&o));
    let lib = dir.0.join("app/ext-src/mb/src/lib.rs");
    let src = std::fs::read_to_string(&lib).unwrap();
    assert!(src.contains("fn slug(title: text) -> text;"), "{src}");
    std::fs::write(
        &lib,
        src.replace(
            "fn slug(title: text) -> text;",
            "fn slug(title: text) -> text;\n    fn gen(n: int) -> text;",
        ),
    )
    .unwrap();
    let o = run(&dir, &["ext", "build", "app", "mb"]);
    assert!(!o.status.success());
    let said = text(&o);
    assert!(
        said.contains(
            "exports a function named `gen`, a reserved word of Rust: `lingot_kit::export!` cannot declare it"
        ),
        "{said}"
    );
    assert!(
        said.contains("rename it in `src/lib.rs`") && said.contains("`make_gen`"),
        "{said}"
    );
    // `cargo` n'a pas tourné.
    assert!(!dir.0.join("app/ext-src/mb/target").exists());
}

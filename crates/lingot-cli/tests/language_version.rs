//! Version du langage (issue #14), sur le vrai binaire : `lingot version`,
//! `lingot upgrade` (écrit la déclaration, garde le reste à l'octet, vérifie
//! ensuite ; `--dry-run` n'écrit rien) et les refus de `lingot check`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_lingot");

/// Copie de `examples/notes/app`, sans données.
fn copy(name: &str) -> PathBuf {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/notes/app");
    let dir = std::env::temp_dir().join(format!("lingot-cli-language-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_tree(&src, &dir);
    dir
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (p, name) = (e.path(), e.file_name());
        if p.is_dir() {
            if name != "data" {
                copy_tree(&p, &to.join(&name));
            }
        } else {
            std::fs::copy(&p, to.join(&name)).unwrap();
        }
    }
}

fn run(args: &[&str]) -> Output {
    Command::new(BIN).args(args).output().unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn version_prints_the_language_range() {
    for arg in ["version", "--version"] {
        let o = run(&[arg]);
        assert!(o.status.success(), "{}", text(&o));
        assert!(text(&o).contains("language 0.1 (reads 0.1 to 0.1)"), "{}", text(&o));
    }
}

#[test]
fn upgrade_declares_the_version_and_keeps_the_rest() {
    let dir = copy("up");
    let app = dir.to_str().unwrap();
    let toml = std::fs::read_to_string(dir.join("lingot.toml")).unwrap();
    assert!(!toml.contains("lingot ="));

    // `--dry-run` : dit ce qui changerait, n'écrit rien.
    let o = run(&["upgrade", app, "--dry-run"]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("declares `lingot = \"0.1\"`"), "{}", text(&o));
    assert!(text(&o).contains("nothing written"), "{}", text(&o));
    assert_eq!(std::fs::read_to_string(dir.join("lingot.toml")).unwrap(), toml);

    let o = run(&["upgrade", app]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("ok: `lingot check` passes"), "{}", text(&o));
    assert_eq!(
        std::fs::read_to_string(dir.join("lingot.toml")).unwrap(),
        format!("lingot = \"0.1\"\n{toml}")
    );

    // Une seconde fois : rien à faire.
    let o = run(&["upgrade", app]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("already in Lingot language 0.1"), "{}", text(&o));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_newer_or_unreadable_version_is_refused() {
    let dir = copy("refus");
    let app = dir.to_str().unwrap();
    let toml = std::fs::read_to_string(dir.join("lingot.toml")).unwrap();
    for (decl, want) in [
        (
            "lingot = \"0.2\"",
            "written in Lingot language 0.2; this binary reads 0.1 to 0.1",
        ),
        ("lingot = 0.1", "`lingot` must be a quoted language version"),
        ("lingot = \"0.1.0\"", "`lingot` must be a quoted language version"),
    ] {
        let written = format!("{decl}\n{toml}");
        std::fs::write(dir.join("lingot.toml"), &written).unwrap();
        let o = run(&["check", app]);
        assert_eq!(o.status.code(), Some(1), "{decl}: {}", text(&o));
        assert!(
            text(&o).contains("E0130") && text(&o).contains(want),
            "{decl}: {}",
            text(&o)
        );
        assert!(text(&o).contains("fix:"), "{}", text(&o));
        // `upgrade` refuse aussi, sans rien écrire.
        let o = run(&["upgrade", app]);
        assert_eq!(o.status.code(), Some(2), "{decl}: {}", text(&o));
        assert_eq!(std::fs::read_to_string(dir.join("lingot.toml")).unwrap(), written);
    }
    // Déclarée : la version courante passe.
    std::fs::write(dir.join("lingot.toml"), format!("lingot = \"0.1\"\n{toml}")).unwrap();
    let o = run(&["check", app]);
    assert!(o.status.success(), "{}", text(&o));
    let _ = std::fs::remove_dir_all(&dir);
}

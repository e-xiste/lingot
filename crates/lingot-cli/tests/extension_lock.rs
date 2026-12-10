//! Empreinte des modules d'extension (10 décembre 2026), sur le vrai binaire :
//! `lingot check` l'enregistre dans `ext/modules.lock`, `lingot serve` refuse
//! un module changé depuis (E0554), `lingot dev` ne contrôle pas.

#![cfg(unix)]

use std::io::Read;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_lingot");

fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/extension/app")
}

/// Copie l'application d'exemple, sans son empreinte, sur le port `port`.
fn copy(name: &str, port: u16) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-cli-extlock-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["templates", "ext"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
        for e in std::fs::read_dir(example().join(sub)).unwrap().flatten() {
            if e.file_name() != "modules.lock" {
                std::fs::copy(e.path(), dir.join(sub).join(e.file_name())).unwrap();
            }
        }
    }
    std::fs::copy(example().join("app.lingot"), dir.join("app.lingot")).unwrap();
    std::fs::write(
        dir.join("lingot.toml"),
        format!(
            "name = \"extension\"\n[server]\nport = {port}\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/extension.redb\"\n"
        ),
    )
    .unwrap();
    dir
}

fn run(args: &[&str], dir: &Path) -> (i32, String, String) {
    let out = Command::new(BIN)
        .args(args)
        .arg(dir)
        .env("LINGOT_SECRET", "0123456789abcdef0123456789abcdef")
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Ajoute au module une section personnalisée : toujours valide, autre
/// empreinte. Ce que fait une reconstruction, ou une main étrangère.
fn alter(dir: &Path) {
    let path = dir.join("ext/tarifs.wasm");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.extend([0, 2, 1, b'x']);
    std::fs::write(&path, bytes).unwrap();
}

#[test]
fn check_records_the_fingerprint_and_serve_refuses_a_changed_module() {
    let port = free_port();
    let dir = copy("refuse", port);
    let lock = dir.join("ext/modules.lock");

    // Jamais vérifiée : `lingot serve` ne sert pas le module.
    let (code, _, err) = run(&["serve"], &dir);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("error[E0554]"), "{err}");
    assert!(
        err.contains("no fingerprint is recorded for extension module `ext/tarifs.wasm`"),
        "{err}"
    );
    assert!(err.contains("fix: run `lingot check <app>`"), "{err}");
    assert!(err.contains("app.lingot:"), "{err}");
    // Refusé avant d'ouvrir la base : rien n'est créé.
    assert!(!dir.join("data").exists());

    // `lingot check` enregistre.
    let (code, out, err) = run(&["check"], &dir);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("1 extension module(s) recorded in ext/modules.lock"),
        "{out}"
    );
    let recorded = std::fs::read_to_string(&lock).unwrap();
    assert!(
        recorded.ends_with("  tarifs.wasm\n") && recorded.len() == 64 + 2 + 11 + 1,
        "{recorded}"
    );
    let (_, json, _) = run(&["check", "--json"], &dir);
    assert!(json.contains("\"extension_modules\":1"), "{json}");
    // La même empreinte que `lingot access`.
    let (_, access, _) = run(&["access"], &dir);
    assert!(access.contains(&format!("sha256 {}", &recorded[..64])), "{access}");

    // Le module est remplacé après la vérification.
    alter(&dir);
    let (code, _, err) = run(&["serve"], &dir);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("error[E0554]"), "{err}");
    assert!(err.contains("is not the one `lingot check` recorded"), "{err}");
    assert!(err.contains(&format!("recorded {}", &recorded[..64])), "{err}");
    assert!(!dir.join("data").exists());

    // Vérifié de nouveau : l'empreinte suit, et le serveur démarre.
    let (code, _, err) = run(&["check"], &dir);
    assert_eq!(code, 0, "{err}");
    assert_ne!(std::fs::read_to_string(&lock).unwrap(), recorded);
    let mut child = Command::new(BIN)
        .arg("serve")
        .arg(&dir)
        .env("LINGOT_SECRET", "0123456789abcdef0123456789abcdef")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    let mut up = false;
    while started.elapsed() < Duration::from_secs(20) {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            up = true;
            break;
        }
        if child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    let mut err = String::new();
    let _ = child.stderr.take().map(|mut e| e.read_to_string(&mut err));
    assert!(!err.contains("E0554"), "{err}");
    // Le port a pu être pris par un autre test entre-temps : seul un refus
    // pour une autre raison que le port compte.
    assert!(up || err.contains("ddress"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `lingot check` sur un module altéré *invalide* reste un refus à la
/// vérification (E0550), et n'enregistre rien.
#[test]
fn a_broken_module_is_refused_by_check_and_nothing_is_recorded() {
    let dir = copy("broken", free_port());
    let path = dir.join("ext/tarifs.wasm");
    let mut bytes = std::fs::read(&path).unwrap();
    let half = bytes.len() / 2;
    bytes.truncate(half);
    std::fs::write(&path, bytes).unwrap();
    let (code, _, err) = run(&["check"], &dir);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("error[E0550]"), "{err}");
    assert!(err.contains("fix: "), "{err}");
    assert!(!dir.join("ext/modules.lock").exists());
    let (code, _, err) = run(&["serve"], &dir);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("error[E0550]"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

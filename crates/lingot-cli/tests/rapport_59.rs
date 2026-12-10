//! Rapport n° 59 (10 décembre 2026), sur le vrai binaire : l'import
//! respecte le quota de l'application (m4) ; un objet abîmé ne bloque plus
//! l'exploitant (M2 : `backup --skip-damaged`, `restore` qui répare,
//! `storage verify` qui nomme la table et la ligne).

#![cfg(unix)]

use std::path::PathBuf;
use std::process::{Command, Output};

const SOURCE: &str = "
table profiles (id id primary key, handle text not null, avatar file);
action add(handle text) as begin insert into profiles (handle) values (:handle); end;
policy add: operator;
page \"/login\" () render \"login.html\";
";

const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49,
    0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D,
    0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

struct AppDir(PathBuf);

impl Drop for AppDir {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

/// Une application ; `storage` : la section `[storage]`, ou rien.
fn write_app(name: &str, storage: &str) -> AppDir {
    let dir = std::env::temp_dir().join(format!("lingot-cli-r59-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    std::fs::write(
        dir.join("app/lingot.toml"),
        format!(
            "name = \"pics\"\n[server]\nport = 8117\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/p.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n[uploads]\nmax_file_bytes = 100000\n{storage}"
        ),
    )
    .unwrap();
    std::fs::write(dir.join("app/app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("app/templates/login.html"), "<p>login</p>").unwrap();
    AppDir(dir)
}

fn lingot(app: &AppDir, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lingot"))
        .args(args)
        .current_dir(&app.0)
        .env_remove("TEST_TOKEN")
        .output()
        .unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// Un dossier de départ : une ligne par fichier, `files/<rang>.bin`.
fn seed(app: &AppDir, files: &[&[u8]]) {
    let s = app.0.join("seed");
    std::fs::create_dir_all(s.join("files")).unwrap();
    let mut csv = String::from("id,handle,avatar\n");
    for (i, bytes) in files.iter().enumerate() {
        std::fs::write(s.join(format!("files/{i}.bin")), bytes).unwrap();
        csv.push_str(&format!("{},h{i},files/{i}.bin\n", i + 1));
    }
    std::fs::write(s.join("profiles.csv"), csv).unwrap();
}

/// m4 : un import qui dépasse `[storage] max_bytes` est refusé, rien n'est
/// importé. Avant : 37 Mo entraient dans une application à 5 Mio.
#[test]
fn m4_an_import_over_the_application_quota_is_refused() {
    let second = [PNG, b"x"].concat();
    let app = write_app("m4", "[storage]\nmax_bytes = 100\n");
    seed(&app, &[PNG, &second]);
    let out = lingot(&app, &["import", "app", "--dir", "seed"]);
    let said = text(&out);
    assert!(!out.status.success(), "{said}");
    assert!(said.contains("import_quota"), "{said}");
    assert!(said.contains("max_bytes"), "{said}");
    let out = lingot(&app, &["storage", "app"]);
    let said = text(&out);
    assert!(
        said.contains("0 file reference(s), 0 distinct object(s), 0 bytes"),
        "{said}"
    );
    // Sous le quota : le même contenu deux fois ne compte qu'une fois.
    let app = write_app("m4-ok", "[storage]\nmax_bytes = 100\n");
    seed(&app, &[PNG, PNG]);
    let out = lingot(&app, &["import", "app", "--dir", "seed"]);
    assert!(out.status.success(), "{}", text(&out));
    let said = text(&lingot(&app, &["storage", "app"]));
    assert!(
        said.contains("2 file reference(s), 1 distinct object(s), 70 bytes"),
        "{said}"
    );
}

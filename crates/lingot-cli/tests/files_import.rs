//! `lingot import` et `lingot export` des fichiers téléversés, sur le vrai
//! binaire (8 décembre 2026) : un dossier de départ charge ses fichiers sous
//! `files/`, `[uploads] max_file_bytes` de l'application borne chaque
//! fichier, un chemin hostile est refusé, et l'aller-retour export → import
//! → export redonne les mêmes octets.

#![cfg(unix)]

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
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

/// Une application dont un fichier fait au plus 100 octets.
fn write_app(name: &str) -> AppDir {
    let dir = std::env::temp_dir().join(format!("lingot-cli-files-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    std::fs::write(
        dir.join("app/lingot.toml"),
        "name = \"pics\"\n[server]\nport = 8117\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/p.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n[uploads]\nmax_file_bytes = 100\n",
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

fn tree(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(root: &Path, d: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for e in std::fs::read_dir(d).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                out.push((
                    path.strip_prefix(root).unwrap().to_string_lossy().into_owned(),
                    std::fs::read(&path).unwrap(),
                ));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

fn seed(app: &AppDir, csv: &str) -> PathBuf {
    let s = app.0.join("seed");
    std::fs::create_dir_all(s.join("files/avatars")).unwrap();
    std::fs::write(s.join("files/avatars/star.png"), PNG).unwrap();
    std::fs::write(s.join("profiles.csv"), csv).unwrap();
    s
}

#[test]
fn a_seed_with_files_imports_and_exports_back_identically() {
    let app = write_app("round");
    seed(
        &app,
        "id,handle,avatar\n1,star,files/avatars/star.png\n2,none,\n4,again,files/avatars/star.png\n",
    );
    let out = lingot(&app, &["import", "app", "--dir", "seed"]);
    assert!(out.status.success(), "{}", text(&out));

    let out = lingot(&app, &["export", "app", "out1"]);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    assert!(
        said.contains("uploaded files: 2 under `files/<reference>/<name>`"),
        "{said}"
    );
    let got = tree(&app.0.join("out1"));
    let names: Vec<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "auth_user.csv",
            "files/1/star.png",
            "files/2/star.png",
            "lingot-export.csv",
            "profiles.csv"
        ]
    );
    let csv = String::from_utf8(got[4].1.clone()).unwrap();
    assert_eq!(
        csv,
        "id,handle,avatar\n1,star,files/1/star.png\n2,none,\n4,again,files/2/star.png\n"
    );
    assert!(String::from_utf8_lossy(&got[3].1).ends_with("lingot-files,2,3\n"));
    assert_eq!(got[1].1, PNG);

    // Import de l'export dans une autre base, puis nouvel export : mêmes octets.
    let other = write_app("round-back");
    std::fs::rename(app.0.join("out1"), other.0.join("back")).unwrap();
    let out = lingot(&other, &["import", "app", "--dir", "back"]);
    assert!(out.status.success(), "{}", text(&out));
    let out = lingot(&other, &["export", "app", "out2"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(tree(&other.0.join("out2")), got);
}

#[test]
fn hostile_or_oversized_files_are_refused_and_the_data_file_stays_empty() {
    let outside = std::env::temp_dir().join(format!("lingot-cli-files-{}-outside.png", std::process::id()));
    std::fs::write(&outside, PNG).unwrap();
    type Setup = fn(&Path, &Path);
    let cases: [(&str, &str, Setup); 5] = [
        ("files/../profiles.csv", "import_file_path", |_, _| {}),
        ("/etc/hostname", "import_file_path", |_, _| {}),
        ("files/out.png", "import_file_link", |s, o| {
            symlink(o, s.join("files/out.png")).unwrap()
        }),
        ("files/none.png", "import_file_missing", |_, _| {}),
        // `[uploads] max_file_bytes = 100` de l'application, pas le défaut.
        ("files/big.png", "import_file_too_large", |s, _| {
            std::fs::write(s.join("files/big.png"), [0x89; 101]).unwrap()
        }),
    ];
    for (i, (path, code, setup)) in cases.into_iter().enumerate() {
        let app = write_app(&format!("bad{i}"));
        let s = seed(
            &app,
            &format!("id,handle,avatar\n1,star,files/avatars/star.png\n2,bad,{path}\n"),
        );
        setup(&s, &outside);
        let out = lingot(&app, &["import", "app", "--dir", "seed"]);
        let said = text(&out);
        assert!(!out.status.success(), "{path}: {said}");
        assert!(
            said.contains(&format!("profiles.csv:3: {code}: column `avatar`, `{path}`")),
            "{said}"
        );
        // Rien d'importé : l'export ne compte aucun fichier ni aucune ligne.
        let out = lingot(&app, &["export", "app", "out"]);
        assert!(out.status.success(), "{}", text(&out));
        let csv = std::fs::read_to_string(app.0.join("out/profiles.csv")).unwrap();
        assert_eq!(csv, "id,handle,avatar\n", "{path}");
        assert!(!app.0.join("out/files").exists(), "{path}");
    }
    let _ = std::fs::remove_file(&outside);
}

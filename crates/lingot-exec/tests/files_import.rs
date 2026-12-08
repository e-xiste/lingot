//! Fichiers téléversés et `lingot import` / `lingot export` (8 décembre
//! 2026), sans serveur : une colonne `file` d'un CSV donne un chemin sous
//! `files/` ; chemins hostiles refusés sans rien écrire ; l'export écrit
//! `files/<référence>/<nom>` et l'aller-retour est exact, références (donc
//! `ETag` d'une image) comprises.

#![cfg(unix)]

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::run_action_operator;
use lingot_store::export::export_closed;
use lingot_store::import::import_dir_limited;
use lingot_store::migrate::{Mode, sync};
use lingot_store::schema::TREE_FILES;
use lingot_store::value::{FileKind, FileValue};
use lingot_store::{Reader, Store};
use std::ops::Bound;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

const TOML: &str = "name = \"pics\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/p.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table profiles (id id primary key, handle text not null, avatar file) with history;
table posts (id id primary key, body text not null, photo file not null);
action add_profile(handle text, avatar file = null) as
begin insert into profiles (handle, avatar) values (:handle, :avatar); end;
policy add_profile: operator;
action add_post(body text, photo file) as
begin insert into posts (body, photo) values (:body, :photo); end;
policy add_post: operator;
action wipe_post(id id) as begin delete from posts where id = :id; end;
policy wipe_post: operator;
page \"/login\" () render \"login.html\";
";

/// Plus gros fichier admis par ces essais (`[uploads] max_file_bytes`).
const MAX: usize = 1000;

fn program() -> Program {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.to_string())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lingot-exec-files-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn open(path: &Path, p: &Program) -> Store {
    let store = Store::open(path, &p.schema.trees, 16 << 20).unwrap();
    sync(&store, &p.schema, &p.migrations, Mode::Refuse).unwrap();
    store
}

fn run(store: &Store, p: &Program, name: &str, params: Vec<Value>) {
    let a = &p.actions[p.action(name).unwrap()];
    store
        .write(true, |w| run_action_operator(&p.schema, w, a, params, 0, 0))
        .unwrap();
}

fn file(name: &str, content: &[u8]) -> Value {
    Value::File(Box::new(FileValue::received(name, content)))
}

/// Contenus rangés : (référence, octets).
fn blobs(store: &Store) -> Vec<(u64, Vec<u8>)> {
    let r = store.read().unwrap();
    let mut out = Vec::new();
    r.scan(TREE_FILES, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        out.push((u64::from_be_bytes(k.try_into().unwrap()), v.to_vec()));
        Ok(true)
    })
    .unwrap();
    out
}

/// La colonne `col` de chaque ligne de `table` : (id, fichier ou rien).
fn column(store: &Store, p: &Program, table: &str, col: &str) -> Vec<(u64, Option<FileValue>)> {
    let t = &p.schema.tables[p.schema.table(table).unwrap()];
    let c = t.col(col).unwrap();
    let r = store.read().unwrap();
    let mut out = Vec::new();
    r.scan(t.tree, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        let id = u64::from_be_bytes(k.try_into().unwrap());
        out.push((
            id,
            match t.layout.get(v, id, c) {
                Value::File(f) => Some(*f),
                _ => None,
            },
        ));
        Ok(true)
    })
    .unwrap();
    out
}

fn rows(store: &Store, p: &Program, table: &str) -> usize {
    column(store, p, table, "id").len()
}

/// Tous les fichiers d'un dossier, à toute profondeur : (chemin relatif, octets).
fn tree(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(root: &Path, d: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for e in std::fs::read_dir(d).unwrap() {
            let e = e.unwrap();
            let path = e.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                out.push((rel, std::fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

fn hash(pw: &[String]) -> Vec<String> {
    pw.to_vec()
}

/// Une image PNG de 1×1 pixel, complète.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49,
    0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D,
    0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

#[test]
fn a_seed_folder_loads_its_files() {
    let p = program();
    let d = dir("seed");
    let seed = d.join("seed");
    std::fs::create_dir_all(seed.join("files/avatars")).unwrap();
    std::fs::create_dir_all(seed.join("files/posts")).unwrap();
    std::fs::write(seed.join("files/avatars/star.png"), PNG).unwrap();
    std::fs::write(seed.join("files/posts/a photo, été.jpg"), b"\xFF\xD8\xFF\xE0jpeg").unwrap();
    // Le nom ment : le type se lit au contenu.
    std::fs::write(seed.join("files/posts/readme.txt"), PNG).unwrap();
    std::fs::write(seed.join("files/posts/doc.bin"), b"plain text").unwrap();
    std::fs::write(
        seed.join("profiles.csv"),
        "id,handle,avatar\n1,star,files/avatars/star.png\n2,two,\n3,three,files/avatars/star.png\n",
    )
    .unwrap();
    std::fs::write(
        seed.join("posts.csv"),
        "id,body,photo\n1,hello,\"files/posts/a photo, été.jpg\"\n2,doc,files/posts/readme.txt\n4,bin,files/posts/doc.bin\n",
    )
    .unwrap();
    let store = open(&d.join("db.redb"), &p);
    let stats = import_dir_limited(&store, &p.schema, &seed, &hash, MAX).unwrap();
    assert!(stats.contains(&("profiles".to_string(), 3)), "{stats:?}");

    let avatars = column(&store, &p, "profiles", "avatar");
    let a1 = avatars[0].1.clone().unwrap();
    assert_eq!(
        (&*a1.name, a1.size, a1.kind),
        ("star.png", PNG.len() as u64, FileKind::Png)
    );
    assert!(avatars[1].1.is_none());
    // Le même chemin sert deux lignes : chacune a son contenu.
    let a3 = avatars[2].1.clone().unwrap();
    assert_ne!(a1.blob, a3.blob);
    let photos = column(&store, &p, "posts", "photo");
    let names: Vec<(&str, FileKind)> = photos
        .iter()
        .map(|(_, f)| {
            let f = f.as_ref().unwrap();
            (&*f.name, f.kind)
        })
        .collect();
    assert_eq!(
        names,
        [
            ("a photo, été.jpg", FileKind::Jpeg),
            ("readme.txt", FileKind::Png),
            ("doc.bin", FileKind::Unknown)
        ]
    );
    let stored = blobs(&store);
    assert_eq!(stored.len(), 5);
    let content = |b: u64| stored.iter().find(|x| x.0 == b).unwrap().1.clone();
    assert_eq!(content(a1.blob), PNG);
    assert_eq!(content(photos[2].1.as_ref().unwrap().blob), b"plain text");
    // Le compteur suit : un fichier envoyé ensuite prend une référence neuve.
    run(&store, &p, "add_profile", vec![Value::text("next"), file("n.png", PNG)]);
    let after = blobs(&store);
    assert_eq!(after.len(), 6);
    assert!(
        after.iter().all(|(r, _)| *r <= 6),
        "{:?}",
        after.iter().map(|x| x.0).collect::<Vec<_>>()
    );
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn hostile_paths_are_refused_and_nothing_is_written() {
    let p = program();
    let d = dir("hostile");
    let outside = d.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret.png"), PNG).unwrap();
    type Setup = fn(&Path, &Path);
    let cases: Vec<(&str, &str, Setup)> = vec![
        ("/etc/passwd", "import_file_path", |_, _| {}),
        ("files/../profiles.csv", "import_file_path", |_, _| {}),
        ("../outside/secret.png", "import_file_path", |_, _| {}),
        ("files/./a.png", "import_file_path", |_, _| {}),
        ("files\\a.png", "import_file_path", |_, _| {}),
        ("avatars/a.png", "import_file_path", |_, _| {}),
        // Lien vers l'extérieur, vers l'intérieur, dossier lié, `files` lié.
        ("files/link.png", "import_file_link", |s, o| {
            symlink(o.join("secret.png"), s.join("files/link.png")).unwrap()
        }),
        ("files/inner.png", "import_file_link", |s, _| {
            std::fs::write(s.join("files/real.png"), PNG).unwrap();
            symlink(s.join("files/real.png"), s.join("files/inner.png")).unwrap()
        }),
        ("files/sub/secret.png", "import_file_link", |s, o| {
            symlink(o, s.join("files/sub")).unwrap()
        }),
        ("files/secret.png", "import_file_link", |s, o| {
            std::fs::remove_dir(s.join("files")).unwrap();
            symlink(o, s.join("files")).unwrap()
        }),
        ("files/missing.png", "import_file_missing", |_, _| {}),
        ("files/nested/missing.png", "import_file_missing", |_, _| {}),
        ("files/empty.png", "import_file_empty", |s, _| {
            std::fs::write(s.join("files/empty.png"), b"").unwrap()
        }),
        ("files/big.png", "import_file_too_large", |s, _| {
            std::fs::write(s.join("files/big.png"), vec![0x89; MAX + 1]).unwrap()
        }),
        ("files/folder.png", "import_file_link", |s, _| {
            std::fs::create_dir(s.join("files/folder.png")).unwrap()
        }),
    ];
    for (i, (path, code, setup)) in cases.into_iter().enumerate() {
        let seed = d.join(format!("seed{i}"));
        std::fs::create_dir_all(seed.join("files")).unwrap();
        setup(&seed, &outside);
        let field = if path.contains(',') {
            format!("\"{path}\"")
        } else {
            path.to_string()
        };
        std::fs::write(
            seed.join("profiles.csv"),
            format!("id,handle,avatar\n1,ok,\n2,bad,{field}\n"),
        )
        .unwrap();
        let store = open(&d.join(format!("db{i}.redb")), &p);
        let e = import_dir_limited(&store, &p.schema, &seed, &hash, MAX).unwrap_err().0;
        assert!(
            e.starts_with(&format!("profiles.csv:3: {code}: column `avatar`, `{path}`: ")),
            "{path}: {e}"
        );
        // Une correction suit le message.
        assert!(e.contains("; "), "{e}");
        // Rien d'écrit : ni contenu, ni ligne de la table refusée.
        assert!(blobs(&store).is_empty(), "{path}");
        assert_eq!(rows(&store, &p, "profiles"), 0, "{path}");
    }
    // Le secret n'a été lu par aucun cas.
    assert_eq!(std::fs::read(outside.join("secret.png")).unwrap(), PNG);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn required_files_and_history_columns() {
    let p = program();
    let d = dir("columns");
    let store = open(&d.join("db.redb"), &p);
    let seed = d.join("a");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::write(seed.join("posts.csv"), "id,body\n1,x\n").unwrap();
    let e = import_dir_limited(&store, &p.schema, &seed, &hash, MAX).unwrap_err().0;
    assert!(
        e.starts_with("posts.csv: import_file_column: table `posts` has the column `photo file not null`"),
        "{e}"
    );
    let seed = d.join("b");
    std::fs::create_dir_all(seed.join("files")).unwrap();
    std::fs::write(seed.join("files/a.png"), PNG).unwrap();
    std::fs::write(
        seed.join("history(profiles).csv"),
        "id,row_id,at,author,action,kind,handle,avatar\n1,1,2026-01-01T00:00:00Z,,add_profile,insert,x,files/a.png\n",
    )
    .unwrap();
    let e = import_dir_limited(&store, &p.schema, &seed, &hash, MAX).unwrap_err().0;
    assert!(
        e.starts_with("history(profiles).csv: import_file_column: column `avatar` is a `file`"),
        "{e}"
    );
    assert!(blobs(&store).is_empty());
    drop(store);
    let _ = std::fs::remove_dir_all(&d);
}

/// Base remplie par les actions, comme en service : noms ordinaires, noms
/// qui ne peuvent pas être des noms de fichier, une ligne supprimée (trou
/// dans les références).
fn served(path: &Path, p: &Program) -> Store {
    let store = open(path, p);
    let jpeg = b"\xFF\xD8\xFF\xE0photo".to_vec();
    run(
        &store,
        p,
        "add_profile",
        vec![Value::text("star"), file("C:\\pics\\star.png", PNG)],
    );
    run(&store, p, "add_profile", vec![Value::text("none"), Value::Null]);
    run(&store, p, "add_profile", vec![Value::text("dots"), file("..", &jpeg)]);
    run(&store, p, "add_post", vec![Value::text("gone"), file("gone.png", PNG)]);
    run(
        &store,
        p,
        "add_post",
        vec![Value::text("kept"), file("été, \"quoted\".jpg", &jpeg)],
    );
    run(
        &store,
        p,
        "add_post",
        vec![Value::text("empty name"), file("", b"%PDF-1.7 x")],
    );
    run(&store, p, "wipe_post", vec![Value::Id(1)]);
    store
}

#[test]
fn an_export_imports_back_exactly_references_and_etags_included() {
    let p = program();
    let d = dir("round");
    let a = d.join("a.redb");
    let store = served(&a, &p);
    let before: Vec<_> = column(&store, &p, "profiles", "avatar")
        .into_iter()
        .chain(column(&store, &p, "posts", "photo"))
        .collect();
    let stored = blobs(&store);
    drop(store);

    let out1 = d.join("out1");
    let done = export_closed(&a, &p.schema, &out1).unwrap();
    assert_eq!((done.files, done.renamed), (4, 2));
    let got = tree(&out1);
    let names: Vec<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "auth_user.csv",
            "files/1/star.png",
            "files/2/file",
            "files/4/été, \"quoted\".jpg",
            "files/5/file",
            "history(profiles).csv",
            "lingot-export.csv",
            "posts.csv",
            "profiles.csv"
        ]
    );
    let text = |n: &str| String::from_utf8(got.iter().find(|x| x.0 == n).unwrap().1.clone()).unwrap();
    assert_eq!(
        text("profiles.csv"),
        "id,handle,avatar\n1,star,files/1/star.png\n2,none,\n3,dots,files/2/file\n"
    );
    assert_eq!(
        text("posts.csv"),
        "id,body,photo\n2,kept,\"files/4/été, \"\"quoted\"\".jpg\"\n3,empty name,files/5/file\n"
    );
    assert!(
        text("lingot-export.csv").ends_with("lingot-files,4,6\n"),
        "{}",
        text("lingot-export.csv")
    );
    // L'historique ne porte pas de colonne `file`.
    assert!(text("history(profiles).csv").starts_with("id,row_id,at,author,action,kind,handle\n"));
    // Droits : dossiers 0700, fichiers 0600 ; contenus exacts.
    let mode = |rel: &str| std::fs::metadata(out1.join(rel)).unwrap().permissions().mode() & 0o777;
    assert_eq!(
        (mode("files"), mode("files/1"), mode("files/1/star.png")),
        (0o700, 0o700, 0o600)
    );
    assert_eq!(got.iter().find(|x| x.0 == "files/1/star.png").unwrap().1, PNG);

    // Import dans une base vide : mêmes références, mêmes contenus, mêmes
    // tailles et types ; les noms changés par l'export valent `file`.
    let b = d.join("b.redb");
    let store = open(&b, &p);
    import_dir_limited(&store, &p.schema, &out1, &hash, MAX).unwrap();
    let after: Vec<_> = column(&store, &p, "profiles", "avatar")
        .into_iter()
        .chain(column(&store, &p, "posts", "photo"))
        .collect();
    assert_eq!(after.len(), before.len());
    for ((id, x), (id2, y)) in before.iter().zip(&after) {
        assert_eq!(id, id2);
        match (x, y) {
            (None, None) => {}
            (Some(x), Some(y)) => {
                assert_eq!((x.blob, x.size, x.kind), (y.blob, y.size, y.kind), "{id}");
                let expect = if matches!(&*x.name, "" | ".." | ".") {
                    "file"
                } else {
                    &*x.name
                };
                assert_eq!(&*y.name, expect);
            }
            _ => panic!("{id}: {x:?} / {y:?}"),
        }
    }
    // Même référence et même contenu : même `ETag` d'image
    // (`"i<référence>-<empreinte du contenu>"`).
    assert_eq!(blobs(&store), stored);
    // Le compteur reprend : le prochain fichier prend la référence 6.
    run(&store, &p, "add_profile", vec![Value::text("new"), file("n.png", PNG)]);
    assert_eq!(blobs(&store).last().unwrap().0, 6);
    drop(store);

    // Un second export de la copie (avant l'ajout) redonne les mêmes octets.
    let c = d.join("c.redb");
    let store = open(&c, &p);
    import_dir_limited(&store, &p.schema, &out1, &hash, MAX).unwrap();
    drop(store);
    let out2 = d.join("out2");
    export_closed(&c, &p.schema, &out2).unwrap();
    assert_eq!(tree(&out2), got);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_export_is_imported_as_written() {
    let p = program();
    let d = dir("written");
    let a = d.join("a.redb");
    drop(served(&a, &p));
    let out = d.join("out");
    export_closed(&a, &p.schema, &out).unwrap();
    let got = tree(&out);
    // Copie de l'export, modifiée par `change`, importée dans une base vide
    // (ou dans `into`).
    let attempt = |name: &str, change: &dyn Fn(&Path), into: Option<&Store>| -> String {
        let copy = d.join(name);
        for (rel, bytes) in &got {
            let path = copy.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        change(&copy);
        let own;
        let store = match into {
            Some(s) => s,
            None => {
                own = open(&d.join(format!("{name}.redb")), &p);
                &own
            }
        };
        import_dir_limited(store, &p.schema, &copy, &hash, MAX).unwrap_err().0
    };
    let rewrite = |path: &Path, from: &str, to: &str| {
        let s = std::fs::read_to_string(path).unwrap();
        assert!(s.contains(from), "{s}");
        std::fs::write(path, s.replace(from, to)).unwrap();
    };
    // Un chemin qui n'est pas `files/<référence>/<nom>`.
    let e = attempt(
        "plain",
        &|c| {
            std::fs::write(c.join("files/star.png"), PNG).unwrap();
            rewrite(&c.join("profiles.csv"), "files/1/star.png", "files/star.png");
        },
        None,
    );
    assert!(
        e.starts_with("profiles.csv:2: import_file_path: column `avatar`, `files/star.png`"),
        "{e}"
    );
    // Deux lignes qui nomment la même référence.
    let e = attempt(
        "twice",
        &|c| rewrite(&c.join("profiles.csv"), "files/2/file", "files/1/star.png"),
        None,
    );
    assert!(
        e.starts_with("profiles.csv:4: import_file_ref: column `avatar`, `files/1/star.png`"),
        "{e}"
    );
    // Un fichier de moins que le manifeste.
    let e = attempt(
        "count",
        &|c| rewrite(&c.join("profiles.csv"), "\n3,dots,files/2/file", "\n3,dots,"),
        None,
    );
    assert!(
        e.contains("import_file_count: 3 file(s) loaded, but `lingot-files` says 4"),
        "{e}"
    );
    // Les fichiers nommés sans la ligne `lingot-files` du manifeste.
    let e = attempt(
        "nocount",
        &|c| rewrite(&c.join("lingot-export.csv"), "lingot-files,4,6\n", ""),
        None,
    );
    assert!(e.contains("import_file_count: column `avatar` names files"), "{e}");
    // Une référence déjà prise dans la base.
    let busy = open(&d.join("busy.redb"), &p);
    run(&busy, &p, "add_post", vec![Value::text("first"), file("f.png", PNG)]);
    let e = attempt("busy", &|_| {}, Some(&busy));
    assert!(e.starts_with("profiles.csv:2: import_file_ref: "), "{e}");
    assert_eq!(blobs(&busy).len(), 1);
    drop(busy);
    let _ = std::fs::remove_dir_all(&d);
}

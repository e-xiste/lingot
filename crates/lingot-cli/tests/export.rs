//! `lingot export`, sur le vrai binaire : aller-retour exact avec
//! `lingot import`, aucun secret dans les fichiers, export à chaud pendant
//! des écritures, dossier de sortie refusé, droits.

#![cfg(unix)]

use redb::{ReadableDatabase, ReadableTable};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SECRET: &str = "jeton-operateur-export";

/// Toutes les sortes de colonnes, `null` compris ; deux actions de
/// l'opérateur pour supprimer une ligne et poser un texte vide et un
/// `null` là où un défaut existe.
const RICH: &str = "
enum mood ('calm', 'busy, loud', 'say \"hi\"');

table items (
  id    id primary key,
  owner id references auth_user(id) on delete cascade,
  title text not null,
  note  text,
  dflt  text default 'zz',
  n     int,
  ok    bool,
  day   date,
  at    timestamp,
  m     mood,
  price decimal(2),
  doc   json,
  pic   file
);

table tags (
  id      id primary key,
  item_id id not null references items(id) on delete cascade,
  label   text not null,
  unique (item_id, label)
);

action wipe(id id) as
begin
  delete from items where id = :id;
end;
policy wipe: operator;
expose action wipe as post \"/_t/wipe\";

action blank(id id) as
begin
  update items set note = '', dflt = null where id = :id;
end;
policy blank: operator;
expose action blank as post \"/_t/blank\";

action add() as
begin
  insert into items (title) values ('new');
end;
policy add: operator;
expose action add as post \"/_t/add\";

page \"/login\" () render \"login.html\";
";

/// `pair` écrit une ligne dans `a` et une dans `b`, dans la même action :
/// tout export cohérent a autant de lignes dans les deux tables.
const PAIRS: &str = "
table a (id id primary key, n int not null);
table b (id id primary key, n int not null);

action pair(n int) as
begin
  insert into a (n) values (:n);
  insert into b (n) values (:n);
end;
policy pair: operator;
expose action pair as post \"/_t/pair\";

page \"/login\" () render \"login.html\";
";

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

struct AppDir {
    dir: PathBuf,
    port: u16,
}

impl Drop for AppDir {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

fn write_app(name: &str, source: &str) -> AppDir {
    let dir = std::env::temp_dir().join(format!("lingot-cli-export-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    let port = free_port();
    let toml = format!(
        "name = \"ex\"\n[server]\nport = {port}\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/ex.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n"
    );
    std::fs::write(dir.join("app/lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app/app.lingot"), source).unwrap();
    std::fs::write(dir.join("app/templates/login.html"), "<p>login</p>").unwrap();
    AppDir { dir, port }
}

fn lingot(app: &AppDir, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lingot"))
        .args(args)
        .current_dir(&app.dir)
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

struct Server {
    child: Child,
    stderr: Arc<Mutex<String>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    fn start(app: &AppDir) -> Server {
        let mut child = Command::new(env!("CARGO_BIN_EXE_lingot"))
            .args(["serve", "app"])
            .current_dir(&app.dir)
            .env("TEST_TOKEN", SECRET)
            .env("LINGOT_LOG", "off")
            .env("LINGOT_CACHE_MB", "64")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stderr = Arc::new(Mutex::new(String::new()));
        let pipe = child.stderr.take().unwrap();
        let sink = stderr.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                let mut all = sink.lock().unwrap();
                all.push_str(&line);
                all.push('\n');
            }
        });
        let server = Server { child, stderr };
        let began = Instant::now();
        while !server.stderr.lock().unwrap().contains("lingot: serving") {
            assert!(
                began.elapsed() < Duration::from_secs(60),
                "the server never listened: {}",
                server.stderr.lock().unwrap()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        server
    }

    fn stop(mut self) {
        let status = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success());
        let began = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            assert!(began.elapsed() < Duration::from_secs(30), "the server did not stop");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn send(port: u16, path: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    let req = format!(
        "POST {path} HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\ncontent-type: application/json\r\nx-test-token: {SECRET}\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

/// Les fichiers d'un dossier, par nom.
fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            (
                e.file_name().to_string_lossy().into_owned(),
                std::fs::read(e.path()).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

/// Les valeurs d'un arbre de la base, lue directement.
fn tree_values(data: &Path, tree: &str) -> Vec<Vec<u8>> {
    let db = redb::Database::open(data).unwrap();
    let r = db.begin_read().unwrap();
    let t = r.open_table(redb::TableDefinition::<&[u8], &[u8]>::new(tree)).unwrap();
    t.iter().unwrap().map(|e| e.unwrap().1.value().to_vec()).collect()
}

fn meta_value(data: &Path, key: &[u8]) -> Option<Vec<u8>> {
    let db = redb::Database::open(data).unwrap();
    let r = db.begin_read().unwrap();
    let t = r
        .open_table(redb::TableDefinition::<&[u8], &[u8]>::new("meta"))
        .unwrap();
    t.get(key).unwrap().map(|v| v.value().to_vec())
}

/// Aucun fichier ni dossier temporaire d'export laissé à côté de `out`.
fn no_staging_beside(out: &Path) {
    let parent = out.parent().unwrap();
    let left: Vec<String> = std::fs::read_dir(parent)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".export-"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn an_export_imports_back_to_the_same_rows_ids_values_and_counters() {
    let app = write_app("rich", RICH);
    let seed = app.dir.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::write(
        seed.join("auth_user.csv"),
        "id,email,password\n1,Ann@Example.com,motdepasse-ann\n4,bob@example.com,motdepasse-bob\n7,cy@example.com,motdepasse-cy\n",
    )
    .unwrap();
    std::fs::write(
        seed.join("items.csv"),
        "id,owner,title,note,dflt,n,ok,day,at,m,price,doc\n\
         1,1,\"Comma, \"\"quote\"\"\",\"two\nlines\r\nand CR\",x,-42,true,2026-12-07,2026-12-07T10:11:12.345678Z,calm,12.50,\"{\"\"a\"\": [1, 2.5, \"\"x,y\"\"], \"\"b\"\": null}\"\n\
         2,4,plain,keep,,0,false,1999-01-31,2026-01-01T00:00:00Z,\"busy, loud\",-0.05,[]\n\
         3,,  spaces  ,,,,,,,\"say \"\"hi\"\"\",,\n\
         5,7,héllo ✓,,y,9223372036854775807,,,,,99999.99,\"\"\"text\"\"\"\n\
         9,1,doomed,,,,,,,,,\n",
    )
    .unwrap();
    std::fs::write(
        seed.join("tags.csv"),
        "id,item_id,label\n3,1,red\n8,1,blue\n10,5,red\n11,9,gone\n",
    )
    .unwrap();
    let out = lingot(&app, &["import", "app", "--dir", "seed"]);
    assert!(out.status.success(), "{}", text(&out));

    // Une suppression (ids non contigus, compteur au-delà du plus grand id),
    // un texte vide et un `null` sur une colonne à défaut.
    let server = Server::start(&app);
    let (status, body) = send(app.port, "/_t/wipe", "{\"id\":9}");
    assert_eq!(status, 200, "{body}");
    let (status, body) = send(app.port, "/_t/blank", "{\"id\":2}");
    assert_eq!(status, 200, "{body}");
    server.stop();

    let out = lingot(&app, &["export", "app", "out1"]);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    assert!(said.contains("(server stopped)"), "{said}");
    assert!(said.contains("not exported: password hashes"), "{said}");
    let out1 = app.dir.join("out1");
    no_staging_beside(&out1);

    // Droits : dossier 0700, fichiers 0600.
    assert_eq!(mode(&out1), 0o700);
    let got = files(&out1);
    let names: Vec<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["auth_user.csv", "items.csv", "lingot-export.csv", "tags.csv"]);
    for (n, _) in &got {
        assert_eq!(mode(&out1.join(n)), 0o600, "{n}");
    }
    let file = |name: &str| String::from_utf8(got.iter().find(|(n, _)| n == name).unwrap().1.clone()).unwrap();

    // Le manifeste garde les compteurs : items 10 (9 supprimé), tags 12.
    // Changé délibérément le 8 décembre 2026 (docs/08, « Import et export
    // des fichiers ») : la colonne `file` est exportée (chemin sous
    // `files/`, ici toujours vide) et le manifeste compte les fichiers.
    assert_eq!(
        file("lingot-export.csv"),
        "table,rows,next_id\nauth_user,3,8\nitems,4,10\ntags,3,12\nlingot-files,0,1\n"
    );
    let items = file("items.csv");
    assert!(
        items.starts_with("id,owner,title,note,dflt,n,ok,day,at,m,price,doc,pic\n"),
        "{items}"
    );
    // Le texte vide est `""`, le `null` un champ vide (`pic` compris).
    assert!(
        items.contains("\n2,4,plain,\"\",,0,false,1999-01-31,2026-01-01T00:00:00Z,\"busy, loud\",-0.05,[],\n"),
        "{items}"
    );
    assert!(
        items.contains("\n3,,  spaces  ,,zz,,,,,\"say \"\"hi\"\"\",,,\n"),
        "{items}"
    );
    assert!(!items.contains("doomed"), "{items}");
    assert!(file("auth_user.csv").starts_with("id,email,created_at\n1,ann@example.com,"));

    // Aucun secret : ni hachage, ni mot de passe, ni clé du serveur.
    let data = app.dir.join("data/ex.redb");
    let hashes = tree_values(&data, "auth/pw");
    assert_eq!(hashes.len(), 3);
    let key = meta_value(&data, b"secret").expect("the server key");
    let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    for (n, bytes) in &got {
        for h in &hashes {
            assert!(!contains(bytes, h), "{n} holds a password hash");
        }
        assert!(
            !contains(bytes, &key) && !contains(bytes, hex.as_bytes()),
            "{n} holds the server key"
        );
        assert!(!contains(bytes, b"motdepasse") && !contains(bytes, b"$argon2"), "{n}");
        assert!(!contains(bytes, b"password"), "{n}");
    }

    // Aller-retour : import dans une base vide, puis nouvel export,
    // identique octet pour octet (lignes, ids, valeurs, compteurs).
    let other = write_app("rich-back", RICH);
    let back = other.dir.join("back");
    std::fs::create_dir_all(&back).unwrap();
    for (n, bytes) in &got {
        std::fs::write(back.join(n), bytes).unwrap();
    }
    let out = lingot(&other, &["import", "app", "--dir", "back"]);
    assert!(out.status.success(), "{}", text(&out));
    let out = lingot(&other, &["export", "app", "out2"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(files(&other.dir.join("out2")), got);
    // Le compteur rétabli sert : la prochaine ligne d'items prend l'id 10,
    // pas 6.
    let server = Server::start(&other);
    let (status, body) = send(other.port, "/_t/add", "");
    assert_eq!(status, 200, "{body}");
    server.stop();
    let out = lingot(&other, &["export", "app", "out3"]);
    assert!(out.status.success(), "{}", text(&out));
    let items = std::fs::read_to_string(other.dir.join("out3/items.csv")).unwrap();
    assert!(items.ends_with("\n10,,new,,zz,,,,,,,,\n"), "{items}");
    // Les comptes importés n'ont pas de mot de passe.
    assert!(tree_values(&other.dir.join("data/ex.redb"), "auth/pw").is_empty());

    // Un export dont une ligne manque ne s'importe pas.
    let third = write_app("rich-cut", RICH);
    let cut = third.dir.join("cut");
    std::fs::create_dir_all(&cut).unwrap();
    for (n, bytes) in &got {
        let mut b = bytes.clone();
        if n == "tags.csv" {
            let s = String::from_utf8(b).unwrap();
            let mut lines: Vec<&str> = s.lines().collect();
            lines.pop();
            b = format!("{}\n", lines.join("\n")).into_bytes();
        }
        std::fs::write(cut.join(n), b).unwrap();
    }
    let out = lingot(&third, &["import", "app", "--dir", "cut"]);
    assert!(!out.status.success());
    assert!(
        text(&out).contains("tags.csv: 2 rows, but lingot-export.csv says 3"),
        "{}",
        text(&out)
    );
}

#[test]
fn the_output_folder_must_be_new_or_empty_and_nothing_partial_is_left() {
    let app = write_app("folder", PAIRS);
    let out = lingot(&app, &["import", "app", "--dir", "nowhere"]);
    assert!(out.status.success(), "{}", text(&out));

    std::fs::create_dir_all(app.dir.join("full")).unwrap();
    std::fs::write(app.dir.join("full/keep.txt"), "mine").unwrap();
    let out = lingot(&app, &["export", "app", "full"]);
    let said = text(&out);
    assert!(!out.status.success(), "{said}");
    assert!(said.contains("error[export_folder_not_empty]"), "{said}");
    assert!(said.contains("fix: "), "{said}");
    assert_eq!(files(&app.dir.join("full")).len(), 1);

    let out = lingot(&app, &["export", "app", "missing/out"]);
    assert!(text(&out).contains("error[export_folder_missing]"), "{}", text(&out));
    assert!(!app.dir.join("missing").exists());

    std::fs::write(app.dir.join("plain"), "x").unwrap();
    let out = lingot(&app, &["export", "app", "plain"]);
    assert!(text(&out).contains("error[export_not_a_folder]"), "{}", text(&out));

    // Un dossier vide existant est accepté, et devient 0700.
    std::fs::create_dir_all(app.dir.join("empty")).unwrap();
    std::fs::set_permissions(app.dir.join("empty"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = lingot(&app, &["export", "app", "empty"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(mode(&app.dir.join("empty")), 0o700);
    assert!(app.dir.join("empty/lingot-export.csv").exists());
    no_staging_beside(&app.dir.join("empty"));

    // Une source qui n'est plus celle de la base : refus, rien d'écrit.
    std::fs::write(
        app.dir.join("app/app.lingot"),
        format!("{PAIRS}\ntable c (id id primary key);\n"),
    )
    .unwrap();
    let out = lingot(&app, &["export", "app", "other"]);
    let said = text(&out);
    assert!(said.contains("error[export_schema]"), "{said}");
    assert!(said.contains("lingot migrate"), "{said}");
    assert!(!app.dir.join("other").exists());
    no_staging_beside(&app.dir.join("other"));
}

#[test]
fn a_hot_export_reads_one_snapshot_while_the_server_writes() {
    let app = write_app("hot", PAIRS);
    let server = Server::start(&app);
    for i in 0..200 {
        let (status, body) = send(app.port, "/_t/pair", &format!("{{\"n\":{i}}}"));
        assert_eq!(status, 200, "{body}");
    }
    let stop = Arc::new(AtomicBool::new(false));
    let writers: Vec<_> = (0..4)
        .map(|t| {
            let stop = stop.clone();
            let port = app.port;
            std::thread::spawn(move || {
                let mut n = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    let (status, body) = send(port, "/_t/pair", &format!("{{\"n\":{t}}}"));
                    assert_eq!(status, 200, "{body}");
                    n += 1;
                }
                n
            })
        })
        .collect();
    std::thread::sleep(Duration::from_millis(200));
    let out = lingot(&app, &["export", "app", "hot"]);
    let said = text(&out);
    std::thread::sleep(Duration::from_millis(200));
    stop.store(true, Ordering::Relaxed);
    let written: u64 = writers.into_iter().map(|w| w.join().unwrap()).sum();
    assert!(written > 0);
    assert!(out.status.success(), "{said}");
    assert!(said.contains("hot, from a snapshot"), "{said}");

    // Un seul instantané : autant de lignes dans `a` que dans `b`, et les
    // mêmes identifiants.
    let lines = |name: &str| {
        std::fs::read_to_string(app.dir.join("hot").join(name))
            .unwrap()
            .lines()
            .skip(1)
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    let (a, b) = (lines("a.csv"), lines("b.csv"));
    assert!(a.len() >= 200, "{}", a.len());
    assert_eq!(a, b);
    let manifest = lines("lingot-export.csv");
    assert_eq!(manifest[1], format!("a,{},{}", a.len(), a.len() + 1));
    assert_eq!(manifest[2], format!("b,{},{}", b.len(), b.len() + 1));
    // L'instantané a été retiré ; aucun fichier temporaire.
    let left: Vec<_> = std::fs::read_dir(app.dir.join("data/backups")).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");
    no_staging_beside(&app.dir.join("hot"));
    // Le serveur a continué d'écrire.
    let alive = !server.stderr.lock().unwrap().contains("panicked");
    assert!(alive);
    server.stop();
}

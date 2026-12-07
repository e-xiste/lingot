//! Sauvegarde et restauration, sur le vrai binaire : `lingot backup` serveur
//! arrêté ou en marche, `POST /_lingot/backup`, `lingot restore`,
//! `lingot verify-backup`.

#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SECRET: &str = "s3cret-de-sauvegarde";

/// `pair` écrit une ligne dans `a` et une dans `b`, dans la même action :
/// toute copie cohérente a autant de lignes dans les deux tables.
const SOURCE: &str = "
table a (id id primary key, n int not null);
table b (id id primary key, n int not null);

action pair(n int) as
begin
  insert into a (n) values (:n);
  insert into b (n) values (:n);
end;
policy pair: operator;
expose action pair as post \"/_t/pair\";

action counts() as
begin
  let x = select count(*) from a q;
  let y = select count(*) from b r;
  return :x as a, :y as b;
end;
policy counts: operator;
expose action counts as post \"/_t/counts\";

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

fn write_app(name: &str, source: &str, data: &str) -> AppDir {
    let dir = std::env::temp_dir().join(format!("lingot-cli-backup-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    let port = free_port();
    let toml = format!(
        "name = \"bk\"\n[server]\nport = {port}\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/bk.redb\"\n{data}[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n"
    );
    std::fs::write(dir.join("app/lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app/app.lingot"), source).unwrap();
    std::fs::write(dir.join("app/templates/login.html"), "<p>login</p>").unwrap();
    AppDir { dir, port }
}

/// `lingot <args>` dans le dossier de l'application.
fn lingot(app: &AppDir, args: &[&str], token: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lingot"));
    cmd.args(args).current_dir(&app.dir).env_remove("TEST_TOKEN");
    if let Some(t) = token {
        cmd.env("TEST_TOKEN", t);
    }
    cmd.output().unwrap()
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

    /// SIGTERM, puis l'attente de la fin.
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

/// Une requête ; `token` : l'en-tête de l'opérateur. Rend (statut, corps).
fn send(port: u16, method: &str, path: &str, token: Option<&str>, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    let auth = token.map_or(String::new(), |t| format!("x-test-token: {t}\r\n"));
    let req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\ncontent-type: application/json\r\n{auth}content-length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

fn number(text: &str, key: &str) -> u64 {
    let at = text
        .find(&format!("\"{key}\":"))
        .unwrap_or_else(|| panic!("{key} in {text}"))
        + key.len()
        + 3;
    text[at..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .unwrap()
}

/// Les lignes `a: N rows` et `b: N rows` d'une sortie de commande.
fn rows(out: &str, table: &str) -> u64 {
    let line = out
        .lines()
        .find(|l| l.trim_start().starts_with(&format!("{table}: ")))
        .unwrap_or_else(|| panic!("no `{table}` line in {out}"));
    line.split_whitespace().nth(1).unwrap().parse().unwrap()
}

fn seed(port: u16, n: u64) {
    for i in 0..n {
        let (status, body) = send(port, "POST", "/_t/pair", Some(SECRET), &format!("{{\"n\":{i}}}"));
        assert_eq!(status, 200, "{body}");
    }
}

/// Des écritures sans pause sur quatre connexions, jusqu'à `stop`.
fn writers(port: u16, stop: &Arc<AtomicBool>) -> Vec<std::thread::JoinHandle<u64>> {
    (0..4)
        .map(|t| {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut n = 0;
                while !stop.load(Ordering::Relaxed) {
                    let (status, body) = send(port, "POST", "/_t/pair", Some(SECRET), &format!("{{\"n\":{t}}}"));
                    assert_eq!(status, 200, "{body}");
                    n += 1;
                }
                n
            })
        })
        .collect()
}

fn file_bytes(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

#[test]
fn a_hot_backup_during_writes_is_a_consistent_snapshot_and_restores() {
    let app = write_app("hot", SOURCE, "");
    let server = Server::start(&app);
    seed(app.port, 200);
    let stop = Arc::new(AtomicBool::new(false));
    let running = writers(app.port, &stop);
    std::thread::sleep(Duration::from_millis(200));

    // Serveur en marche : `lingot backup` passe par lui.
    let out = lingot(&app, &["backup", "app", "hot.redb"], Some(SECRET));
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    assert!(said.contains("hot, through the server"), "{said}");
    std::thread::sleep(Duration::from_millis(200));
    stop.store(true, Ordering::Relaxed);
    let written: u64 = running.into_iter().map(|w| w.join().unwrap()).sum();
    assert!(written > 0);
    let (a, b) = (rows(&said, "a"), rows(&said, "b"));
    assert_eq!(a, b, "the backup is not a snapshot: {said}");
    assert!(a >= 200, "{said}");

    // Le serveur a continué d'écrire pendant et après la copie.
    let (_, now) = send(app.port, "POST", "/_t/counts", Some(SECRET), "");
    let live = number(&now, "a");
    assert_eq!(live, 200 + written, "{now}");
    assert!(live > a, "no write after the backup: {live} vs {a}");
    // La sauvegarde du serveur a été déplacée sous le nom demandé.
    let left: Vec<_> = std::fs::read_dir(app.dir.join("data/backups")).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");

    // Le fichier se contrôle.
    let out = lingot(&app, &["verify-backup", "hot.redb"], None);
    let checked = text(&out);
    assert!(out.status.success(), "{checked}");
    assert!(checked.contains("is intact"), "{checked}");
    assert_eq!(rows(&checked, "a"), a);

    // Pas de restauration serveur en marche ; la base n'a pas bougé.
    let out = lingot(&app, &["restore", "app", "hot.redb"], None);
    assert!(!out.status.success());
    assert!(text(&out).contains("error[data_file_in_use]"), "{}", text(&out));
    assert!(text(&out).contains("fix: "), "{}", text(&out));
    server.stop();

    // Serveur arrêté : restauration, l'ancienne base gardée de côté.
    let before = file_bytes(&app.dir.join("data/bk.redb"));
    let out = lingot(&app, &["restore", "app", "hot.redb"], None);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    let kept: Vec<PathBuf> = std::fs::read_dir(app.dir.join("data"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().contains("bk.redb.before-restore-"))
        .collect();
    assert_eq!(kept.len(), 1, "{said}");
    assert!(
        said.contains(&kept[0].file_name().unwrap().to_string_lossy().to_string()),
        "{said}"
    );
    assert!(file_bytes(&kept[0]) == before, "the old data file was changed");

    let server = Server::start(&app);
    assert!(!server.stderr.lock().unwrap().contains("not closed cleanly"));
    let (_, now) = send(app.port, "POST", "/_t/counts", Some(SECRET), "");
    assert_eq!((number(&now, "a"), number(&now, "b")), (a, b), "{now}");
    server.stop();

    // Serveur arrêté : `lingot backup` copie lui-même.
    let out = lingot(&app, &["backup", "app", "cold.redb"], None);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("server stopped"), "{}", text(&out));
    assert_eq!(rows(&text(&out), "a"), a);
    // Jamais par-dessus un fichier.
    let out = lingot(&app, &["backup", "app", "cold.redb"], None);
    assert!(text(&out).contains("error[backup_exists]"), "{}", text(&out));
}

#[test]
fn the_backup_route_needs_the_operator_token_and_writes_only_in_the_configured_folder() {
    let app = write_app("route", SOURCE, "backup_dir = \"saves\"\n");
    let server = Server::start(&app);
    seed(app.port, 3);
    let (missing, body404) = send(app.port, "POST", "/_lingot/nothing", None, "");
    assert_eq!(missing, 404);
    // Sans le secret, ou avec un faux : la réponse d'une route inconnue.
    for token in [None, Some("wrong"), Some("")] {
        let (status, body) = send(app.port, "POST", "/_lingot/backup", token, "");
        assert_eq!((status, &body), (404, &body404), "{token:?}");
        let (status, _) = send(app.port, "GET", "/_lingot/backup", token, "");
        assert_eq!(status, 404, "{token:?}");
    }
    assert!(!app.dir.join("saves").exists());

    // Un chemin glissé dans la requête est ignoré.
    let elsewhere = app.dir.join("elsewhere.redb");
    let body = format!("{{\"path\":\"{}\",\"file\":\"../x.redb\"}}", elsewhere.display());
    let (status, answer) = send(
        app.port,
        "POST",
        &format!("/_lingot/backup?path={}&file=..%2Fx.redb", elsewhere.display()),
        Some(SECRET),
        &body,
    );
    assert_eq!(status, 200, "{answer}");
    assert!(!elsewhere.exists());
    assert!(!app.dir.join("x.redb").exists());
    let saves: Vec<PathBuf> = std::fs::read_dir(app.dir.join("saves"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(saves.len(), 1, "{saves:?}");
    let name = saves[0].file_name().unwrap().to_string_lossy().to_string();
    assert!(name.starts_with("bk-") && name.ends_with(".redb"), "{name}");
    assert!(answer.contains(&format!("\"file\":\"{name}\"")), "{answer}");
    assert_eq!(number(&answer, "a"), 3, "{answer}");
    assert_eq!(number(&answer, "format"), lingot_store::DATA_FORMAT, "{answer}");
    // Avec le secret, la méthode est dite.
    let (status, _) = send(app.port, "GET", "/_lingot/backup", Some(SECRET), "");
    assert_eq!(status, 405);
    // Deux demandes à la suite : deux fichiers distincts.
    let (status, again) = send(app.port, "POST", "/_lingot/backup", Some(SECRET), "");
    assert_eq!(status, 200, "{again}");
    assert_eq!(std::fs::read_dir(app.dir.join("saves")).unwrap().count(), 2);

    // `lingot backup` sans le secret, serveur en marche : refus qui le dit.
    let out = lingot(&app, &["backup", "app", "x.redb"], None);
    assert!(!out.status.success());
    assert!(text(&out).contains("error[operator_token_missing]"), "{}", text(&out));
    let out = lingot(&app, &["backup", "app", "x.redb"], Some("wrong"));
    assert!(text(&out).contains("error[operator_refused]"), "{}", text(&out));
    assert!(!app.dir.join("x.redb").exists());
    server.stop();
}

#[test]
fn restore_refuses_a_backup_of_another_schema_or_format_and_changes_nothing() {
    let app = write_app("refuse", SOURCE, "");
    let server = Server::start(&app);
    seed(app.port, 5);
    server.stop();
    let out = lingot(&app, &["backup", "app", "old.redb"], None);
    assert!(out.status.success(), "{}", text(&out));

    // La source gagne une table : la sauvegarde n'est plus de son schéma.
    let source = format!("{SOURCE}\ntable c (id id primary key, n int not null);\n");
    std::fs::write(app.dir.join("app/app.lingot"), source).unwrap();
    let out = lingot(&app, &["migrate", "app"], None);
    assert!(out.status.success(), "{}", text(&out));
    let data = app.dir.join("data/bk.redb");
    let before = file_bytes(&data);
    let out = lingot(&app, &["restore", "app", "old.redb"], None);
    let said = text(&out);
    assert!(!out.status.success(), "{said}");
    assert!(said.contains("error[backup_schema]"), "{said}");
    assert!(
        said.contains("fix: restore with the source the backup was taken with"),
        "{said}"
    );
    assert!(file_bytes(&data) == before, "the data file was changed");

    // Un format plus récent que le binaire : refusé, à la restauration comme
    // au contrôle.
    std::fs::write(app.dir.join("app/app.lingot"), SOURCE).unwrap();
    let newer = app.dir.join("newer.redb");
    std::fs::copy(app.dir.join("old.redb"), &newer).unwrap();
    {
        let db = redb::Database::create(&newer).unwrap();
        let w = db.begin_write().unwrap();
        {
            let mut t = w
                .open_table(redb::TableDefinition::<&[u8], &[u8]>::new("meta"))
                .unwrap();
            t.insert(
                lingot_store::format::KEY_FORMAT,
                (lingot_store::DATA_FORMAT + 1).to_le_bytes().as_slice(),
            )
            .unwrap();
        }
        w.commit().unwrap();
    }
    let out = lingot(&app, &["restore", "app", "newer.redb"], None);
    assert!(text(&out).contains("error[backup_format]"), "{}", text(&out));
    assert!(file_bytes(&data) == before, "the data file was changed");
    let out = lingot(&app, &["verify-backup", "newer.redb"], None);
    assert!(!out.status.success());
    assert!(text(&out).contains("error[backup_format]"), "{}", text(&out));

    // Un fichier abîmé : refusé.
    let mut bytes = file_bytes(&app.dir.join("old.redb"));
    let mid = bytes.len() / 2;
    for b in &mut bytes[mid..mid + 4096] {
        *b ^= 0x5a;
    }
    std::fs::write(app.dir.join("broken.redb"), bytes).unwrap();
    let out = lingot(&app, &["verify-backup", "broken.redb"], None);
    assert!(!out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("error[backup_unreadable]"), "{}", text(&out));
    let out = lingot(&app, &["restore", "app", "broken.redb"], None);
    assert!(text(&out).contains("error[backup_unreadable]"), "{}", text(&out));
    assert!(file_bytes(&data) == before, "the data file was changed");
    // Aucun fichier temporaire ni copie de côté n'est resté.
    let names: Vec<String> = std::fs::read_dir(app.dir.join("data"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["bk.redb"], "{names:?}");
}

#[test]
fn a_data_file_left_open_by_kill_9_is_still_backed_up_and_replaced() {
    let app = write_app("killed", SOURCE, "");
    let server = Server::start(&app);
    seed(app.port, 7);
    drop(server); // SIGKILL : le fichier n'est pas fermé proprement.
    let out = lingot(&app, &["backup", "app", "k.redb"], None);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(rows(&text(&out), "a"), 7);
    let server = Server::start(&app);
    seed(app.port, 1);
    drop(server);
    let out = lingot(&app, &["restore", "app", "k.redb"], None);
    assert!(out.status.success(), "{}", text(&out));
    let server = Server::start(&app);
    let (_, now) = send(app.port, "POST", "/_t/counts", Some(SECRET), "");
    assert_eq!(number(&now, "a"), 7, "{now}");
    server.stop();
}

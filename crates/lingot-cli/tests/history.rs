//! Historique par ligne (8 décembre 2026), sur le vrai binaire : une
//! sauvegarde à chaud garde l'historique et la restauration le rend ;
//! `lingot export` écrit `history(<t>).csv` comme toute table, et
//! `lingot import` le recharge à l'identique sans ajouter d'entrée pour les
//! lignes qu'il charge.

#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SECRET: &str = "jeton-operateur-historique";

const SOURCE: &str = "
table notes (
  id    id primary key,
  title text not null,
  pic   file
) with history;

action add(title text) as begin insert into notes (title) values (:title); end;
policy add: operator;
expose action add as post \"/_t/add\";

action edit(id id, title text) as begin update notes set title = :title where id = :id; end;
policy edit: operator;
expose action edit as post \"/_t/edit\";

action wipe(id id) as begin delete from notes where id = :id; end;
policy wipe: operator;
expose action wipe as post \"/_t/wipe\";

view hist(id id) as
  select h.id, h.row_id, h.kind, h.action, h.author, h.title
  from history(notes) h where h.row_id = :id order by h.id page 100;
policy hist: operator;
expose view hist as get \"/_t/hist/{id}\";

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

fn write_app(name: &str) -> AppDir {
    let dir = std::env::temp_dir().join(format!("lingot-cli-history-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    let port = free_port();
    let toml = format!(
        "name = \"hist\"\n[server]\nport = {port}\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/h.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n"
    );
    std::fs::write(dir.join("app/lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app/app.lingot"), SOURCE).unwrap();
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

fn send(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\ncontent-type: application/json\r\nx-test-token: {SECRET}\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

fn post(app: &AppDir, path: &str, body: &str) {
    let (status, out) = send(app.port, "POST", path, body);
    assert_eq!(status, 200, "{path}: {out}");
}

fn hist(app: &AppDir, id: u64) -> String {
    let (status, out) = send(app.port, "GET", &format!("/_t/hist/{id}"), "");
    assert_eq!(status, 200, "{out}");
    out
}

fn kinds(body: &str) -> Vec<String> {
    body.split("\"kind\":\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap().to_string())
        .collect()
}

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

#[test]
fn a_backup_keeps_the_history_and_a_restore_gives_it_back() {
    let app = write_app("backup");
    let server = Server::start(&app);
    post(&app, "/_t/add", "{\"title\":\"a\"}");
    post(&app, "/_t/edit", "{\"id\":1,\"title\":\"b\"}");
    // Sauvegarde à chaud : le serveur tient la base.
    let out = lingot(&app, &["backup", "app", "kept.redb"]);
    assert!(out.status.success(), "{}", text(&out));
    post(&app, "/_t/edit", "{\"id\":1,\"title\":\"c\"}");
    post(&app, "/_t/wipe", "{\"id\":1}");
    assert_eq!(kinds(&hist(&app, 1)), ["insert", "update", "update", "delete"]);
    server.stop();

    let out = lingot(&app, &["verify-backup", "kept.redb"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("history(notes)"), "{}", text(&out));
    let out = lingot(&app, &["restore", "app", "kept.redb"]);
    assert!(out.status.success(), "{}", text(&out));
    let server = Server::start(&app);
    let body = hist(&app, 1);
    assert_eq!(kinds(&body), ["insert", "update"], "{body}");
    assert!(
        body.contains("\"title\":\"b\"") && !body.contains("\"title\":\"c\""),
        "{body}"
    );
    // Les écritures reprennent, numérotées après la sauvegarde.
    post(&app, "/_t/edit", "{\"id\":1,\"title\":\"d\"}");
    let body = hist(&app, 1);
    assert_eq!(kinds(&body), ["insert", "update", "update"], "{body}");
    assert!(body.contains("{\"id\":3,"), "{body}");
    server.stop();
}

#[test]
fn an_export_carries_the_history_and_an_import_adds_no_entry() {
    let app = write_app("export");
    let server = Server::start(&app);
    post(&app, "/_t/add", "{\"title\":\"a\"}");
    post(&app, "/_t/add", "{\"title\":\"z\"}");
    post(&app, "/_t/edit", "{\"id\":1,\"title\":\"b\"}");
    post(&app, "/_t/wipe", "{\"id\":2}");
    server.stop();
    let out = lingot(&app, &["export", "app", "out"]);
    assert!(out.status.success(), "{}", text(&out));
    let got = files(&app.dir.join("out"));
    let names: Vec<&str> = got.iter().map(|f| f.0.as_str()).collect();
    assert!(names.contains(&"history(notes).csv"), "{names:?}");
    let csv = String::from_utf8_lossy(&got.iter().find(|f| f.0 == "history(notes).csv").unwrap().1).to_string();
    let mut lines = csv.lines();
    assert_eq!(
        lines.next(),
        Some("id,row_id,at,author,action,kind,title"),
        "a file column stays out of the CSV: {csv}"
    );
    assert_eq!(lines.count(), 4, "{csv}");

    // Dans une base vide de la même source : les mêmes entrées, et aucune
    // pour les lignes que l'import charge ; un nouvel export est identique.
    let other = write_app("export-back");
    let back = other.dir.join("back");
    std::fs::create_dir_all(&back).unwrap();
    for (n, bytes) in &got {
        std::fs::write(back.join(n), bytes).unwrap();
    }
    let out = lingot(&other, &["import", "app", "--dir", "back"]);
    assert!(out.status.success(), "{}", text(&out));
    let out = lingot(&other, &["export", "app", "again"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(files(&other.dir.join("again")), got);
    let server = Server::start(&other);
    assert_eq!(kinds(&hist(&other, 1)), ["insert", "update"]);
    assert_eq!(kinds(&hist(&other, 2)), ["insert", "delete"]);
    post(&other, "/_t/edit", "{\"id\":1,\"title\":\"c\"}");
    let body = hist(&other, 1);
    assert_eq!(kinds(&body), ["insert", "update", "update"]);
    assert!(body.contains("{\"id\":5,"), "the counter goes on: {body}");
    server.stop();

    // Sans manifeste, des lignes chargées par CSV n'ont pas d'entrée.
    let third = write_app("export-plain");
    let seed = third.dir.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::write(seed.join("notes.csv"), "id,title\n7,seeded\n").unwrap();
    let out = lingot(&third, &["import", "app", "--dir", "seed"]);
    assert!(out.status.success(), "{}", text(&out));
    let server = Server::start(&third);
    assert_eq!(kinds(&hist(&third, 7)), Vec::<String>::new());
    server.stop();
}

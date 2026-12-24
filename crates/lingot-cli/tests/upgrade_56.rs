//! Rapport n° 56 (10 décembre 2026) : la mise à jour sans coupure, encore.
//!
//! - M1 : un successeur qui a reçu le verrou et les ports, puis ne confirme
//!   pas, est tué et récolté ; un signal d'arrêt pendant l'attente du verdict
//!   n'attend pas le délai entier (m9).
//! - M2 : un fichier de verrou supprimé est vu et repris ; une base à deux
//!   noms (lien dur) est refusée.
//! - m3 : un téléversement plus long que `LINGOT_STOP_SECONDS` est coupé
//!   sans faire attendre les nouvelles connexions une seconde de plus.
//! - m4 : une valeur refusée de `LINGOT_STOP_SECONDS` est dite, sans panique.
//! - m7 : une enveloppe sans `exec` reçoit une correction exacte.
//!
//! Le faux successeur est ce binaire d'essais lui-même : le serveur relance
//! le fichier de son chemin de lancement, que l'essai remplace par un script
//! qui fait `exec` de ce binaire sur l'essai `fake_successor`.

#![cfg(target_os = "linux")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SECRET: &str = "s3cret-de-test";

const SOURCE: &str = "
table notes (id id primary key, n int not null);
table files (id id primary key, f file);

action note(n int) as
begin
  insert into notes (n) values (:n);
end;
policy note: operator;
expose action note as post \"/_t/note\";

action upload(f file) as
begin
  insert into files (f) values (:f);
end;
policy upload: public;

page \"/\" () render \"home.html\";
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

impl AppDir {
    /// Le binaire que le serveur relance à la mise à jour.
    fn binary(&self) -> PathBuf {
        self.dir.join("bin").join("lingot")
    }

    /// Remet le vrai binaire au chemin de lancement.
    fn real_binary(&self) {
        let _ = std::fs::remove_file(self.binary());
        std::fs::copy(env!("CARGO_BIN_EXE_lingot"), self.binary()).unwrap();
    }

    /// Met un script au chemin de lancement.
    fn script(&self, body: &str) {
        let _ = std::fs::remove_file(self.binary());
        std::fs::write(self.binary(), format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(self.binary(), std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Le faux successeur : ce binaire d'essais, sur `fake_successor`.
    fn fake(&self, mode: &str) {
        let me = std::env::current_exe().unwrap();
        self.script(&format!(
            "FAKE_SUCCESSOR={mode} exec '{}' fake_successor --exact --nocapture --test-threads 1",
            me.display()
        ));
    }
}

fn write_app(name: &str) -> AppDir {
    let dir = std::env::temp_dir().join(format!("lingot-cli-up56-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    let port = free_port();
    let toml = format!(
        "name = \"up\"\n[server]\nport = {port}\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/up.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n"
    );
    std::fs::write(dir.join("app/lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app/app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("app/templates/login.html"), "<p>login</p>").unwrap();
    std::fs::write(
        dir.join("app/templates/home.html"),
        "<form lingot-action=\"upload\" lingot-then=\"/\"><input type=\"file\" name=\"f\"><button>send</button></form>",
    )
    .unwrap();
    let app = AppDir { dir, port };
    app.real_binary();
    app
}

/// Le serveur lancé par l'essai, et ceux qui ont pris la main après lui.
struct Server {
    child: Child,
    stderr: Arc<Mutex<String>>,
    pids: Vec<u32>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        for pid in &self.pids {
            signal(*pid, "KILL");
        }
    }
}

fn signal(pid: u32, name: &str) {
    let _ = Command::new("kill")
        .arg(format!("-{name}"))
        .arg(pid.to_string())
        .stderr(Stdio::null())
        .status();
}

fn alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
        && !std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| s.contains(") Z "))
}

impl Server {
    fn start(app: &AppDir, env: &[(&str, &str)]) -> Server {
        let mut cmd = Command::new(app.binary());
        cmd.args(["serve", "app"])
            .current_dir(&app.dir)
            .env("TEST_TOKEN", SECRET)
            .env("LINGOT_LOG", "off")
            .env("LINGOT_CACHE_MB", "64")
            .env_remove("LINGOT_TAKEOVER_TOKEN")
            .envs(env.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        // Défaut de l'essai (24 décembre 2026) : le script vient d'être
        // écrit, et un essai voisin peut forker pendant que le descripteur
        // d'écriture est ouvert ; l'enfant le garde jusqu'à son `exec`, et
        // lancer le script rend `ETXTBSY` (une fois sur trois, seul). On
        // relance quelques fois, comme le fait Cargo pour le même cas.
        let mut tries = 0;
        let mut child = loop {
            match cmd.spawn() {
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 50 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(20));
                }
                r => break r.unwrap(),
            }
        };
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
        let pid = child.id();
        let server = Server {
            child,
            stderr,
            pids: vec![pid],
        };
        server.wait_for("lingot: serving", Duration::from_secs(60));
        server
    }

    fn err(&self) -> String {
        self.stderr.lock().unwrap().clone()
    }

    fn wait_for(&self, what: &str, limit: Duration) {
        let began = Instant::now();
        while !self.err().contains(what) {
            assert!(began.elapsed() < limit, "never said `{what}`: {}", self.err());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Le pid écrit après `prefix` dans la sortie d'erreur.
    fn pid_after(&self, prefix: &str) -> u32 {
        let err = self.err();
        let at = err.rfind(prefix).unwrap_or_else(|| panic!("no `{prefix}`: {err}")) + prefix.len();
        err[at..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .unwrap()
    }
}

fn lingot(app: &AppDir, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lingot"))
        .args(args)
        .current_dir(&app.dir)
        .env("TEST_TOKEN", SECRET)
        .env("LINGOT_LOG", "off")
        .env_remove("LINGOT_TAKEOVER_TOKEN")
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

fn note(port: u16, n: u64) -> Result<u16, String> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|e| e.to_string())?;
    let body = format!("{{\"n\":{n}}}");
    s.write_all(
        format!(
            "POST /_t/note HTTP/1.1\r\nhost: localhost\r\ncontent-type: application/json\r\nx-test-token: {SECRET}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    let mut answer = String::new();
    s.read_to_string(&mut answer).map_err(|e| e.to_string())?;
    answer
        .get(9..12)
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| format!("unreadable answer: {answer:?}"))
}

/// Le faux successeur, lancé par le serveur au signal SIGUSR2 (voir
/// `AppDir::fake`). Sans `FAKE_SUCCESSOR`, il ne fait rien : c'est un essai
/// vide quand la suite tourne.
#[test]
fn fake_successor() {
    let Ok(mode) = std::env::var("FAKE_SUCCESSOR") else {
        return;
    };
    let token = std::env::var("LINGOT_TAKEOVER_TOKEN").unwrap_or_default();
    let mut s = std::os::unix::net::UnixStream::connect("data/.up.redb.sock").unwrap();
    s.write_all(format!("lingot-takeover 2 {token}\n").as_bytes()).unwrap();
    let mut buf = [0u8; 64];
    let _ = s.read(&mut buf);
    if mode == "silent" {
        s.write_all(b"go\n").unwrap();
        let _ = s.read(&mut buf);
    }
    // Ni `go`, ni verdict : il attend d'être tué.
    std::thread::sleep(Duration::from_secs(120));
}

/// M1 : un successeur qui a reçu le verrou et les ports mais ne confirme
/// pas est tué ; le serveur sert, s'arrête, redémarre et se met à jour
/// normalement ensuite.
#[test]
fn a_successor_that_does_not_confirm_is_killed() {
    let app = write_app("nogo");
    let server = Server::start(&app, &[]);
    app.fake("no_go");
    signal(server.child.id(), "USR2");
    server.wait_for("did not confirm", Duration::from_secs(30));
    server.wait_for("killing process ", Duration::from_secs(5));
    let fake = server.pid_after("killing process ");
    let began = Instant::now();
    while alive(fake) {
        assert!(
            began.elapsed() < Duration::from_secs(10),
            "{fake} lives: {}",
            server.err()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(note(app.port, 1), Ok(200));
    // La mise à jour suivante, avec le vrai binaire, aboutit.
    app.real_binary();
    signal(server.child.id(), "USR2");
    server.wait_for("lingot: handed over to process ", Duration::from_secs(60));
    let mut server = server;
    let next = server.pid_after("lingot: handed over to process ");
    server.pids.push(next);
    assert_eq!(note(app.port, 2), Ok(200));
    signal(next, "TERM");
}

/// m9 : un signal d'arrêt pendant l'attente du verdict arrête le serveur
/// sans attendre `LINGOT_TAKEOVER_SECONDS` ; le successeur est tué, et le
/// redémarrage sert.
#[test]
fn sigterm_while_waiting_for_the_verdict_stops_at_once() {
    let app = write_app("term");
    let mut server = Server::start(&app, &[("LINGOT_TAKEOVER_SECONDS", "600")]);
    app.fake("silent");
    signal(server.child.id(), "USR2");
    server.wait_for("takes over; finishing", Duration::from_secs(30));
    let fake = server.pid_after("lingot: process ");
    std::thread::sleep(Duration::from_millis(300));
    let began = Instant::now();
    signal(server.child.id(), "TERM");
    let status = server.child.wait().unwrap();
    assert!(status.success(), "{status}: {}", server.err());
    assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
    assert!(server.err().contains("stop signal while process"), "{}", server.err());
    assert!(!alive(fake), "{fake} lives: {}", server.err());
    app.real_binary();
    let again = Server::start(&app, &[]);
    assert_eq!(note(app.port, 1), Ok(200));
    drop(again);
}

/// m7 : une enveloppe sans `exec` est refusée, et la correction le dit.
#[test]
fn a_wrapper_without_exec_is_told_to_exec() {
    let app = write_app("wrap");
    let server = Server::start(&app, &[]);
    let real = app.dir.join("bin").join("lingot.real");
    std::fs::copy(env!("CARGO_BIN_EXE_lingot"), &real).unwrap();
    app.script(&format!("'{}' \"$@\"", real.display()));
    signal(server.child.id(), "USR2");
    server.wait_for("the new process ended", Duration::from_secs(30));
    let err = server.err();
    assert!(err.contains("starts lingot without `exec`"), "{err}");
    assert_eq!(note(app.port, 1), Ok(200));
}

/// M2 : le fichier de verrou supprimé pendant que le serveur tourne est vu
/// au signal, repris, et la passation suit ; une base à deux noms est
/// refusée au démarrage.
#[test]
fn a_removed_lock_file_is_taken_again_and_hard_links_are_refused() {
    let app = write_app("lock");
    let mut server = Server::start(&app, &[]);
    let lock = app.dir.join("data/.up.redb.lock");
    std::fs::remove_file(&lock).unwrap();
    signal(server.child.id(), "USR2");
    server.wait_for("lingot: handed over to process ", Duration::from_secs(60));
    let next = server.pid_after("lingot: handed over to process ");
    server.pids.push(next);
    let err = server.err();
    assert!(err.contains("was removed while this server held it"), "{err}");
    assert!(lock.exists());
    // Le nouveau tient le verrou du chemin : une importation est refusée.
    let o = lingot(&app, &["import", "app", "--dir", "nothing"]);
    assert!(text(&o).contains("data_file_in_use"), "{}", text(&o));
    signal(next, "TERM");
    let began = Instant::now();
    while alive(next) {
        assert!(began.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(server);
    std::fs::hard_link(app.dir.join("data/up.redb"), app.dir.join("data/other.redb")).unwrap();
    let o = lingot(&app, &["serve", "app"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o).contains("error[data_file_has_links]"), "{}", text(&o));
    assert!(text(&o).contains("-samefile"), "{}", text(&o));
}

/// m4 : une valeur refusée de `LINGOT_STOP_SECONDS` est dite ; le défaut
/// s'applique ; aucune panique, à l'arrêt non plus.
#[test]
fn a_refused_stop_delay_is_said_and_nothing_panics() {
    let app = write_app("env");
    let mut server = Server::start(&app, &[("LINGOT_STOP_SECONDS", "18446744073709551615")]);
    assert!(
        server.err().contains(
            "`LINGOT_STOP_SECONDS=18446744073709551615` is not a whole number of seconds from 1 to 600; 10 s is used"
        ),
        "{}",
        server.err()
    );
    assert_eq!(note(app.port, 1), Ok(200));
    signal(server.child.id(), "TERM");
    let status = server.child.wait().unwrap();
    assert!(status.success(), "{status}: {}", server.err());
    assert!(!server.err().contains("panicked"), "{}", server.err());
}

/// m3 : un téléversement qui dure plus que `LINGOT_STOP_SECONDS` est coupé
/// à l'échéance, sans une seconde de plus pour les nouvelles connexions.
#[test]
fn a_too_long_upload_is_cut_without_making_others_wait() {
    let app = write_app("upload");
    let mut server = Server::start(&app, &[("LINGOT_STOP_SECONDS", "1")]);
    let port = app.port;
    // La page : cookie anonyme et jeton CSRF, pour que le corps soit lu.
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(b"GET / HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n")
        .unwrap();
    let mut page = String::new();
    s.read_to_string(&mut page).unwrap();
    let cookie = page
        .lines()
        .find_map(|l| {
            l.to_ascii_lowercase()
                .starts_with("set-cookie:")
                .then(|| l[11..].trim().to_string())
        })
        .unwrap();
    let cookie = cookie.split(';').next().unwrap().to_string();
    let at = page.find("name=\"_csrf\" value=\"").unwrap() + 20;
    let csrf = &page[at..at + page[at..].find('"').unwrap()];
    let mut up = TcpStream::connect(("127.0.0.1", port)).unwrap();
    up.write_all(
        format!(
            "POST /_action/upload HTTP/1.1\r\nhost: localhost:{port}\r\norigin: http://localhost:{port}\r\ncookie: {cookie}\r\ncontent-type: multipart/form-data; boundary=b\r\ncontent-length: 100000\r\nconnection: close\r\n\r\n--b\r\nContent-Disposition: form-data; name=\"_csrf\"\r\n\r\n{csrf}\r\n--b\r\nContent-Disposition: form-data; name=\"f\"; filename=\"a.bin\"\r\nContent-Type: application/octet-stream\r\n\r\naaaa"
        )
        .as_bytes(),
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(200));
    signal(server.child.id(), "USR2");
    server.wait_for("lingot: handed over to process ", Duration::from_secs(60));
    let next = server.pid_after("lingot: handed over to process ");
    server.pids.push(next);
    server.wait_for("new connections waited ", Duration::from_secs(10));
    let err = server.err();
    let at = err.rfind("new connections waited ").unwrap() + "new connections waited ".len();
    let waited: u64 = err[at..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap();
    assert!(waited < 700, "new connections waited {waited} ms: {err}");
    assert!(err.contains("still receiving an upload after 1 s"), "{err}");
    assert_eq!(note(port, 1), Ok(200));
    signal(next, "TERM");
}

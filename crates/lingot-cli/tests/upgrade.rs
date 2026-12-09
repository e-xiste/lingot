//! Mise à jour sans coupure de `lingot serve` (9 décembre 2026), sur le
//! vrai binaire.
//!
//! Chaque test écrit une application dans un dossier temporaire, lance
//! `lingot serve`, envoie un flot continu de requêtes (lectures et écritures,
//! une connexion par requête, et des connexions gardées ouvertes), puis le
//! signal SIGUSR2 : le serveur lance `lingot serve app --takeover` (le même
//! binaire), qui prend la main. Aucune requête ne doit échouer.

#![cfg(target_os = "linux")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SECRET: &str = "s3cret-de-test";
const REPAIR: &str = "not closed cleanly";

const SOURCE: &str = "
table notes (id id primary key, n int not null);

action note(n int) as
begin
  insert into notes (n) values (:n);
end;
policy note: operator;
expose action note as post \"/_t/note\";

action noted(lo int, hi int) as
begin
  let c = select count(*) from notes x where x.n >= :lo and x.n < :hi;
  return :c as c;
end;
policy noted: operator;
expose action noted as post \"/_t/noted\";

page \"/login\" () render \"login.html\";
page \"/board\" () render \"board.html\";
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
    let dir = std::env::temp_dir().join(format!("lingot-cli-upgrade-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    let port = free_port();
    let toml = format!(
        "name = \"upgrade\"\n[server]\nport = {port}\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/upgrade.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n"
    );
    std::fs::write(dir.join("app/lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app/app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("app/templates/login.html"), "<p>login</p>").unwrap();
    std::fs::write(dir.join("app/templates/board.html"), "<ul lingot-live></ul>").unwrap();
    AppDir { dir, port }
}

/// Le serveur lancé par le test ; le processus qui prend la main est lancé
/// par lui, et écrit sur la même sortie d'erreur.
struct Server {
    child: Child,
    stderr: Arc<Mutex<String>>,
    /// Le processus qui a pris la main, à arrêter à la fin.
    successor: Option<u32>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(pid) = self.successor {
            let _ = Command::new("kill").arg("-KILL").arg(pid.to_string()).status();
        }
    }
}

fn kill(pid: u32, name: &str) {
    let status = Command::new("kill")
        .arg(format!("-{name}"))
        .arg(pid.to_string())
        .status()
        .unwrap();
    assert!(status.success(), "kill -{name} {pid} failed");
}

fn alive(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists()
        && !std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| s.contains(") Z "))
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
        let server = Server {
            child,
            stderr,
            successor: None,
        };
        server.wait_for("lingot: serving", Duration::from_secs(60));
        server
    }

    fn err(&self) -> String {
        self.stderr.lock().unwrap().clone()
    }

    fn said(&self, what: &str) -> bool {
        self.stderr.lock().unwrap().contains(what)
    }

    fn wait_for(&self, what: &str, limit: Duration) {
        let began = Instant::now();
        while !self.said(what) {
            assert!(began.elapsed() < limit, "never said `{what}`: {}", self.err());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Le nombre écrit juste après `prefix` dans la sortie d'erreur.
    fn number_after(&self, prefix: &str) -> u64 {
        let err = self.err();
        let at = err.find(prefix).unwrap_or_else(|| panic!("no `{prefix}`: {err}")) + prefix.len();
        let digits: String = err[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
        digits
            .parse()
            .unwrap_or_else(|_| panic!("no number after `{prefix}`: {err}"))
    }

    /// Le code de sortie du processus lancé par le test.
    fn exit_code(&mut self, limit: Duration) -> Option<i32> {
        let began = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status.code();
            }
            assert!(began.elapsed() < limit, "still running: {}", self.err());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// SIGTERM au processus qui sert, et son arrêt propre.
    fn stop_successor(&mut self) {
        let pid = self.successor.take().expect("a successor");
        kill(pid, "TERM");
        let began = Instant::now();
        while alive(pid) {
            assert!(
                began.elapsed() < Duration::from_secs(30),
                "{pid} still running: {}",
                self.err()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        self.wait_for("lingot: stopped\n", Duration::from_secs(5));
    }
}

// ---- Client HTTP ----

fn connect(port: u16) -> std::io::Result<TcpStream> {
    let s = TcpStream::connect(("127.0.0.1", port))?;
    s.set_read_timeout(Some(Duration::from_secs(30)))?;
    Ok(s)
}

fn post_request(path: &str, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\ncontent-type: application/json\r\nx-test-token: {SECRET}\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    )
}

/// Une requête sur une connexion neuve ; le statut, ou l'erreur.
fn post(port: u16, path: &str, body: &str) -> Result<(u16, String), String> {
    let mut s = connect(port).map_err(|e| format!("connect: {e}"))?;
    s.write_all(post_request(path, body).as_bytes())
        .map_err(|e| format!("write: {e}"))?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| format!("read: {e}"))?;
    let text = String::from_utf8_lossy(&raw).to_string();
    let status = text.get(9..12).and_then(|c| c.parse().ok()).ok_or("no answer")?;
    let body = text.split_once("\r\n\r\n").map_or("", |p| p.1).to_string();
    Ok((status, body))
}

fn count(port: u16, lo: i64, hi: i64) -> i64 {
    let (status, text) = post(port, "/_t/noted", &format!("{{\"lo\":{lo},\"hi\":{hi}}}")).unwrap();
    assert_eq!(status, 200, "{text}");
    let at = text.find("\"c\":").unwrap() + 4;
    text[at..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .unwrap()
}

/// Lit une réponse sur une connexion gardée ouverte (`Content-Length`).
/// `Ok(None)` : la connexion était fermée avant le premier octet.
fn read_kept(s: &mut BufReader<TcpStream>) -> std::io::Result<Option<u16>> {
    let mut status = String::new();
    if s.read_line(&mut status)? == 0 {
        return Ok(None);
    }
    let mut len = 0usize;
    loop {
        let mut line = String::new();
        if s.read_line(&mut line)? == 0 {
            return Err(std::io::Error::other("cut in the headers"));
        }
        if line == "\r\n" {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; len];
    s.read_exact(&mut body)?;
    Ok(status.get(9..12).and_then(|c| c.parse().ok()))
}

/// Tout ce que le flot a vu.
#[derive(Default)]
struct Tally {
    ok: AtomicU64,
    /// Requêtes sans réponse ou avec une réponse autre que 200.
    failed: AtomicU64,
    errors: Mutex<Vec<String>>,
}

impl Tally {
    fn fail(&self, what: String) {
        self.failed.fetch_add(1, Ordering::Relaxed);
        let mut e = self.errors.lock().unwrap();
        if e.len() < 20 {
            e.push(what);
        }
    }
}

/// Le flot continu : `writers` fils qui écrivent (une connexion par
/// requête ; le fil `t` écrit `t * 1_000_000 + i`), `readers` qui lisent
/// `/login` sur une connexion neuve, `kept` qui lisent `/login` sur une
/// connexion gardée ouverte. Une connexion gardée que le serveur ferme
/// pendant qu'elle est au repos est rouverte et la requête renvoyée, comme
/// le fait un navigateur pour une requête `GET` : c'est la règle de HTTP/1.1
/// (RFC 9112, 9.3.1), pas une erreur. Rend, par fil d'écriture, le nombre
/// d'écritures acquittées.
fn flood(
    port: u16,
    writers: i64,
    readers: usize,
    kept: usize,
    stop: &Arc<AtomicBool>,
    tally: &Arc<Tally>,
) -> (Vec<std::thread::JoinHandle<i64>>, Vec<std::thread::JoinHandle<()>>) {
    let w = (0..writers)
        .map(|t| {
            let (stop, tally) = (stop.clone(), tally.clone());
            std::thread::spawn(move || {
                let mut acked = 0;
                while !stop.load(Ordering::Relaxed) {
                    let n = t * 1_000_000 + acked;
                    match post(port, "/_t/note", &format!("{{\"n\":{n}}}")) {
                        Ok((200, _)) => {
                            acked += 1;
                            tally.ok.fetch_add(1, Ordering::Relaxed);
                        }
                        other => tally.fail(format!("write {n}: {other:?}")),
                    }
                }
                acked
            })
        })
        .collect();
    let mut r: Vec<std::thread::JoinHandle<()>> = (0..readers)
        .map(|_| {
            let (stop, tally) = (stop.clone(), tally.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let got = connect(port).map_err(|e| e.to_string()).and_then(|mut s| {
                        s.write_all(b"GET /login HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n")
                            .map_err(|e| e.to_string())?;
                        let mut raw = Vec::new();
                        s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
                        Ok(raw)
                    });
                    match got {
                        Ok(raw) if raw.starts_with(b"HTTP/1.1 200") => {
                            tally.ok.fetch_add(1, Ordering::Relaxed);
                        }
                        other => tally.fail(format!(
                            "read: {:?}",
                            other.map(|r| String::from_utf8_lossy(&r).to_string())
                        )),
                    }
                }
            })
        })
        .collect();
    for _ in 0..kept {
        let (stop, tally) = (stop.clone(), tally.clone());
        r.push(std::thread::spawn(move || {
            let mut conn: Option<BufReader<TcpStream>> = None;
            while !stop.load(Ordering::Relaxed) {
                let reused = conn.is_some();
                let mut s = match conn.take() {
                    Some(s) => s,
                    None => match connect(port) {
                        Ok(s) => BufReader::new(s),
                        Err(e) => {
                            tally.fail(format!("kept connect: {e}"));
                            continue;
                        }
                    },
                };
                let sent = s.get_mut().write_all(b"GET /login HTTP/1.1\r\nhost: localhost\r\n\r\n");
                match sent.and_then(|()| read_kept(&mut s)) {
                    Ok(Some(200)) => {
                        tally.ok.fetch_add(1, Ordering::Relaxed);
                        conn = Some(s);
                    }
                    // Connexion au repos fermée par le serveur avant tout
                    // octet de réponse : on rouvre et on renvoie.
                    Ok(None) | Err(_) if reused => {}
                    other => tally.fail(format!("kept: {other:?}")),
                }
            }
        }));
    }
    (w, r)
}

// ---- 1. Le même binaire prend la main sous charge ----

#[test]
fn an_update_under_load_loses_no_request_and_keeps_every_acknowledged_write() {
    let app = write_app("load");
    let mut server = Server::start(&app);
    let port = app.port;
    // Un flux `lingot-live` ouvert pendant la passation.
    let mut live = connect(port).unwrap();
    live.write_all(b"GET /_lingot/live?page=/board HTTP/1.1\r\nhost: localhost\r\n\r\n")
        .unwrap();
    let mut head = [0u8; 12];
    live.read_exact(&mut head).unwrap();
    assert_eq!(&head, b"HTTP/1.1 200");

    let stop = Arc::new(AtomicBool::new(false));
    let tally = Arc::new(Tally::default());
    let (writers, readers) = flood(port, 4, 4, 2, &stop, &tally);
    std::thread::sleep(Duration::from_millis(400));
    let before = tally.ok.load(Ordering::Relaxed);
    kill(server.child.id(), "USR2");
    server.wait_for("lingot: handed over to process ", Duration::from_secs(60));
    let pid = server.number_after("lingot: handed over to process ") as u32;
    server.successor = Some(pid);
    assert_eq!(server.exit_code(Duration::from_secs(10)), Some(0), "{}", server.err());
    let waited = server.number_after("new connections waited ");
    // Le flot continue contre le nouveau processus.
    let at_handover = tally.ok.load(Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(400));
    stop.store(true, Ordering::Relaxed);
    let acked: Vec<i64> = writers.into_iter().map(|w| w.join().unwrap()).collect();
    for r in readers {
        r.join().unwrap();
    }
    let after = tally.ok.load(Ordering::Relaxed);
    let failed = tally.failed.load(Ordering::Relaxed);
    eprintln!(
        "upgrade under load: {after} requests answered ({before} before the signal, {} after the handover), {failed} failed; new connections waited {waited} ms",
        after - at_handover
    );
    assert_eq!(failed, 0, "{:?}\n{}", tally.errors.lock().unwrap(), server.err());
    assert!(before > 0 && after > at_handover, "the flood did not run on both sides");
    assert!(waited < 1000, "connections waited {waited} ms");
    assert!(!server.said(REPAIR), "{}", server.err());

    // Le flux s'est terminé proprement (fin de corps « chunked ») : le
    // script se reconnecte de lui-même, au nouveau processus.
    let mut rest = Vec::new();
    live.read_to_end(&mut rest).unwrap();
    assert!(rest.ends_with(b"0\r\n\r\n"), "{}", String::from_utf8_lossy(&rest));
    let mut again = connect(port).unwrap();
    again
        .write_all(b"GET /_lingot/live?page=/board HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n")
        .unwrap();
    again.read_exact(&mut head).unwrap();
    assert_eq!(&head, b"HTTP/1.1 200");
    drop(again);

    // Chaque écriture acquittée, par l'un ou l'autre, est dans la base.
    for (t, &n) in acked.iter().enumerate() {
        let lo = t as i64 * 1_000_000;
        assert_eq!(count(port, lo, lo + n), n, "thread {t}");
    }
    assert!(server.said(&format!("lingot: took over from process {}", server.child.id())));
    server.stop_successor();
}

// ---- 2. Une source au schéma changé : refusée, l'ancien reprend ----

#[test]
fn a_new_schema_is_refused_and_the_running_server_serves_again() {
    let app = write_app("schema");
    let mut server = Server::start(&app);
    let port = app.port;
    let stop = Arc::new(AtomicBool::new(false));
    let tally = Arc::new(Tally::default());
    let (writers, readers) = flood(port, 2, 2, 1, &stop, &tally);
    std::thread::sleep(Duration::from_millis(200));
    // Une table de plus : `serve` refuse la base, `lingot migrate` d'abord.
    let source = format!("{SOURCE}\ntable extra (id id primary key, n int not null);\n");
    std::fs::write(app.dir.join("app/app.lingot"), source).unwrap();
    kill(server.child.id(), "USR2");
    server.wait_for("could not take over; serving again", Duration::from_secs(60));
    server.wait_for("this server goes on", Duration::from_secs(10));
    std::thread::sleep(Duration::from_millis(300));
    stop.store(true, Ordering::Relaxed);
    let acked: Vec<i64> = writers.into_iter().map(|w| w.join().unwrap()).collect();
    for r in readers {
        r.join().unwrap();
    }
    assert_eq!(
        tally.failed.load(Ordering::Relaxed),
        0,
        "{:?}\n{}",
        tally.errors.lock().unwrap(),
        server.err()
    );
    assert!(
        server.said("lingot migrate"),
        "the refusal names the fix: {}",
        server.err()
    );
    for (t, &n) in acked.iter().enumerate() {
        let lo = t as i64 * 1_000_000;
        assert_eq!(count(port, lo, lo + n), n, "thread {t}");
    }
    kill(server.child.id(), "TERM");
    assert_eq!(server.exit_code(Duration::from_secs(30)), Some(0), "{}", server.err());
    assert!(server.said("lingot: stopped\n"), "{}", server.err());
}

// ---- 3. Une source qui ne compile pas : rien ne s'arrête ----

#[test]
fn a_new_source_that_does_not_compile_stops_nothing() {
    let app = write_app("broken");
    let mut server = Server::start(&app);
    std::fs::write(app.dir.join("app/app.lingot"), "table broken (").unwrap();
    kill(server.child.id(), "USR2");
    server.wait_for("this server goes on", Duration::from_secs(60));
    assert!(!server.said("takes over"), "{}", server.err());
    let (status, _) = post(app.port, "/_t/note", "{\"n\":1}").unwrap();
    assert_eq!(status, 200);
    kill(server.child.id(), "TERM");
    assert_eq!(server.exit_code(Duration::from_secs(30)), Some(0), "{}", server.err());
}

// ---- 4. `--takeover` sans serveur ----

#[test]
fn takeover_without_a_running_server_says_how_to_start() {
    let app = write_app("alone");
    let out = Command::new(env!("CARGO_BIN_EXE_lingot"))
        .args(["serve", "app", "--takeover"])
        .current_dir(&app.dir)
        .env("TEST_TOKEN", SECRET)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("error[takeover]: no running server to take over"), "{err}");
    assert!(err.contains("fix:"), "{err}");
    // Rien n'a été ouvert ni créé.
    assert!(!app.dir.join("data/upgrade.redb").exists());
}

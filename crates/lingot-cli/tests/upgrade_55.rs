//! Rapport n° 55 (10 décembre 2026) : la mise à jour sans coupure, attaquée.
//!
//! - G1 : une commande qui ouvre la base pendant une passation (`backup`,
//!   `export`, `import`, un second `serve`) ne doit plus jamais laisser le
//!   service sans processus. Le verrou de service passe de l'ancien au
//!   nouveau avec les ports ; les commandes passent par la socket ou
//!   refusent.
//! - M3 : seul l'enfant que le serveur lance au signal SIGUSR2 reçoit les
//!   ports ; un `--takeover` lancé à la main est refusé et dit d'envoyer le
//!   signal.
//! - M4 : un téléversement en cours pendant la mise à jour n'est pas coupé.

#![cfg(target_os = "linux")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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

fn write_app(name: &str) -> AppDir {
    let dir = std::env::temp_dir().join(format!("lingot-cli-up55-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    std::fs::create_dir_all(dir.join("imp")).unwrap();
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
    AppDir { dir, port }
}

/// Le serveur lancé par le test, et ceux qui ont pris la main après lui
/// (même sortie d'erreur).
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
            let _ = Command::new("kill")
                .arg("-KILL")
                .arg(pid.to_string())
                .stderr(Stdio::null())
                .status();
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
            .env_remove("LINGOT_TAKEOVER_TOKEN")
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

    fn count(&self, what: &str) -> usize {
        self.stderr.lock().unwrap().matches(what).count()
    }

    fn wait_count(&self, what: &str, n: usize, limit: Duration) {
        let began = Instant::now();
        while self.count(what) < n {
            assert!(began.elapsed() < limit, "never said `{what}` {n} times: {}", self.err());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn wait_for(&self, what: &str, limit: Duration) {
        self.wait_count(what, 1, limit);
    }

    /// Le pid du processus qui sert : le dernier à avoir pris la main.
    fn serving(&self) -> u32 {
        let err = self.err();
        let prefix = "lingot: handed over to process ";
        match err.rfind(prefix) {
            Some(at) => err[at + prefix.len()..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse()
                .unwrap(),
            None => self.child.id(),
        }
    }

    /// Une mise à jour : SIGUSR2 au processus qui sert, et la passation
    /// numéro `n` (depuis le départ) faite.
    fn update(&mut self, n: usize) {
        kill(self.serving(), "USR2");
        self.wait_count("lingot: handed over to process ", n, Duration::from_secs(60));
        let pid = self.serving();
        self.pids.push(pid);
    }

    fn stop(&mut self) {
        let pid = self.serving();
        kill(pid, "TERM");
        let began = Instant::now();
        while alive(pid) {
            assert!(began.elapsed() < Duration::from_secs(30), "{pid}: {}", self.err());
            std::thread::sleep(Duration::from_millis(5));
        }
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

/// Une requête sur une connexion neuve ; le statut, ou l'erreur.
fn note(port: u16, n: u64) -> Result<u16, String> {
    let body = format!("{{\"n\":{n}}}");
    let mut s = TcpStream::connect(("127.0.0.1", port)).map_err(|e| format!("connect: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    s.write_all(
        format!(
            "POST /_t/note HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\ncontent-type: application/json\r\nx-test-token: {SECRET}\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    )
    .map_err(|e| format!("write: {e}"))?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| format!("read: {e}"))?;
    String::from_utf8_lossy(&raw)
        .get(9..12)
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| "no answer".to_string())
}

/// G1 : pendant trois mises à jour, des commandes ouvrent la base en boucle.
/// Aucune requête n'échoue, chaque sauvegarde et chaque export aboutit (par
/// la socket), chaque import et chaque `serve` refuse, et le service n'est
/// jamais sans processus.
#[test]
fn commands_during_updates_never_leave_the_service_without_a_process() {
    let app = write_app("g1");
    let mut server = Server::start(&app);
    let port = app.port;
    let stop = Arc::new(AtomicBool::new(false));
    let failed = Arc::new(Mutex::new(Vec::<String>::new()));
    let acked = Arc::new(AtomicU64::new(0));
    let writer = {
        let (stop, failed, acked) = (stop.clone(), failed.clone(), acked.clone());
        std::thread::spawn(move || {
            let mut n = 0;
            while !stop.load(Ordering::Relaxed) {
                match note(port, n) {
                    Ok(200) => {
                        acked.fetch_add(1, Ordering::Relaxed);
                    }
                    other => failed.lock().unwrap().push(format!("note {n}: {other:?}")),
                }
                n += 1;
            }
        })
    };
    // Les commandes en boucle, deux fils : une sauvegarde à chaud à la fois
    // (`backup_in_progress` sinon, ce qui n'est pas le propos).
    let outcomes = Arc::new(Mutex::new(Vec::<(String, bool, String)>::new()));
    let commands: Vec<_> = [["backup", "export"], ["import", "serve"]]
        .into_iter()
        .map(|kinds| {
            let (stop, outcomes) = (stop.clone(), outcomes.clone());
            let dir = app.dir.clone();
            let port = app.port;
            std::thread::spawn(move || {
                let app = AppDir { dir, port };
                let mut i = 0;
                while !stop.load(Ordering::Relaxed) {
                    i += 1;
                    let kind = kinds[i % 2];
                    let (file, out) = (format!("{kind}-{i}.redb"), format!("{kind}-{i}"));
                    let args: Vec<&str> = match kind {
                        "backup" => vec!["backup", "app", &file],
                        "export" => vec!["export", "app", &out],
                        "import" => vec!["import", "app", "--dir", "imp"],
                        _ => vec!["serve", "app"],
                    };
                    let o = lingot(&app, &args);
                    outcomes
                        .lock()
                        .unwrap()
                        .push((kind.to_string(), o.status.success(), text(&o)));
                }
                // Le dossier appartient au test : pas de nettoyage ici.
                std::mem::forget(app);
            })
        })
        .collect();
    std::thread::sleep(Duration::from_millis(300));
    for n in 1..=3 {
        server.update(n);
        std::thread::sleep(Duration::from_millis(300));
    }
    stop.store(true, Ordering::Relaxed);
    writer.join().unwrap();
    for c in commands {
        c.join().unwrap();
    }
    let failed = failed.lock().unwrap().clone();
    assert!(failed.is_empty(), "{failed:?}\n{}", server.err());
    assert!(acked.load(Ordering::Relaxed) > 0);
    assert!(!server.err().contains("could not take over"), "{}", server.err());
    let outcomes = outcomes.lock().unwrap().clone();
    let mut seen = std::collections::HashMap::<String, usize>::new();
    for (kind, ok, said) in &outcomes {
        *seen.entry(kind.clone()).or_default() += 1;
        match kind.as_str() {
            "backup" | "export" => {
                assert!(*ok, "{kind}: {said}");
                assert!(said.contains("hot, "), "{kind} opened the data file itself: {said}");
            }
            _ => {
                assert!(!*ok, "{kind} succeeded on a served data file: {said}");
                assert!(said.contains("error[data_file_in_use]"), "{kind}: {said}");
                assert!(said.contains("fix: "), "{kind}: {said}");
            }
        }
    }
    for kind in ["backup", "export", "import", "serve"] {
        assert!(seen.get(kind).copied().unwrap_or(0) > 0, "{kind} never ran");
    }
    // Le dernier processus sert toujours.
    assert_eq!(note(port, 999_999), Ok(200), "{}", server.err());
    server.stop();
}

/// M3 : `--takeover` lancé à la main, ou avec un faux jeton, ne reçoit
/// rien ; le serveur continue et le dit.
#[test]
fn only_the_child_started_on_sigusr2_takes_over() {
    let app = write_app("m3");
    let mut server = Server::start(&app);
    let pid = server.child.id();
    let o = lingot(&app, &["serve", "app", "--takeover"]);
    assert_eq!(o.status.code(), Some(1));
    let said = text(&o);
    assert!(said.contains("error[takeover]"), "{said}");
    assert!(said.contains(&format!("kill -USR2 {pid}")), "{said}");
    let o = Command::new(env!("CARGO_BIN_EXE_lingot"))
        .args(["serve", "app", "--takeover"])
        .current_dir(&app.dir)
        .env("TEST_TOKEN", SECRET)
        .env("LINGOT_TAKEOVER_TOKEN", "00112233445566778899aabbccddeeff")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o).contains("the running server refused: denied"), "{}", text(&o));
    server.wait_for("was not started by this server", Duration::from_secs(10));
    assert!(!server.err().contains("takes over"), "{}", server.err());
    assert_eq!(note(app.port, 1), Ok(200));
    // Le signal, lui, passe la main.
    server.update(1);
    assert_eq!(note(app.port, 2), Ok(200));
    server.stop();
}

/// M4 : un téléversement lent, commencé avant le signal, finit pendant la
/// mise à jour : l'ancien sert jusqu'à sa fin, puis passe la main. Les
/// autres requêtes ne l'attendent pas.
#[test]
fn an_upload_in_progress_is_not_cut_by_an_update() {
    let app = write_app("m4");
    let mut server = Server::start(&app);
    let port = app.port;
    // La page : cookie anonyme et jeton CSRF.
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
    let boundary = "XyZ55";
    let payload = vec![b'a'; 600 * 1024];
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"_csrf\"\r\n\r\n{csrf}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"f\"; filename=\"a.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(&payload);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let mut up = TcpStream::connect(("127.0.0.1", port)).unwrap();
    up.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    up.write_all(
        format!(
            "POST /_action/upload HTTP/1.1\r\nhost: localhost:{port}\r\norigin: http://localhost:{port}\r\ncookie: {cookie}\r\ncontent-type: multipart/form-data; boundary={boundary}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        )
        .as_bytes(),
    )
    .unwrap();
    let chunks: Vec<&[u8]> = body.chunks(body.len().div_ceil(8)).collect();
    up.write_all(chunks[0]).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let old = server.child.id();
    kill(old, "USR2");
    // Pendant que le corps arrive, l'ancien sert les autres requêtes.
    let mut during = Vec::new();
    for (i, c) in chunks[1..].iter().enumerate() {
        std::thread::sleep(Duration::from_millis(200));
        up.write_all(c).unwrap();
        let began = Instant::now();
        assert_eq!(note(port, i as u64), Ok(200));
        during.push(began.elapsed());
    }
    let mut answer = String::new();
    up.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 303"), "{answer}\n{}", server.err());
    server.wait_count("lingot: handed over to process ", 1, Duration::from_secs(60));
    let next = server.serving();
    server.pids.push(next);
    let err = server.err();
    assert!(err.contains("still receiving their body (uploads)"), "{err}");
    assert!(!err.contains("were cut"), "{err}");
    let slowest = during.iter().max().copied().unwrap_or_default();
    assert!(slowest < Duration::from_millis(500), "a request waited {slowest:?}");
    // Le fichier est dans la base du nouveau processus.
    assert_eq!(note(port, 100), Ok(200));
    server.stop();
}

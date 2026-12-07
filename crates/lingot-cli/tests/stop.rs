//! Arrêt propre de `lingot serve`, sur le vrai binaire.
//!
//! Chaque test écrit une application dans un dossier temporaire, lance
//! `lingot serve` dessus, lui envoie un signal par la commande `kill` du
//! système, puis relance le serveur sur la même base. La ligne
//! `not closed cleanly` de la sortie d'erreur dit si redb a dû réparer le
//! fichier : un test la provoque par `kill -9`, pour que son absence
//! ailleurs prouve quelque chose.

#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SECRET: &str = "s3cret-de-test";
const REPAIR: &str = "not closed cleanly";

const SOURCE: &str = "
table notes (id id primary key, n int not null);
table follows (id id primary key, follower int not null, followee id not null, unique (followee, follower));
table feed (id id primary key, owner int not null, post_id id not null);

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

action seed(who id, base int) as
begin
  insert into follows (follower, followee) select :base + g.value, :who from generate_series(1, 1000) g;
end;
policy seed: operator;
expose action seed as post \"/_t/seed\";

action publish(who id, post_id id) as
begin
  insert into feed (owner, post_id)
    select f.follower, :post_id from follows f where f.followee = :who
    in batches;
end;
policy publish: operator;
expose action publish as post \"/_t/publish\";

action fed(post_id id) as
begin
  let c = select count(*) from feed f where f.post_id = :post_id;
  return :c as c;
end;
policy fed: operator;
expose action fed as post \"/_t/fed\";

page \"/login\" () render \"login.html\";
page \"/board\" () render \"board.html\";
";

// ---- Application et processus ----

/// Un port libre à l'instant de l'appel.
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

fn write_app(name: &str) -> AppDir {
    let dir = std::env::temp_dir().join(format!("lingot-cli-stop-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    let port = free_port();
    let toml = format!(
        "name = \"stop\"\n[server]\nport = {port}\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/stop.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n"
    );
    std::fs::write(dir.join("app/lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app/app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("app/templates/login.html"), "<p>login</p>").unwrap();
    std::fs::write(dir.join("app/templates/board.html"), "<ul lingot-live></ul>").unwrap();
    AppDir { dir, port }
}

impl Drop for AppDir {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

struct Server {
    child: Child,
    port: u16,
    /// Tout ce que le serveur a écrit sur sa sortie d'erreur.
    stderr: Arc<Mutex<String>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    /// Lance `lingot serve` et attend qu'il écoute.
    fn start(app: &AppDir, env: &[(&str, &str)]) -> Server {
        Server::run("serve", app, env)
    }

    /// Lance `lingot <command>` (`serve` ou `dev`) et attend qu'il écoute.
    fn run(command: &str, app: &AppDir, env: &[(&str, &str)]) -> Server {
        let mut child = Command::new(env!("CARGO_BIN_EXE_lingot"))
            .args([command, "app"])
            .current_dir(&app.dir)
            .env("TEST_TOKEN", SECRET)
            .env("LINGOT_LOG", "off")
            .env("LINGOT_CACHE_MB", "64")
            .envs(env.iter().copied())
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
        let mut server = Server {
            child,
            port: app.port,
            stderr,
        };
        let began = Instant::now();
        while !server.said("lingot: serving") {
            if let Some(status) = server.child.try_wait().unwrap() {
                panic!("the server did not start ({status}): {}", server.err());
            }
            assert!(began.elapsed() < Duration::from_secs(60), "the server never listened");
            std::thread::sleep(Duration::from_millis(5));
        }
        server
    }

    fn err(&self) -> String {
        self.stderr.lock().unwrap().clone()
    }

    fn said(&self, what: &str) -> bool {
        self.stderr.lock().unwrap().contains(what)
    }

    /// Envoie un signal par la commande `kill` du système.
    fn signal(&self, name: &str) {
        let status = Command::new("kill")
            .arg(format!("-{name}"))
            .arg(self.child.id().to_string())
            .status()
            .unwrap();
        assert!(status.success(), "kill -{name} failed");
    }

    /// Attend la fin du processus. Rend son code de sortie (`None` : tué par
    /// un signal) et la durée de l'attente.
    fn wait(&mut self, limit: Duration) -> (Option<i32>, Duration) {
        let began = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                // La sortie d'erreur est lue jusqu'au bout.
                std::thread::sleep(Duration::from_millis(50));
                return (status.code(), began.elapsed());
            }
            assert!(
                began.elapsed() < limit,
                "the server is still running after {limit:?}: {}",
                self.err()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// SIGTERM, puis un arrêt propre : code 0, ligne `lingot: stopped`.
    fn stop_cleanly(mut self) -> Duration {
        self.signal("TERM");
        let (code, took) = self.wait(Duration::from_secs(30));
        assert_eq!(code, Some(0), "{}", self.err());
        assert!(self.said("lingot: stopped\n"), "{}", self.err());
        took
    }
}

// ---- Client HTTP ----

fn request(path: &str, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\ncontent-type: application/json\r\nx-test-token: {SECRET}\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    )
}

/// Lit une réponse jusqu'à la fermeture de la connexion.
fn answer(mut s: TcpStream) -> std::io::Result<(u16, String)> {
    let mut raw = Vec::new();
    s.read_to_end(&mut raw)?;
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .get(9..12)
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| std::io::Error::other("no answer"))?;
    Ok((status, body.to_string()))
}

fn connect(port: u16) -> std::io::Result<TcpStream> {
    let s = TcpStream::connect(("127.0.0.1", port))?;
    s.set_read_timeout(Some(Duration::from_secs(60)))?;
    Ok(s)
}

/// Une requête de l'opérateur. Une erreur : le serveur n'a pas répondu.
fn post(port: u16, path: &str, body: &str) -> std::io::Result<(u16, String)> {
    let mut s = connect(port)?;
    s.write_all(request(path, body).as_bytes())?;
    answer(s)
}

fn ok(port: u16, path: &str, body: &str) -> String {
    let (status, text) = post(port, path, body).unwrap_or_else(|e| panic!("{path}: {e}"));
    assert_eq!(status, 200, "{path}: {text}");
    text
}

/// Le nombre `c` rendu par une action de comptage.
fn count(port: u16, path: &str, body: &str) -> i64 {
    let text = ok(port, path, body);
    let at = text.find("\"c\":").unwrap_or_else(|| panic!("{text}")) + 4;
    let digits: String = text[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().unwrap_or_else(|_| panic!("{text}"))
}

/// Des écritures sans pause sur `threads` connexions, jusqu'à la première
/// qui n'obtient pas 200 après `until`. Rend, par fil, le nombre d'écritures
/// qui ont reçu 200 : le fil `t` a écrit `t * 1_000_000 + i`, `i` croissant.
fn write_notes(port: u16, threads: i64, stop: &Arc<AtomicBool>) -> Vec<std::thread::JoinHandle<i64>> {
    (0..threads)
        .map(|t| {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut acked = 0;
                loop {
                    let n = t * 1_000_000 + acked;
                    match post(port, "/_t/note", &format!("{{\"n\":{n}}}")) {
                        Ok((200, _)) => acked += 1,
                        other => {
                            assert!(stop.load(Ordering::Relaxed), "write refused before the stop: {other:?}");
                            return acked;
                        }
                    }
                }
            })
        })
        .collect()
}

/// Chaque écriture qui a reçu 200 est dans la base.
fn assert_notes_present(port: u16, acked: &[i64]) {
    for (t, &n) in acked.iter().enumerate() {
        let lo = t as i64 * 1_000_000;
        let found = count(port, "/_t/noted", &format!("{{\"lo\":{lo},\"hi\":{}}}", lo + n));
        assert_eq!(found, n, "thread {t}: {n} writes got 200, {found} are stored");
    }
}

// ---- 1. SIGTERM pendant des écritures concurrentes ----

#[test]
fn sigterm_during_concurrent_writes_loses_nothing_and_closes_the_data_file() {
    let app = write_app("writes");
    let server = Server::start(&app, &[]);
    assert!(!server.said(REPAIR), "{}", server.err());
    let stop = Arc::new(AtomicBool::new(false));
    let writers = write_notes(app.port, 8, &stop);
    std::thread::sleep(Duration::from_millis(400));
    stop.store(true, Ordering::Relaxed);
    let took = server.stop_cleanly();
    let acked: Vec<i64> = writers.into_iter().map(|w| w.join().unwrap()).collect();
    assert!(acked.iter().sum::<i64>() > 0, "no write went through before the stop");
    assert!(
        took < Duration::from_secs(5),
        "stopping took {took:?} with no slow request"
    );

    let server = Server::start(&app, &[]);
    assert!(!server.said(REPAIR), "the data file was repaired: {}", server.err());
    assert_notes_present(server.port, &acked);
    // Le serveur relancé écrit, et s'arrête proprement à son tour (SIGINT).
    ok(server.port, "/_t/note", "{\"n\":-1}");
    let mut server = server;
    server.signal("INT");
    let (code, _) = server.wait(Duration::from_secs(30));
    assert_eq!(code, Some(0), "{}", server.err());
    assert!(server.said("lingot: stopped\n"), "{}", server.err());
}

// ---- 2. SIGTERM pendant un travail `in batches` ----

#[test]
fn sigterm_during_a_batch_job_resumes_it_with_an_exact_total() {
    const ROWS: i64 = 60_000;
    let app = write_app("batches");
    let server = Server::start(&app, &[]);
    for k in 0..ROWS / 1000 {
        ok(server.port, "/_t/seed", &format!("{{\"who\":7,\"base\":{}}}", k * 1000));
    }
    ok(server.port, "/_t/publish", "{\"who\":7,\"post_id\":1}");
    // Le signal arrive au milieu du travail : des lots sont validés, pas tous.
    let before = count(server.port, "/_t/fed", "{\"post_id\":1}");
    assert!(
        (1000..ROWS).contains(&before),
        "the job was not in progress: {before} rows"
    );
    server.stop_cleanly();

    let server = Server::start(&app, &[]);
    assert!(!server.said(REPAIR), "the data file was repaired: {}", server.err());
    // Ce qui était validé à l'arrêt est là, puis le travail reprend à son
    // curseur : aucune ligne perdue, aucune ligne écrite deux fois (la table
    // n'a pas de contrainte d'unicité qui cacherait un doublon).
    let began = Instant::now();
    let mut fed = count(server.port, "/_t/fed", "{\"post_id\":1}");
    assert!(fed >= before, "{fed} rows after the restart, {before} before the stop");
    while fed < ROWS {
        assert!(
            began.elapsed() < Duration::from_secs(120),
            "the job did not finish: {fed} rows"
        );
        std::thread::sleep(Duration::from_millis(20));
        fed = count(server.port, "/_t/fed", "{\"post_id\":1}");
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(count(server.port, "/_t/fed", "{\"post_id\":1}"), ROWS);
    server.stop_cleanly();
}

// ---- 3. Requête en cours au moment du signal ----

#[test]
fn a_request_in_progress_at_sigterm_gets_its_answer() {
    let app = write_app("slow");
    let server = Server::start(&app, &[]);
    // Une requête lente : son corps n'arrive qu'après le signal.
    let wire = request("/_t/note", "{\"n\":42}");
    let (head, tail) = wire.split_at(wire.len() - 4);
    let mut slow = connect(server.port).unwrap();
    slow.write_all(head.as_bytes()).unwrap();
    // Une connexion au repos, une autre gardée ouverte après une réponse, et
    // un flux du direct : aucun ne retient l'arrêt.
    let idle = connect(server.port).unwrap();
    let mut kept = connect(server.port).unwrap();
    kept.write_all(
        request("/_t/note", "{\"n\":1}")
            .replace("connection: close\r\n", "")
            .as_bytes(),
    )
    .unwrap();
    let mut first = [0u8; 12];
    kept.read_exact(&mut first).unwrap();
    assert_eq!(&first, b"HTTP/1.1 200");
    let mut live = connect(server.port).unwrap();
    live.write_all(b"GET /_lingot/live HTTP/1.1\r\nhost: localhost\r\n\r\n")
        .unwrap();
    live.read_exact(&mut first).unwrap();
    assert_eq!(&first, b"HTTP/1.1 200");
    std::thread::sleep(Duration::from_millis(100));

    let mut server = server;
    server.signal("TERM");
    std::thread::sleep(Duration::from_millis(400));
    assert!(
        server.child.try_wait().unwrap().is_none(),
        "stopped without waiting for the request: {}",
        server.err()
    );
    // Plus aucune connexion n'est acceptée.
    assert!(post(server.port, "/_t/note", "{\"n\":2}").is_err());
    slow.write_all(tail.as_bytes()).unwrap();
    let (status, body) = answer(slow).unwrap();
    assert_eq!(status, 200, "{body}");
    let (code, took) = server.wait(Duration::from_secs(30));
    assert_eq!(code, Some(0), "{}", server.err());
    assert!(server.said("lingot: stopped\n"), "{}", server.err());
    assert!(
        took < Duration::from_secs(3),
        "idle connections held the stop for {took:?}"
    );
    // Le flux du direct et les connexions au repos ont été fermés.
    let mut rest = Vec::new();
    assert!(live.read_to_end(&mut rest).is_ok());
    drop((idle, kept));

    let server = Server::start(&app, &[]);
    assert!(!server.said(REPAIR), "the data file was repaired: {}", server.err());
    assert_eq!(count(server.port, "/_t/noted", "{\"lo\":42,\"hi\":43}"), 1);
    server.stop_cleanly();
}

// ---- 4. Le filet : arrêt brutal, réparation annoncée ----

#[test]
fn after_kill_9_the_next_start_says_it_checks_the_data_file_and_keeps_every_acknowledged_write() {
    let app = write_app("kill9");
    let server = Server::start(&app, &[]);
    let stop = Arc::new(AtomicBool::new(false));
    let writers = write_notes(app.port, 4, &stop);
    std::thread::sleep(Duration::from_millis(300));
    stop.store(true, Ordering::Relaxed);
    let mut server = server;
    server.signal("KILL");
    let (code, _) = server.wait(Duration::from_secs(10));
    assert_eq!(code, None);
    let acked: Vec<i64> = writers.into_iter().map(|w| w.join().unwrap()).collect();
    assert!(acked.iter().sum::<i64>() > 0);

    let server = Server::start(&app, &[]);
    assert!(
        server.said("lingot: the data file was not closed cleanly, checking it ...\n"),
        "{}",
        server.err()
    );
    assert_notes_present(server.port, &acked);
    server.stop_cleanly();
    // Réparé puis fermé proprement : plus rien à vérifier.
    let server = Server::start(&app, &[]);
    assert!(!server.said(REPAIR), "{}", server.err());
    server.stop_cleanly();
}

// ---- 5. Second signal, délai dépassé ----

/// Une requête dont le corps n'arrive jamais : elle retient l'arrêt.
fn stuck_request(port: u16) -> TcpStream {
    let wire = request("/_t/note", "{\"n\":9}");
    let mut s = connect(port).unwrap();
    s.write_all(&wire.as_bytes()[..wire.len() - 4]).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    s
}

#[test]
fn a_second_signal_exits_at_once_with_a_failure_code() {
    let app = write_app("twice");
    let mut server = Server::start(&app, &[]);
    ok(server.port, "/_t/note", "{\"n\":5}");
    let _stuck = stuck_request(server.port);
    server.signal("TERM");
    std::thread::sleep(Duration::from_millis(300));
    assert!(server.child.try_wait().unwrap().is_none(), "{}", server.err());
    server.signal("TERM");
    let (code, took) = server.wait(Duration::from_secs(5));
    assert_eq!(code, Some(1), "{}", server.err());
    assert!(took < Duration::from_secs(1), "{took:?}");
    assert!(server.said("second signal"), "{}", server.err());
    assert!(!server.said("lingot: stopped\n"), "{}", server.err());

    // Rien n'est corrompu : le démarrage suivant vérifie le fichier et sert.
    let server = Server::start(&app, &[]);
    assert!(server.said(REPAIR), "{}", server.err());
    assert_eq!(count(server.port, "/_t/noted", "{\"lo\":5,\"hi\":6}"), 1);
    server.stop_cleanly();
}

#[test]
fn past_the_delay_the_busy_connection_is_cut_and_the_data_file_still_closed() {
    let app = write_app("late");
    let mut server = Server::start(&app, &[("LINGOT_STOP_SECONDS", "1")]);
    ok(server.port, "/_t/note", "{\"n\":5}");
    let stuck = stuck_request(server.port);
    server.signal("TERM");
    let (code, took) = server.wait(Duration::from_secs(10));
    assert_eq!(code, Some(1), "{}", server.err());
    assert!(
        took >= Duration::from_millis(900) && took < Duration::from_secs(4),
        "{took:?}"
    );
    assert!(server.said("1 connection(s) still busy"), "{}", server.err());
    // La requête coupée n'a pas reçu de réponse.
    assert!(!matches!(answer(stuck), Ok((200, _))));

    let server = Server::start(&app, &[]);
    assert!(!server.said(REPAIR), "the data file was repaired: {}", server.err());
    assert_eq!(count(server.port, "/_t/noted", "{\"lo\":5,\"hi\":6}"), 1);
    assert_eq!(count(server.port, "/_t/noted", "{\"lo\":9,\"hi\":10}"), 0);
    server.stop_cleanly();
}

// ---- 6. `lingot dev`, port déjà pris ----

#[test]
fn lingot_dev_stops_the_same_way() {
    let app = write_app("dev");
    let server = Server::run("dev", &app, &[]);
    ok(server.port, "/_t/note", "{\"n\":5}");
    // Un rechargement a eu lieu : le fil qui surveille la source tourne.
    let source: &Path = &app.dir.join("app/app.lingot");
    std::fs::write(source, format!("{SOURCE}\ntable more (id id primary key);\n")).unwrap();
    let began = Instant::now();
    while !server.said("lingot: reloaded") {
        assert!(began.elapsed() < Duration::from_secs(20), "{}", server.err());
        std::thread::sleep(Duration::from_millis(20));
    }
    server.stop_cleanly();
    let server = Server::run("dev", &app, &[]);
    assert!(!server.said(REPAIR), "the data file was repaired: {}", server.err());
    assert_eq!(count(server.port, "/_t/noted", "{\"lo\":5,\"hi\":6}"), 1);
    server.stop_cleanly();
}

#[test]
fn a_server_that_cannot_listen_leaves_the_data_file_closed() {
    let app = write_app("taken");
    let first = Server::start(&app, &[]);
    ok(first.port, "/_t/note", "{\"n\":5}");
    first.stop_cleanly();
    // Le port est pris : le serveur ouvre la base, échoue, et la referme.
    let holder = std::net::TcpListener::bind(("0.0.0.0", app.port)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_lingot"))
        .args(["serve", "app"])
        .current_dir(&app.dir)
        .env("TEST_TOKEN", SECRET)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("cannot listen on port"), "{err}");
    drop(holder);
    let server = Server::start(&app, &[]);
    assert!(!server.said(REPAIR), "the data file was repaired: {}", server.err());
    server.stop_cleanly();
}

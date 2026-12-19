//! Arrêt propre de `lingot serve`, sur le vrai binaire.
//!
//! Chaque test écrit une application dans un dossier temporaire, lance
//! `lingot serve` dessus, lui envoie un signal par la commande `kill` du
//! système, puis relance le serveur sur la même base. La ligne
//! `not closed cleanly` de la sortie d'erreur dit si redb a dû réparer le
//! fichier : un test la provoque par `kill -9`, pour que son absence
//! ailleurs prouve quelque chose.

#![cfg(unix)]

use std::cell::Cell;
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

/// Un port libre à l'instant de l'appel. Il peut ne plus l'être quand le
/// serveur l'ouvre : un autre test, lancé en parallèle, l'a pris entre-temps.
/// `Server::run` recommence alors sur un autre port.
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

struct AppDir {
    dir: PathBuf,
    /// Le port écrit dans `lingot.toml`.
    port: Cell<u16>,
}

impl AppDir {
    /// Écrit un autre port libre dans `lingot.toml`.
    fn move_port(&self) {
        let (old, new) = (self.port.get(), free_port());
        let path = self.dir.join("app/lingot.toml");
        let toml = std::fs::read_to_string(&path).unwrap();
        let line = format!("port = {old}\n");
        assert_eq!(toml.matches(&line).count(), 1, "{toml}");
        std::fs::write(&path, toml.replace(&line, &format!("port = {new}\n"))).unwrap();
        self.port.set(new);
    }
}

/// Ce que le serveur dit quand son port est déjà pris.
const PORT_TAKEN: &str = "Address already in use";

fn write_app(name: &str) -> AppDir {
    write_app_with(name, SOURCE, "")
}

/// Une requête longue, pour les essais du contre-essai n° 23 : `slow` écrit
/// mille lignes par ligne de `notes` dont `n` ne dépasse pas `k`.
const SLOW: &str = "
table big (id id primary key, n int not null);

action fill_notes() as
begin
  insert into notes (n) select g.value from generate_series(1, 1000) g;
end;
policy fill_notes: operator;
expose action fill_notes as post \"/_t/fill_notes\";

action slow(k int) as
begin
  insert into big (n) select a.n from notes a join notes b on b.n > 0 where a.n <= :k;
  insert into big (n) select a.n from notes a join notes b on b.n > 0 where a.n <= :k;
  insert into big (n) select a.n from notes a join notes b on b.n > 0 where a.n <= :k;
  insert into big (n) select a.n from notes a join notes b on b.n > 0 where a.n <= :k;
end;
policy slow: operator;
expose action slow as post \"/_t/slow\";

action bigs() as
begin
  let c = select count(*) from big b;
  return :c as c;
end;
policy bigs: operator;
expose action bigs as post \"/_t/bigs\";
";

/// Écrit l'application `source` ; `server` : des lignes de plus pour la
/// section `[server]` de `lingot.toml`.
fn write_app_with(name: &str, source: &str, server: &str) -> AppDir {
    let dir = std::env::temp_dir().join(format!("lingot-cli-stop-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    let port = free_port();
    let toml = format!(
        "name = \"stop\"\n[server]\nport = {port}\n{server}[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/stop.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n"
    );
    std::fs::write(dir.join("app/lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app/app.lingot"), source).unwrap();
    std::fs::write(dir.join("app/templates/login.html"), "<p>login</p>").unwrap();
    std::fs::write(dir.join("app/templates/board.html"), "<ul lingot-live></ul>").unwrap();
    AppDir {
        dir,
        port: Cell::new(port),
    }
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
    ///
    /// Le port de l'application a été choisi libre, puis relâché : un autre
    /// test a pu le prendre avant que le serveur l'ouvre. Si le serveur sort
    /// en disant que son port est pris, il est relancé sur un autre port,
    /// quelques fois. Toute autre sortie reste un échec.
    fn run(command: &str, app: &AppDir, env: &[(&str, &str)]) -> Server {
        let mut tries = 0;
        loop {
            match Server::try_run(command, app, env) {
                Ok(server) => return server,
                Err(said) => {
                    tries += 1;
                    assert!(
                        tries < 5 && said.contains("cannot listen on port") && said.contains(PORT_TAKEN),
                        "the server did not start: {said}"
                    );
                    app.move_port();
                }
            }
        }
    }

    /// Un essai de `run`. `Err` : le serveur est sorti avant d'écouter, avec
    /// ce qu'il a écrit sur sa sortie d'erreur.
    fn try_run(command: &str, app: &AppDir, env: &[(&str, &str)]) -> Result<Server, String> {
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
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                let mut all = sink.lock().unwrap();
                all.push_str(&line);
                all.push('\n');
            }
        });
        let mut server = Server {
            child,
            port: app.port.get(),
            stderr,
        };
        let began = Instant::now();
        while !server.said("lingot: serving") {
            if let Some(status) = server.child.try_wait().unwrap() {
                // La sortie d'erreur est lue jusqu'au bout.
                let _ = reader.join();
                return Err(format!("({status}) {}", server.err()));
            }
            assert!(began.elapsed() < Duration::from_secs(60), "the server never listened");
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(server)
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
    let writers = write_notes(server.port, 8, &stop);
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
    live.write_all(b"GET /_lingot/live?page=%2Fboard HTTP/1.1\r\nhost: localhost\r\n\r\n")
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
    let writers = write_notes(server.port, 4, &stop);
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
    // Les dernières écritures confirmées étaient dans le journal
    // d'écriture, pas encore dans la base (19 décembre 2026).
    assert!(
        server.said("acknowledged write(s) from the write-ahead log"),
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
    // Contre-essai n° 23, C.3 : la base est fermée proprement, donc code 0
    // (ce test affirmait le code 1) ; la ligne d'arrêt compte la connexion.
    assert_eq!(code, Some(0), "{}", server.err());
    assert!(
        took >= Duration::from_millis(900) && took < Duration::from_secs(4),
        "{took:?}"
    );
    assert!(
        server.said("lingot: stopped, the data file is closed; 1 connection(s) were cut: 1 had not sent a whole request 1 s after the signal, 0 still busy after 1 s\n"),
        "{}",
        server.err()
    );
    // La requête coupée n'a pas reçu de réponse.
    assert!(!matches!(answer(stuck), Ok((200, _))));

    let server = Server::start(&app, &[]);
    assert!(!server.said(REPAIR), "the data file was repaired: {}", server.err());
    assert_eq!(count(server.port, "/_t/noted", "{\"lo\":5,\"hi\":6}"), 1);
    assert_eq!(count(server.port, "/_t/noted", "{\"lo\":9,\"hi\":10}"), 0);
    server.stop_cleanly();
}

// ---- 5 bis. Client lent, requête longue (contre-essai n° 23, C.3) ----

/// Envoie `wire` un octet toutes les 300 ms sur `s`, jusqu'au refus du
/// serveur. Rend la main quand la connexion est coupée.
fn drip(mut s: TcpStream, wire: Vec<u8>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for byte in wire {
            if s.write_all(&[byte]).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    })
}

#[test]
fn a_slow_client_does_not_hold_the_stop_nor_fail_its_exit_code() {
    let app = write_app("drip");
    let mut server = Server::start(&app, &[]);
    ok(server.port, "/_t/note", "{\"n\":5}");
    // Trois connexions au compte-gouttes : les en-têtes, sans compte ni
    // secret ; le corps d'un `POST` ; les en-têtes d'une seconde requête sur
    // une connexion déjà servie (au repos pour hyper : fermée au signal).
    let head = b"GET /login HTTP/1.1\r\nhost: localhost\r\nx-padding: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n\r\n";
    let slow_head = drip(connect(server.port).unwrap(), head.to_vec());
    let wire = request("/_t/note", &format!("{{\"n\":77{}}}", " ".repeat(64)));
    let (sent, kept) = wire.split_at(wire.len() - 60);
    let mut posting = connect(server.port).unwrap();
    posting.write_all(sent.as_bytes()).unwrap();
    let slow_body = drip(posting, kept.as_bytes().to_vec());
    let mut served = connect(server.port).unwrap();
    served
        .write_all(b"GET /login HTTP/1.1\r\nhost: localhost\r\n\r\n")
        .unwrap();
    let mut first = [0u8; 12];
    served.read_exact(&mut first).unwrap();
    assert_eq!(&first, b"HTTP/1.1 200");
    let slow_again = drip(served, head.to_vec());
    std::thread::sleep(Duration::from_millis(700));

    // Délai par défaut (10 s) : l'arrêt n'attend ces connexions qu'une
    // seconde, et sort avec le code 0.
    server.signal("TERM");
    let (code, took) = server.wait(Duration::from_secs(30));
    assert_eq!(code, Some(0), "{}", server.err());
    assert!(
        took >= Duration::from_millis(900) && took < Duration::from_secs(3),
        "{took:?}: {}",
        server.err()
    );
    assert!(
        server.said("lingot: stopped, the data file is closed; 2 connection(s) were cut: 2 had not sent a whole request 1 s after the signal, 0 still busy after 10 s\n"),
        "{}",
        server.err()
    );
    for client in [slow_head, slow_body, slow_again] {
        client.join().unwrap();
    }

    let server = Server::start(&app, &[]);
    assert!(!server.said(REPAIR), "the data file was repaired: {}", server.err());
    assert_eq!(count(server.port, "/_t/noted", "{\"lo\":5,\"hi\":6}"), 1);
    // La requête coupée n'a rien écrit.
    assert_eq!(count(server.port, "/_t/noted", "{\"lo\":77,\"hi\":78}"), 0);
    server.stop_cleanly();
}

/// Lignes que `slow` écrit pour chaque unité de `k` : quatre instructions de
/// mille lignes. Une seule (un million de lignes au plus) finissait en moins
/// d'une seconde sur la machine de l'intégration continue, et la requête
/// « lente » ne l'était plus (7 décembre 2026, défaut du test).
const SLOW_ROWS_PER_K: i64 = 4 * 1000;

/// L'application avec la requête longue, mille lignes dans `notes`, et le
/// `k` qui fait durer `slow` trois secondes environ sur cette machine.
fn slow_app(name: &str, env: &[(&str, &str)]) -> (AppDir, Server, i64) {
    let source = format!("{SOURCE}{SLOW}");
    let app = write_app_with(name, &source, "max_rows_read = 100000000\n");
    let server = Server::start(&app, env);
    ok(server.port, "/_t/fill_notes", "{}");
    let began = Instant::now();
    ok(server.port, "/_t/slow", "{\"k\":50}");
    let per_k = began.elapsed().as_secs_f64() / 50.0;
    let k = ((3.0 / per_k) as i64).clamp(50, 1000);
    (app, server, k)
}

#[test]
fn a_whole_request_being_processed_at_sigterm_is_answered_past_the_short_delay() {
    let (app, mut server, k) = slow_app("long", &[("LINGOT_STOP_SECONDS", "120")]);
    let before = count(server.port, "/_t/bigs", "{}");
    // La requête est partie en entier ; le signal arrive pendant qu'elle
    // s'exécute. Un client lent traîne à côté.
    let mut long = connect(server.port).unwrap();
    long.write_all(request("/_t/slow", &format!("{{\"k\":{k}}}")).as_bytes())
        .unwrap();
    let slow_head = drip(
        connect(server.port).unwrap(),
        b"GET /login HTTP/1.1\r\nhost: localhost\r\nx-padding: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n\r\n".to_vec(),
    );
    std::thread::sleep(Duration::from_millis(200));
    server.signal("TERM");
    let signalled = Instant::now();
    let (status, body) = answer(long).unwrap();
    assert_eq!(status, 200, "{body}");
    // Elle a duré plus que le délai court : c'est une requête en cours, elle
    // a droit au délai entier.
    let after = signalled.elapsed();
    assert!(
        after > Duration::from_secs(1),
        "the request ended {after:?} after the signal"
    );
    let (code, _) = server.wait(Duration::from_secs(30));
    assert_eq!(code, Some(0), "{}", server.err());
    assert!(
        server.said(
            "1 connection(s) were cut: 1 had not sent a whole request 1 s after the signal, 0 still busy after 120 s\n"
        ),
        "{}",
        server.err()
    );
    slow_head.join().unwrap();

    // L'écriture acquittée est là.
    let server = Server::start(&app, &[]);
    assert!(!server.said(REPAIR), "the data file was repaired: {}", server.err());
    assert_eq!(count(server.port, "/_t/bigs", "{}"), before + k * SLOW_ROWS_PER_K);
    server.stop_cleanly();
}

#[test]
fn a_whole_request_still_running_past_the_delay_is_cut_and_the_exit_code_is_0() {
    let (app, mut server, k) = slow_app("over", &[("LINGOT_STOP_SECONDS", "1")]);
    let mut long = connect(server.port).unwrap();
    long.write_all(request("/_t/slow", &format!("{{\"k\":{k}}}")).as_bytes())
        .unwrap();
    std::thread::sleep(Duration::from_millis(200));
    server.signal("TERM");
    let (code, _) = server.wait(Duration::from_secs(60));
    // La connexion est coupée au bout du délai ; l'écriture en cours finit,
    // la base est fermée : code 0, et la ligne d'arrêt le dit.
    assert_eq!(code, Some(0), "{}", server.err());
    assert!(
        server.said("lingot: stopped, the data file is closed; 1 connection(s) were cut: 0 had not sent a whole request 1 s after the signal, 1 still busy after 1 s\n"),
        "{}",
        server.err()
    );
    assert!(!matches!(answer(long), Ok((200, _))));

    let server = Server::start(&app, &[]);
    assert!(!server.said(REPAIR), "the data file was repaired: {}", server.err());
    server.stop_cleanly();
}

// ---- 5 ter. `lingot migrate` interrompu (contre-essai n° 23, C.5) ----

#[test]
fn lingot_migrate_interrupted_says_that_nothing_was_written() {
    let (app, server, k) = slow_app("migrate", &[]);
    ok(server.port, "/_t/slow", &format!("{{\"k\":{k}}}"));
    let rows = count(server.port, "/_t/bigs", "{}");
    server.stop_cleanly();
    // Une vue de plus : un index de `big` à construire, sur toutes ses lignes.
    let wider = format!(
        "{SOURCE}{SLOW}\nview by_n(n int) as select b.id from big b where b.n = :n order by b.id limit 10;\npolicy by_n: operator;\n"
    );
    std::fs::write(app.dir.join("app/app.lingot"), wider).unwrap();
    let migrate = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_lingot"))
            .args(["migrate", "app"])
            .args(args)
            .current_dir(&app.dir)
            .env("TEST_TOKEN", SECRET)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    for (name, code, args) in [("TERM", 143, &[][..]), ("INT", 130, &[]), ("TERM", 143, &["--dry-run"])] {
        let child = migrate(args);
        std::thread::sleep(Duration::from_millis(300));
        let status = Command::new("kill")
            .arg(format!("-{name}"))
            .arg(child.id().to_string())
            .status()
            .unwrap();
        assert!(status.success(), "the migration ended before the signal");
        let out = child.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "SIG{name} {args:?}: {err}");
        assert!(err.ends_with("lingot: interrupted, nothing was written\n"), "{err}");
        assert!(!String::from_utf8_lossy(&out.stdout).contains("migrated"));
    }
    // Rien n'est écrit : le plan est entier, puis s'applique.
    let out = migrate(&[]).wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(
        text.contains("rebuild indexes of big") && text.contains("migrated in"),
        "{text}"
    );
    let server = Server::start(&app, &[]);
    assert!(!server.said(REPAIR), "the data file was repaired: {}", server.err());
    assert_eq!(count(server.port, "/_t/bigs", "{}"), rows);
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
    // (Si un autre test vient de prendre ce port, le test en choisit un autre
    // pour le tenir lui-même.)
    let holder = loop {
        match std::net::TcpListener::bind(("0.0.0.0", app.port.get())) {
            Ok(held) => break held,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => app.move_port(),
            Err(e) => panic!("cannot hold the port: {e}"),
        }
    };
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

/// Le remède de ce fichier à sa propre course : le port choisi libre est pris
/// par un autre avant que le serveur l'ouvre, le lancement recommence
/// ailleurs.
#[test]
fn the_harness_starts_on_another_port_when_its_port_was_taken_meanwhile() {
    let app = write_app("moved");
    let taken = app.port.get();
    let holder = std::net::TcpListener::bind(("0.0.0.0", taken)).unwrap();
    let server = Server::start(&app, &[]);
    assert_ne!(server.port, taken);
    assert_eq!(server.port, app.port.get());
    ok(server.port, "/_t/note", "{\"n\":5}");
    drop(holder);
    server.stop_cleanly();
}

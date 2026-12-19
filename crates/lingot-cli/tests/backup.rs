//! Sauvegarde et restauration, sur le vrai binaire : `lingot backup` serveur
//! arrêté ou en marche (par la socket du serveur), `lingot restore`,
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
        // Changement délibéré du 8 décembre 2026 (docs/08, « Supervision de
        // production intégrée ») : le journal et les séries du serveur lancé
        // plus haut vivent à côté de la base ; ce ne sont ni des temporaires
        // ni des copies de côté.
        // Changement délibéré du 10 décembre 2026 (docs/08, « Rapport
        // n° 55 ») : le verrou de service `.bk.redb.lock` reste aussi, vide ;
        // il n'est jamais supprimé (le supprimer pendant qu'un autre l'attend
        // laisserait deux détenteurs).
        // Changement délibéré du 19 décembre 2026 (docs/08, « Journal
        // d'écriture en tête ») : le journal d'écriture `bk.redb.wal` fait
        // partie des données de la base.
        .filter(|n| n != ".bk.redb.logs" && n != ".bk.redb.monitor" && n != ".bk.redb.lock" && n != "bk.redb.wal")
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

// Après le rapport n° 34 : la route `POST /_lingot/backup` est retirée ;
// `lingot backup` passe par la socket Unix du serveur, sans secret.

fn mode(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

fn socket_of(app: &AppDir) -> PathBuf {
    app.dir.join("data/.bk.redb.sock")
}

/// Une copie de `data/bk.redb` faite serveur arrêté, sous `name`.
fn cold_copy(app: &AppDir, name: &str) -> PathBuf {
    let out = lingot(app, &["backup", "app", name], None);
    assert!(out.status.success(), "{}", text(&out));
    app.dir.join(name)
}

#[test]
fn the_hot_backup_goes_through_a_private_socket_without_any_secret() {
    use std::os::unix::fs::FileTypeExt;
    let app = write_app("socket", SOURCE, "");
    let server = Server::start(&app);
    seed(app.port, 3);
    let socket = socket_of(&app);
    let meta = socket.symlink_metadata().unwrap();
    assert!(meta.file_type().is_socket());
    assert_eq!(mode(&socket), 0o600);
    // La base neuve est privée elle aussi.
    assert_eq!(mode(&app.dir.join("data/bk.redb")), 0o600);

    // La route HTTP n'existe plus, même avec le secret.
    let (_, unknown) = send(app.port, "POST", "/_lingot/nothing", None, "");
    let (status, body) = send(app.port, "POST", "/_lingot/backup", Some(SECRET), "");
    assert_eq!((status, &body), (404, &unknown));
    assert!(!app.dir.join("data/backups").exists());

    // Sans aucune variable d'environnement : la socket suffit.
    let out = lingot(&app, &["backup", "app", "hot.redb"], None);
    let said = text(&out);
    assert!(out.status.success(), "{said}");
    assert!(said.contains("hot, through the server's socket"), "{said}");
    assert_eq!(rows(&said, "a"), 3);
    assert_eq!(mode(&app.dir.join("hot.redb")), 0o600);
    assert_eq!(mode(&app.dir.join("data/backups")), 0o700);
    let left: Vec<_> = std::fs::read_dir(app.dir.join("data/backups")).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");
    // Le serveur a écrit sous un nom imprévisible.
    let log = server.stderr.lock().unwrap().clone();
    let written = log
        .lines()
        .find_map(|l| l.strip_prefix("lingot: backup written to "))
        .unwrap_or_else(|| panic!("{log}"));
    let name = Path::new(written.split(' ').next().unwrap()).file_name().unwrap();
    assert!(
        lingot_store::backup::is_backup_name("bk", &name.to_string_lossy()),
        "{log}"
    );
    // Deux sauvegardes à la suite : deux noms distincts, dans `backup_dir`.
    let out = lingot(&app, &["backup", "app", "hot2.redb"], None);
    assert!(out.status.success(), "{}", text(&out));
    let log = server.stderr.lock().unwrap().clone();
    let names: Vec<&str> = log
        .lines()
        .filter_map(|l| l.strip_prefix("lingot: backup written to "))
        .map(|w| w.split(' ').next().unwrap())
        .collect();
    assert_eq!(names.len(), 2, "{log}");
    assert_ne!(names[0], names[1]);
    assert!(names.iter().all(|n| n.starts_with("data/backups/")), "{log}");

    // Une demande malformée : refusée, rien n'est écrit.
    {
        let mut s = std::os::unix::net::UnixStream::connect(&socket).unwrap();
        s.write_all(b"POST /_lingot/backup HTTP/1.1\r\n\r\n").unwrap();
        let mut answer = String::new();
        s.read_to_string(&mut answer).unwrap();
        assert_eq!(answer, "err bad_request\n");
    }
    assert_eq!(std::fs::read_dir(app.dir.join("data/backups")).unwrap().count(), 0);

    // Un dossier de destination absent : refus avant toute copie.
    let out = lingot(&app, &["backup", "app", "absent/x.redb"], None);
    assert!(text(&out).contains("error[backup_folder_missing]"), "{}", text(&out));
    assert_eq!(std::fs::read_dir(app.dir.join("data/backups")).unwrap().count(), 0);

    // La base tenue par le serveur n'est pas « une sauvegarde abîmée ».
    let out = lingot(&app, &["verify-backup", "data/bk.redb"], None);
    assert!(text(&out).contains("error[data_file_in_use]"), "{}", text(&out));
    assert!(!text(&out).contains("not an intact backup"), "{}", text(&out));

    // Arrêt propre : la socket est retirée.
    server.stop();
    assert!(socket.symlink_metadata().is_err());
}

/// Une socket factice à la place de celle du serveur : répond `answer` à
/// chaque connexion.
fn fake_socket(path: &Path, answer: &'static str) -> std::thread::JoinHandle<()> {
    let _ = std::fs::remove_file(path);
    let listener = std::os::unix::net::UnixListener::bind(path).unwrap();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut buf = [0u8; 64];
            let _ = s.read(&mut buf);
            let _ = s.write_all(answer.as_bytes());
        }
    })
}

#[test]
fn the_command_sends_nothing_to_the_port_and_moves_only_a_backup_of_its_folder() {
    let app = write_app("fake", SOURCE, "");
    let server = Server::start(&app);
    seed(app.port, 2);
    server.stop();
    // La base est tenue sans socket (un serveur qui la vérifie encore, une
    // autre commande) ; un autre processus écoute le port.
    let held = redb::Database::open(app.dir.join("data/bk.redb")).unwrap();
    let port = std::net::TcpListener::bind(("127.0.0.1", app.port)).unwrap();
    port.set_nonblocking(true).unwrap();
    let out = lingot(&app, &["backup", "app", "stolen.redb"], Some(SECRET));
    let said = text(&out);
    assert!(!out.status.success(), "{said}");
    assert!(said.contains("error[server_unreachable]"), "{said}");
    assert!(said.contains(".bk.redb.sock"), "{said}");
    assert!(port.accept().is_err(), "the command connected to the port");
    assert!(!app.dir.join("stolen.redb").exists());

    // Un faux serveur sur la socket : le nom qu'il donne est contrôlé avant
    // tout déplacement.
    std::fs::write(app.dir.join("precious.txt"), "precious").unwrap();
    std::fs::create_dir_all(app.dir.join("data/backups")).unwrap();
    let socket = socket_of(&app);
    let bogus = "bk-20260101T000000Z-0123456789abcdef.redb";
    std::os::unix::fs::symlink(app.dir.join("precious.txt"), app.dir.join("data/backups").join(bogus)).unwrap();
    for answer in [
        "ok ../../precious.txt\n",
        "ok /etc/passwd\n",
        "ok bk-20260101T000000Z-0123456789abcdef.redb\n",
        "HTTP/1.1 200 OK\r\n\r\n{\"path\":\"precious.txt\"}",
    ] {
        let fake = fake_socket(&socket, answer);
        let out = lingot(&app, &["backup", "app", "stolen.redb"], None);
        fake.join().unwrap();
        let said = text(&out);
        assert!(said.contains("error[backup_failed]"), "{answer}: {said}");
        assert!(
            said.contains("nothing was moved") || said.contains("the server answered"),
            "{said}"
        );
        assert_eq!(
            std::fs::read_to_string(app.dir.join("precious.txt")).unwrap(),
            "precious"
        );
        assert!(!app.dir.join("stolen.redb").exists());
    }
    std::fs::remove_file(&socket).unwrap();
    drop(held);
}

#[test]
fn a_server_cannot_start_while_its_data_file_is_held() {
    let app = write_app("held", SOURCE, "");
    let server = Server::start(&app);
    server.stop();
    // Ce que fait `lingot restore` d'une base absente : il la crée et la
    // tient jusqu'au renommage.
    let held = redb::Database::open(app.dir.join("data/bk.redb")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_lingot"))
        .args(["serve", "app"])
        .current_dir(&app.dir)
        .env("TEST_TOKEN", SECRET)
        .env("LINGOT_LOG", "off")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(text(&out).contains("error[data_file_in_use]"), "{}", text(&out));
    assert!(text(&out).contains("fix: "), "{}", text(&out));
    drop(held);
}

#[test]
fn restore_checks_every_row_and_keeps_files_private() {
    let app = write_app("rows", SOURCE, "");
    let server = Server::start(&app);
    seed(app.port, 4);
    server.stop();
    let good = cold_copy(&app, "good.redb");
    assert_eq!(mode(&good), 0o600);
    let forge = |name: &str, change: &dyn Fn(&redb::WriteTransaction)| {
        let p = app.dir.join(name);
        std::fs::copy(&good, &p).unwrap();
        let db = redb::Database::create(&p).unwrap();
        let w = db.begin_write().unwrap();
        change(&w);
        w.commit().unwrap();
        p
    };
    let table = |name| redb::TableDefinition::<&[u8], &[u8]>::new(name);
    let bad_row = forge("bad-row.redb", &|w| {
        let mut t = w.open_table(table("t/a")).unwrap();
        t.insert(1u64.to_be_bytes().as_slice(), [0xffu8].as_slice()).unwrap();
    });
    let bad_key = forge("bad-key.redb", &|w| {
        let mut t = w.open_table(table("t/b")).unwrap();
        t.insert(b"xyz".as_slice(), [0u8; 9].as_slice()).unwrap();
    });
    let multimap = forge("multimap.redb", &|w| {
        let def = redb::MultimapTableDefinition::<&[u8], &[u8]>::new("evil");
        w.open_multimap_table(def)
            .unwrap()
            .insert(b"k".as_slice(), b"v".as_slice())
            .unwrap();
    });
    let data = app.dir.join("data/bk.redb");
    let before = file_bytes(&data);
    for (p, why) in [(&bad_row, "row 1"), (&bad_key, "table `b`"), (&multimap, "multimap")] {
        let out = lingot(&app, &["restore", "app", p.to_str().unwrap()], None);
        let said = text(&out);
        assert!(!out.status.success(), "{said}");
        assert!(
            said.contains("error[backup_unreadable]") && said.contains(why),
            "{said}"
        );
        assert!(file_bytes(&data) == before, "the data file was changed");
    }

    // Une restauration réussie : la base et l'ancienne, privées.
    std::fs::set_permissions(&data, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
    let out = lingot(&app, &["restore", "app", "good.redb"], None);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(mode(&data), 0o600);
    let kept: Vec<PathBuf> = std::fs::read_dir(app.dir.join("data"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().contains("before-restore"))
        .collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(mode(&kept[0]), 0o600);

    // Une base que d'autres comptes peuvent lire : le serveur le dit.
    std::fs::set_permissions(&data, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
    let server = Server::start(&app);
    let log = server.stderr.lock().unwrap().clone();
    assert!(
        log.contains("can be read by other users") && log.contains("chmod 600"),
        "{log}"
    );
    server.stop();
}

#[test]
fn leftovers_of_an_interrupted_backup_are_swept() {
    let app = write_app("sweep", SOURCE, "");
    let server = Server::start(&app);
    server.stop();
    let dir = app.dir.join("data/backups");
    std::fs::create_dir_all(&dir).unwrap();
    // Un processus qui n'existe pas (au-delà de `pid_max`).
    let dead = ".bk-20260101T000000Z-0123456789abcdef.redb.backup-4194399-0";
    std::fs::write(dir.join(dead), b"partial").unwrap();
    std::fs::write(dir.join("keep.txt"), b"mine").unwrap();
    let out = lingot(&app, &["backup", "app", "c.redb"], None);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains(dead), "{}", text(&out));
    assert!(!dir.join(dead).exists());
    assert!(dir.join("keep.txt").exists());
    // Au démarrage du serveur aussi.
    std::fs::write(dir.join(dead), b"partial").unwrap();
    let server = Server::start(&app);
    assert!(server.stderr.lock().unwrap().contains(dead));
    assert!(!dir.join(dead).exists());
    server.stop();
}

/// Rapport n° 35, B5 : un `backup_dir` où d'autres comptes peuvent écrire
/// est signalé au démarrage, comme une base lisible par d'autres ; son
/// mode n'est pas changé.
#[test]
fn a_backup_dir_open_to_other_accounts_is_reported() {
    use std::os::unix::fs::PermissionsExt;
    let app = write_app("opendir", SOURCE, "");
    let dir = app.dir.join("data/backups");
    std::fs::create_dir_all(&dir).unwrap();
    for (m, warned) in [(0o777, true), (0o770, true), (0o755, false), (0o700, false)] {
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(m)).unwrap();
        let server = Server::start(&app);
        let log = server.stderr.lock().unwrap().clone();
        server.stop();
        assert_eq!(
            log.contains("chmod 700 data/backups") && log.contains("other users"),
            warned,
            "{m:o}: {log}"
        );
        assert_eq!(mode(&dir), m, "the mode was changed");
    }
}

/// Rapport n° 36, BC : le dossier du fichier de données ouvert aux autres
/// comptes est signalé au démarrage, comme `backup_dir`, et n'est pas changé.
#[test]
fn a_data_folder_open_to_other_accounts_is_reported() {
    use std::os::unix::fs::PermissionsExt;
    let app = write_app("opendata", SOURCE, "");
    let dir = app.dir.join("data");
    let server = Server::start(&app);
    server.stop();
    for (m, warned, shown) in [
        (0o777, true, "mode 777"),
        (0o1777, true, "mode 1777"),
        (0o775, true, "mode 775"),
        (0o755, false, ""),
        (0o700, false, ""),
    ] {
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(m)).unwrap();
        let server = Server::start(&app);
        let log = server.stderr.lock().unwrap().clone();
        server.stop();
        assert_eq!(log.contains("run `chmod 700 data`"), warned, "{m:o}: {log}");
        if warned {
            assert!(
                log.contains("the folder of the data file") && log.contains(shown),
                "{m:o}: {log}"
            );
        }
        assert_eq!(mode(&dir), m & 0o777, "the mode was changed");
    }
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
}

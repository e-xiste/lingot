//! Rapport du testeur n° 63 (11 décembre 2026), sur le vrai binaire :
//! - G1 : une requête coupée pendant qu'un fichier se range ne laisse aucun
//!   objet ; `lingot storage` compte ce que le magasin porte sans ligne ;
//!   un arrêt brutal laisse au plus des objets que `gc` ramasse ;
//! - M1 : le fil d'écriture a son compte par appelant, que `fuel` ne relève
//!   pas ;
//! - M2 : une route `download ... through` juge le débit avant de lire ;
//! - M4, m8, m11 : `lingot ext build` sous `CARGO_TARGET_DIR`, devant un
//!   lien, sur une sortie fermée ;
//! - m1, m4, m5, m6 : nom long, `json` trop large, borne nommée, `text`
//!   d'une colonne ;
//! - m2, m7, m12, m14 : `lingot storage` sans base, notes de `lingot
//!   check`, messages de `lingot try`, recettes recopiées ;
//! - non testé par le rapport : une action planifiée et la suite d'un
//!   effet qui produisent un fichier.
//!
//! `LINGOT_BIN_UNDER_TEST` rejoue ces essais sur un autre binaire (celui
//! d'avant la correction, pour les voir échouer).

#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn bin() -> String {
    std::env::var("LINGOT_BIN_UNDER_TEST").unwrap_or_else(|_| env!("CARGO_BIN_EXE_lingot").to_string())
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

const SOURCE: &str = "
table docs (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  doc file not null,
  label text not null
);
table reports (id id primary key, kind int not null, doc file);
table notes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  body text not null
);
table blobs (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  doc json not null
);
extern function big(n int) returns file from \"r63.wasm\";
extern function named(n int) returns file from \"r63.wasm\";
extern function doc(n int) returns json from \"r63.wasm\";
extern function deep(n int) returns json from \"r63.wasm\";
extern function words(n int) returns text from \"r63.wasm\";
extern function burn(n int) returns int from \"r63.wasm\";
extern function hold(n int) returns int from \"r63.wasm\";
extern function sized(doc json) returns file from \"r63.wasm\";

action enroll(email text, password text) as
begin
  let uid = auth_signup(:email, :password);
end;
policy enroll: public;
action keep(n int) as
begin
  let f = big(:n);
  check :f is not null else 'nothing';
  insert into docs (doc, label) values (:f, file_name(:f));
end;
policy keep: authenticated;
action up(doc file) as
begin
  insert into docs (doc, label) values (:doc, 'sent');
end;
policy up: authenticated;
action name_it(n int) as
begin
  let f = named(:n);
  check :f is not null else 'nothing';
  insert into docs (doc, label) values (:f, file_name(:f));
end;
policy name_it: authenticated;
action count_docs() as
begin
  let c = select count(*) from docs d where d.owner = session.user_id;
  return :c as c;
end;
policy count_docs: authenticated;
action longest() as
begin
  let n = select max(length(d.label)) from docs d where d.owner = session.user_id;
  return :n as n;
end;
policy longest: authenticated;
action jot(n int) as
begin
  let t = words(:n);
  check :t is not null else 'nothing';
  insert into notes (body) values (:t);
end;
policy jot: authenticated;
action blob(n int) as
begin
  let d = doc(:n);
  check :d is not null else 'nothing';
  insert into blobs (doc) values (:d);
end;
policy blob: authenticated;
action nest(n int) as
begin
  let d = deep(:n);
  check :d is not null else 'nothing';
  insert into blobs (doc) values (:d);
end;
policy nest: authenticated;
action spin(n int) as
begin
  let x = burn(:n);
  return :x as x;
end;
policy spin: authenticated;
action txspin(n int) as
begin
  let c = select count(*) from notes m where m.owner = session.user_id;
  let x = burn(:n + :c);
  return :x as x;
end;
policy txspin: authenticated;
action fill(n int) as
begin
  let x = hold(:n);
  return :x as x;
end;
policy fill: authenticated;

view my_docs() as
  select d.id, d.label from docs d where d.owner = session.user_id order by d.id page 50;
policy my_docs: authenticated;
view one_doc(id id) returns one as
  select d.id, d.label from docs d where d.id = :id and d.owner = session.user_id;
policy one_doc: authenticated;
download \"/export\" () from my_docs() through sized;
download \"/one/{id}\" (id id) from one_doc(id => :id) through sized;
page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () render \"home.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "home.html",
        "<form lingot-action=\"keep\"><input name=\"n\"><button>ok</button></form>
<form lingot-action=\"up\"><input type=\"file\" name=\"doc\"><button>ok</button></form>",
    ),
];

struct App {
    dir: PathBuf,
    port: u16,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl App {
    /// Le dossier du magasin local.
    fn objects(&self) -> PathBuf {
        self.dir.join("data/.r63.redb.objects")
    }

    /// Les objets du magasin : (nombre, octets).
    fn stored(&self) -> (usize, u64) {
        fn walk(dir: &Path, out: &mut (usize, u64)) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.file_name().is_some_and(|n| n.len() == 64) {
                    out.0 += 1;
                    out.1 += e.metadata().map_or(0, |m| m.len());
                }
            }
        }
        let mut out = (0, 0);
        walk(&self.objects(), &mut out);
        out
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("server.log")).unwrap_or_default()
    }
}

fn free_port() -> u16 {
    // Un port libre à l'instant : rendu aussitôt, pris par le serveur.
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn toml(port: u16, extra: &str) -> String {
    format!(
        "name = \"r63\"\n[server]\nport = {port}\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/r63.redb\"\n[operator]\ntoken_env = \"R63_OP\"\nheader = \"X-Op\"\n{extra}"
    )
}

/// Une application avec le module d'essai `r63.wasm`, vérifiée (l'empreinte
/// du module est notée).
fn write_app(name: &str, source: &str, extra: &str) -> App {
    let dir = std::env::temp_dir().join(format!("lingot-cli-r63-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    std::fs::create_dir_all(dir.join("app/ext")).unwrap();
    let port = free_port();
    std::fs::write(dir.join("app/lingot.toml"), toml(port, extra)).unwrap();
    std::fs::write(dir.join("app/app.lingot"), source).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("app/templates").join(file), html).unwrap();
    }
    std::fs::copy(
        root().join("crates/lingot-ext/fixtures/r63.wasm"),
        dir.join("app/ext/r63.wasm"),
    )
    .unwrap();
    let app = App { dir, port };
    let o = lingot(&app, &["check", "app"]);
    assert!(o.status.success(), "{}", text(&o));
    app
}

fn lingot(app: &App, args: &[&str]) -> Output {
    Command::new(bin())
        .args(args)
        .current_dir(&app.dir)
        .env("R63_OP", "operator-secret-of-the-test")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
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

struct Resp {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Resp {
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(": ")?;
            k.eq_ignore_ascii_case(name).then(|| v.to_string())
        })
    }
    fn cookie(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(": ")?;
            let v = k
                .eq_ignore_ascii_case("set-cookie")
                .then_some(v)?
                .strip_prefix(name)?
                .strip_prefix('=')?;
            Some(v.split(';').next().unwrap_or("").to_string())
        })
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
    fn hidden(&self, name: &str) -> String {
        let text = self.text();
        let key = format!("name=\"{name}\" value=\"");
        let at = text.find(&key).unwrap_or_else(|| panic!("no field {name}: {text}")) + key.len();
        text[at..].split('"').next().unwrap().to_string()
    }
    fn error(&self) -> Option<String> {
        self.header("x-lingot-error")
            .map(|e| e.split(';').next().unwrap().to_string())
    }
}

fn request(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Option<Resp> {
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(3)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(60))).ok()?;
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    let mut bytes = req.into_bytes();
    bytes.extend_from_slice(body);
    s.write_all(&bytes).ok()?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).ok()?;
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&raw[..at]).to_string();
    Some(Resp {
        status: head.split(' ').nth(1)?.parse().ok()?,
        head,
        body: raw[at + 4..].to_vec(),
    })
}

const FORM: (&str, &str) = ("Content-Type", "application/x-www-form-urlencoded");
const BOUNDARY: &str = "----LingotTestBoundary63";
const MULTIPART: (&str, &str) = ("Content-Type", "multipart/form-data; boundary=----LingotTestBoundary63");

/// Inscrit un compte par le formulaire et rend son cookie de session.
fn signup(port: u16, email: &str) -> String {
    let shown = request(port, "GET", "/signup", &[], b"").unwrap();
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").unwrap());
    let body = format!(
        "_csrf={}&_back=%2Fsignup&email={}&password=longpassword1",
        shown.hidden("_csrf"),
        email.replace('@', "%40")
    );
    let done = request(
        port,
        "POST",
        "/_action/auth_signup",
        &[FORM, ("Cookie", &anon)],
        body.as_bytes(),
    )
    .unwrap();
    assert_eq!(done.status, 303, "{}", done.head);
    format!("lingot_session={}", done.cookie("lingot_session").expect("session"))
}

struct Server(Child);

impl Server {
    /// `lingot <mode> app`, sa sortie d'erreur dans `server.log`.
    fn start(app: &App, mode: &str) -> Server {
        let log = std::fs::File::create(app.dir.join("server.log")).unwrap();
        let child = Command::new(bin())
            .args([mode, "app"])
            .current_dir(&app.dir)
            .env("R63_OP", "operator-secret-of-the-test")
            .stdout(Stdio::null())
            .stderr(Stdio::from(log))
            .spawn()
            .unwrap();
        let began = Instant::now();
        while request(app.port, "GET", "/_lingot/health", &[], b"").is_none() {
            assert!(
                began.elapsed() < Duration::from_secs(30),
                "`lingot {mode}` did not start: {}",
                app.log()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        Server(child)
    }

    fn signal(&mut self, name: &str) {
        let _ = Command::new("kill").args([name, &self.0.id().to_string()]).status();
    }

    /// SIGTERM par le PID, et la fin du processus attendue.
    fn stop(mut self) {
        self.signal("-TERM");
        let _ = self.0.wait();
    }

    /// SIGKILL par le PID : rien n'est rendu, rien n'est fini.
    fn kill(mut self) {
        self.signal("-KILL");
        let _ = self.0.wait();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.signal("-TERM");
        let _ = self.0.wait();
    }
}

const ANA: &str = "ana@example.org";

/// Le compte existe déjà (inscrit par le formulaire) : rien à faire, sinon
/// vérifier que l'essai le trouve.
fn enroll_known(app: &App) {
    let out = attempt(app, "count_docs", &[]);
    assert!(out.contains("\"ok\":true"), "{out}");
}

fn enroll(app: &App, email: &str) {
    let o = lingot(
        app,
        &[
            "try",
            "app",
            "enroll",
            &format!("email={email}"),
            "password=longpassword1",
        ],
    );
    assert!(o.status.success(), "{}", text(&o));
}

/// `lingot try app <action> k=v ... --as ana` : la sortie, d'une ligne.
fn attempt(app: &App, action: &str, args: &[&str]) -> String {
    let mut all = vec!["try", "app", action];
    all.extend_from_slice(args);
    all.extend_from_slice(&["--as", ANA]);
    text(&lingot(app, &all)).trim().to_string()
}

fn code_of(out: &str) -> String {
    let key = "\"code\":\"";
    match out.find(key) {
        Some(at) => out[at + key.len()..].split('"').next().unwrap().to_string(),
        None if out.contains("\"ok\":true") => "ok".to_string(),
        None => format!("? {out}"),
    }
}

fn wait_until(what: &str, seconds: u64, mut cond: impl FnMut() -> bool) {
    let began = Instant::now();
    while !cond() {
        assert!(began.elapsed() < Duration::from_secs(seconds), "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Le nombre que rend une action `count_*`.
fn count(app: &App, action: &str) -> usize {
    count_with(app, action, &[])
}

fn count_with(app: &App, action: &str, args: &[&str]) -> usize {
    let out = attempt(app, action, args);
    out.split("\"c\":")
        .nth(1)
        .and_then(|x| x.trim_end_matches('}').parse().ok())
        .unwrap_or_else(|| panic!("{out}"))
}

/// Les nombres d'une ligne de `lingot storage`.
fn numbers(line: &str) -> Vec<u64> {
    line.split(|c: char| !c.is_ascii_digit())
        .filter(|x| !x.is_empty())
        .filter_map(|x| x.parse().ok())
        .collect()
}

/// (objets référencés, objets attachés à aucune ligne) selon `lingot storage`.
fn storage(app: &App) -> (u64, u64) {
    let o = lingot(app, &["storage", "app"]);
    let out = text(&o);
    assert!(o.status.success(), "{out}");
    let refs = out
        .lines()
        .find(|l| l.contains("distinct object(s)"))
        .unwrap_or_else(|| panic!("{out}"));
    let loose = out
        .lines()
        .find(|l| l.contains("attached to no row"))
        .unwrap_or_else(|| panic!("`lingot storage` does not count the objects attached to no row: {out}"));
    (numbers(refs)[1], numbers(loose)[0])
}

// --- G1 ---------------------------------------------------------------------

/// (lignes, objets, octets) une fois le serveur au repos : le magasin ne
/// porte que ce que des lignes référencent, huit relevés de suite (un appel
/// du module qui finissait peut encore ranger puis rendre un fichier). Au
/// bout de quinze secondes, le dernier relevé, tel quel.
fn settled(app: &App) -> (usize, usize, u64) {
    let began = Instant::now();
    let mut calm = 0;
    loop {
        let rows = count(app, "count_docs");
        let (objects, bytes) = app.stored();
        calm = if objects == rows { calm + 1 } else { 0 };
        if calm == 8 || began.elapsed() > Duration::from_secs(15) {
            return (rows, objects, bytes);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

const QUOTA: &str = "[storage]\nmax_account_bytes = 5000000\nmax_bytes = 50000000\n";

/// Une requête d'essai envoyée, puis la connexion fermée après `wait`.
fn cut(port: u16, n: usize, wait: Duration) {
    let body = format!("n={n}");
    let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) else {
        return;
    };
    let _ = write!(
        s,
        "POST /_lingot/dev/try/keep?as=ana%40example.org HTTP/1.1\r\nHost: localhost:{port}\r\nX-Lingot-Try: 1\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    std::thread::sleep(wait);
}

#[test]
fn g1_requests_cut_while_a_file_is_stored_leave_no_object_behind() {
    let app = write_app("g1cut", SOURCE, QUOTA);
    let dev = Server::start(&app, "dev");
    enroll(&app, ANA);
    // 96 requêtes d'1,5 Mo, coupées de 0 à 7 ms après l'envoi, sous un
    // quota de 5 Mo par compte.
    for round in 0..12 {
        let threads: Vec<_> = (0..8)
            .map(|j| {
                let port = app.port;
                std::thread::spawn(move || cut(port, 1_500_000 + round * 8 + j, Duration::from_millis(j as u64)))
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
    }
    // Les transactions déjà en file aboutissent, le reste est rendu : le
    // magasin ne porte que ce que des lignes référencent.
    let (rows, objects, bytes) = settled(&app);
    assert_eq!(objects, rows, "objects in the store, for {rows} row(s): {bytes} bytes");
    assert!(bytes <= 5_000_000, "{bytes} bytes stored under a quota of 5 000 000");
    // L'arrêt ordinaire rend ce qui est encore en cours (un appel du
    // module qui finissait, une écriture restée en file).
    dev.stop();
    let (refs, loose) = storage(&app);
    assert_eq!(loose, 0, "{refs} referenced");
    let (objects, bytes) = app.stored();
    assert_eq!(objects as u64, refs);
    // 1,5 Mo par ligne sous un quota de 5 Mo.
    assert!(refs <= 3 && bytes <= 5_000_000, "{refs} rows, {bytes} bytes");
}

/// Le même défaut par un envoi ordinaire, sans module : le formulaire est
/// reçu en entier, puis la connexion est fermée pendant le rangement.
#[test]
fn g1_uploads_cut_while_they_are_stored_leave_no_object_behind() {
    let app = write_app(
        "g1up",
        SOURCE,
        "[uploads]\nmax_file_bytes = 4000000\nmax_request_bytes = 4100000\n[storage]\nmax_account_bytes = 5000000\nmax_bytes = 50000000\n",
    );
    let dev = Server::start(&app, "dev");
    let ana = signup(app.port, ANA);
    let shown = request(app.port, "GET", "/", &[("Cookie", ana.as_str())], b"").unwrap();
    let token = shown.hidden("_csrf");
    for round in 0..8 {
        let threads: Vec<_> = (0..8)
            .map(|j| {
                let (port, ana, token) = (app.port, ana.clone(), token.clone());
                std::thread::spawn(move || {
                    let data = vec![b'K'; 1_900_000 + round * 8 + j];
                    let body = multipart(&[
                        ("_csrf", None, token.as_bytes()),
                        ("_back", None, b"/"),
                        ("doc", Some("k.bin"), &data),
                    ]);
                    let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) else {
                        return;
                    };
                    let head = format!(
                        "POST /_action/up HTTP/1.1\r\nHost: localhost:{port}\r\nCookie: {ana}\r\nContent-Type: {}\r\nContent-Length: {}\r\n\r\n",
                        MULTIPART.1,
                        body.len()
                    );
                    let _ = s.write_all(head.as_bytes());
                    let _ = s.write_all(&body);
                    std::thread::sleep(Duration::from_millis(2 * j as u64));
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
    }
    enroll_known(&app);
    let (rows, objects, bytes) = settled(&app);
    assert_eq!(objects, rows, "objects in the store, for {rows} row(s): {bytes} bytes");
    assert!(bytes <= 5_000_000, "{bytes} bytes stored under a quota of 5 000 000");
    dev.stop();
    let (refs, loose) = storage(&app);
    assert_eq!(loose, 0, "{refs} referenced");
    assert_eq!(app.stored().0 as u64, refs);
}

/// Non testé par le rapport : un processus tué entre le rangement d'un
/// fichier et sa transaction. Rien ne peut le rendre à cet instant ; `lingot
/// storage` le compte, `gc` le garde une heure (un envoi en cours ailleurs
/// pourrait le référencer) puis le retire.
#[test]
fn g1_an_object_left_by_a_killed_server_is_counted_then_collected() {
    let app = write_app("g1kill", SOURCE, "");
    let dev = Server::start(&app, "dev");
    enroll(&app, ANA);
    assert_eq!(code_of(&attempt(&app, "keep", &["n=1000"])), "ok");
    // Des rangements en cours au moment de l'arrêt.
    for j in 0..8 {
        let port = app.port;
        std::thread::spawn(move || cut(port, 1_900_000 + j, Duration::from_millis(400)));
    }
    std::thread::sleep(Duration::from_millis(60));
    dev.kill();
    // Un objet que rien ne référence, quoi qu'il soit arrivé aux autres.
    let planted = app.objects().join("ab").join(format!("ab{}", "0".repeat(62)));
    std::fs::create_dir_all(planted.parent().unwrap()).unwrap();
    std::fs::write(&planted, b"left behind").unwrap();

    let (refs, loose) = storage(&app);
    assert!(loose >= 1, "{loose}");
    assert_eq!(app.stored().0 as u64, refs + loose, "what the store holds");
    // Plus jeune qu'une heure : gardé, et dit.
    let o = lingot(&app, &["storage", "app", "gc"]);
    let out = text(&o);
    assert!(o.status.success(), "{out}");
    assert!(out.contains("attached to no row"), "{out}");
    assert_eq!(storage(&app), (refs, loose));
    // Passé l'heure : retiré.
    fn age(dir: &Path) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                age(&p);
            } else {
                let done = Command::new("touch")
                    .args(["-d", "2 hours ago"])
                    .arg(&p)
                    .status()
                    .unwrap();
                assert!(done.success());
            }
        }
    }
    age(&app.objects());
    let o = lingot(&app, &["storage", "app", "gc"]);
    assert!(o.status.success(), "{}", text(&o));
    assert_eq!(storage(&app), (refs, 0));
    assert_eq!(app.stored().0 as u64, refs);
    assert!(!planted.exists());
    // Le serveur repart sur cette base, et le fichier rangé avant l'arrêt
    // est toujours là.
    let dev = Server::start(&app, "dev");
    assert!(count(&app, "count_docs") >= 1);
    dev.stop();
}

#[test]
fn m2_storage_creates_no_data_file_and_says_where_it_looked() {
    let app = write_app("m2", SOURCE, "");
    // Jamais servie : aucune base. Depuis un autre dossier que celui du
    // serveur, la commande en créait une, vide, et répondait « 0 ».
    let elsewhere = app.dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let o = Command::new(bin())
        .args(["storage", "../app"])
        .current_dir(&elsewhere)
        .output()
        .unwrap();
    let out = text(&o);
    assert_eq!(o.status.code(), Some(1), "{out}");
    assert!(
        out.contains("error[no_data_file]") && out.contains("\n  fix: ") && out.contains("nothing was created"),
        "{out}"
    );
    assert!(!elsewhere.join("data").exists(), "a data folder was created");
    assert!(!app.dir.join("data").exists());
}

// --- M1 ---------------------------------------------------------------------

#[test]
fn m1_raising_fuel_does_not_raise_the_time_of_the_write_thread() {
    // `fuel` au plafond du rapport : avant la correction, le compte d'un
    // appelant valait 3 × `fuel`, soit trente appels de 100 millions
    // d'unités dans la transaction au lieu de trois.
    let app = write_app(
        "m1",
        SOURCE,
        "[extensions]\nfuel = 1_000_000_000\nbudgets_per_minute = 3\n",
    );
    let _dev = Server::start(&app, "dev");
    enroll(&app, ANA);
    // Trois appels sans fin dans la transaction : `transaction_fuel` chacun.
    for i in 0..3 {
        assert_eq!(code_of(&attempt(&app, "txspin", &["n=-1"])), "too_costly", "call {i}");
    }
    let refused = attempt(&app, "txspin", &["n=-1"]);
    assert_eq!(code_of(&refused), "extension_rate_limited", "{refused}");
    assert!(refused.contains("budgets_per_minute"), "{refused}");
    // Le compte d'avant la transaction n'est pas épuisé pour autant.
    assert_eq!(code_of(&attempt(&app, "spin", &["n=10"])), "ok");
    // `lingot access` donne les deux comptes.
    let access = text(&lingot(&app, &["access", "app"]));
    assert!(
        access.contains("3000000000 fuel before the transaction")
            && access.contains("300000000 fuel in the transaction"),
        "{access}"
    );
    // Rapport n° 78, m3 : la file et ses réglages y sont aussi.
    assert!(
        access.contains("16 requests with a call running or waiting")
            && access.contains("then 429 extension_queue_full (`caller_share_percent`, `caller_waiting`)"),
        "{access}"
    );
}

// --- M2 ---------------------------------------------------------------------

#[test]
fn m2_a_through_route_judges_the_caller_before_it_reads_the_view() {
    let app = write_app("m2gate", SOURCE, "[extensions]\nbudgets_per_minute = 1\n");
    let _dev = Server::start(&app, "dev");
    let ana = signup(app.port, ANA);
    let cookie = [("Cookie", ana.as_str())];
    // Une ligne absente : la vue répond 404.
    let missing = request(app.port, "GET", "/one/999", &cookie, b"").unwrap();
    assert_eq!(missing.status, 404, "{}", missing.head);
    // Le compte dépense sa minute.
    assert_eq!(code_of(&attempt(&app, "spin", &["n=-1"])), "too_costly");
    // Refusé avant toute lecture : 429, pas le 404 de la vue.
    let limited = request(app.port, "GET", "/one/999", &cookie, b"").unwrap();
    assert_eq!(limited.status, 429, "{}", limited.head);
    assert_eq!(limited.error().as_deref(), Some("extension_rate_limited"));
    // Rapport n° 68 (m6) : le délai réel, ce qui reste de la minute, pas toujours 60.
    let wait: u64 = limited.header("retry-after").expect("Retry-After").parse().unwrap();
    assert!((1..=60).contains(&wait), "{wait}");
    let listed = request(app.port, "GET", "/export", &cookie, b"").unwrap();
    assert_eq!(listed.status, 429, "{}", listed.head);
    // Sans compte : renvoi à la connexion, sans place prise.
    let anonymous = request(app.port, "GET", "/export", &[], b"").unwrap();
    assert_eq!(anonymous.status, 303, "{}", anonymous.head);
}

// --- m1, m4, m5, m6 ---------------------------------------------------------

#[test]
fn m5_too_costly_names_the_bound_and_the_key_to_raise() {
    let app = write_app("m5", SOURCE, "[extensions]\nbudgets_per_minute = 1000\n");
    let _dev = Server::start(&app, "dev");
    let ana = signup(app.port, ANA);
    let said = |action: &str, n: &str, key: &str| {
        let before = app.log().len();
        let out = attempt(&app, action, &[n]);
        assert_eq!(code_of(&out), "too_costly", "{action} {n}: {out}");
        // L'essai dit où lire la cause.
        assert!(out.contains("output of `lingot dev`"), "{out}");
        let log = app.log()[before..].to_string();
        let line = log
            .lines()
            .find(|l| l.contains("too_costly"))
            .unwrap_or_else(|| panic!("{action} {n}: nothing in the log: {log}"));
        assert!(
            line.contains(&format!("action {action}:"))
                && line.contains(&format!("`[extensions] {key}`"))
                && line.contains(&format!("raise `{key}` in lingot.toml (at most ")),
            "{action} {n}: {line}"
        );
    };
    // Boucle sans fin avant la transaction, puis dedans.
    said("spin", "n=-1", "fuel");
    said("txspin", "n=-1", "transaction_fuel");
    // 64 Mio occupés sous 32.
    said("fill", "n=67108864", "memory_bytes");
    // Un fichier de 3 Mo sous 2 Mio, un texte de 2 Mo sous 1 Mio, un
    // document de 100 000 octets sous 65 536 (m4 : c'était un 500).
    said("keep", "n=3000000", "file_bytes");
    said("jot", "n=2000000", "text_bytes");
    said("blob", "n=100000", "json_bytes");
    // m4 : plus de 32 niveaux n'est pas une borne relevable ; l'échec le dit.
    let before = app.log().len();
    let out = attempt(&app, "nest", &["n=40"]);
    assert_eq!(code_of(&out), "extension_failed", "{out}");
    assert!(app.log()[before..].contains("32 levels of nesting"), "{}", app.log());
    assert_eq!(code_of(&attempt(&app, "nest", &["n=32"])), "ok");

    // Une route `through` le dit dans sa réponse : six noms de 1 000 octets
    // pèsent plus que `file_bytes`.
    drop(_dev);
    std::fs::write(
        app.dir.join("app/lingot.toml"),
        toml(app.port, "[extensions]\nfile_bytes = 4096\n"),
    )
    .unwrap();
    let _dev = Server::start(&app, "dev");
    for _ in 0..6 {
        assert_eq!(code_of(&attempt(&app, "name_it", &["n=250"])), "ok");
    }
    let ana = {
        let _ = ana;
        login(app.port, ANA)
    };
    let r = request(app.port, "GET", "/export", &[("Cookie", ana.as_str())], b"").unwrap();
    assert_eq!(
        (r.status, r.error().as_deref()),
        (400, Some("too_costly")),
        "{}",
        r.head
    );
    let why = format!("{}{}", r.head, r.text());
    assert!(why.contains("file_bytes") && why.contains("4096"), "{why}");
}

/// Ouvre une session par le formulaire de connexion.
fn login(port: u16, email: &str) -> String {
    let shown = request(port, "GET", "/login", &[], b"").unwrap();
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").unwrap());
    let body = format!(
        "_csrf={}&_back=%2Flogin&email={}&password=longpassword1",
        shown.hidden("_csrf"),
        email.replace('@', "%40")
    );
    let done = request(
        port,
        "POST",
        "/_action/auth_login",
        &[FORM, ("Cookie", &anon)],
        body.as_bytes(),
    )
    .unwrap();
    assert_eq!(done.status, 303, "{}", done.head);
    format!("lingot_session={}", done.cookie("lingot_session").expect("session"))
}

#[test]
fn m1_a_long_file_name_is_shortened_not_refused() {
    let app = write_app("m1name", SOURCE, "");
    let _dev = Server::start(&app, "dev");
    enroll(&app, ANA);
    // 300 émojis et `.txt` : 1 204 octets de nom. C'était `extension_failed`.
    let out = attempt(&app, "name_it", &["n=300"]);
    assert_eq!(code_of(&out), "ok", "{out}: {}", app.log());
    // Le nom rangé tient dans 255 caractères et garde son extension.
    let longest = attempt(&app, "longest", &[]);
    let n: usize = longest
        .split("\"n\":")
        .nth(1)
        .and_then(|x| x.trim_end_matches('}').parse().ok())
        .unwrap_or_else(|| panic!("{longest}"));
    assert!((4..=1020).contains(&n), "{n}");
    // Une ligne de nom sans fin reste un résultat mal formé.
    let before = app.log().len();
    assert_eq!(code_of(&attempt(&app, "name_it", &["n=2000"])), "extension_failed");
    assert!(app.log()[before..].contains("name"), "{}", app.log());
}

#[test]
fn m6_a_text_of_a_module_does_not_enter_a_row_beyond_one_mebibyte() {
    // `text_bytes` relevé : le résultat passe la frontière (il peut être
    // lu, découpé, rendu) ; une ligne n'en garde pas plus d'1 Mio.
    let app = write_app("m6", SOURCE, "[extensions]\ntext_bytes = 4194304\n");
    let _dev = Server::start(&app, "dev");
    enroll(&app, ANA);
    assert_eq!(code_of(&attempt(&app, "jot", &["n=1048576"])), "ok");
    let before = app.log().len();
    let out = attempt(&app, "jot", &["n=2000000"]);
    assert_eq!(code_of(&out), "too_costly", "{out}");
    let log = app.log()[before..].to_string();
    assert!(
        log.contains("2000000 bytes") && log.contains("`notes.body`") && log.contains("1048576"),
        "{log}"
    );
}

// --- m7, m12, m14 -----------------------------------------------------------

#[test]
fn m7_bounds_that_contradict_each_other_are_noted() {
    let app = write_app(
        "m7",
        SOURCE,
        "[uploads]\nmax_file_bytes = 1048576\n[storage]\nmax_account_bytes = 1_000_000\n[extensions]\nfile_bytes = 67_108_864\n",
    );
    let o = lingot(&app, &["check", "app"]);
    let out = text(&o);
    assert!(o.status.success(), "{out}");
    let notes: Vec<&str> = out.lines().filter(|l| l.trim_start().starts_with("note:")).collect();
    let has = |a: &str, b: &str| notes.iter().any(|n| n.contains(a) && n.contains(b));
    assert!(
        has(
            "`[extensions] file_bytes` (67108864 bytes)",
            "`[extensions] memory_bytes`"
        ),
        "{out}"
    );
    assert!(
        has(
            "`[extensions] file_bytes` (67108864 bytes)",
            "`[storage] max_account_bytes`"
        ),
        "{out}"
    );
    // Des bornes cohérentes : aucune note.
    let quiet = write_app("m7quiet", SOURCE, "[extensions]\nfile_bytes = 4_194_304\n");
    let out = text(&lingot(&quiet, &["check", "app"]));
    assert!(!out.contains("note:"), "{out}");
}

#[test]
fn m12_try_says_what_it_called_when_nothing_answers() {
    let app = write_app("m12", SOURCE, "");
    let o = lingot(&app, &["try", "app", "spin", "n=1"]);
    let out = text(&o);
    assert_eq!(o.status.code(), Some(1), "{out}");
    assert!(
        out.contains("error[no_dev_server]")
            && out.contains(&format!("nothing answers on 127.0.0.1:{}", app.port))
            && out.contains("--host"),
        "{out}"
    );
    // Un autre programme sur le port : la route d'essai ne répond pas, et
    // le message ne suppose plus que le serveur est `lingot serve`.
    let listener = TcpListener::bind(("127.0.0.1", app.port)).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let answering = {
        let stop = stop.clone();
        std::thread::spawn(move || answer(listener, stop, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"))
    };
    let o = lingot(&app, &["try", "app", "spin", "n=1"]);
    let out = text(&o);
    stop.store(true, Ordering::Relaxed);
    answering.join().unwrap();
    assert_eq!(o.status.code(), Some(1), "{out}");
    assert!(
        out.contains("error[no_dev_server]")
            && out.contains("does not answer the try route")
            && out.contains("docker exec"),
        "{out}"
    );
}

/// Un serveur HTTP d'une réponse fixe, jusqu'à `stop`.
fn answer(listener: TcpListener, stop: Arc<AtomicBool>, response: &str) {
    listener.set_nonblocking(true).unwrap();
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((mut s, _)) => {
                let _ = s.set_nonblocking(false);
                let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf);
                let _ = s.write_all(response.as_bytes());
            }
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

#[test]
fn m14_the_fix_of_a_missing_export_gives_the_kit_form_first() {
    let app = write_app("m14fix", SOURCE, "");
    let source = format!("{SOURCE}extern function nope(doc file, rate decimal(2)) returns file from \"r63.wasm\";\n");
    std::fs::write(app.dir.join("app/app.lingot"), source).unwrap();
    let o = lingot(&app, &["check", "app"]);
    let out = text(&o);
    assert!(!o.status.success(), "{out}");
    assert!(out.contains("E0551"), "{out}");
    let kit = out
        .find("fn nope(doc: file, rate: decimal) -> file;")
        .unwrap_or_else(|| panic!("{out}"));
    let bare = out.find("#[unsafe(no_mangle)]").unwrap_or_else(|| panic!("{out}"));
    assert!(kit < bare && out.contains("lingot_kit::export!"), "{out}");
}

// --- Kit : M4, m8, m11, m14 --------------------------------------------------

/// Faux si la cible `wasm32-unknown-unknown` manque : l'erreur dit comment
/// l'installer, et l'essai s'arrête là.
fn built(o: &Output) -> bool {
    if o.status.success() {
        return true;
    }
    let err = text(o);
    assert!(err.contains("rustup target add wasm32-unknown-unknown"), "{err}");
    let installed = Command::new("rustup").args(["target", "list", "--installed"]).output();
    let has_target = installed.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("wasm32-unknown-unknown"));
    assert!(!has_target, "the target is installed and the build failed: {err}");
    false
}

fn bare_app(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-cli-r63-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::write(dir.join("app/lingot.toml"), "name = \"x\"\n").unwrap();
    dir
}

fn ext(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut c = Command::new(bin());
    c.arg("ext").args(args).current_dir(dir);
    for (k, v) in env {
        c.env(k, v);
    }
    c.output().unwrap()
}

#[test]
fn m4_ext_build_works_when_cargo_is_told_another_target_folder() {
    let dir = bare_app("m4");
    assert!(ext(&dir, &["new", "app", "pricing"], &[]).status.success());
    // Variable d'environnement d'un poste ou d'une intégration continue.
    let away = dir.join("away");
    let o = ext(
        &dir,
        &["build", "app", "pricing"],
        &[("CARGO_TARGET_DIR", away.to_str().unwrap())],
    );
    if !built(&o) {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    assert!(dir.join("app/ext/pricing.wasm").exists(), "{}", text(&o));
    // `build.target-dir` dans la configuration de cargo du module.
    std::fs::remove_file(dir.join("app/ext/pricing.wasm")).unwrap();
    let config = dir.join("app/ext-src/pricing/.cargo/config.toml");
    let mut written = std::fs::read_to_string(&config).unwrap();
    assert!(!written.contains("target-dir"), "{written}");
    written = if written.contains("[build]") {
        written.replacen("[build]", "[build]\ntarget-dir = \"elsewhere\"", 1)
    } else {
        format!("{written}\n[build]\ntarget-dir = \"elsewhere\"\n")
    };
    std::fs::write(&config, written).unwrap();
    let o = ext(&dir, &["build", "app", "pricing"], &[]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(dir.join("app/ext/pricing.wasm").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m8_ext_writes_nothing_through_a_link() {
    let dir = bare_app("m8");
    let outside = dir.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    // `ext-src` est un lien vers un dossier hors de l'application.
    std::os::unix::fs::symlink(&outside, dir.join("app/ext-src")).unwrap();
    let o = ext(&dir, &["new", "app", "pricing"], &[]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert!(
        text(&o).contains("symbolic link") && text(&o).contains("\n  fix: "),
        "{}",
        text(&o)
    );
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    std::fs::remove_file(dir.join("app/ext-src")).unwrap();

    assert!(ext(&dir, &["new", "app", "pricing"], &[]).status.success());
    // `ext` est un lien : rien n'y est copié.
    std::os::unix::fs::symlink(&outside, dir.join("app/ext")).unwrap();
    let o = ext(&dir, &["build", "app", "pricing"], &[]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert!(text(&o).contains("symbolic link"), "{}", text(&o));
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    std::fs::remove_file(dir.join("app/ext")).unwrap();

    // `ext/pricing.wasm.part` est un lien vers un fichier d'ailleurs : la
    // copie le remplace, sans écrire dans sa cible.
    std::fs::create_dir_all(dir.join("app/ext")).unwrap();
    let victim = outside.join("victim.txt");
    std::fs::write(&victim, "untouched").unwrap();
    std::os::unix::fs::symlink(&victim, dir.join("app/ext/pricing.wasm.part")).unwrap();
    let o = ext(&dir, &["build", "app", "pricing"], &[]);
    if built(&o) {
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "untouched");
        let wasm = dir.join("app/ext/pricing.wasm");
        assert!(std::fs::read(&wasm).unwrap().starts_with(b"\0asm"));
        assert!(!std::fs::symlink_metadata(&wasm).unwrap().file_type().is_symlink());
        assert!(!dir.join("app/ext/pricing.wasm.part").exists());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn m11_ext_build_ends_cleanly_when_its_output_is_closed() {
    let dir = bare_app("m11");
    assert!(ext(&dir, &["new", "app", "pricing"], &[]).status.success());
    // Une première construction, pour savoir si la cible est installée.
    if !built(&ext(&dir, &["build", "app", "pricing"], &[])) {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    // La sortie est un tube dont le lecteur est parti (`| head -0`).
    let mut child = Command::new(bin())
        .args(["ext", "build", "app", "pricing"])
        .current_dir(&dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    drop(child.stderr.take());
    let status = child.wait().unwrap();
    // Ni signal (SIGABRT : 134 dans un shell), ni panique (101).
    assert_eq!(status.code(), Some(0), "{status:?}");
    assert!(dir.join("app/ext/pricing.wasm").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Le bloc de code d'une recette, par sa langue.
fn block(recipe: &str, lang: &str) -> String {
    let text = std::fs::read_to_string(root().join("crates/lingot-mcp/resources/recettes").join(recipe)).unwrap();
    let open = format!("```{lang}\n");
    let at = text
        .find(&open)
        .unwrap_or_else(|| panic!("no {lang} block in {recipe}"))
        + open.len();
    text[at..].split("\n```").next().unwrap().to_string()
}

fn multipart(parts: &[(&str, Option<&str>, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, filename, data) in parts {
        out.extend_from_slice(format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"").as_bytes());
        if let Some(f) = filename {
            out.extend_from_slice(format!("; filename=\"{f}\"\r\nContent-Type: application/octet-stream").as_bytes());
        }
        out.extend_from_slice(b"\r\n\r\n");
        out.extend_from_slice(data);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    out
}

/// Un agent recopie les recettes `extensions`, `extensions-kit` et
/// `extensions-fichiers` : le module se construit, l'application passe
/// `lingot check`, l'import garde les titres et l'export les rend.
#[test]
fn m14_the_recipes_copied_together_build_and_keep_the_titles() {
    let dir = std::env::temp_dir().join(format!("lingot-cli-r63-{}-m14", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    let app = App { dir, port: free_port() };
    std::fs::write(app.dir.join("app/lingot.toml"), toml(app.port, "")).unwrap();
    // Ce que les recettes ne déclarent pas : les tables du domaine, les
    // règles restantes et les pages.
    let source = format!(
        "table listings (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  reference text not null,
  title text not null,
  base_cents int,
  unique (owner, reference)
);
table quotes (
  id id primary key,
  listing_id id not null references listings(id) on delete cascade,
  total_cents int not null
);
{}
policy quote_stay: authenticated;
{}
page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () render \"home.html\";
",
        block("extensions.md", "sql"),
        block("extensions-fichiers.md", "sql"),
    );
    std::fs::write(app.dir.join("app/app.lingot"), source).unwrap();
    for (file, html) in TEMPLATES {
        let html = if file == "home.html" {
            "<form lingot-action=\"import_file\"><input type=\"file\" name=\"doc\"><button>Importer</button></form>"
        } else {
            html
        };
        std::fs::write(app.dir.join("app/templates").join(file), html).unwrap();
    }
    // Le module de la recette du kit, tel quel.
    assert!(ext(&app.dir, &["new", "app", "tarifs"], &[]).status.success());
    std::fs::write(
        app.dir.join("app/ext-src/tarifs/src/lib.rs"),
        block("extensions-kit.md", "rust"),
    )
    .unwrap();
    if !built(&ext(&app.dir, &["build", "app", "tarifs"], &[])) {
        return;
    }
    let o = lingot(&app, &["check", "app"]);
    assert!(o.status.success(), "{}", text(&o));

    let _dev = Server::start(&app, "dev");
    let ana = signup(app.port, ANA);
    let cookie = ("Cookie", ana.as_str());
    let shown = request(app.port, "GET", "/", &[cookie], b"").unwrap();
    assert_eq!(shown.status, 200, "{}", shown.head);
    let token = shown.hidden("_csrf");
    let csv = b"reference,title\r\nA1,Chalet\r\nB2,\"Studio, vue mer\"\r\n";
    let body = multipart(&[
        ("_csrf", None, token.as_bytes()),
        ("_back", None, b"/"),
        ("doc", Some("l.csv"), csv),
    ]);
    let done = request(app.port, "POST", "/_action/import_file", &[MULTIPART, cookie], &body).unwrap();
    assert_eq!((done.status, done.error()), (303, None), "{} {}", done.head, app.log());
    let export = request(app.port, "GET", "/exports/listings.csv", &[cookie], b"").unwrap();
    assert_eq!(export.status, 200, "{} {}", export.head, app.log());
    // Le fichier commence par la marque d'ordre des octets (tableurs).
    let lines: Vec<String> = export
        .text()
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(
        lines,
        ["reference,title", "A1,Chalet", "B2,\"Studio, vue mer\""],
        "{}",
        export.text()
    );
}

// --- Non testé par le rapport -------------------------------------------------

/// Une action planifiée et la suite d'un effet qui produisent un fichier :
/// l'appel et le rangement se font sans requête, le fichier est attaché à
/// sa ligne, et rien d'autre ne reste dans le magasin.
#[test]
fn a_scheduled_action_and_an_effect_follow_up_store_the_file_they_produce() {
    let hook = TcpListener::bind("127.0.0.1:0").unwrap();
    let hook_port = hook.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let answering = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            answer(
                hook,
                stop,
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
            )
        })
    };
    let source = format!(
        "{SOURCE}
action snapshot() as
begin
  let f = big(1000);
  insert into reports (kind, doc) values (1, :f);
end;
policy snapshot: operator;
schedule snapshot every interval '1 second';
effect ping(n int) as
  post \"http://127.0.0.1:{hook_port}/hook\"
  json (n => :n)
  retry 1
  then pinged(n => :n);
action pinged(n int) as
begin
  let f = big(:n);
  insert into reports (kind, doc) values (2, :f);
end;
policy pinged: operator;
action ping_now(n int) as
begin
  perform ping(n => :n);
end;
policy ping_now: authenticated;
action count_reports(kind int, bytes int) as
begin
  let c = select count(*) from reports r where r.kind = :kind and file_size(r.doc) = :bytes;
  return :c as c;
end;
policy count_reports: authenticated;
"
    );
    let app = write_app("jobs", &source, "");
    let dev = Server::start(&app, "dev");
    enroll(&app, ANA);
    assert_eq!(code_of(&attempt(&app, "ping_now", &["n=1234"])), "ok");
    // Le travail planifié a tourné, et la suite de l'effet aussi : deux
    // tailles de fichier.
    wait_until("the scheduled action and the follow-up ran", 30, || {
        count_with(&app, "count_reports", &["kind=1", "bytes=1000"]) >= 1
            && count_with(&app, "count_reports", &["kind=2", "bytes=1234"]) == 1
    });
    dev.stop();
    stop.store(true, Ordering::Relaxed);
    answering.join().unwrap();
    // Deux objets distincts, tous deux attachés ; rien d'autre.
    assert_eq!(storage(&app), (2, 0), "{}", app.log());
    assert_eq!(app.stored().0, 2);
}

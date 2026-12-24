//! Rapport du testeur n° 62 (11 décembre 2026), sur le vrai binaire :
//! - G1 : la route d'essai juge l'adresse de la connexion, jamais
//!   `X-Forwarded-For` ; `lingot dev` n'écoute que la boucle locale, sauf
//!   `--host=` ;
//! - M2 : la route exige un `Host` de boucle locale et refuse une requête
//!   relayée (`X-Forwarded-*`, `Forwarded`, `Via`) ;
//! - m1 : une action à règle `operator` est refusée avec une explication ;
//! - m2 : `/_lingot/dev/status` ne répond pas à un `Host` de nom étranger ;
//! - m3 : `lingot try` refuse le serveur `lingot dev` d'une autre
//!   application qui tient le même port ;
//! - m10 : `pending` voit une source remplacée par un fichier plus ancien ;
//! - m11 : deux imports simultanés ne parlent pas d'un serveur ;
//! - les chemins de `lingot try` que le rapport n'avait pas joués.
//!
//! `LINGOT_BIN_UNDER_TEST` rejoue ces essais sur un autre binaire (celui
//! d'avant la correction, pour les voir échouer).

#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

fn bin() -> String {
    std::env::var("LINGOT_BIN_UNDER_TEST").unwrap_or_else(|_| env!("CARGO_BIN_EXE_lingot").to_string())
}

const SOURCE: &str = "
table marks (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  n int not null,
  unique (user_id, n)
);
action enroll(email text, password text) as
begin
  let uid = auth_signup(:email, :password);
end;
policy enroll: public;
action mark(n int) as
begin
  let added = insert into marks (user_id, n) values (session.user_id, :n) on conflict do nothing;
  return :added as added;
end;
policy mark: authenticated;
action purge() as
begin
  delete from marks where id > 0;
end;
policy purge: operator;
";

struct App {
    dir: PathBuf,
    port: u16,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn free_port() -> u16 {
    // Un port libre à l'instant : rendu aussitôt, pris par le serveur.
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn write_app_on(name: &str, source: &str, port: u16, server: &str) -> App {
    let dir = std::env::temp_dir().join(format!("lingot-cli-r62-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::write(
        dir.join("app/lingot.toml"),
        format!(
            "name = \"r62\"\n[server]\nport = {port}\n{server}[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/r62.redb\"\n[operator]\ntoken_env = \"R62_OP\"\nheader = \"X-Op\"\n"
        ),
    )
    .unwrap();
    std::fs::write(dir.join("app/app.lingot"), source).unwrap();
    App { dir, port }
}

fn write_app(name: &str, source: &str) -> App {
    write_app_on(name, source, free_port(), "")
}

fn lingot(app: &App, args: &[&str]) -> Output {
    Command::new(bin())
        .args(args)
        .current_dir(&app.dir)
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

/// Une requête HTTP/1.1 vers `to`, avec le `Host` donné ; rend (statut, corps).
fn http_to(
    to: IpAddr,
    port: u16,
    method: &str,
    path: &str,
    host: &str,
    headers: &str,
    body: &str,
) -> Option<(u16, String)> {
    let mut s = TcpStream::connect_timeout(&(to, port).into(), Duration::from_secs(3)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{headers}Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    let status = out.split(' ').nth(1)?.parse().ok()?;
    let body = out.split_once("\r\n\r\n").map(|x| x.1.to_string()).unwrap_or_default();
    Some((status, body))
}

fn local() -> IpAddr {
    "127.0.0.1".parse().unwrap()
}

fn http(port: u16, method: &str, path: &str, headers: &str, body: &str) -> Option<(u16, String)> {
    http_to(local(), port, method, path, &format!("localhost:{port}"), headers, body)
}

/// Une adresse de la machine qui n'est pas la boucle locale (celle de la
/// route par défaut), s'il y en a une. Aucun paquet n'est émis.
fn lan() -> Option<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

struct Server(Child);

impl Server {
    fn start_with(app: &App, args: &[&str]) -> Server {
        let child = Command::new(bin())
            .args(args)
            .current_dir(&app.dir)
            .env("R62_OP", "operator-secret-of-the-test")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let began = Instant::now();
        while http(app.port, "GET", "/_lingot/health", "", "").is_none() {
            assert!(
                began.elapsed() < Duration::from_secs(30),
                "`lingot {args:?}` did not start"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        Server(child)
    }

    fn start(app: &App, mode: &str) -> Server {
        Server::start_with(app, &[mode, "app"])
    }

    /// SIGTERM par le PID, sans attendre la fin du processus.
    fn term(&mut self) {
        let _ = Command::new("kill").args(["-TERM", &self.0.id().to_string()]).status();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.term();
        let _ = self.0.wait();
    }
}

const TRY: &str = "X-Lingot-Try: 1\r\n";

fn enroll(app: &App) {
    let o = lingot(
        app,
        &["try", "app", "enroll", "email=a@example.org", "password=longpassword1"],
    );
    assert!(o.status.success(), "{}", text(&o));
}

/// Le nombre de lignes que `mark` a écrites pour le compte : chaque essai
/// qui « ne doit rien exécuter » le relit.
fn marks(app: &App) -> String {
    let o = lingot(app, &["try", "app", "count", "--as", "a@example.org"]);
    text(&o).trim().to_string()
}

const COUNT: &str = "
action count() as
begin
  let c = select count(*) from marks m where m.user_id = session.user_id;
  return :c as c;
end;
policy count: authenticated;
";

// --- G1 -------------------------------------------------------------------

#[test]
fn g1_a_forged_forwarded_for_does_not_make_a_request_local() {
    // `proxies = 1` : la configuration que la recette de production fait
    // écrire, lue aussi par `lingot dev`.
    let app = write_app_on("g1", &format!("{SOURCE}{COUNT}"), free_port(), "proxies = 1\n");
    let _dev = Server::start(&app, "dev");
    enroll(&app);
    let path = "/_lingot/dev/try/mark?as=a%40example.org";
    // Depuis la boucle locale, sans relais : admis.
    let (status, body) = http(app.port, "POST", path, TRY, "n=1").unwrap();
    assert_eq!((status, body.contains("\"added\":1")), (200, true), "{body}");
    // Une requête qui porte `X-Forwarded-For` est relayée : refusée, quelle
    // que soit l'adresse annoncée, lisible ou non.
    for forged in ["127.0.0.1", "::1", "203.0.113.9", "unknown"] {
        let h = format!("{TRY}X-Forwarded-For: {forged}\r\n");
        let (status, body) = http(app.port, "POST", path, &h, "n=2").unwrap();
        assert_eq!(status, 404, "X-Forwarded-For: {forged}: {body}");
        assert!(!body.contains("mark"), "{body}");
    }
    assert_eq!(marks(&app), "{\"ok\":true,\"status\":200,\"returns\":{\"c\":1}}");
}

#[test]
fn g1_dev_listens_on_the_loopback_only_unless_host_opens_it() {
    let Some(lan) = lan() else {
        eprintln!("no non-loopback address on this machine: skipped");
        return;
    };
    let app = write_app_on("g1lan", &format!("{SOURCE}{COUNT}"), free_port(), "proxies = 1\n");
    let path = "/_lingot/dev/try/mark?as=a%40example.org";
    {
        let _dev = Server::start(&app, "dev");
        enroll(&app);
        // Par défaut, rien n'écoute sur l'adresse de la carte réseau.
        assert!(
            http_to(
                lan,
                app.port,
                "GET",
                "/_lingot/health",
                &format!("{lan}:{}", app.port),
                "",
                ""
            )
            .is_none(),
            "`lingot dev` answers on {lan}"
        );
    }
    // Ouvert par `--host=0.0.0.0` : l'application répond sur le réseau, la
    // route d'essai non, même avec un `X-Forwarded-For` forgé.
    let _dev = Server::start_with(&app, &["dev", "app", "--host=0.0.0.0"]);
    let host = format!("{lan}:{}", app.port);
    assert_eq!(
        http_to(lan, app.port, "GET", "/_lingot/health", &host, "", "").map(|r| r.0),
        Some(200)
    );
    for headers in [
        TRY.to_string(),
        format!("{TRY}X-Forwarded-For: 127.0.0.1\r\n"),
        format!("{TRY}X-Forwarded-For: ::1\r\n"),
    ] {
        for host in [host.clone(), format!("localhost:{}", app.port)] {
            let r = http_to(lan, app.port, "POST", path, &host, &headers, "n=5").unwrap();
            assert_eq!(r.0, 404, "{headers:?} {host}: {}", r.1);
            // Rien n'est appris à qui n'est pas admis.
            let r = http_to(lan, app.port, "POST", "/_lingot/dev/try/nope", &host, &headers, "").unwrap();
            assert!(r.0 == 404 && !r.1.contains("mark"), "{}", r.1);
            let r = http_to(
                lan,
                app.port,
                "POST",
                "/_lingot/dev/try/mark?as=nobody%40example.org",
                &host,
                &headers,
                "n=5",
            )
            .unwrap();
            assert!(r.0 == 404 && !r.1.contains("unknown_account"), "{}", r.1);
        }
    }
    assert_eq!(marks(&app), "{\"ok\":true,\"status\":200,\"returns\":{\"c\":0}}");
}

#[test]
fn g1_dev_refuses_an_option_it_does_not_know() {
    let app = write_app("g1opt", SOURCE);
    for bad in ["--host", "--host=everywhere", "--open"] {
        let o = lingot(&app, &["dev", "app", bad]);
        assert_eq!(o.status.code(), Some(2), "{bad}: {}", text(&o));
        assert!(text(&o).contains("error[bad_argument]"), "{}", text(&o));
        assert!(
            text(&o).contains("fix: `lingot dev <app>` listens on 127.0.0.1 only"),
            "{}",
            text(&o)
        );
    }
}

// --- M2 -------------------------------------------------------------------

#[test]
fn m2_the_try_route_wants_a_loopback_host_and_no_relay() {
    let app = write_app("m2", &format!("{SOURCE}{COUNT}"));
    let _dev = Server::start(&app, "dev");
    enroll(&app);
    let path = "/_lingot/dev/try/mark?as=a%40example.org";
    let port = app.port;
    let post = |host: &str, headers: &str| http_to(local(), port, "POST", path, host, headers, "n=7").unwrap();
    // Les trois noms de la boucle locale, avec ou sans port.
    let hosts = [
        format!("localhost:{port}"),
        format!("127.0.0.1:{port}"),
        format!("[::1]:{port}"),
        "LOCALHOST".to_string(),
        "127.0.0.1".to_string(),
    ];
    for (n, host) in hosts.iter().enumerate() {
        let body = format!("n={n}");
        let r = http_to(local(), port, "POST", path, host, TRY, &body).unwrap();
        assert_eq!((r.0, r.1.contains("\"added\":1")), (200, true), "{host}: {}", r.1);
    }
    // Un autre nom : un tunnel, un mandataire, ou un domaine résolu ici.
    for host in [
        format!("evil.example:{port}"),
        "evil.example".to_string(),
        format!("localhost.evil.example:{port}"),
        format!("127.0.0.1.evil.example:{port}"),
        format!("192.168.1.21:{port}"),
        format!("localhost:{port}x"),
        "localhost:".to_string(),
        format!("[::1:{port}"),
        String::new(),
    ] {
        let r = post(&host, TRY);
        assert_eq!(r.0, 404, "Host `{host}`: {}", r.1);
    }
    // Deux `Host` : refusé.
    let r = post(&format!("localhost:{port}"), &format!("{TRY}Host: evil.example\r\n"));
    assert!(r.0 == 404 || r.0 == 400, "{}", r.1);
    // Une marque de relais : refusé, sans `proxies`.
    for mark in [
        "X-Forwarded-For: 203.0.113.9",
        "X-Forwarded-Host: demo.example",
        "X-Forwarded-Proto: https",
        "Forwarded: for=203.0.113.9",
        "Via: 1.1 tunnel",
        "X-Real-IP: 203.0.113.9",
    ] {
        let r = post(&format!("localhost:{port}"), &format!("{TRY}{mark}\r\n"));
        assert_eq!(r.0, 404, "{mark}: {}", r.1);
    }
    assert_eq!(marks(&app), "{\"ok\":true,\"status\":200,\"returns\":{\"c\":5}}");
}

// --- m1, m2, m3 -----------------------------------------------------------

#[test]
fn m1_an_operator_action_says_why_it_cannot_be_tried() {
    let app = write_app("m1", SOURCE);
    let _dev = Server::start(&app, "dev");
    let o = lingot(&app, &["try", "app", "purge"]);
    assert!(!o.status.success());
    assert!(
        text(&o).contains("\"status\":403,\"code\":\"operator_rule\",\"why\":\"the rule of `purge` is `operator`"),
        "{}",
        text(&o)
    );
    // L'en-tête de l'opérateur n'y change rien : l'essai ne joue pas l'opérateur.
    let (status, body) = http(
        app.port,
        "POST",
        "/_lingot/dev/try/purge",
        &format!("{TRY}X-Op: operator-secret-of-the-test\r\n"),
        "",
    )
    .unwrap();
    assert_eq!((status, body.contains("operator_rule")), (403, true), "{body}");
}

#[test]
fn m2_dev_status_is_not_read_through_a_foreign_host_name() {
    let app = write_app("status", SOURCE);
    let _dev = Server::start(&app, "dev");
    let port = app.port;
    let status = |host: &str| http_to(local(), port, "GET", "/_lingot/dev/status", host, "", "").unwrap();
    for host in [
        format!("localhost:{port}"),
        format!("127.0.0.1:{port}"),
        format!("[::1]:{port}"),
    ] {
        let r = status(&host);
        assert_eq!((r.0, r.1.contains("\"pending\":")), (200, true), "{host}: {}", r.1);
    }
    for host in [format!("evil.example:{port}"), "evil.example".to_string()] {
        let r = status(&host);
        assert_eq!((r.0, r.1.contains("pending")), (404, false), "{host}: {}", r.1);
    }
}

#[test]
fn m3_try_refuses_the_dev_server_of_another_application() {
    let port = free_port();
    let served = write_app_on("m3a", &format!("{SOURCE}{COUNT}"), port, "");
    let other = write_app_on("m3b", &format!("{SOURCE}{COUNT}"), port, "");
    let _dev = Server::start(&served, "dev");
    enroll(&served);
    // Depuis l'autre application, même port, action de même nom.
    let o = lingot(&other, &["try", "app", "mark", "--as", "a@example.org", "n=1"]);
    assert!(!o.status.success(), "{}", text(&o));
    assert!(
        text(&o).contains("\"status\":409,\"code\":\"other_app\""),
        "{}",
        text(&o)
    );
    assert!(text(&o).contains("m3a"), "{}", text(&o));
    assert_eq!(marks(&served), "{\"ok\":true,\"status\":200,\"returns\":{\"c\":0}}");
}

// --- m10, m11 -------------------------------------------------------------

#[test]
fn m10_a_source_replaced_by_an_older_file_is_read_again() {
    let app = write_app("m10", SOURCE);
    let _dev = Server::start(&app, "dev");
    let status = || http(app.port, "GET", "/_lingot/dev/status", "", "").unwrap().1;
    assert!(status().contains("\"pending\":false,\"reloads\":0"), "{}", status());
    // Une sauvegarde plus ancienne que toute source, mise à la place de la
    // source (`mv`, `cp -p`, `rsync -t`) : même nombre de fichiers, date la
    // plus récente inchangée.
    std::fs::write(app.dir.join("app/z.lingot"), "table z (id id primary key);\n").unwrap();
    let began = Instant::now();
    while !status().contains("\"pending\":false,\"reloads\":1") {
        assert!(began.elapsed() < Duration::from_secs(20), "{}", status());
        std::thread::sleep(Duration::from_millis(20));
    }
    let backup = app.dir.join("backup.lingot");
    std::fs::write(
        &backup,
        format!("{SOURCE}\ntable other (id id primary key, n int not null);\n"),
    )
    .unwrap();
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(&backup)
        .unwrap()
        .set_modified(old)
        .unwrap();
    std::fs::rename(&backup, app.dir.join("app/app.lingot")).unwrap();
    // Relue : `reloads` avance. Avant la correction, `pending` restait faux
    // et le serveur servait l'ancienne source.
    let began = Instant::now();
    while !status().contains("\"pending\":false,\"reloads\":2") {
        assert!(
            began.elapsed() < Duration::from_secs(10),
            "not read again: {}",
            status()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn m11_a_lock_held_by_a_command_is_not_called_a_server() {
    let app = write_app("m11", SOURCE);
    std::fs::create_dir_all(app.dir.join("rows")).unwrap();
    // Une première commande crée la base.
    let o = lingot(&app, &["import", "app", "--dir", "rows"]);
    assert!(o.status.success(), "{}", text(&o));
    // Le verrou de service tenu par un autre processus qui ne sert pas
    // (comme un second `lingot import`), lâché après 400 ms.
    let lock = lingot_store::lock::take(&app.dir.join("data/r62.redb"), false)
        .unwrap()
        .expect("the lock is free");
    let holder = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        drop(lock);
    });
    let o = lingot(&app, &["import", "app", "--dir", "rows"]);
    holder.join().unwrap();
    assert!(o.status.success(), "{}", text(&o));
    assert!(
        text(&o).contains("is held by another `lingot` process that does not serve it"),
        "{}",
        text(&o)
    );
    assert!(
        text(&o).contains("or another command such as `lingot import`"),
        "{}",
        text(&o)
    );
    assert!(!text(&o).contains("held by a server that is"), "{}", text(&o));
}

// --- Chemins de `lingot try` que le rapport n'avait pas joués (section 10) ---

/// `{hook}` : le port du service qu'appelle l'effet.
const PATHS: &str = "
table items (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, n int not null, unique (owner, n));
table copies (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, n int not null, unique (owner, n));
table pings (id id primary key, n int not null, status int not null, unique (n));
table notes (id id primary key, owner id not null default session.user_id references auth_user(id) on delete cascade, body text not null, doc file);
table memos (id id primary key, body text not null);
action enroll(email text, password text) as begin let uid = auth_signup(:email, :password); end;
policy enroll: public;
action fill(base int) as begin insert into items (n) select :base + g.value from generate_series(1, 1000) g; end;
policy fill: authenticated;
action copy() as begin
  insert into copies (n) select i.n from items i where i.owner = session.user_id on conflict do nothing in batches;
end;
policy copy: authenticated;
action copied() as begin let c = select count(*) from copies c where c.owner = session.user_id; return :c as c; end;
policy copied: authenticated;
effect hook(n int) as
  post \"http://127.0.0.1:{hook}/hook\"
  json (n => :n)
  retry 1
  then pinged(n => :n, status => response.status)
  else pinged(n => :n, status => response.status);
action pinged(n int, status int) as begin insert into pings (n, status) values (:n, :status); end;
policy pinged: operator;
action ping(n int) as begin perform hook(n => :n); end;
policy ping: authenticated;
action pings(n int) as begin let s = select p.status from pings p where p.n = :n; return :s as status; end;
policy pings: authenticated;
action note(body text, doc file = null) as begin
  let id = insert into notes (body, doc) values (:body, :doc) returning id;
  return :id as id;
end;
policy note: authenticated;
action need(doc file) as begin insert into notes (body, doc) values ('f', :doc); end;
policy need: authenticated;
action memo(body text) as begin insert into memos (body) values (:body); end;
policy memo: public;
action memo_len(id id) as begin
  let l = select length(m.body) from memos m where m.id = :id;
  return :l as len;
end;
policy memo_len: public;
page \"/login\" () render \"login.html\";
";

const PATHS_PAGE: &str = "<!doctype html><html lang=\"en\"><head><title>t</title></head><body><h1>t</h1>\n<form lingot-action=\"memo\"><input name=\"body\"><button>ok</button></form>\n</body></html>\n";

fn paths_app(name: &str, hook: u16) -> App {
    let app = write_app(name, &PATHS.replace("{hook}", &hook.to_string()));
    std::fs::create_dir_all(app.dir.join("app/templates")).unwrap();
    std::fs::write(app.dir.join("app/templates/login.html"), PATHS_PAGE).unwrap();
    app
}

fn try_as(app: &App, args: &[&str]) -> String {
    let mut all = vec!["try", "app"];
    all.extend_from_slice(args);
    all.extend_from_slice(&["--as", "a@example.org"]);
    text(&lingot(app, &all)).trim().to_string()
}

/// Rejoue `probe` jusqu'à ce qu'il rende `want`, trente secondes au plus.
fn until(want: &str, mut probe: impl FnMut() -> String) {
    let began = Instant::now();
    loop {
        let got = probe();
        if got.contains(want) {
            return;
        }
        assert!(began.elapsed() < Duration::from_secs(30), "never `{want}`: {got}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn try_runs_an_action_in_batches_to_its_end() {
    let app = paths_app("batches", 9);
    let _dev = Server::start(&app, "dev");
    enroll(&app);
    for base in ["base=0", "base=1000", "base=2000"] {
        assert!(try_as(&app, &["fill", base]).starts_with("{\"ok\":true"));
    }
    // Les 1 000 premières lignes dans l'action, le reste par lots, sous le
    // compte que l'essai a joué.
    assert!(try_as(&app, &["copy"]).starts_with("{\"ok\":true"));
    until("\"c\":3000", || try_as(&app, &["copied"]));
}

#[test]
fn try_runs_an_action_whose_effect_calls_out() {
    // Le service appelé : il répond 200 et rend ce qu'il a reçu.
    let service = TcpListener::bind("127.0.0.1:0").unwrap();
    let hook = service.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for mut s in service.incoming().flatten() {
            let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
            let mut got = Vec::new();
            let mut buf = [0u8; 4096];
            // Jusqu'à la fin du corps JSON (un objet plat).
            while !got.ends_with(b"}") {
                match s.read(&mut buf) {
                    Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
                    _ => break,
                }
            }
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
            let _ = tx.send(String::from_utf8_lossy(&got).into_owned());
        }
    });
    let app = paths_app("effect", hook);
    let _dev = Server::start(&app, "dev");
    enroll(&app);
    assert!(try_as(&app, &["ping", "n=7"]).starts_with("{\"ok\":true"));
    let got = rx.recv_timeout(Duration::from_secs(30)).expect("the effect was sent");
    assert!(got.starts_with("POST /hook ") && got.contains("\"n\":7"), "{got}");
    // La suite de l'effet (`then`, action `operator`) a écrit sa ligne.
    until("\"status\":200", || try_as(&app, &["pings", "n=7"]));
}

#[test]
fn try_says_what_it_does_with_a_file_parameter() {
    let app = paths_app("file", 9);
    let _dev = Server::start(&app, "dev");
    enroll(&app);
    // Facultatif et absent : `null`, l'action s'exécute.
    assert!(try_as(&app, &["note", "body=x"]).starts_with("{\"ok\":true,\"status\":200,\"returns\":{\"id\":"));
    // Donné, ou exigé : refusé avant toute exécution, avec la voie.
    for args in [
        &["note", "body=y", "doc=abc"][..],
        &["need"][..],
        &["need", "doc=abc"][..],
    ] {
        let out = try_as(&app, args);
        assert!(
            out.contains("\"status\":400,\"code\":\"file_param\"") && out.contains("form in a browser"),
            "{args:?}: {out}"
        );
    }
}

/// Une requête écrite à la main ; rend la réponse entière.
fn raw(port: u16, request: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    s.write_all(request.as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

/// Poste `body` à l'action `memo` par son formulaire ; rend la réponse.
fn post_memo_form(port: u16, body: &str) -> String {
    let page = raw(
        port,
        &format!("GET /login HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n"),
    );
    let anon = page
        .lines()
        .find_map(|l| l.strip_prefix("set-cookie: lingot_anon="))
        .unwrap_or_else(|| panic!("{page}"))
        .split(';')
        .next()
        .unwrap();
    let csrf = page
        .split("name=\"_csrf\" value=\"")
        .nth(1)
        .unwrap_or_else(|| panic!("{page}"))
        .split('"')
        .next()
        .unwrap();
    let form = format!("_csrf={csrf}&_back=%2Flogin&{body}");
    raw(
        port,
        &format!(
            "POST /_action/memo HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncookie: lingot_anon={anon}\r\ncontent-type: application/x-www-form-urlencoded\r\ncontent-length: {}\r\n\r\n{form}",
            form.len()
        ),
    )
}

#[test]
fn try_binds_a_field_as_the_form_does() {
    let app = paths_app("bind", 9);
    let _dev = Server::start(&app, "dev");
    let try_memo = |body: &str| http(app.port, "POST", "/_lingot/dev/try/memo", TRY, body).unwrap();
    let len = |id: u32| text(&lingot(&app, &["try", "app", "memo_len", &format!("id={id}")]));
    // Un octet nul dans un `text` (section 10 du rapport) : les deux chemins
    // lisent le champ par la même fonction et rendent le même verdict.
    let (status, body) = try_memo("body=a%00b");
    let form = post_memo_form(app.port, "body=a%00b");
    let form_refused = form.contains("x-lingot-error: invalid_param") || form.starts_with("HTTP/1.1 4");
    assert_eq!(status != 200, form_refused, "try: {status} {body}\nform: {form}");
    if status == 200 {
        // Admis par les deux : la même valeur est écrite.
        assert!(len(1).contains("\"len\":3"), "{}", len(1));
        assert!(len(2).contains("\"len\":3"), "{}", len(2));
    }
    // Un champ que l'action n'a pas. Règle changée le 24 décembre 2026
    // (issue #11) : le formulaire l'ignore, comme tout serveur web ; `try`,
    // que l'agent tape, le refuse encore pour lui signaler une faute de
    // frappe dans un nom de paramètre.
    let (status, body) = try_memo("body=x&extra=1");
    assert_eq!((status, body.contains("unknown_param")), (400, true), "{body}");
    let form = post_memo_form(app.port, "body=x&extra=1");
    assert!(!form.contains("x-lingot-error"), "{form}");
    // Un texte vide pour un `text` exigé : les deux l'écrivent vide.
    let (status, _) = try_memo("body=");
    let form = post_memo_form(app.port, "body=");
    assert_eq!((status, form.starts_with("HTTP/1.1 303")), (200, true), "{form}");
    assert!(!form.contains("x-lingot-error"), "{form}");
}

#[test]
fn try_runs_an_action_that_calls_an_extension() {
    // L'exemple du point d'extension, copié : son module WebAssembly et
    // l'empreinte enregistrée.
    let from = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/extension/app");
    let port = free_port();
    let dir = std::env::temp_dir().join(format!("lingot-cli-r62-{}-ext", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/ext")).unwrap();
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    for sub in ["ext", "templates"] {
        for f in std::fs::read_dir(from.join(sub)).unwrap().flatten() {
            std::fs::copy(f.path(), dir.join("app").join(sub).join(f.file_name())).unwrap();
        }
    }
    let toml = std::fs::read_to_string(from.join("lingot.toml")).unwrap();
    assert!(toml.contains("port = 8100"), "{toml}");
    std::fs::write(
        dir.join("app/lingot.toml"),
        toml.replace("port = 8100", &format!("port = {port}")),
    )
    .unwrap();
    let source = std::fs::read_to_string(from.join("app.lingot")).unwrap();
    std::fs::write(
        dir.join("app/app.lingot"),
        format!("{source}\naction enroll(email text, password text) as begin let uid = auth_signup(:email, :password); end;\npolicy enroll: public;\n"),
    )
    .unwrap();
    let app = App { dir, port };
    let _dev = Server::start(&app, "dev");
    enroll(&app);
    // Le module calcule dans l'action, sous le compte joué.
    assert_eq!(
        try_as(&app, &["try_stress", "kind=0"]),
        "{\"ok\":true,\"status\":200,\"returns\":{\"done\":0}}"
    );
    let out = try_as(&app, &["quote_stay", "listing_id=1", "nights=2", "guests=2"]);
    assert!(
        out.starts_with("{\"ok\":true,\"status\":200,\"returns\":{\"id\":1,\"total_cents\":"),
        "{out}"
    );
    // Le `check` qui suit l'appel du module répond par son code.
    let out = try_as(&app, &["import_feed", "csv=garbage"]);
    assert!(
        out.starts_with("{\"ok\":false,\"status\":400,\"code\":\"bad_feed\""),
        "{out}"
    );
}

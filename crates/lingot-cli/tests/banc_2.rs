//! Banc n° 2 (11 décembre 2026), sur le vrai binaire :
//! - `lingot try` exécute une action sur le serveur `lingot dev`, au nom
//!   d'un compte, sous sa règle d'accès ; la route n'existe ni pour
//!   `lingot serve`, ni pour une page d'un autre site ;
//! - `/_lingot/dev/status` dit `pending` tant qu'une modification n'est pas
//!   relue ;
//! - `lingot import` lancé juste après l'arrêt du serveur attend le verrou
//!   au lieu de refuser (`data_file_in_use`) ;
//! - `lingot check` note une vue qui lit une table sans le prédicat que les
//!   autres lui appliquent.

#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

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
  check :n < 10 else 'too_big' status 403;
  let added = insert into marks (user_id, n) values (session.user_id, :n) on conflict do nothing;
  return :added as added;
end;
policy mark: authenticated;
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

fn write_app(name: &str, source: &str) -> App {
    let dir = std::env::temp_dir().join(format!("lingot-cli-banc2-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).unwrap();
    // Un port libre à l'instant : rendu aussitôt, pris par le serveur.
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    std::fs::write(
        dir.join("app/lingot.toml"),
        format!(
            "name = \"banc\"\n[server]\nport = {port}\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/banc.redb\"\n"
        ),
    )
    .unwrap();
    std::fs::write(dir.join("app/app.lingot"), source).unwrap();
    App { dir, port }
}

fn lingot(app: &App, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lingot"))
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

/// Une requête HTTP/1.1 ; rend (statut, corps).
fn http(port: u16, method: &str, path: &str, headers: &str, body: &str) -> Option<(u16, String)> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: localhost:{port}\r\n{headers}Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    let status = out.split(' ').nth(1)?.parse().ok()?;
    let body = out.split_once("\r\n\r\n").map(|x| x.1.to_string()).unwrap_or_default();
    Some((status, body))
}

struct Server(Child);

impl Server {
    fn start(app: &App, mode: &str) -> Server {
        let child = Command::new(env!("CARGO_BIN_EXE_lingot"))
            .args([mode, "app"])
            .current_dir(&app.dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let began = Instant::now();
        while http(app.port, "GET", "/_lingot/health", "", "").is_none() {
            assert!(
                began.elapsed() < Duration::from_secs(30),
                "`lingot {mode}` did not start"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        Server(child)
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

#[test]
fn try_runs_an_action_under_its_rule_on_the_dev_server_only() {
    let app = write_app("try", SOURCE);
    // Sans serveur : l'erreur dit quoi lancer.
    let o = lingot(&app, &["try", "app", "mark", "n=1"]);
    assert!(!o.status.success());
    assert!(text(&o).contains("error[no_dev_server]"), "{}", text(&o));
    assert!(text(&o).contains("fix: start `lingot dev app`"), "{}", text(&o));
    {
        let _dev = Server::start(&app, "dev");
        let o = lingot(
            &app,
            &["try", "app", "enroll", "email=a@example.org", "password=longpassword1"],
        );
        assert!(o.status.success(), "{}", text(&o));
        // Sans compte : la règle `authenticated` refuse, comme par un formulaire.
        let o = lingot(&app, &["try", "app", "mark", "n=1"]);
        assert!(!o.status.success());
        assert!(
            text(&o).contains("\"status\":401,\"code\":\"unauthenticated\""),
            "{}",
            text(&o)
        );
        // Au nom du compte : la ligne, puis 0 quand elle existe.
        let o = lingot(&app, &["try", "app", "mark", "--as", "a@example.org", "n=1"]);
        assert_eq!(
            text(&o).trim(),
            "{\"ok\":true,\"status\":200,\"returns\":{\"added\":1}}"
        );
        let o = lingot(&app, &["try", "app", "mark", "--as=a@example.org", "n=1"]);
        assert_eq!(
            text(&o).trim(),
            "{\"ok\":true,\"status\":200,\"returns\":{\"added\":0}}"
        );
        // Un `check` : son code et son statut.
        let o = lingot(&app, &["try", "app", "mark", "--as", "a@example.org", "n=12"]);
        assert!(!o.status.success());
        assert!(text(&o).contains("\"status\":403,\"code\":\"too_big\""), "{}", text(&o));
        // Les fautes d'appel nomment ce qui est attendu.
        let o = lingot(&app, &["try", "app", "mark", "--as", "a@example.org", "m=1"]);
        assert!(text(&o).contains("\"code\":\"unknown_param\""), "{}", text(&o));
        assert!(text(&o).contains("parameters: n (int"), "{}", text(&o));
        let o = lingot(&app, &["try", "app", "marks"]);
        assert!(text(&o).contains("\"code\":\"unknown_action\""), "{}", text(&o));
        assert!(text(&o).contains("actions: enroll, mark"), "{}", text(&o));
        let o = lingot(&app, &["try", "app", "mark", "--as", "b@example.org", "n=1"]);
        assert!(text(&o).contains("\"code\":\"unknown_account\""), "{}", text(&o));
        // Ni sans l'en-tête, ni depuis une page (`Origin`).
        let path = "/_lingot/dev/try/mark?as=a%40example.org";
        assert_eq!(http(app.port, "POST", path, "", "n=2").unwrap().0, 404);
        let from_page = "X-Lingot-Try: 1\r\nOrigin: http://evil.example\r\n";
        assert_eq!(http(app.port, "POST", path, from_page, "n=2").unwrap().0, 404);
        let (status, body) = http(app.port, "POST", path, "X-Lingot-Try: 1\r\n", "n=2").unwrap();
        assert_eq!((status, body.contains("\"added\":1")), (200, true), "{body}");
    }
    // `lingot serve` n'a pas la route.
    let _serve = Server::start(&app, "serve");
    let path = "/_lingot/dev/try/mark?as=a%40example.org";
    assert_eq!(
        http(app.port, "POST", path, "X-Lingot-Try: 1\r\n", "n=3").unwrap().0,
        404
    );
    let o = lingot(&app, &["try", "app", "mark", "--as", "a@example.org", "n=3"]);
    assert!(text(&o).contains("error[no_dev_server]"), "{}", text(&o));
}

#[test]
fn dev_status_says_pending_until_a_change_is_read() {
    let app = write_app("pending", SOURCE);
    let _dev = Server::start(&app, "dev");
    let status = || http(app.port, "GET", "/_lingot/dev/status", "", "").unwrap().1;
    assert_eq!(
        status(),
        "{\"stale\":false,\"pending\":false,\"reloads\":0,\"errors\":null}"
    );
    std::fs::write(
        app.dir.join("app/more.lingot"),
        "table more (id id primary key, n int not null);\n",
    )
    .unwrap();
    // Lue aussitôt : le serveur n'a pas encore regardé (300 ms).
    assert!(status().contains("\"pending\":true,\"reloads\":0"), "{}", status());
    let began = Instant::now();
    while status().contains("\"pending\":true") {
        assert!(began.elapsed() < Duration::from_secs(20), "{}", status());
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        status(),
        "{\"stale\":false,\"pending\":false,\"reloads\":1,\"errors\":null}"
    );
    // Une source refusée : plus en attente, et l'erreur est là.
    std::fs::write(app.dir.join("app/more.lingot"), "table more (\n").unwrap();
    let began = Instant::now();
    while !status().contains("\"stale\":true") {
        assert!(began.elapsed() < Duration::from_secs(20), "{}", status());
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(status().contains("\"pending\":false,\"reloads\":1"), "{}", status());
}

#[test]
fn import_right_after_the_stop_signal_waits_for_the_lock() {
    let app = write_app("lock", SOURCE);
    std::fs::create_dir_all(app.dir.join("rows")).unwrap();
    for round in 0..5 {
        let mut dev = Server::start(&app, "dev");
        // Servie : refus immédiat, sans attente.
        let began = Instant::now();
        let o = lingot(&app, &["import", "app", "--dir", "rows"]);
        assert!(
            text(&o).contains("error[data_file_in_use]"),
            "round {round}: {}",
            text(&o)
        );
        assert!(text(&o).contains("is served by a running"), "{}", text(&o));
        assert!(began.elapsed() < Duration::from_secs(5));
        // Le signal part, l'import suit sans attendre la fin du processus.
        dev.term();
        let o = lingot(&app, &["import", "app", "--dir", "rows"]);
        assert!(o.status.success(), "round {round}: {}", text(&o));
    }
}

#[test]
fn check_notes_a_view_without_the_predicate_the_others_apply() {
    let source = "
table posts (id id primary key, author id not null references auth_user(id) on delete cascade, body text not null, private bool not null default false);
predicate can_see(author id, private bool) as :private = false or :author = session.user_id;
view a(id id) returns one as select p.body from posts p where p.id = :id and can_see(p.author, p.private);
view b(id id) returns one as select p.id from posts p where p.id = :id and can_see(p.author, p.private);
view c(id id) returns one as select p.author from posts p where p.id = :id and can_see(p.author, p.private);
view counted(id id) returns one as select p.body as text from posts p where p.id = :id;
policy a: public;
policy b: public;
policy c: public;
policy counted: public;
";
    let app = write_app("note", source);
    let o = lingot(&app, &["check", "app"]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(
        text(&o).contains("note: view `counted` reads `posts` without `can_see`, which 3 other views apply to it"),
        "{}",
        text(&o)
    );
    let o = lingot(&app, &["check", "app", "--json"]);
    assert!(
        text(&o).contains("\"unguarded\":[{\"view\":\"counted\",\"table\":\"posts\",\"predicate\":\"can_see\""),
        "{}",
        text(&o)
    );
    // Aucune note quand toutes les vues portent le prédicat.
    let app = write_app(
        "quiet",
        &source.replace(
            "where p.id = :id;",
            "where p.id = :id and can_see(p.author, p.private);",
        ),
    );
    let o = lingot(&app, &["check", "app"]);
    assert!(o.status.success() && !text(&o).contains("note: view"), "{}", text(&o));
}

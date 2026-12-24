//! Issue #12 : l'origine d'un effet lue dans l'environnement
//! (`"{origin:HOOK}/x/{id}"`, `LINGOT_ORIGIN_HOOK`).
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn app(name: &str, port: u16) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-origin-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app")).unwrap();
    std::fs::write(
        dir.join("app/lingot.toml"),
        format!("name = \"origin\"\n[server]\nport = {port}\n[data]\npath = \"data/o.redb\"\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("app/app.lingot"),
        "table pings (id id primary key, n int not null);
effect hook(id int) as
  post \"{origin:HOOK}/x/{id}\"
  retry 1;
action ping(n int) as begin
  insert into pings (n) values (:n);
  perform hook(id => :n);
end;
policy ping: public;
expose action ping as post \"/api/ping\";
",
    )
    .unwrap();
    dir
}

fn call(port: u16, body: &str) -> Option<String> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok()?;
    let req = format!(
        "POST /api/ping HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out)
}

#[test]
fn serve_refuses_to_start_without_the_origin() {
    let port = free_port();
    let dir = app("missing", port);
    let out = Command::new(env!("CARGO_BIN_EXE_lingot"))
        .args(["serve", "app"])
        .current_dir(&dir)
        .env_remove("LINGOT_ORIGIN_HOOK")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("LINGOT_ORIGIN_HOOK"), "{err}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_effect_reaches_the_origin_set_in_the_environment() {
    let hook = TcpListener::bind("127.0.0.1:0").unwrap();
    let hook_port = hook.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut s, _) = hook.accept().unwrap();
        let mut line = String::new();
        BufReader::new(s.try_clone().unwrap()).read_line(&mut line).unwrap();
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        tx.send(line).unwrap();
    });
    let port = free_port();
    let dir = app("set", port);
    let mut child = Command::new(env!("CARGO_BIN_EXE_lingot"))
        .args(["serve", "app"])
        .current_dir(&dir)
        // Un préfixe de chemin et une barre finale, que Lingot retire.
        .env("LINGOT_ORIGIN_HOOK", format!("http://127.0.0.1:{hook_port}/pre/"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let began = Instant::now();
    let answer = loop {
        if let Some(a) = call(port, "{\"n\":7}") {
            break a;
        }
        assert!(began.elapsed() < Duration::from_secs(30), "server did not start");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    let line = rx.recv_timeout(Duration::from_secs(30));
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(line.unwrap().trim_end(), "POST /pre/x/7 HTTP/1.1");
    let _ = std::fs::remove_dir_all(dir);
}

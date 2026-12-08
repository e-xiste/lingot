//! Export CSV d'un million de lignes (`download ... as csv`), sur le vrai
//! binaire : la réponse part en flux, complète, et la mémoire du serveur ne
//! suit pas le volume, même quand le client cesse un temps de lire.

#![cfg(target_os = "linux")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SOURCE: &str = "
table entries (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  label text not null,
  amount decimal(2) not null,
  at timestamp not null
);
view my_entries() as
  select e.id, e.label, e.amount, e.at from entries e where e.owner = session.user_id
  order by e.id page 50;
policy my_entries: authenticated;
download \"/exports/entries.csv\" () from my_entries() as csv;
page \"/login\" () render \"login.html\";
";

const ROWS: usize = 1_000_000;

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn status_kib(pid: u32, field: &str) -> u64 {
    let s = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    s.lines()
        .find_map(|l| l.strip_prefix(field)?.strip_prefix(':'))
        .and_then(|v| v.trim().strip_suffix(" kB"))
        .unwrap()
        .parse()
        .unwrap()
}

fn request(port: u16, raw: &str) -> Vec<u8> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    s.write_all(raw.as_bytes()).unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).unwrap();
    out
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|l| {
        let (k, v) = l.split_once(": ")?;
        k.eq_ignore_ascii_case(name).then_some(v)
    })
}

/// Se connecte par le formulaire : la page, ses cookies et son jeton.
fn login(port: u16) -> String {
    let page = String::from_utf8(request(
        port,
        &format!("GET /login HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n"),
    ))
    .unwrap();
    let (head, body) = page.split_once("\r\n\r\n").unwrap();
    let anon = head
        .lines()
        .find_map(|l| l.strip_prefix("set-cookie: lingot_anon="))
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    let csrf = body
        .split("name=\"_csrf\" value=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let form = format!("_csrf={csrf}&_back=%2Flogin&_then=%2F&email=a%40example.com&password=motdepasse");
    let done = String::from_utf8(request(
        port,
        &format!(
            "POST /_action/auth_login HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncookie: lingot_anon={anon}\r\ncontent-type: application/x-www-form-urlencoded\r\ncontent-length: {}\r\n\r\n{form}",
            form.len()
        ),
    ))
    .unwrap();
    let session = done
        .lines()
        .find_map(|l| l.strip_prefix("set-cookie: lingot_session="))
        .unwrap_or_else(|| panic!("{done}"))
        .split(';')
        .next()
        .unwrap();
    format!("lingot_session={session}")
}

#[test]
fn a_million_rows_stream_in_bounded_memory() {
    let dir = Dir(std::env::temp_dir().join(format!("lingot-cli-csv-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    std::fs::create_dir_all(dir.0.join("app/templates")).unwrap();
    std::fs::create_dir_all(dir.0.join("seed")).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    std::fs::write(
        dir.0.join("app/lingot.toml"),
        format!(
            "name = \"big\"\n[server]\nport = {port}\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/big.redb\"\n"
        ),
    )
    .unwrap();
    std::fs::write(dir.0.join("app/app.lingot"), SOURCE).unwrap();
    std::fs::write(
        dir.0.join("app/templates/login.html"),
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    )
    .unwrap();
    std::fs::write(
        dir.0.join("seed/auth_user.csv"),
        "id,email,password\n1,a@example.com,motdepasse\n",
    )
    .unwrap();
    let mut seed = std::io::BufWriter::new(std::fs::File::create(dir.0.join("seed/entries.csv")).unwrap());
    writeln!(seed, "id,owner,label,amount,at").unwrap();
    for i in 1..=ROWS {
        writeln!(
            seed,
            "{i},1,entry number {i} for the monthly report,{}.{:02},2026-12-08T13:05:09Z",
            i / 100,
            i % 100
        )
        .unwrap();
    }
    drop(seed);
    let bin = env!("CARGO_BIN_EXE_lingot");
    let out = Command::new(bin)
        .args(["import", "app", "--dir", "seed"])
        .current_dir(&dir.0)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let mut child = Command::new(bin)
        .args(["serve", "app"])
        .current_dir(&dir.0)
        .env("LINGOT_LOG", "off")
        .env("LINGOT_CACHE_MB", "16")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id();
    let logs = Arc::new(Mutex::new(String::new()));
    let pipe = child.stderr.take().unwrap();
    let sink = logs.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
            sink.lock().unwrap().push_str(&(line + "\n"));
        }
    });
    let _server = Server(child);
    let began = Instant::now();
    while !logs.lock().unwrap().contains("lingot: serving") {
        assert!(began.elapsed() < Duration::from_secs(60), "{}", logs.lock().unwrap());
        std::thread::sleep(Duration::from_millis(5));
    }
    let cookie = login(port);
    let before = status_kib(pid, "VmRSS");

    // L'export, lu par un client qui s'arrête une seconde après 64 Kio.
    let started = Instant::now();
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    write!(
        s,
        "GET /exports/entries.csv HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncookie: {cookie}\r\n\r\n"
    )
    .unwrap();
    let mut raw = vec![0u8; 64 << 10];
    s.read_exact(&mut raw).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    let stalled = status_kib(pid, "VmRSS");
    s.read_to_end(&mut raw).unwrap();
    let elapsed = started.elapsed();
    let peak = status_kib(pid, "VmHWM");

    let at = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&raw[..at]).to_string();
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert_eq!(header(&head, "transfer-encoding"), Some("chunked"));
    // Décodage des morceaux : la réponse finit par le morceau vide.
    let mut body = Vec::with_capacity(raw.len());
    let mut i = at + 4;
    let mut complete = false;
    while let Some(eol) = raw[i..].windows(2).position(|w| w == b"\r\n") {
        let size = usize::from_str_radix(std::str::from_utf8(&raw[i..i + eol]).unwrap(), 16).unwrap();
        i += eol + 2;
        if size == 0 {
            complete = true;
            break;
        }
        body.extend_from_slice(&raw[i..i + size]);
        i += size + 2;
    }
    assert!(complete, "the export ended early");
    let lines = body.windows(2).filter(|w| w == b"\r\n").count();
    assert_eq!(lines, ROWS + 1);
    assert!(body.starts_with(b"\xEF\xBB\xBFid,label,amount,at\r\n1,entry number 1 for the monthly report,0.01,"));
    assert!(body.ends_with(b"1000000,entry number 1000000 for the monthly report,10000.00,2026-12-08 13:05:09\r\n"));
    eprintln!(
        "csv export: {ROWS} rows, {:.1} MB in {:.2} s (1 s of stall included); server RSS {} MiB before, {} MiB while the client stalls, peak {} MiB",
        body.len() as f64 / 1e6,
        elapsed.as_secs_f64(),
        before / 1024,
        stalled / 1024,
        peak / 1024
    );
    // Le fichier fait plus de 70 Mo ; le serveur n'en garde qu'une petite
    // partie à la fois : cache de 16 Mio compris, la pointe reste loin du
    // volume.
    assert!(body.len() > 70_000_000);
    assert!(
        stalled.saturating_sub(before) < 32 * 1024,
        "RSS grew by {} KiB while the client stalled",
        stalled - before
    );
    assert!(peak < 96 * 1024, "peak RSS {peak} KiB");
}

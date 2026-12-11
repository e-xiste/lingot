//! Fonctions d'extension de bout en bout, par HTTP sur un vrai serveur
//! (10 décembre 2026) : un module fautif est refusé proprement et le serveur
//! reste vivant ; un module lent appelé avant la transaction ne retient pas
//! les autres écritures. Module des essais :
//! `crates/lingot-ext/fixtures/bornes.wasm`.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TOML: &str = "name = \"bornes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/b.redb\"\n[extensions]\nbudgets_per_minute = 100000\n";

const SOURCE: &str = "
table hits (id id primary key, n int not null);
table knobs (id id primary key, rounds int not null);

extern function spin(rounds int) returns int from \"bornes.wasm\";
extern function fill(bytes int) returns text from \"bornes.wasm\";
extern function fault(kind int) returns int from \"bornes.wasm\";

view last_hits() as select h.id, h.n from hits h order by h.id desc limit 100 scan (hits);
action hit() as
begin
  insert into hits (n) values (1);
end;
action slow_early(rounds int) as
begin
  let r = spin(:rounds);
  insert into hits (n) values (2);
  return :r as r;
end;
action set_knob(rounds int) as
begin
  let knob = insert into knobs (rounds) values (:rounds) returning id;
  return :knob as id;
end;
action slow_late(knob id) as
begin
  let k = select k.rounds from knobs k where k.id = :knob;
  let r = spin(coalesce(:k, 0));
  insert into hits (n) values (3);
  return :r as r;
end;
action faulty(kind int) as
begin
  insert into hits (n) values (9);
  let r = fault(:kind);
  return :r as r;
end;
action big(bytes int) as
begin
  insert into hits (n) values (9);
  let t = fill(:bytes);
  return length(:t) as len;
end;
policy last_hits: public;
policy hit: public;
policy slow_early: public;
policy set_knob: public;
policy slow_late: public;
policy faulty: public;
policy big: public;
expose view last_hits as get \"/api/hits\";
expose action hit as post \"/api/hit\";
expose action slow_early as post \"/api/slow-early\";
expose action set_knob as post \"/api/knob\";
expose action slow_late as post \"/api/slow-late\";
expose action faulty as post \"/api/faulty\";
expose action big as post \"/api/big\";
page \"/login\" () render \"login.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

struct Served {
    port: u16,
    dir: PathBuf,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-ext-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("ext")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("templates/login.html"), LOGIN).unwrap();
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../lingot-ext/fixtures/bornes.wasm"),
        dir.join("ext/bornes.wasm"),
    )
    .unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
}

/// Une requête JSON ; rend le statut et le corps.
async fn send(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

async fn rows(port: u16) -> usize {
    let (status, body) = send(port, "GET", "/api/hits", "").await;
    assert_eq!(status, 200, "{body}");
    body.matches("\"id\":").count()
}

/// Boucle sans fin, mémoire qui gonfle, résultat trop gros, pièges : chaque
/// appel est refusé avec son code, l'action est défaite (aucune ligne), et le
/// serveur répond toujours.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_faulty_module_is_refused_and_the_server_stays_alive() {
    let s = start("faulty").await;
    assert_eq!(send(s.port, "POST", "/api/hit", "{}").await.0, 200);
    let cases = [
        ("/api/faulty", "{\"kind\":1}", 400, "too_costly"),
        ("/api/faulty", "{\"kind\":2}", 400, "too_costly"),
        ("/api/faulty", "{\"kind\":3}", 500, "extension_failed"),
        ("/api/faulty", "{\"kind\":4}", 500, "extension_failed"),
        ("/api/faulty", "{\"kind\":5}", 500, "extension_failed"),
        ("/api/faulty", "{\"kind\":6}", 400, "too_costly"),
        ("/api/big", "{\"bytes\":1048577}", 400, "too_costly"),
    ];
    for (path, body, status, code) in cases {
        let got = send(s.port, "POST", path, body).await;
        assert_eq!(
            got,
            (status, format!("{{\"error\":{{\"code\":\"{code}\"}}}}")),
            "{path} {body}"
        );
        // La ligne que l'action venait d'écrire n'existe pas.
        assert_eq!(rows(s.port).await, 1, "{path} {body}");
    }
    // Les fautes en parallèle ne font pas tomber le serveur non plus.
    let mut all = Vec::new();
    for kind in [1, 2, 3, 4, 6, 1, 2, 3] {
        let port = s.port;
        all.push(tokio::spawn(async move {
            send(port, "POST", "/api/faulty", &format!("{{\"kind\":{kind}}}"))
                .await
                .0
        }));
    }
    for t in all {
        assert!(matches!(t.await.unwrap(), 400 | 500));
    }
    // Dans les bornes, les mêmes fonctions aboutissent, et l'écriture suit.
    assert_eq!(
        send(s.port, "POST", "/api/faulty", "{\"kind\":0}").await,
        (200, "{\"r\":0}".into())
    );
    assert_eq!(
        send(s.port, "POST", "/api/big", "{\"bytes\":1048576}").await,
        (200, "{\"len\":1048576}".into())
    );
    assert_eq!(send(s.port, "POST", "/api/hit", "{}").await.0, 200);
    assert_eq!(rows(s.port).await, 4);
}

/// Un nombre de tours de `spin` qui consomme plus de la moitié du carburant
/// d'une action : la plus grande puissance de deux admise.
async fn slowest_rounds(port: u16) -> u64 {
    let mut rounds = 1u64 << 16;
    loop {
        let body = format!("{{\"rounds\":{}}}", rounds * 2);
        if send(port, "POST", "/api/slow-early", &body).await.0 != 200 {
            return rounds;
        }
        rounds *= 2;
    }
}

/// Pendant que quatre clients appellent sans relâche un module lent, des
/// écritures simples passent. `path` et `body` : l'appel lent. Rend la durée
/// moyenne d'une écriture simple, et le nombre d'appels lents terminés.
async fn hits_under_load(port: u16, path: &'static str, body: String, n: u32) -> (Duration, usize) {
    let stop = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicUsize::new(0));
    let mut slow = Vec::new();
    for _ in 0..4 {
        let (stop, done, body) = (stop.clone(), done.clone(), body.clone());
        slow.push(tokio::spawn(async move {
            while !stop.load(Ordering::Relaxed) {
                assert_eq!(send(port, "POST", path, &body).await.0, 200);
                done.fetch_add(1, Ordering::Relaxed);
            }
        }));
    }
    // Les appels lents sont en route.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let t = Instant::now();
    for _ in 0..n {
        assert_eq!(send(port, "POST", "/api/hit", "{}").await.0, 200);
    }
    let each = t.elapsed() / n;
    stop.store(true, Ordering::Relaxed);
    for t in slow {
        t.await.unwrap();
    }
    (each, done.load(Ordering::Relaxed))
}

/// Le défaut du prototype : l'appel se faisait sur le fil d'écriture, et un
/// module lent retenait toutes les écritures. Un appel dont les arguments ne
/// dépendent que de l'entrée se fait désormais avant la transaction : une
/// écriture simple n'attend pas derrière lui.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn a_slow_module_fed_by_the_input_does_not_hold_the_writes() {
    let s = start("slow").await;
    let rounds = slowest_rounds(s.port).await;
    let body = format!("{{\"rounds\":{rounds}}}");
    // Un appel lent seul : sa durée.
    let t = Instant::now();
    assert_eq!(send(s.port, "POST", "/api/slow-early", &body).await.0, 200);
    let one = t.elapsed();

    let (each, done) = hits_under_load(s.port, "/api/slow-early", body, 20).await;
    assert!(done > 0);
    // Derrière le fil d'écriture, chaque écriture attendrait au moins un
    // appel lent en entier (mesuré : quatre). Ici, moins de la moitié d'un.
    assert!(
        each * 2 < one,
        "a plain write took {each:?} while a slow call takes {one:?}"
    );
}

/// Le témoin : le même module, appelé avec un argument lu dans une table,
/// s'exécute dans la transaction et retient les écritures. C'est la limite
/// documentée, bornée par le carburant d'une action ; ce test la tient
/// visible, et prouve que le précédent mesure bien quelque chose.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn a_slow_module_fed_by_a_read_holds_the_writes_within_its_fuel() {
    let s = start("late").await;
    let rounds = slowest_rounds(s.port).await;
    let (status, knob) = send(s.port, "POST", "/api/knob", &format!("{{\"rounds\":{rounds}}}")).await;
    assert_eq!(status, 200, "{knob}");
    let body = knob.replace("\"id\"", "\"knob\"");
    let t = Instant::now();
    assert_eq!(send(s.port, "POST", "/api/slow-late", &body).await.0, 200);
    let one = t.elapsed();

    let (each, done) = hits_under_load(s.port, "/api/slow-late", body, 4).await;
    assert!(done > 0);
    assert!(
        each * 2 > one,
        "a plain write took {each:?} while a slow call in the transaction takes {one:?}"
    );
}

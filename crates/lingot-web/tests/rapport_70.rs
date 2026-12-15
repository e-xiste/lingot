//! Rapport de test n° 70 (15 décembre 2026), de bout en bout.
//!
//! - A-M4 : la vue de l'attaque ne se charge plus ; corrigée, elle ne rend
//!   que les lignes de l'atelier demandé ;
//! - A-M3 : soixante bons codes simultanés d'une adresse passent tous ; les
//!   codes faux simultanés ne sont jamais jugés plus de `n` fois ;
//! - A-m1 : un /64 fermé ne ferme pas son voisin du même /48 ;
//! - A-m2 : un refus de règle 403 compte, un 401 ne compte pas ;
//! - A-m6, A-m7 : `unaccent` d'un texte long ne fait plus échouer la liste,
//!   et deux écritures d'un même texte ont une seule clé de tri.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    head: String,
    body: String,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
    }
    fn cookie(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let v = l.strip_prefix("set-cookie: ")?.strip_prefix(name)?.strip_prefix('=')?;
            Some(v.split(';').next().unwrap_or("").to_string())
        })
    }
    fn hidden(&self, name: &str) -> String {
        let key = format!("name=\"{name}\" value=\"");
        let at = self.body.find(&key).unwrap_or_else(|| panic!("no field {name}")) + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    if !body.is_empty() {
        req.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let lowered: Vec<String> = head
        .lines()
        .map(|l| match l.split_once(": ") {
            Some((k, v)) => format!("{}: {v}", k.to_lowercase()),
            None => l.to_string(),
        })
        .collect();
    Resp {
        status: head[9..12].parse().unwrap(),
        head: lowered.join("\n"),
        body: body.to_string(),
    }
}

const SECRET: &str = "s3cret-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);
const JSON: (&str, &str) = ("content-type", "application/json");

const TOML: &str = "name = \"r70\"\n[server]\nport = 8080\nproxies = 1\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SCHEMA: &str = "
table workshops (id id primary key, name text not null, unique (name));
table interventions (
  id id primary key,
  workshop_id id not null references workshops(id) on delete cascade,
  client_name text not null,
  day date not null
);
table parcels (id id primary key, code text not null, place text not null max_bytes 200000, unique (code));
table notes (
  id id primary key,
  owner_id id not null references auth_user(id) on delete cascade,
  body text not null
);
predicate own(note_id id) as
  exists (select 1 from notes n where n.id = :note_id and n.owner_id = session.user_id);
";

/// La vue du testeur : la table jointe par la seule valeur de la suite. La
/// version servie, liée à la ligne, est `public` (l'essai n'a pas de session).
const LEAK: &str = "
view days(workshop_id id, d date) as
  select w.id, w.name,
    array(select g.value as back, count(x.id) as n, max(x.client_name) as last_client
          from generate_series(0, 2) g
          left join interventions x on x.day = :d - g.value
          group by g.value order by g.value limit 3) as days
  from workshops w where w.id = :workshop_id order by w.id limit 1;
policy days: public;
expose view days as get \"/api/days/{workshop_id}\";
";

const REST: &str = "
action add_workshop(name text) as begin insert into workshops (name) values (:name); end;
policy add_workshop: operator;
expose action add_workshop as post \"/_test/workshops\";
action add_intervention(workshop text, client_name text, day date) as
begin
  insert into interventions (workshop_id, client_name, day)
    select w.id, :client_name, :day from workshops w where w.name = :workshop;
end;
policy add_intervention: operator;
expose action add_intervention as post \"/_test/interventions\";
action add_parcel(code text, place text) as
begin
  insert into parcels (code, place) values (:code, :place);
end;
policy add_parcel: operator;
expose action add_parcel as post \"/_test/parcels\";

action open(code text) as
begin
  let pid = select p.id from parcels p where p.code = :code;
  check :pid is not null else 'unknown_code' status 404;
  return :pid as id;
end;
policy open: public limit 3 failures per interval '10 minutes';
expose action open as post \"/api/open\";

action del(note_id id) as begin delete from notes where id = :note_id; end;
policy del: own(:note_id) limit 3 failures per interval '10 minutes';
expose action del as post \"/api/del\";

view by_place() as
  select p.code, unaccent(p.place) as k from parcels p order by unaccent(p.place), p.id limit 20 scan (parcels);
policy by_place: public;
expose view by_place as get \"/api/places\";

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/n\" () render \"n.html\";
";

const LOGIN: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>In</title></head><body><h1>In</h1><form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form></body></html>";

const SIGNUP: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Up</title></head><body><h1>Up</h1><form lingot-action=\"auth_signup\"><input name=\"email\"><input name=\"password\"><button>ok</button></form></body></html>";

const NOTE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>N</title></head><body><h1>N</h1><form lingot-action=\"del\"><input name=\"note_id\"><button>ok</button></form></body></html>";

struct Served {
    port: u16,
    dir: PathBuf,
    app: Arc<App>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn folder(name: &str, view: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-web-r70-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), format!("{SCHEMA}{view}{REST}")).unwrap();
    std::fs::write(dir.join("templates/login.html"), LOGIN).unwrap();
    std::fs::write(dir.join("templates/signup.html"), SIGNUP).unwrap();
    std::fs::write(dir.join("templates/n.html"), NOTE).unwrap();
    dir
}

fn tied() -> String {
    LEAK.replace("on x.day =", "on x.workshop_id = w.id and x.day =")
}

async fn start(name: &str) -> Served {
    let dir = folder(name, &tied());
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 64 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, Some(SECRET.to_string())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    let s = Served { port, dir, app, server };
    op(&s, "/_test/parcels", "{\"code\":\"12345678\",\"place\":\"quai 4\"}").await;
    s
}

async fn op(s: &Served, path: &str, body: &str) {
    let made = send(s.port, "POST", path, &[OP, JSON], body).await;
    assert!(made.status < 300, "{} {}", made.head, made.body);
}

async fn open(port: u16, from: &str, code: &str) -> Resp {
    send(
        port,
        "POST",
        "/api/open",
        &[JSON, ("x-forwarded-for", from)],
        &format!("{{\"code\":\"{code}\"}}"),
    )
    .await
}

/// A-M4. La vue du testeur ne se charge plus (E0404, avec la jointure à
/// écrire) ; liée à la ligne, elle ne compte que l'atelier demandé, et le
/// nom du client de l'autre atelier n'en sort plus.
#[tokio::test(flavor = "multi_thread")]
async fn r70_a_series_reads_only_the_rows_of_its_outer_row() {
    // Sous une règle qui cloisonne (ici : tout compte connecté).
    let dir = folder(
        "leak",
        &LEAK.replace("policy days: public;", "policy days: authenticated;"),
    );
    let Err(refused) = lingot_web::load_program(&dir) else {
        panic!("the attack is accepted")
    };
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        refused.contains("E0404") && refused.contains("x.workshop_id = w.id and x.day = :d - g.value"),
        "{refused}"
    );

    let s = start("tied").await;
    op(&s, "/_test/workshops", "{\"name\":\"north\"}").await;
    op(&s, "/_test/workshops", "{\"name\":\"south\"}").await;
    for (w, client, day) in [
        ("north", "Abel", "2026-12-15"),
        ("south", "Zoe", "2026-12-15"),
        ("south", "Yann", "2026-12-15"),
        ("south", "Xavier", "2026-12-14"),
    ] {
        op(
            &s,
            "/_test/interventions",
            &format!("{{\"workshop\":\"{w}\",\"client_name\":\"{client}\",\"day\":\"{day}\"}}"),
        )
        .await;
    }
    let north = send(s.port, "GET", "/api/days/1?d=2026-12-15", &[], "").await;
    assert_eq!(north.status, 200, "{}", north.body);
    assert!(
        north.body.contains(
            "\"days\":[{\"back\":0,\"n\":1,\"last_client\":\"Abel\"},{\"back\":1,\"n\":0,\"last_client\":null},{\"back\":2,\"n\":0,\"last_client\":null}]"
        ),
        "{}",
        north.body
    );
    for other in ["Zoe", "Yann", "Xavier"] {
        assert!(!north.body.contains(other), "{}", north.body);
    }
    let south = send(s.port, "GET", "/api/days/2?d=2026-12-15", &[], "").await;
    assert!(
        south
            .body
            .contains("{\"back\":0,\"n\":2,\"last_client\":\"Zoe\"},{\"back\":1,\"n\":1,\"last_client\":\"Xavier\"}"),
        "{}",
        south.body
    );
}

/// A-M3. Soixante bons codes d'une même adresse, en même temps : aucun
/// n'est refusé (34 l'étaient). Trente codes faux en même temps : trois
/// sont jugés, pas un de plus, et le délai annoncé est celui de la fenêtre,
/// connu seulement une fois les trois échecs inscrits.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r70_simultaneous_honest_calls_pass_and_failures_are_never_judged_past_the_limit() {
    let s = start("burst").await;
    let t0 = 1_800_000_000_000_000i64;
    s.app.clock.set(Some(t0));
    let port = s.port;
    for round in 0..3 {
        let calls: Vec<_> = (0..60)
            .map(|_| tokio::spawn(async move { open(port, "203.0.113.5", "12345678").await.status }))
            .collect();
        let mut passed = 0;
        for c in calls {
            let status = c.await.unwrap();
            assert_eq!(status, 200, "round {round}");
            passed += 1;
        }
        assert_eq!(passed, 60);
    }
    // Des échecs en même temps que des réussites : les réussites attendent
    // la place tenue, puis passent tant que la limite n'est pas atteinte.
    let calls: Vec<_> = (0..30)
        .map(|_| {
            tokio::spawn(async move {
                let r = open(port, "198.51.100.9", "00000000").await;
                (r.status, r.header("retry-after").map(str::to_string))
            })
        })
        .collect();
    let mut judged = 0;
    for c in calls {
        match c.await.unwrap() {
            (404, _) => judged += 1,
            (429, wait) => assert_eq!(
                wait.as_deref(),
                Some("600"),
                "the window, once the failures are written"
            ),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(judged, 3, "never more failures judged than the limit");
    // La limite atteinte ferme l'adresse, bon code compris ; pas la voisine.
    let closed = open(port, "198.51.100.9", "12345678").await;
    assert_eq!((closed.status, closed.header("retry-after")), (429, Some("600")));
    assert_eq!(open(port, "198.51.100.10", "12345678").await.status, 200);
    // Le délai suit l'horloge.
    s.app.clock.set(Some(t0 + 480_000_000));
    assert_eq!(
        open(port, "198.51.100.9", "12345678").await.header("retry-after"),
        Some("120")
    );
    s.app.clock.set(Some(t0 + 600_000_000));
    assert_eq!(open(port, "198.51.100.9", "12345678").await.status, 200);
}

/// A-m1. Un /64 fermé ne ferme plus les autres /64 de son /48 ; une adresse
/// du même /64 partage son compte.
#[tokio::test(flavor = "multi_thread")]
async fn r70_a_closed_64_leaves_its_48_open() {
    let s = start("v6").await;
    s.app.clock.set(Some(1_800_000_000_000_000));
    for _ in 0..3 {
        assert_eq!(open(s.port, "2001:db8:1:2::1", "00000000").await.status, 404);
    }
    assert_eq!(open(s.port, "2001:db8:1:2::1", "12345678").await.status, 429);
    assert_eq!(
        open(s.port, "2001:db8:1:2:aaaa::7", "12345678").await.status,
        429,
        "same /64"
    );
    for n in 3..40 {
        let from = format!("2001:db8:1:{n:x}::1");
        assert_eq!(open(s.port, &from, "12345678").await.status, 200, "{from}");
    }
}

/// A-m2. `failures` compte un refus de règle qui juge quelque chose (403 :
/// le compte n'a pas le droit) ; un 401 ne juge rien (personne n'est
/// connecté) et n'est pas compté.
#[tokio::test(flavor = "multi_thread")]
async fn r70_a_403_counts_as_a_failure_and_a_401_does_not() {
    let s = start("rule").await;
    s.app.clock.set(Some(1_800_000_000_000_000));
    let from = ("x-forwarded-for", "192.0.2.44");
    for _ in 0..6 {
        let anon = send(s.port, "POST", "/api/del", &[JSON, from], "{\"note_id\":1}").await;
        assert_eq!(anon.status, 401, "{}", anon.body);
    }
    let form = ("content-type", "application/x-www-form-urlencoded");
    let shown = send(s.port, "GET", "/signup", &[from], "").await;
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").expect("anonymous cookie"));
    let body = format!(
        "_csrf={}&_back=%2Fsignup&_then=%2Fn&email=a%40example.test&password=motdepasse70",
        shown.hidden("_csrf")
    );
    let done = send(
        s.port,
        "POST",
        "/_action/auth_signup",
        &[form, ("cookie", &anon), from],
        &body,
    )
    .await;
    assert_eq!(done.status, 303, "{} {}", done.head, done.body);
    let session = format!("lingot_session={}", done.cookie("lingot_session").expect("session"));
    let page = send(s.port, "GET", "/n", &[("cookie", &session), from], "").await;
    let body = format!("_csrf={}&_back=%2Fn&note_id=1", page.hidden("_csrf"));
    let mut seen = Vec::new();
    for _ in 0..4 {
        let r = send(
            s.port,
            "POST",
            "/_action/del",
            &[form, ("cookie", &session), from],
            &body,
        )
        .await;
        seen.push(r.header("x-lingot-error").unwrap_or("").to_string());
    }
    assert_eq!(seen, ["policy", "policy", "policy", "rate_limited"]);
}

/// A-m6, A-m7. Un texte de plus de 65 536 octets ne fait plus échouer la
/// liste : sa clé est coupée. Précomposé ou décomposé, un texte a une clé.
#[tokio::test(flavor = "multi_thread")]
async fn r70_unaccent_cuts_a_long_text_and_folds_both_spellings_alike() {
    let s = start("fold").await;
    let long = "é".repeat(70_000);
    op(
        &s,
        "/_test/parcels",
        &format!("{{\"code\":\"long\",\"place\":\"{long}\"}}"),
    )
    .await;
    for (code, place) in [
        ("pre", "Vi\u{1ec7}t"),
        ("dec", "Vie\u{323}\u{302}t"),
        ("cyr", "\u{439}\u{457}"),
        ("lig", "\u{fb01}n \u{ff21}\u{ff42}"),
    ] {
        op(
            &s,
            "/_test/parcels",
            &format!("{{\"code\":\"{code}\",\"place\":\"{place}\"}}"),
        )
        .await;
    }
    let list = send(s.port, "GET", "/api/places", &[], "").await;
    assert_eq!(list.status, 200, "{}", &list.body[..list.body.len().min(300)]);
    let key = |code: &str| {
        let at = list.body.find(&format!("\"code\":\"{code}\",\"k\":\"")).unwrap() + code.len() + 15;
        list.body[at..].split('"').next().unwrap().to_string()
    };
    assert_eq!((key("pre"), key("dec")), ("viet".to_string(), "viet".to_string()));
    assert_eq!(key("cyr"), "\u{438}\u{456}");
    assert_eq!(key("lig"), "fin ab");
    let cut = key("long");
    assert!(cut.len() == 65_536 && cut.bytes().all(|b| b == b'e'), "{}", cut.len());
}

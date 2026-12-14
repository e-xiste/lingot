//! Rapport n° 68 (14 décembre 2026), de bout en bout par HTTP.
//!
//! M1 : l'attaque du rapport (un compte range le dossier d'un autre sous son
//! client par `attach`, `unscoped (cases)`, puis s'en fait le référent par
//! `my_client(client_ref)`) ne se sert plus : la source est refusée à la
//! vérification. L'application corrigée comme l'erreur le propose est
//! servie, et l'attaque rejouée y est refusée.
//!
//! M2 : les comptes d'une même adresse partagent un budget de carburant
//! pour leurs lectures de vues ; un compte neuf de l'adresse épuisée est
//! refusé à sa première lecture, une autre adresse est servie. m6 :
//! `Retry-After` dit le délai réel, pas toujours 60.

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
    fn text_of(&self, id: &str) -> Option<String> {
        let at = self.body.find(&format!(" id=\"{id}\">"))?;
        let rest = &self.body[at..];
        Some(rest[rest.find('>')? + 1..].split('<').next()?.to_string())
    }
    fn hidden(&self, name: &str) -> String {
        let key = format!("name=\"{name}\" value=\"");
        let at = self.body.find(&key).unwrap_or_else(|| panic!("no field {name}")) + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
}

/// Une requête venue de l'adresse `from` (`proxies = 1`).
async fn send(port: u16, from: &str, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\nx-forwarded-for: {from}\r\n"
    );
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

const JSON: (&str, &str) = ("content-type", "application/json");
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");
const HOME: &str = "192.0.2.10";

const TOML: &str = "name = \"r68\"\n[server]\nport = 8080\nproxies = 1\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "settings.html",
        "{{#if request.result.token}}<code id=\"t\">{{request.result.token}}</code>{{/if}}<form lingot-action=\"auth_create_token\" lingot-then=\"/settings\"><input name=\"label\"><button>ok</button></form>",
    ),
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/settings\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
];

const PAGES: &str = "
page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
view me() returns one as select u.id from auth_user u where u.id = session.user_id;
policy me: authenticated;
page \"/settings\" () load me = me() render \"settings.html\";
";

/// Les tables et les actions du testeur (`essais/testeur-68/g1`), sans
/// `attach`.
const CASES: &str = "
table clients (id id primary key, user_id id not null default session.user_id references auth_user(id) on delete cascade, name text not null);
table cases (id id primary key, client_ref id references clients(id) on delete set null, staff_id id references auth_user(id) on delete set null, title text not null);
action new_client(name text) as begin insert into clients (name) values (:name); end;
policy new_client: authenticated;
action open_case(title text) as begin insert into cases (staff_id, title) values (session.user_id, :title); end;
policy open_case: authenticated;
predicate my_client(client id) as exists (select 1 from clients c where c.id = :client and c.user_id = session.user_id);
predicate manages(case_id id) as exists (select 1 from cases c where c.id = :case_id and c.staff_id = session.user_id);
action rename_case(case_id id, title text) as begin update cases set title = :title where id = :case_id; end;
policy rename_case: manages(:case_id);
action promote(case_id id) as begin update cases set staff_id = session.user_id where id = :case_id and my_client(client_ref); end;
policy promote: authenticated;
view my_clients() as select c.id from clients c where c.user_id = session.user_id order by c.id limit 10;
policy my_clients: authenticated;
view my_cases() as select c.id, c.title from cases c where c.staff_id = session.user_id order by c.id limit 10;
policy my_cases: authenticated;
expose action new_client as post \"/api/clients\";
expose action open_case as post \"/api/cases\";
expose action rename_case as post \"/api/rename\";
expose action attach as post \"/api/attach\";
expose action promote as post \"/api/promote\";
expose view my_clients as get \"/api/clients\";
expose view my_cases as get \"/api/cases\";
";

/// `attach` du testeur : la référence posée sous `unscoped (cases)`.
const ATTACH_FREE: &str = "
action attach(case_id id, client id) as begin check my_client(:client) else 'no'; update cases set client_ref = :client where id = :case_id; end;
policy attach: authenticated unscoped (cases);
";

/// `attach` corrigée comme E0305 le propose : la règle contrôle la ligne de
/// `cases`, et `cases` sort de `unscoped`.
const ATTACH_HELD: &str = "
action attach(case_id id, client id) as begin update cases set client_ref = :client where id = :case_id; end;
policy attach: manages(:case_id) and my_client(:client);
";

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

fn dir_of(name: &str, toml: &str, src: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-web-r68-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("ext")).unwrap();
    std::fs::write(dir.join("lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app.lingot"), src).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../lingot-ext/fixtures/lignes.wasm"),
        dir.join("ext/lignes.wasm"),
    )
    .unwrap();
    dir
}

async fn start(name: &str, toml: &str, src: &str) -> Served {
    let dir = dir_of(name, toml, src);
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::new(store, program, None, false).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
}

/// Un vrai compte, inscrit par le formulaire depuis l'adresse `from` :
/// l'en-tête `Authorization` d'un jeton d'API.
async fn account(port: u16, from: &str, name: &str) -> String {
    let shown = send(port, from, "GET", "/signup", &[], "").await;
    assert_eq!(shown.status, 200, "{}", shown.head);
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").expect("anonymous cookie"));
    let body = format!(
        "_csrf={}&_back=%2Fsignup&email={name}%40example.org&password=motdepasse",
        shown.hidden("_csrf")
    );
    let r = send(
        port,
        from,
        "POST",
        "/_action/auth_signup",
        &[FORM, ("cookie", &anon)],
        &body,
    )
    .await;
    let session = format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    );
    let shown = send(port, from, "GET", "/settings", &[("cookie", &session)], "").await;
    assert_eq!(shown.status, 200, "{}", shown.head);
    let body = format!("_csrf={}&_back=%2Fsettings&label=api", shown.hidden("_csrf"));
    let made = send(
        port,
        from,
        "POST",
        "/_action/auth_create_token",
        &[FORM, ("cookie", &session)],
        &body,
    )
    .await;
    assert_eq!(made.status, 303, "{}", made.head);
    let flash = format!("{session}; lingot_flash={}", made.cookie("lingot_flash").unwrap());
    let shown = send(port, from, "GET", "/settings", &[("cookie", &flash)], "").await;
    format!("Bearer {}", shown.text_of("t").expect("a token"))
}

async fn post(port: u16, bearer: &str, path: &str, body: &str) -> Resp {
    send(port, HOME, "POST", path, &[JSON, ("authorization", bearer)], body).await
}

async fn get(port: u16, from: &str, bearer: &str, path: &str) -> Resp {
    send(port, from, "GET", path, &[("authorization", bearer)], "").await
}

fn id_of(body: &str) -> u64 {
    body.split("\"id\":")
        .nth(1)
        .unwrap_or_else(|| panic!("{body}"))
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap()
}

#[test]
fn the_attack_of_the_report_does_not_reach_a_server() {
    // `essais/testeur-68/g1` : avant, `lingot check` rendait `ok` et, à
    // l'exécution, `mallory` devenait référente du dossier d'`alice`
    // (l'ancienne référente recevait 403). La source ne se charge plus.
    let dir = dir_of("attack", TOML, &format!("{CASES}{ATTACH_FREE}{PAGES}"));
    let err = match lingot_web::load_program(&dir) {
        Ok(_) => panic!("the attack still compiles"),
        Err(e) => e.to_string(),
    };
    let _ = std::fs::remove_dir_all(&dir);
    assert!(err.contains("E0305"), "{err}");
    assert!(err.contains("action `promote`"), "{err}");
    assert!(err.contains("`attach` does so under `unscoped (cases)`"), "{err}");
    assert!(
        err.contains("make the policy of `attach` control the row of `cases` it updates"),
        "{err}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_attack_replayed_on_the_corrected_application_is_refused() {
    let s = start("held", TOML, &format!("{CASES}{ATTACH_HELD}{PAGES}")).await;
    let alice = account(s.port, HOME, "alice").await;
    let mallory = account(s.port, HOME, "mallory").await;
    let opened = post(s.port, &alice, "/api/cases", "{\"title\":\"A\"}").await;
    assert_eq!(opened.status, 200, "{}{}", opened.head, opened.body);
    let case = id_of(&get(s.port, HOME, &alice, "/api/cases").await.body);
    // Les trois pas de l'attaque.
    let made = post(s.port, &mallory, "/api/clients", "{\"name\":\"M\"}").await;
    assert_eq!(made.status, 200, "{}", made.body);
    let client = id_of(&get(s.port, HOME, &mallory, "/api/clients").await.body);
    let attach = format!("{{\"case_id\":{case},\"client\":{client}}}");
    let r = post(s.port, &mallory, "/api/attach", &attach).await;
    assert_eq!(r.status, 403, "attach: {}", r.body);
    let r = post(s.port, &mallory, "/api/promote", &format!("{{\"case_id\":{case}}}")).await;
    assert_ne!(r.status, 500, "promote: {}", r.body);
    let rename = format!("{{\"case_id\":{case},\"title\":\"pwned\"}}");
    let r = post(s.port, &mallory, "/api/rename", &rename).await;
    assert_eq!(r.status, 403, "rename: {}", r.body);
    // Le dossier est resté à sa référente, intact.
    assert!(!get(s.port, HOME, &mallory, "/api/cases").await.body.contains("\"id\""));
    let mine = get(s.port, HOME, &alice, "/api/cases").await.body;
    assert!(mine.contains("\"title\":\"A\""), "{mine}");
    let rename = format!("{{\"case_id\":{case},\"title\":\"B\"}}");
    assert_eq!(post(s.port, &alice, "/api/rename", &rename).await.status, 200);
    // Et la référente range toujours son dossier sous son propre client.
    assert_eq!(
        post(s.port, &alice, "/api/clients", "{\"name\":\"C\"}").await.status,
        200
    );
    let own = id_of(&get(s.port, HOME, &alice, "/api/clients").await.body);
    let attach = format!("{{\"case_id\":{case},\"client\":{own}}}");
    assert_eq!(post(s.port, &alice, "/api/attach", &attach).await.status, 200);
}

/// Vingt lignes, deux appels par ligne : environ 500 000 unités la lecture.
const ITEMS: &str = "
table items (id id primary key, n int not null, cents int not null);
extern function twice(n int) returns int from \"lignes.wasm\";
extern function amount(cents int, currency text) returns text from \"lignes.wasm\";
view listed() as
  select i.id, i.n, twice(i.n) as double, amount(i.cents, 'EUR') as price
  from items i order by i.id page 20 scan (items);
policy listed: authenticated;
view plain() as select i.id, i.n from items i order by i.id limit 5 scan (items);
policy plain: authenticated;
action seed() as begin
  insert into items (n, cents) select g.value, g.value * 1234567 from generate_series(1, 40) g;
end;
policy seed: authenticated;
expose view listed as get \"/api/items\";
expose view plain as get \"/api/plain\";
expose action seed as post \"/api/seed\";
";

fn retry_after(r: &Resp) -> u64 {
    r.header("retry-after")
        .unwrap_or_else(|| panic!("no Retry-After: {}", r.head))
        .parse()
        .unwrap_or_else(|_| panic!("{}", r.head))
}

/// Les lectures servies au compte avant son premier refus (30 au plus).
async fn served(port: u16, from: &str, bearer: &str) -> (u32, Option<Resp>) {
    for n in 0..30 {
        let r = get(port, from, bearer, "/api/items").await;
        if r.status != 200 {
            return (n, Some(r));
        }
    }
    (30, None)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_accounts_of_one_address_share_a_budget_for_their_reads() {
    // Un compte : 4 budgets d'un million d'unités par minute. Son adresse :
    // 6 budgets, tous comptes confondus.
    let toml = format!("{TOML}[extensions]\nfuel = 1000000\nbudgets_per_minute = 4\naddress_budgets_per_minute = 6\n");
    let s = start("address", &toml, &format!("{ITEMS}{PAGES}")).await;
    let office = "198.51.100.7";
    let first = account(s.port, office, "a1").await;
    assert_eq!(post(s.port, &first, "/api/seed", "{}").await.status, 200);
    // Le premier compte épuise sa part : refusé pour la minute, `Retry-After`
    // dit ce qu'il en reste.
    let (n1, refused) = served(s.port, office, &first).await;
    let refused = refused.expect("the first account is never refused");
    assert!(n1 >= 4, "{n1} reads served");
    assert_eq!(refused.status, 429, "{}", refused.body);
    assert_eq!(refused.body, "{\"error\":{\"code\":\"extension_rate_limited\"}}");
    assert!((1..=60).contains(&retry_after(&refused)), "{}", refused.head);
    // Le deuxième compte de l'adresse n'a que le reste du compte de
    // l'adresse : moins que le premier.
    let second = account(s.port, office, "a2").await;
    let (n2, refused) = served(s.port, office, &second).await;
    let refused = refused.expect("the second account is never refused");
    assert!(
        n2 >= 1 && n2 < n1,
        "{n2} reads served to the second account, {n1} to the first"
    );
    assert_eq!(refused.status, 429);
    // Un compte neuf de la même adresse : refusé à sa première lecture.
    // Avant, chaque compte neuf rouvrait un budget entier.
    let third = account(s.port, office, "a3").await;
    let r = get(s.port, office, &third, "/api/items").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (429, "{\"error\":{\"code\":\"extension_rate_limited\"}}")
    );
    assert!((1..=60).contains(&retry_after(&r)), "{}", r.head);
    // Il lit toujours ce qui n'appelle aucun module.
    assert_eq!(get(s.port, office, &third, "/api/plain").await.status, 200);
    // Un compte d'une autre adresse n'a rien perdu, et ce même compte venu
    // d'ailleurs est servi : c'est l'adresse qui est épuisée, pas lui.
    let other = account(s.port, "203.0.113.50", "b1").await;
    assert_eq!(get(s.port, "203.0.113.50", &other, "/api/items").await.status, 200);
    assert_eq!(get(s.port, "203.0.113.60", &third, "/api/items").await.status, 200);
}

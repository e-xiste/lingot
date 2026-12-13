//! Appel d'une fonction d'extension par ligne dans une vue, de bout en bout
//! par HTTP sur un vrai serveur (13 décembre 2026). Un essai par chemin de
//! lecture : page, zone `lingot-live` (ouverture du flux), API, export CSV.
//! Puis les bornes : faute du module sur une ligne, carburant de la lecture,
//! débit de l'appelant. Module des essais :
//! `crates/lingot-ext/fixtures/lignes.wasm`.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// `proxies = 1` : l'adresse du client se lit dans `X-Forwarded-For`, pour
/// jouer deux clients sans compte.
const TOML: &str = "name = \"lignes\"\n[server]\nport = 8080\nproxies = 1\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/l.redb\"\n";

const SOURCE: &str = "
table items (id id primary key, n int not null, cents int not null);

extern function twice(n int) returns int from \"lignes.wasm\";
extern function amount(cents int, currency text) returns text from \"lignes.wasm\";
extern function boom(n int) returns int from \"lignes.wasm\";

view listed() as
  select i.id, i.n, twice(i.n) as double, amount(i.cents, 'EUR') as price
  from items i order by i.id page 20 scan (items);
view fragile() as
  select i.id, boom(i.n) as b from items i order by i.id limit 100 scan (items);
view plain() as
  select i.id, i.n from items i order by i.id limit 5 scan (items);
action seed(first int, last int) as
begin
  insert into items (n, cents)
    select g.value, g.value * 1234567 from generate_series(:first, :last) g;
end;
policy listed: public;
policy fragile: public;
policy plain: public;
policy seed: public;
expose view listed as get \"/api/items\";
expose view fragile as get \"/api/fragile\";
expose view plain as get \"/api/plain\";
expose action seed as post \"/api/seed\";
download \"/exports/items.csv\" () from listed() as csv;
page \"/login\" () render \"login.html\";
page \"/\" () load items = listed() render \"home.html\";
page \"/fragile\" () load items = fragile() render \"fragile.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";
const HOME: &str = "<!doctype html><html lang=\"en\"><head><title>Items</title></head><body><h1>Items</h1>\
<ul lingot-live>{{#each items.rows as i}}<li>{{i.n}}: {{i.double}}, {{i.price}}</li>{{/each}}</ul></body></html>";
const FRAGILE: &str = "<!doctype html><html lang=\"en\"><head><title>Fragile</title></head><body><h1>Fragile</h1>\
<ul>{{#each items.rows as i}}<li>{{i.b}}</li>{{/each}}</ul></body></html>";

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

async fn start(name: &str, extensions: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-extv-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("ext")).unwrap();
    std::fs::write(dir.join("lingot.toml"), format!("{TOML}{extensions}")).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("templates/login.html"), LOGIN).unwrap();
    std::fs::write(dir.join("templates/home.html"), HOME).unwrap();
    std::fs::write(dir.join("templates/fragile.html"), FRAGILE).unwrap();
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../lingot-ext/fixtures/lignes.wasm"),
        dir.join("ext/lignes.wasm"),
    )
    .unwrap();
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 64 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
}

/// Une requête du client `who` ; rend le statut, les en-têtes et le corps
/// (les morceaux d'une réponse en flux recollés).
async fn send_as(port: u16, who: &str, method: &str, path: &str, body: &str) -> (u16, String, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\nx-forwarded-for: {who}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        dechunk(body)
    } else {
        body.to_string()
    };
    (head[9..12].parse().unwrap(), head.to_string(), body)
}

fn dechunk(mut body: &str) -> String {
    let mut out = String::new();
    while let Some((size, rest)) = body.split_once("\r\n") {
        let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
        if n == 0 || rest.len() < n {
            break;
        }
        out.push_str(&rest[..n]);
        body = rest[n..].trim_start_matches("\r\n");
    }
    out
}

async fn send(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let (status, _, body) = send_as(port, "192.0.2.1", method, path, body).await;
    (status, body)
}

async fn seed(port: u16, first: i64, last: i64) {
    let body = format!("{{\"first\":{first},\"last\":{last}}}");
    let got = send(port, "POST", "/api/seed", &body).await;
    assert_eq!(got.0, 200, "{}", got.1);
}

/// Page, API et export CSV rendent la colonne calculée par le module ; une
/// page de 20 lignes sur 2 500 fait 40 appels, pas 5 000.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_page_an_api_route_and_a_csv_export_render_the_computed_columns() {
    let s = start("paths", "").await;
    for k in 0..3 {
        seed(s.port, k * 1000 + 1, (k * 1000 + 1000).min(2500)).await;
    }
    // La page.
    let (status, html) = send(s.port, "GET", "/", "").await;
    assert_eq!(status, 200, "{html}");
    assert!(html.contains("<li>1: 2, 12 345,67 EUR</li>"), "{html}");
    assert!(html.contains("<li>20: 40, 246 913,40 EUR</li>"), "{html}");
    assert_eq!(html.matches("<li>").count(), 20);
    // L'API, et sa page suivante par curseur.
    let (status, json) = send(s.port, "GET", "/api/items", "").await;
    assert_eq!(status, 200, "{json}");
    assert!(
        json.contains("\"n\":1,\"double\":2,\"price\":\"12 345,67 EUR\""),
        "{json}"
    );
    let cursor = json.split("\"next_cursor\":\"").nth(1).unwrap().split('"').next().unwrap();
    let (status, next) = send(s.port, "GET", &format!("/api/items?cursor={cursor}"), "").await;
    assert_eq!(status, 200, "{next}");
    assert!(next.contains("\"n\":21,\"double\":42,"), "{next}");
    // L'export : toutes les lignes, en trois paquets de mille au plus, un
    // appel par ligne et par colonne calculée.
    let (status, head, csv) = send_as(s.port, "192.0.2.1", "GET", "/exports/items.csv", "").await;
    assert_eq!(status, 200, "{head}\n{csv}");
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 2501, "{}", &csv[..200.min(csv.len())]);
    assert_eq!(lines[0].trim_start_matches('\u{feff}'), "id,n,double,price");
    assert!(lines[1].ends_with(",1,2,\"12 345,67 EUR\""), "{}", lines[1]);
    assert!(lines[2500].ends_with(",2500,5000,\"30 864 175,00 EUR\""), "{}", lines[2500]);
}

/// Une zone `lingot-live` : la page est rejouée par sa route ordinaire, et
/// le flux ne s'ouvre qu'après le jugement de la page, appels compris.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_live_zone_opens_its_stream_on_a_page_that_calls_a_module() {
    let s = start("live", "").await;
    seed(s.port, 1, 30).await;
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", s.port)).await.unwrap();
    let req = format!(
        "GET /_lingot/live?page=/ HTTP/1.1\r\nhost: localhost:{}\r\nx-forwarded-for: 192.0.2.9\r\naccept: text/event-stream\r\n\r\n",
        s.port
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut buf = vec![0u8; 512];
    let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buf))
        .await
        .unwrap()
        .unwrap();
    let head = String::from_utf8_lossy(&buf[..n]).to_string();
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert!(head.to_ascii_lowercase().contains("text/event-stream"), "{head}");
    // Une écriture, puis la page relue : la zone porte la ligne nouvelle,
    // calculée par le module.
    seed(s.port, 31, 31).await;
    let (_, html) = send(s.port, "GET", "/", "").await;
    assert!(html.contains("<ul lingot-live"), "{html}");
    assert!(html.contains("<li>20: 40, 246 913,40 EUR</li>"), "{html}");
}

/// Une faute du module sur une ligne : la lecture entière échoue, avec un
/// code, sur chaque chemin ; les autres vues répondent toujours.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_fault_on_one_row_fails_the_read_with_a_named_error_on_every_path() {
    let s = start("fault", "").await;
    seed(s.port, 1, 12).await;
    let (status, json) = send(s.port, "GET", "/api/fragile", "").await;
    assert_eq!(status, 200, "{json}");
    assert_eq!(json.matches("\"b\":").count(), 12);
    // La treizième ligne fait paniquer le module.
    seed(s.port, 13, 13).await;
    assert_eq!(
        send(s.port, "GET", "/api/fragile", "").await,
        (500, "{\"error\":{\"code\":\"extension_failed\"}}".into())
    );
    let (status, head, html) = send_as(s.port, "192.0.2.1", "GET", "/fragile", "").await;
    assert_eq!(status, 500, "{html}");
    assert!(!html.contains("<li>"), "no partial page: {html}");
    assert!(head.contains("extension_failed") || html.contains("extension_failed"), "{head}\n{html}");
    // Les autres vues répondent.
    assert_eq!(send(s.port, "GET", "/api/plain", "").await.0, 200);
    assert_eq!(send(s.port, "GET", "/", "").await.0, 200);
}

/// Le carburant d'une lecture : au plancher (100 000 unités), une page de
/// 20 lignes à deux appels le dépasse. `too_costly`, jamais une page
/// partielle ; relevé par déclaration, la même page répond.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_fuel_of_a_read_gives_too_costly_and_is_raised_by_declaration() {
    let low = start("low", "[extensions]\nview_fuel = 100000\n").await;
    seed(low.port, 1, 3).await;
    assert_eq!(send(low.port, "GET", "/api/items", "").await.0, 200);
    seed(low.port, 4, 40).await;
    assert_eq!(
        send(low.port, "GET", "/api/items", "").await,
        (400, "{\"error\":{\"code\":\"too_costly\"}}".into())
    );
    let (status, html) = send(low.port, "GET", "/", "").await;
    assert_eq!(status, 400, "{html}");
    assert!(!html.contains("<li>"), "no partial page: {html}");
    // L'export a sa propre borne, `fuel` pour tous ses paquets : il passe.
    let (status, _, csv) = send_as(low.port, "192.0.2.1", "GET", "/exports/items.csv", "").await;
    assert_eq!(status, 200, "an export runs under `fuel`, not `view_fuel`: {csv}");
    assert_eq!(csv.lines().count(), 41);
    assert_eq!(send(low.port, "GET", "/api/plain", "").await.0, 200);
    drop(low);
    // `fuel` au plancher (un million d'unités) : l'export de 200 lignes le
    // dépasse dans son premier paquet. Refusé avant le premier octet, avec
    // son statut et son code ; la page, elle, tient dans `view_fuel`.
    let tight = start("tight", "[extensions]\nfuel = 1000000\nbudgets_per_minute = 1000\n").await;
    seed(tight.port, 1, 200).await;
    let (status, _, body) = send_as(tight.port, "192.0.2.1", "GET", "/exports/items.csv", "").await;
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("too_costly") && !body.contains("EUR"), "{body}");
    assert_eq!(send(tight.port, "GET", "/", "").await.0, 200);
    drop(tight);
    let raised = start("raised", "[extensions]\nview_fuel = 1000000\n").await;
    seed(raised.port, 1, 40).await;
    assert_eq!(send(raised.port, "GET", "/api/items", "").await.0, 200);
    assert_eq!(send(raised.port, "GET", "/", "").await.0, 200);
}

/// Le débit par appelant : une page rafraîchie en boucle dépense le compte
/// de son client et reçoit 429 ; un autre client lit la même page, et le
/// premier lit toujours les vues qui n'appellent aucun module.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_caller_that_loops_on_a_page_spends_its_own_share_only() {
    // Dix budgets d'un million d'unités par minute : une vingtaine de pages
    // de 20 lignes à deux appels (500 000 unités la page, environ).
    let s = start("share", "[extensions]\nbudgets_per_minute = 10\nfuel = 1000000\n").await;
    seed(s.port, 1, 40).await;
    let greedy = "198.51.100.7";
    let (mut served, mut refused) = (0, 0);
    for _ in 0..200 {
        let (status, _, body) = send_as(s.port, greedy, "GET", "/", "").await;
        match status {
            200 => {
                assert_eq!(refused, 0, "once refused, refused for the minute");
                served += 1;
            }
            429 => {
                assert!(!body.contains("<li>"), "{body}");
                refused += 1;
            }
            other => panic!("{other}: {body}"),
        }
    }
    assert!(served >= 5 && refused >= 100, "{served} served, {refused} refused");
    // L'API du même client : le même compte.
    let (status, _, body) = send_as(s.port, greedy, "GET", "/api/items", "").await;
    assert_eq!(
        (status, body.as_str()),
        (429, "{\"error\":{\"code\":\"extension_rate_limited\"}}")
    );
    // L'export aussi.
    assert_eq!(send_as(s.port, greedy, "GET", "/exports/items.csv", "").await.0, 429);
    // Ce client lit toujours ce qui n'appelle aucun module.
    assert_eq!(send_as(s.port, greedy, "GET", "/api/plain", "").await.0, 200);
    // Un autre client n'a rien perdu.
    let (status, _, html) = send_as(s.port, "203.0.113.50", "GET", "/", "").await;
    assert_eq!(status, 200, "{html}");
    assert_eq!(html.matches("<li>").count(), 20);
    assert_eq!(send_as(s.port, "203.0.113.50", "GET", "/api/items", "").await.0, 200);
}

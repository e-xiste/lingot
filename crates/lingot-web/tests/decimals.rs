//! Le type `decimal(s)` de bout en bout, par HTTP sur un vrai serveur : une
//! petite application « articles » (`price decimal(2)`, `rate decimal(4)`).
//! Création par formulaire, par JSON (chaîne et nombre) et par import CSV,
//! lecture en HTML et en JSON, filtre borné par l'index, tri, pagination par
//! curseur, sommes par groupe, arrondis, refus des entrées mal formées, et
//! relecture à l'identique après un redémarrage.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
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
    /// Ce qui suit `label=` jusqu'au prochain `<`.
    fn shown(&self, label: &str) -> String {
        let key = format!("{label}=");
        let at = self
            .body
            .find(&key)
            .unwrap_or_else(|| panic!("no {label} in {}", self.body))
            + key.len();
        self.body[at..].split('<').next().unwrap().to_string()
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
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

const TOML: &str = "name = \"articles\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/articles.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table articles (
  id id primary key,
  category text not null,
  name text not null,
  price decimal(2) not null,
  rate decimal(4) not null default 0.2,
  stock int not null default 1,
  unique (name)
);

-- Liste par prix : filtre borné par l'index, pagination par curseur.
view by_price(lo decimal(2) = -1000000, hi decimal(2) = 1000000) as
  select a.id, a.name, a.price, a.rate,
         round(a.price * a.rate, 2) as tax,
         round(a.price * (1 + a.rate), 2) as gross,
         a.price * a.stock as value
  from articles a
  where a.price between :lo and :hi
  order by a.price, a.id page 3 scan (articles);
policy by_price: public;
expose view by_price as get \"/api/articles\";

view at_price(price decimal(2)) as
  select a.id, a.name from articles a where a.price = :price order by a.id limit 50;
policy at_price: public;
expose view at_price as get \"/api/price/{price}\";

view totals() as
  select a.category, sum(a.price) as total, count(*) as n,
         min(a.price) as cheapest, max(a.price) as dearest,
         round(sum(a.price) / count(*), 2) as mean,
         round(sum(a.price), 0) as whole
  from articles a
  group by a.category order by a.category limit 100 scan (articles);
policy totals: public;
expose view totals as get \"/api/totals\";

action add_article(category text, name text, price decimal(2), rate decimal(4) = 0.2, stock int = 1) as
begin
  check :price >= 0 else 'negative_price';
  check :rate between 0 and 1 else 'bad_rate';
  let id = insert into articles (category, name, price, rate, stock)
    values (:category, :name, :price, :rate, :stock) returning id;
  return :id as id, :price as price, :rate as rate;
end;
policy add_article: public;
expose action add_article as post \"/api/articles\";

-- Par l'opérateur : déplace un prix, vers le bas aussi.
action raise(id id, by decimal(2)) as
begin
  update articles set price = price + :by where id = :id;
end;
policy raise: operator;
expose action raise as post \"/_test/raise\";

page \"/login\" () render \"login.html\";
-- Rapport n° 26, B2 : un paramètre de page `int` passé à un argument décimal.
page \"/under/{n}\" (n int) load items = by_price(hi => :n) render \"under.html\";
page \"/\" (lo decimal(2) = -1000000, hi decimal(2) = 1000000, cursor text = null)
  load items = by_price(lo => :lo, hi => :hi, cursor => :cursor)
  load totals = totals()
  render \"home.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "under.html",
        "<ul>{{#each items.rows as a}}<li>{{a.name}} {{a.price}}</li>{{/each}}</ul>",
    ),
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "home.html",
        "<ul>{{#each items.rows as a}}<li>{{a.name}} {{a.price}} {{a.rate}} {{a.tax}} {{a.gross}} {{a.value}}{{#if a.price == 0}} free{{/if}}{{#if a.price == '9.99'}} deal{{/if}}</li>{{/each}}</ul><p>next={{items.next_cursor}}</p><ol>{{#each totals.rows as t}}<li>{{t.category}} {{t.total}} {{t.n}} {{t.mean}} {{t.whole}}</li>{{/each}}</ol><form lingot-action=\"add_article\"><input name=\"category\"><input name=\"name\"><input name=\"price\" value=\"{{params.lo}}\"><input name=\"rate\"><input name=\"stock\"><button>ok</button></form><p>error={{request.error}}</p>",
    ),
];

struct Served {
    port: u16,
    app: Arc<App>,
    store: Arc<Store>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Served {
    /// Arrête le serveur et rend la base : le magasin est fermé au retour.
    async fn stop(self) {
        self.server.abort();
        let _ = self.server.await;
        drop(self.app);
        for _ in 0..500 {
            if Arc::strong_count(&self.store) == 1 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the store is still in use");
    }
}

fn case_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-web-decimals-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    dir
}

/// Sert l'application du dossier, sur la base qui s'y trouve déjà ou sur une
/// base neuve.
async fn serve(dir: &Path) -> Served {
    let program = lingot_web::load_program(dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store.clone(), program, None, true, Some(SECRET.to_string())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served {
        port,
        app,
        store,
        server,
    }
}

/// Importe un fichier `articles.csv` dans la base servie.
fn import(s: &Served, dir: &Path, name: &str, csv: &str) -> Result<(), String> {
    let program = lingot_web::load_program(dir).unwrap();
    let folder = dir.join(name);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("articles.csv"), csv).unwrap();
    lingot_store::import::import_dir(&s.store, &program.schema, &folder, &|p: &[String]| p.to_vec())
        .map(|_| ())
        .map_err(|e| e.0)
}

/// Les éléments `<li>` d'une liste (`<ul>` ou `<ol>`) d'une page.
fn items(r: &Resp, list: &str) -> Vec<String> {
    let open = format!("<{list}>");
    let close = format!("</{list}>");
    let inner = r
        .body
        .split(&open)
        .nth(1)
        .unwrap_or("")
        .split(&close)
        .next()
        .unwrap_or("");
    inner
        .split("<li>")
        .skip(1)
        .map(|s| s.split("</li>").next().unwrap().to_string())
        .collect()
}

/// Crée un article par l'API ; rend la réponse.
async fn add(port: u16, json: &str) -> Resp {
    send(port, "POST", "/api/articles", &[JSON], json).await
}

/// Toutes les pages de `/api/articles`, en suivant le curseur : les lignes
/// JSON telles que rendues, dans l'ordre, et le nombre de pages.
async fn all_pages(port: u16, query: &str) -> (Vec<String>, usize) {
    let mut rows = Vec::new();
    let mut pages = 0;
    let mut cursor: Option<String> = None;
    loop {
        let mut path = format!("/api/articles?{query}");
        if let Some(c) = &cursor {
            path.push_str(&format!("&cursor={c}"));
        }
        let r = send(port, "GET", &path, &[], "").await;
        assert_eq!(r.status, 200, "{path}: {}", r.body);
        pages += 1;
        let (list, rest) = r.body.split_once("],\"next_cursor\":").unwrap();
        let list = list.strip_prefix("{\"rows\":[").unwrap();
        let page: Vec<String> = if list.is_empty() {
            Vec::new()
        } else {
            list.split("},{")
                .map(|x| x.trim_matches(|c| c == '{' || c == '}').to_string())
                .collect()
        };
        assert!(page.len() <= 3, "{}", r.body);
        rows.extend(page);
        match rest.trim_end_matches('}') {
            "null" => return (rows, pages),
            c => cursor = Some(c.trim_matches('"').to_string()),
        }
        assert!(pages < 20);
    }
}

fn invalid(param: &str, expected: &str) -> String {
    format!("{{\"error\":{{\"code\":\"invalid_param\",\"param\":\"{param}\",\"expected\":\"{expected}\"}}}}")
}

const PRICE: &str = "decimal(2): digits, then optionally a point and 1 to 2 digit(s), like 12.50; no exponent, space, comma or thousands separator";
const RATE: &str = "decimal(4): digits, then optionally a point and 1 to 4 digit(s), like 12.50; no exponent, space, comma or thousands separator";

/// Ce que `/api/articles` rend une fois le jeu de données monté, dans
/// l'ordre du prix.
const EXPECTED: [&str; 9] = [
    "\"id\":9,\"name\":\"Loan-b\",\"price\":\"-0.25\",\"rate\":\"0.1000\",\"tax\":\"-0.03\",\"gross\":\"-0.28\",\"value\":\"-0.25\"",
    "\"id\":3,\"name\":\"Tea\",\"price\":\"-0.05\",\"rate\":\"0.2000\",\"tax\":\"-0.01\",\"gross\":\"-0.06\",\"value\":\"-0.50\"",
    "\"id\":8,\"name\":\"Loan-a\",\"price\":\"-0.02\",\"rate\":\"0.2000\",\"tax\":\"0.00\",\"gross\":\"-0.02\",\"value\":\"-0.02\"",
    "\"id\":6,\"name\":\"Nail\",\"price\":\"0.25\",\"rate\":\"0.1000\",\"tax\":\"0.03\",\"gross\":\"0.28\",\"value\":\"25.00\"",
    "\"id\":4,\"name\":\"Jam\",\"price\":\"3.50\",\"rate\":\"0.2000\",\"tax\":\"0.70\",\"gross\":\"4.20\",\"value\":\"14.00\"",
    "\"id\":7,\"name\":\"Drill\",\"price\":\"7.00\",\"rate\":\"0.0001\",\"tax\":\"0.00\",\"gross\":\"7.00\",\"value\":\"21.00\"",
    "\"id\":2,\"name\":\"Novel\",\"price\":\"9.99\",\"rate\":\"0.0550\",\"tax\":\"0.55\",\"gross\":\"10.54\",\"value\":\"9.99\"",
    "\"id\":1,\"name\":\"Atlas\",\"price\":\"12.50\",\"rate\":\"0.0550\",\"tax\":\"0.69\",\"gross\":\"13.19\",\"value\":\"25.00\"",
    "\"id\":5,\"name\":\"Saw\",\"price\":\"25.00\",\"rate\":\"0.2000\",\"tax\":\"5.00\",\"gross\":\"30.00\",\"value\":\"25.00\"",
];

const TOTALS: &str = "{\"rows\":[\
{\"category\":\"books\",\"total\":\"22.49\",\"n\":2,\"cheapest\":\"9.99\",\"dearest\":\"12.50\",\"mean\":\"11.25\",\"whole\":22},\
{\"category\":\"debt\",\"total\":\"-0.27\",\"n\":2,\"cheapest\":\"-0.25\",\"dearest\":\"-0.02\",\"mean\":\"-0.14\",\"whole\":0},\
{\"category\":\"food\",\"total\":\"3.45\",\"n\":2,\"cheapest\":\"-0.05\",\"dearest\":\"3.50\",\"mean\":\"1.73\",\"whole\":3},\
{\"category\":\"tools\",\"total\":\"32.25\",\"n\":3,\"cheapest\":\"0.25\",\"dearest\":\"25.00\",\"mean\":\"10.75\",\"whole\":32}\
],\"next_cursor\":null}";

/// Monte le jeu de données : trois articles par CSV, un par formulaire, cinq
/// par JSON, puis trois prix déplacés par l'opérateur.
async fn seed(s: &Served, dir: &Path) {
    let port = s.port;
    // Import CSV : toutes les décimales, ou moins.
    import(
        s,
        dir,
        "ok",
        "id,category,name,price,rate,stock\n1,books,Atlas,12.50,0.055,2\n2,books,Novel,9.99,0.0550,1\n3,food,Tea,0.05,0.2,10\n",
    )
    .unwrap();

    // Formulaire : `3.5` vaut `3.50`.
    let page = send(port, "GET", "/", &[], "").await;
    assert_eq!(page.status, 200, "{}", page.body);
    let anon = format!("lingot_anon={}", page.cookie("lingot_anon").unwrap());
    let body = format!(
        "_csrf={}&_back=%2F&category=food&name=Jam&price=3.5&rate=0.2&stock=4",
        page.hidden("_csrf")
    );
    let done = send(port, "POST", "/_action/add_article", &[FORM, ("cookie", &anon)], &body).await;
    assert_eq!(done.status, 303, "{} {}", done.head, done.body);
    assert_eq!(done.header("location"), Some("/"), "{}", done.head);

    // JSON : une chaîne, un nombre à virgule, un nombre entier. La réponse
    // rend le décimal en chaîne, avec toutes ses décimales.
    let r = add(port, "{\"category\":\"tools\",\"name\":\"Saw\",\"price\":\"25.00\"}").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (200, "{\"id\":5,\"price\":\"25.00\",\"rate\":\"0.2000\"}")
    );
    let r = add(
        port,
        "{\"category\":\"tools\",\"name\":\"Nail\",\"price\":0.25,\"rate\":0.1,\"stock\":100}",
    )
    .await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (200, "{\"id\":6,\"price\":\"0.25\",\"rate\":\"0.1000\"}")
    );
    let r = add(
        port,
        "{\"category\":\"tools\",\"name\":\"Drill\",\"price\":7,\"rate\":\"0.0001\",\"stock\":3}",
    )
    .await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (200, "{\"id\":7,\"price\":\"7.00\",\"rate\":\"0.0001\"}")
    );
    let r = add(port, "{\"category\":\"debt\",\"name\":\"Loan-a\",\"price\":0}").await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = add(
        port,
        "{\"category\":\"debt\",\"name\":\"Loan-b\",\"price\":\"0.00\",\"rate\":\"0.1\"}",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);

    // Un prix nul se reconnaît dans le gabarit, comparé à un nombre entier.
    let free = send(port, "GET", "/?lo=0&hi=0.00", &[], "").await;
    assert_eq!(
        items(&free, "ul"),
        [
            "Loan-a 0.00 0.2000 0.00 0.00 0.00 free",
            "Loan-b 0.00 0.1000 0.00 0.00 0.00 free"
        ]
    );

    // `price = price + :by`, avec un montant négatif.
    for body in [
        "{\"id\":3,\"by\":\"-0.10\"}",
        "{\"id\":8,\"by\":-0.02}",
        "{\"id\":9,\"by\":\"-0.25\"}",
    ] {
        let r = send(port, "POST", "/_test/raise", &[OP, JSON], body).await;
        assert_eq!(r.status, 200, "{body}: {}", r.body);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn articles_are_written_read_filtered_and_summed_exactly() {
    let dir = case_dir("articles");
    let s = serve(&dir).await;
    let port = s.port;
    seed(&s, &dir).await;

    // Lecture JSON : triée par prix, négatifs d'abord, trois par page, le
    // curseur porté par la colonne décimale.
    let (rows, pages) = all_pages(port, "").await;
    assert_eq!(rows, EXPECTED);
    assert_eq!(pages, 3);

    // Filtre `between`, bornes comprises, écrites avec ou sans zéros.
    let (rows, _) = all_pages(port, "lo=9.99&hi=12.5").await;
    assert_eq!(rows, EXPECTED[6..8]);
    let (rows, pages) = all_pages(port, "lo=-0.05&hi=3.50").await;
    assert_eq!(rows, EXPECTED[1..5]);
    assert_eq!(pages, 2);
    let (rows, _) = all_pages(port, "lo=-1&hi=0").await;
    assert_eq!(rows, EXPECTED[0..3]);
    let (rows, _) = all_pages(port, "lo=25.01").await;
    assert!(rows.is_empty());
    let (rows, _) = all_pages(port, "lo=12.51&hi=12.49").await;
    assert!(rows.is_empty());

    // Paramètre de chemin.
    let r = send(port, "GET", "/api/price/9.99", &[], "").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (200, "{\"rows\":[{\"id\":2,\"name\":\"Novel\"}],\"next_cursor\":null}")
    );
    let r = send(port, "GET", "/api/price/-0.05", &[], "").await;
    assert!(r.body.contains("\"name\":\"Tea\""), "{}", r.body);
    let r = send(port, "GET", "/api/price/7", &[], "").await;
    assert!(r.body.contains("\"name\":\"Drill\""), "{}", r.body);

    // Sommes, extrêmes et moyennes par groupe ; `round(x, 0)` est un `int`.
    let r = send(port, "GET", "/api/totals", &[], "").await;
    assert_eq!((r.status, r.body.as_str()), (200, TOTALS));

    // Lecture HTML : le même texte que le JSON, sans guillemets.
    let home = send(port, "GET", "/?lo=0.25&hi=12.50", &[], "").await;
    assert_eq!(home.status, 200, "{}", home.body);
    assert_eq!(
        items(&home, "ul"),
        [
            "Nail 0.25 0.1000 0.03 0.28 25.00",
            "Jam 3.50 0.2000 0.70 4.20 14.00",
            "Drill 7.00 0.0001 0.00 7.00 21.00",
        ]
    );
    assert_eq!(
        items(&home, "ol"),
        [
            "books 22.49 2 11.25 22",
            "debt -0.27 2 -0.14 0",
            "food 3.45 2 1.73 3",
            "tools 32.25 3 10.75 32"
        ]
    );
    // Le paramètre de page relu dans le gabarit : toutes ses décimales.
    assert!(home.body.contains("name=\"price\" value=\"0.25\""), "{}", home.body);
    // La page suivante, par le curseur de la page.
    let next = home.shown("next");
    assert!(!next.is_empty());
    let home = send(port, "GET", &format!("/?lo=0.25&hi=12.50&cursor={next}"), &[], "").await;
    assert_eq!(
        items(&home, "ul"),
        [
            "Novel 9.99 0.0550 0.55 10.54 9.99 deal",
            "Atlas 12.50 0.0550 0.69 13.19 25.00"
        ]
    );
    assert_eq!(home.shown("next"), "");

    // Redémarrage : les valeurs relues sont les mêmes, octet pour octet.
    let before = (
        all_pages(port, "").await,
        send(port, "GET", "/api/totals", &[], "").await.body,
        send(port, "GET", "/?lo=0.25&hi=12.50", &[], "").await.body,
    );
    s.stop().await;
    let s = serve(&dir).await;
    let port = s.port;
    let after = (
        all_pages(port, "").await,
        send(port, "GET", "/api/totals", &[], "").await.body,
        send(port, "GET", "/?lo=0.25&hi=12.50", &[], "").await.body,
    );
    // Seul le jeton anti-CSRF de la page change d'une visite à l'autre.
    let without_csrf = |html: &str| {
        let key = "name=\"_csrf\" value=\"";
        match html.find(key) {
            Some(at) => {
                let end = html[at + key.len()..].find('"').unwrap();
                format!("{}{}", &html[..at], &html[at + key.len() + end..])
            }
            None => html.to_string(),
        }
    };
    assert_eq!(before.0, after.0);
    assert_eq!(before.0.0, EXPECTED);
    assert_eq!(before.1, after.1);
    assert_eq!(without_csrf(&before.2), without_csrf(&after.2));
    // Et l'on écrit encore après : la suite des identifiants continue.
    let r = add(port, "{\"category\":\"tools\",\"name\":\"Glue\",\"price\":\"1.10\"}").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (200, "{\"id\":10,\"price\":\"1.10\",\"rate\":\"0.2000\"}")
    );
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn malformed_decimals_are_refused_never_rounded() {
    let dir = case_dir("refused");
    let s = serve(&dir).await;
    let port = s.port;
    let article = |price: &str| format!("{{\"category\":\"c\",\"name\":\"n\",\"price\":{price}}}");

    // JSON : trois décimales, exposant, virgule, espace, signe `+`, booléen,
    // rien ; en chaîne comme en nombre. Rien n'est arrondi, rien n'est écrit.
    for price in [
        "1.234",
        "\"1.234\"",
        "\"1.230\"",
        "1e2",
        "1.5e1",
        "\"1e2\"",
        "\"1,5\"",
        "\" 1.5\"",
        "\"1.5 \"",
        "\"+1.5\"",
        "\"1 000\"",
        "\"1,000.00\"",
        "\".5\"",
        "\"5.\"",
        "\"\"",
        "\"abc\"",
        "\"0x10\"",
        "true",
        "null",
        "[1.5]",
        "92233720368547758.08",
        "\"92233720368547758.08\"",
        "\"-92233720368547758.09\"",
    ] {
        let r = add(port, &article(price)).await;
        assert_eq!(
            (r.status, r.body.as_str()),
            (
                400,
                invalid("price", &format!("JSON string or number: {PRICE}, required")).as_str()
            ),
            "{price}"
        );
    }
    // L'échelle est celle du paramètre : quatre décimales pour le taux, pas cinq.
    let r = add(
        port,
        "{\"category\":\"c\",\"name\":\"n\",\"price\":1,\"rate\":\"0.12345\"}",
    )
    .await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (400, invalid("rate", &format!("JSON string or number: {RATE}")).as_str())
    );
    // Un décimal ne va pas dans un `int`.
    let r = add(port, "{\"category\":\"c\",\"name\":\"n\",\"price\":1,\"stock\":1.5}").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (400, invalid("stock", "JSON number: int").as_str())
    );
    // Les bornes de 64 bits passent encore ; le calcul qui en sort échoue
    // avec le code d'un débordement d'`int`.
    let r = send(
        port,
        "GET",
        "/api/articles?lo=-92233720368547758.08&hi=92233720368547758.07",
        &[],
        "",
    )
    .await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"rows\":[],\"next_cursor\":null}"));

    // Paramètre de requête et paramètre de chemin.
    for bad in ["1.234", "1e1", "abc", "1,5", "%201.5", "+1.5", ".5", "5."] {
        let r = send(port, "GET", &format!("/api/articles?lo={bad}"), &[], "").await;
        assert_eq!(
            (r.status, r.body.as_str()),
            (400, invalid("lo", PRICE).as_str()),
            "{bad}"
        );
    }
    let r = send(port, "GET", "/api/price/9.999", &[], "").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (400, invalid("price", &format!("{PRICE}, required")).as_str())
    );

    // Formulaire : renvoyé à la page avec le code, rien n'est écrit.
    let page = send(port, "GET", "/", &[], "").await;
    let anon = format!("lingot_anon={}", page.cookie("lingot_anon").unwrap());
    for price in ["3.555", "3%2C50", "1e2", "+3.50"] {
        let body = format!(
            "_csrf={}&_back=%2F&category=c&name=n&price={price}&rate=0.2&stock=1",
            page.hidden("_csrf")
        );
        let done = send(port, "POST", "/_action/add_article", &[FORM, ("cookie", &anon)], &body).await;
        assert_eq!(done.status, 303, "{price}: {} {}", done.head, done.body);
        assert_eq!(done.header("location"), Some("/"), "{price}");
        let flash = format!("{anon}; lingot_flash={}", done.cookie("lingot_flash").unwrap());
        let shown = send(port, "GET", "/", &[("cookie", &flash)], "").await;
        assert_eq!(shown.shown("error"), "invalid_param", "{price}: {}", shown.body);
    }

    // Les `check` de l'action lisent le décimal : codes de l'application.
    let r = add(port, &article("\"-0.01\"")).await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("\"code\":\"negative_price\""), "{}", r.body);
    let r = add(port, "{\"category\":\"c\",\"name\":\"n\",\"price\":1,\"rate\":1.0001}").await;
    assert!(r.body.contains("\"code\":\"bad_rate\""), "{}", r.body);
    // La borne du `check` est comprise.
    let r = add(port, "{\"category\":\"c\",\"name\":\"edge\",\"price\":0,\"rate\":1}").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (200, "{\"id\":1,\"price\":\"0.00\",\"rate\":\"1.0000\"}")
    );

    // Débordement au calcul : le code que rend déjà un `int`.
    let r = add(
        port,
        "{\"category\":\"c\",\"name\":\"huge\",\"price\":\"92233720368547758.07\",\"stock\":2}",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = send(
        port,
        "GET",
        "/api/articles?lo=1000000000&hi=92233720368547758.07",
        &[],
        "",
    )
    .await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("\"code\":\"overflow\""), "{}", r.body);
    let r = send(port, "POST", "/_test/raise", &[OP, JSON], "{\"id\":2,\"by\":\"0.01\"}").await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("\"code\":\"overflow\""), "{}", r.body);

    // Import CSV : une valeur mal formée arrête l'import, sans arrondi.
    for (name, csv) in [
        ("three", "id,category,name,price,rate,stock\n20,c,x,1.234,0.2,1\n"),
        ("comma", "id,category,name,price,rate,stock\n20,c,x,\"1,5\",0.2,1\n"),
        ("exp", "id,category,name,price,rate,stock\n20,c,x,1e2,0.2,1\n"),
        ("rate", "id,category,name,price,rate,stock\n20,c,x,1.5,0.12345,1\n"),
    ] {
        let e = import(&s, &dir, name, csv).unwrap_err();
        assert!(e.contains("articles.csv") || e.contains("line"), "{name}: {e}");
    }
    let (rows, _) = all_pages(port, "hi=1000").await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    s.stop().await;
}

/// Rapport n° 26, B2 et B7 : un paramètre de page `int` est promu vers
/// l'argument décimal d'un `load` (au-delà des 64 bits, `overflow`, comme tout
/// `int` promu) ; un nombre JSON à zéros en tête est un JSON invalide, pour un
/// décimal comme pour un `int`, alors que la chaîne `"00012.50"` reste admise.
#[tokio::test(flavor = "multi_thread")]
async fn page_ints_are_promoted_and_json_numbers_follow_the_rfc() {
    let dir = case_dir("report-26");
    let s = serve(&dir).await;
    let port = s.port;
    for (name, price) in [("a", "\"3.50\""), ("b", "12.5"), ("c", "\"00012.50\"")] {
        let r = add(
            port,
            &format!("{{\"category\":\"c\",\"name\":\"{name}\",\"price\":{price}}}"),
        )
        .await;
        assert_eq!(r.status, 200, "{price}: {}", r.body);
    }
    // B2 : `hi => :n`, `n int` ; 12 vaut 12.00.
    let r = send(port, "GET", "/under/12", &[], "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(items(&r, "ul"), ["a 3.50"]);
    let r = send(port, "GET", "/under/13", &[], "").await;
    assert_eq!(items(&r, "ul"), ["a 3.50", "b 12.50", "c 12.50"]);
    let r = send(port, "GET", "/under/-1", &[], "").await;
    assert_eq!((r.status, items(&r, "ul").len()), (200, 0));
    // La dernière valeur qui tient à l'échelle 2, puis la première qui déborde.
    let r = send(port, "GET", "/under/92233720368547758", &[], "").await;
    assert_eq!((r.status, items(&r, "ul").len()), (200, 3), "{}", r.body);
    for n in ["92233720368547759", "9223372036854775807", "-9223372036854775808"] {
        let r = send(port, "GET", &format!("/under/{n}"), &[], "").await;
        assert_eq!(
            (r.status, r.header("x-lingot-error")),
            (400, Some("overflow")),
            "{n}: {}",
            r.body
        );
    }
    // B7 : zéros en tête dans un nombre JSON.
    for body in [
        "{\"category\":\"c\",\"name\":\"z1\",\"price\":00012.50}",
        "{\"category\":\"c\",\"name\":\"z2\",\"price\":-01.5}",
        "{\"category\":\"c\",\"name\":\"z3\",\"price\":1,\"stock\":007}",
        "{\"category\":\"c\",\"name\":\"z4\",\"price\":1,\"stock\":00}",
    ] {
        let r = add(port, body).await;
        assert_eq!(
            (r.status, r.body.as_str()),
            (400, "{\"error\":{\"code\":\"invalid_json\"}}"),
            "{body}"
        );
    }
    // Un zéro seul, ou devant le point, reste un nombre.
    let r = add(port, "{\"category\":\"c\",\"name\":\"z5\",\"price\":0.5,\"stock\":0}").await;
    assert_eq!(r.status, 200, "{}", r.body);
    s.stop().await;
}

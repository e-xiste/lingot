//! Exports CSV (`download ... as csv`, 8 décembre 2026), de bout en bout :
//! un vrai serveur, de vraies sessions, des lignes importées. Cellules sûres
//! (formules, guillemets, fins de ligne, UTF-8), plusieurs paquets en flux,
//! règle de la vue (anonyme, autre compte, paramètre), `HEAD`, borne
//! `[server] max_export_rows` qui interrompt la réponse, en-têtes traduits
//! et séparateur de la langue.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    head: String,
    /// Le corps tel que reçu (morceaux compris).
    raw: Vec<u8>,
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
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.raw).to_string()
    }
    fn hidden(&self, name: &str) -> String {
        let text = self.text();
        let key = format!("name=\"{name}\" value=\"");
        let at = text.find(&key).unwrap_or_else(|| panic!("no field {name}")) + key.len();
        text[at..].split('"').next().unwrap().to_string()
    }
    fn error(&self) -> Option<&str> {
        self.header("x-lingot-error").map(|e| e.split(';').next().unwrap())
    }
    /// Le corps décodé, et s'il s'est terminé normalement (dernier morceau
    /// de taille nulle, ou longueur annoncée atteinte).
    fn body(&self) -> (Vec<u8>, bool) {
        if self.header("transfer-encoding") != Some("chunked") {
            let n: usize = self.header("content-length").unwrap().parse().unwrap();
            return (self.raw.clone(), self.raw.len() == n);
        }
        let mut out = Vec::new();
        let mut at = 0;
        loop {
            let Some(eol) = self.raw[at..].windows(2).position(|w| w == b"\r\n") else {
                return (out, false);
            };
            let size = usize::from_str_radix(std::str::from_utf8(&self.raw[at..at + eol]).unwrap(), 16).unwrap();
            at += eol + 2;
            if size == 0 {
                return (out, true);
            }
            if self.raw.len() < at + size + 2 {
                out.extend_from_slice(&self.raw[at..]);
                return (out, false);
            }
            out.extend_from_slice(&self.raw[at..at + size]);
            at += size + 2;
        }
    }
}

fn parse(raw: &[u8]) -> Resp {
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..at]).to_string();
    let lowered: Vec<String> = head
        .lines()
        .map(|l| match l.split_once(": ") {
            Some((k, v)) => format!("{}: {v}", k.to_lowercase()),
            None => l.to_string(),
        })
        .collect();
    Resp {
        status: head.get(9..12).and_then(|s| s.parse().ok()).unwrap_or(0),
        head: lowered.join("\n"),
        raw: raw.get(at + 4..).unwrap_or(&[]).to_vec(),
    }
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    if !body.is_empty() {
        req.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    let mut bytes = req.into_bytes();
    bytes.extend_from_slice(body);
    s.write_all(&bytes).await.unwrap();
    let mut raw = Vec::new();
    // Une réponse interrompue ferme la connexion : la lecture s'arrête là.
    let _ = s.read_to_end(&mut raw).await;
    parse(&raw)
}

async fn get(port: u16, path: &str, cookie: Option<&str>) -> Resp {
    match cookie {
        Some(c) => send(port, "GET", path, &[("cookie", c)], b"").await,
        None => send(port, "GET", path, &[], b"").await,
    }
}

const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

const SOURCE: &str = "
enum kind ('in', 'out');
table lists (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table entries (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  label text not null,
  amount decimal(2) not null,
  kind kind not null,
  at timestamp not null
);
predicate owns_list(list_id id) as
  exists (select 1 from lists l where l.id = :list_id and l.owner = session.user_id);

view list_entries(list_id id, q text = null) as
  check :q is null or length(:q) >= 2 else 'query_too_short'
  select e.id, e.label, e.amount, e.kind, e.at
  from entries e where e.list_id = :list_id and (:q is null or contains(e.label, :q))
  order by e.id page 50;
policy list_entries: owns_list(:list_id);
download \"/lists/{list_id}/entries.csv\" (list_id id, q text = null)
  from list_entries(list_id => :list_id, q => :q) as csv;

view my_lists() as
  select l.id, l.name from lists l where l.owner = session.user_id order by l.id limit 20;
policy my_lists: authenticated;
download \"/lists.csv\" () from my_lists() as csv local;

page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/signup\" () render \"signup.html\" layout \"base.html\";
page \"/\" () load lists = my_lists() render \"home.html\" layout \"base.html\";
";

const TOML: &str = "name = \"exports\"\n[server]\nport = 8080\ntimezone = \"Europe/Paris\"\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/e.redb\"\n";

struct Served {
    port: u16,
    dir: PathBuf,
    store: Arc<Store>,
    app: Arc<App>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn start(name: &str, toml: &str, templates: &[(&str, &str)], messages: &[(&str, &str)]) -> Served {
    start_src(name, toml, SOURCE, templates, messages).await
}

async fn start_src(
    name: &str,
    toml: &str,
    source: &str,
    templates: &[(&str, &str)],
    messages: &[(&str, &str)],
) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-csv-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app.lingot"), source).unwrap();
    for (file, html) in templates {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    if !messages.is_empty() {
        std::fs::create_dir_all(dir.join("messages")).unwrap();
        for (file, text) in messages {
            std::fs::write(dir.join("messages").join(file), text).unwrap();
        }
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store.clone(), program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served {
        port,
        dir,
        store,
        app,
        server,
    }
}

const TEMPLATES: [(&str, &str); 4] = [
    ("base.html", "<!doctype html><html><body>{{> content}}</body></html>"),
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
        "<a href=\"/lists.csv\">csv</a>{{#each lists.rows as l}}<a href=\"/lists/{{l.id}}/entries.csv\">{{l.name}}</a>{{/each}}",
    ),
];

async fn signup(port: u16, email: &str) -> String {
    let shown = get(port, "/signup", None).await;
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").unwrap());
    let body = format!(
        "_csrf={}&_back=%2Fsignup&email={}&password=motdepasse",
        shown.hidden("_csrf"),
        email.replace('@', "%40")
    );
    let done = send(
        port,
        "POST",
        "/_action/auth_signup",
        &[FORM, ("cookie", &anon)],
        body.as_bytes(),
    )
    .await;
    assert_eq!(done.status, 303, "{}", done.head);
    format!("lingot_session={}", done.cookie("lingot_session").expect("session"))
}

/// Les libellés qui éprouvent la mise en forme : formules, séparateur,
/// guillemets, fins de ligne, UTF-8.
const HOSTILE: [&str; 10] = [
    "=1+1",
    "+SUM(A1)",
    "-2+3",
    "@cmd",
    "\tx",
    "=HYPERLINK(\"http://evil.example\",\"clic\")",
    "Dupont, \"Jo\"",
    "ligne1\nligne2",
    "ligne1\r\nligne2",
    "élève ☕ 漢字 \u{202E}abc",
];

/// Importe la liste 1 (au compte 1) avec `n` lignes, la liste 2 (au compte
/// 2) avec une ligne. Les premières lignes de la liste 1 portent `HOSTILE`.
fn import(s: &Served, n: usize, lists: &[(u64, u64)]) {
    let folder = s.dir.join(format!("seed-{n}"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut l = String::from("id,owner,name\n");
    for (id, owner) in lists {
        l.push_str(&format!("{id},{owner},list {id}\n"));
    }
    std::fs::write(folder.join("lists.csv"), l).unwrap();
    let mut e = String::from("id,list_id,label,amount,kind,at\n");
    let quote = |t: &str| format!("\"{}\"", t.replace('"', "\"\""));
    for i in 1..=n {
        let label = HOSTILE.get(i - 1).map_or(format!("entry {i}"), |h| h.to_string());
        let kind = if i % 2 == 1 { "in" } else { "out" };
        e.push_str(&format!(
            "{i},1,{},{}.{:02},{kind},2026-12-08T13:05:09Z\n",
            quote(&label),
            i / 100,
            i % 100
        ));
    }
    e.push_str(&format!("{},2,other,1.00,in,2026-12-08T13:05:09Z\n", n + 1));
    std::fs::write(folder.join("entries.csv"), e).unwrap();
    let program = lingot_web::load_program(&s.dir).unwrap();
    lingot_store::import::import_dir(&s.store, &program.schema, &folder, &|p: &[String]| p.to_vec()).unwrap();
}

/// Lit un CSV (RFC 4180, séparateur `sep`) : lignes de cellules.
fn read_csv(bytes: &[u8], sep: char) -> Vec<Vec<String>> {
    let text = std::str::from_utf8(bytes).unwrap();
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut chars = text.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
        } else if c == '"' {
            quoted = true;
        } else if c == sep {
            row.push(std::mem::take(&mut cell));
        } else if c == '\r' {
            assert_eq!(chars.next(), Some('\n'), "a bare CR outside quotes");
            row.push(std::mem::take(&mut cell));
            rows.push(std::mem::take(&mut row));
        } else {
            assert_ne!(c, '\n', "a bare LF outside quotes");
            cell.push(c);
        }
    }
    assert!(row.is_empty() && cell.is_empty(), "the file ends without CRLF");
    rows
}

#[tokio::test]
async fn an_export_streams_every_row_with_safe_cells() {
    let s = start("rows", TOML, &TEMPLATES, &[]).await;
    let a = signup(s.port, "a@example.com").await;
    let _b = signup(s.port, "b@example.com").await;
    // Deux paquets et demi.
    import(&s, 2_500, &[(1, 1), (2, 2)]);
    let r = get(s.port, "/lists/1/entries.csv", Some(&a)).await;
    assert_eq!(r.status, 200, "{}\n{}", r.head, r.text());
    assert_eq!(
        r.header("content-type"),
        Some("text/csv; charset=utf-8; header=present")
    );
    assert_eq!(
        r.header("content-disposition"),
        Some("attachment; filename=\"entries.csv\"; filename*=UTF-8''entries.csv")
    );
    assert_eq!(r.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(r.header("content-security-policy"), Some("default-src 'none'; sandbox"));
    assert_eq!(r.header("cache-control"), Some("private, no-store"));
    assert_eq!(r.header("transfer-encoding"), Some("chunked"));
    assert_eq!(r.header("content-language"), None);
    let (body, complete) = r.body();
    assert!(complete, "the export ended early");
    assert!(
        body.starts_with(b"\xEF\xBB\xBFid,label,amount,kind,at\r\n"),
        "{:?}",
        &body[..40]
    );
    let rows = read_csv(&body[3..], ',');
    assert_eq!(rows.len(), 2_501);
    assert_eq!(rows[0], ["id", "label", "amount", "kind", "at"]);
    // Formules : apostrophe en tête, entre guillemets.
    let labels: Vec<&str> = rows[1..=HOSTILE.len()].iter().map(|r| r[1].as_str()).collect();
    assert_eq!(
        labels,
        [
            "'=1+1",
            "'+SUM(A1)",
            "'-2+3",
            "'@cmd",
            "'\tx",
            "'=HYPERLINK(\"http://evil.example\",\"clic\")",
            "Dupont, \"Jo\"",
            "ligne1\nligne2",
            "ligne1\r\nligne2",
            "élève ☕ 漢字 \u{202E}abc",
        ]
    );
    let text = String::from_utf8(body.clone()).unwrap();
    assert!(
        text.contains("\r\n1,\"'=1+1\",0.01,in,2026-12-08 14:05:09\r\n"),
        "{}",
        &text[..200]
    );
    assert!(text.contains("\"Dupont, \"\"Jo\"\"\""));
    // Chaque ligne, dans l'ordre de la vue ; rien de la liste 2.
    for (i, row) in rows[1..].iter().enumerate() {
        assert_eq!(row[0], (i + 1).to_string());
        assert_eq!(row.len(), 5);
    }
    assert_eq!(rows[2_500][1], "entry 2500");
    assert_eq!(rows[2_500][2], "25.00");
    assert!(!text.contains("other"));
    // Une vue filtrée par la chaîne de requête.
    let r = get(s.port, "/lists/1/entries.csv?q=entry%20249", Some(&a)).await;
    let (body, complete) = r.body();
    assert!(complete);
    let rows = read_csv(&body[3..], ',');
    assert_eq!(rows.len(), 1 + 11, "{rows:?}");
    // Un export d'un seul paquet a sa longueur.
    let r = get(s.port, "/lists.csv", Some(&a)).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.header("transfer-encoding"), None);
    let (body, complete) = r.body();
    assert!(complete);
    assert_eq!(body, b"\xEF\xBB\xBFid,name\r\n1,list 1\r\n");
    // `HEAD` : les mêmes en-têtes, sans corps.
    for path in ["/lists/1/entries.csv", "/lists.csv"] {
        let h = send(s.port, "HEAD", path, &[("cookie", &a)], b"").await;
        assert_eq!(h.status, 200, "{}", h.head);
        assert_eq!(
            h.header("content-type"),
            Some("text/csv; charset=utf-8; header=present")
        );
        assert!(h.header("content-disposition").is_some());
        assert!(h.raw.is_empty());
    }
}

#[tokio::test]
async fn access_follows_the_rule_of_the_view() {
    let s = start("access", TOML, &TEMPLATES, &[]).await;
    let a = signup(s.port, "a@example.com").await;
    let b = signup(s.port, "b@example.com").await;
    import(&s, 5, &[(1, 1), (2, 2)]);
    // Anonyme : renvoyé à la connexion, même avec un paramètre mal formé.
    for path in ["/lists/1/entries.csv", "/lists/abc/entries.csv", "/lists.csv"] {
        let r = get(s.port, path, None).await;
        assert_eq!(r.status, 303, "{path}: {}", r.head);
        assert_eq!(r.header("location"), Some("/login"));
        assert!(!r.text().contains("entry"));
    }
    // Un autre compte : 403, rien du contenu.
    let r = get(s.port, "/lists/1/entries.csv", Some(&b)).await;
    assert_eq!(r.status, 403, "{}", r.head);
    assert_eq!(r.error(), Some("policy"));
    assert_eq!(r.header("cache-control"), Some("no-store"));
    assert!(!r.text().contains("entry") && r.header("content-disposition").is_none());
    // Liste absente : la règle refuse.
    assert_eq!(get(s.port, "/lists/99/entries.csv", Some(&a)).await.status, 403);
    // Paramètre mal formé : 400 ; `check` de la vue : son code.
    let r = get(s.port, "/lists/abc/entries.csv", Some(&a)).await;
    // Règle changée le 26 décembre 2026 (suite de #3) : un segment du chemin illisible répond 404, raison `invalid_param` gardée.
    assert_eq!(r.status, 404, "{}", r.head);
    let r = get(s.port, "/lists/1/entries.csv?q=e", Some(&a)).await;
    assert_eq!((r.status, r.error()), (400, Some("query_too_short")));
    // Le compte 2 exporte sa liste, et seulement elle.
    let r = get(s.port, "/lists/2/entries.csv", Some(&b)).await;
    let (body, complete) = r.body();
    assert!(complete);
    assert_eq!(
        String::from_utf8(body).unwrap(),
        "\u{feff}id,label,amount,kind,at\r\n6,other,1.00,in,2026-12-08 14:05:09\r\n"
    );
    let r = get(s.port, "/lists.csv", Some(&b)).await;
    assert_eq!(r.body().0, b"\xEF\xBB\xBFid,name\r\n2,list 2\r\n");
}

#[tokio::test]
async fn beyond_max_export_rows_the_response_is_cut() {
    let toml = TOML.replace("port = 8080\n", "port = 8080\nmax_export_rows = 1000\n");
    let s = start("cut", &toml, &TEMPLATES, &[]).await;
    let a = signup(s.port, "a@example.com").await;
    let _b = signup(s.port, "b@example.com").await;
    import(&s, 1_000, &[(1, 1), (2, 2)]);
    // Juste la borne : complet.
    let r = get(s.port, "/lists/1/entries.csv", Some(&a)).await;
    assert_eq!(r.status, 200);
    let (body, complete) = r.body();
    assert!(complete);
    assert_eq!(read_csv(&body[3..], ',').len(), 1_001);
    // Une ligne de plus : la réponse commence, puis s'interrompt sans le
    // dernier morceau. Le navigateur voit un téléchargement échoué.
    let folder = s.dir.join("more");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("entries.csv"),
        "id,list_id,label,amount,kind,at\n5000,1,one too many,1.00,in,2026-12-08T13:05:09Z\n",
    )
    .unwrap();
    let program = lingot_web::load_program(&s.dir).unwrap();
    lingot_store::import::import_dir(&s.store, &program.schema, &folder, &|p: &[String]| p.to_vec()).unwrap();
    let r = get(s.port, "/lists/1/entries.csv", Some(&a)).await;
    assert_eq!(r.status, 200, "{}", r.head);
    let (body, complete) = r.body();
    assert!(!complete, "a cut export must not end like a complete one");
    assert!(!String::from_utf8_lossy(&body).contains("one too many"));
}

/// Rapport n° 68 (m7) : un export en flux laisse une ligne de journal, à la
/// fin du flux. Coupé, elle porte la méthode, le statut envoyé et le code de
/// la coupure ; avant, une ligne « 200 » sans code, puis une seconde sans
/// méthode ni statut.
#[tokio::test]
async fn a_cut_export_leaves_one_line_in_the_journal() {
    use lingot_web::monitor::journal::{self, Console};
    let toml = TOML.replace("port = 8080\n", "port = 8080\nmax_export_rows = 1000\n");
    let s = start("cutlog", &toml, &TEMPLATES, &[]).await;
    let logs = s.dir.join("journal");
    s.app.monitor.journal.start(Some(logs.clone()), Console::Off).unwrap();
    let a = signup(s.port, "a@example.com").await;
    let _b = signup(s.port, "b@example.com").await;
    import(&s, 1_000, &[(1, 1), (2, 2)]);
    let folder = s.dir.join("more");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("entries.csv"),
        "id,list_id,label,amount,kind,at\n5000,1,one too many,1.00,in,2026-12-08T13:05:09Z\n",
    )
    .unwrap();
    let program = lingot_web::load_program(&s.dir).unwrap();
    lingot_store::import::import_dir(&s.store, &program.schema, &folder, &|p: &[String]| p.to_vec()).unwrap();
    let r = get(s.port, "/lists/1/entries.csv", Some(&a)).await;
    assert_eq!(r.status, 200, "{}", r.head);
    assert!(!r.body().1, "the export is cut");
    let f = journal::Filter {
        route: "entries.csv".into(),
        ..journal::Filter::default()
    };
    for _ in 0..100 {
        s.app.monitor.journal.flush();
        if !journal::query(&logs, &f).is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    // La ligne vient à la fin du flux : rien d'autre n'arrive après elle.
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    s.app.monitor.journal.flush();
    let found = journal::query(&logs, &f);
    assert_eq!(found.len(), 1, "{}", found.len());
    let line = &found[0];
    assert_eq!(
        (
            line.method.as_str(),
            line.status,
            line.code.as_str(),
            line.level.as_str()
        ),
        ("GET", 200, "export_too_large", "warn")
    );
    assert!(line.msg.contains("CSV export interrupted"), "{}", line.msg);
    assert!(line.user.is_some());
}

const FR: &str = "csv.list_entries.id = \"N°\"
csv.list_entries.label = \"Libellé\"
csv.list_entries.amount = \"Montant\"
csv.list_entries.kind = \"Sens\"
csv.list_entries.at = \"Date\"
csv.my_lists.id = \"N°\"
csv.my_lists.name = \"Nom; court\"
";
const EN: &str = "csv.list_entries.id = \"No.\"
csv.list_entries.label = \"Label\"
csv.list_entries.amount = \"Amount\"
csv.list_entries.kind = \"Direction\"
csv.list_entries.at = \"Date\"
csv.my_lists.id = \"No.\"
csv.my_lists.name = \"=Name\"
";

#[tokio::test]
async fn a_translated_application_writes_headers_and_numbers_in_the_language() {
    let toml = format!("{TOML}[i18n]\nlanguages = \"fr en\"\n");
    let templates = [
        (
            "base.html",
            "<!doctype html><html lang=\"{{request.lang}}\"><body>{{> content}}</body></html>",
        ),
        (
            "login.html",
            "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>{{t 'ok'}}</button></form>",
        ),
        (
            "signup.html",
            "<form lingot-action=\"auth_signup\"><input name=\"email\"><input name=\"password\"><button>{{t 'ok'}}</button></form>",
        ),
        (
            "home.html",
            "<a href=\"/lists.csv\">{{t 'ok'}}</a>{{#each lists.rows as l}}<a href=\"/lists/{{l.id}}/entries.csv\">{{l.name}}</a>{{/each}}",
        ),
    ];
    let fr = format!("ok = \"OK\"\n{FR}");
    let en = format!("ok = \"OK\"\n{EN}");
    let s = start("i18n", &toml, &templates, &[("fr.toml", &fr), ("en.toml", &en)]).await;
    let a = signup(s.port, "a@example.com").await;
    let _b = signup(s.port, "b@example.com").await;
    import(&s, 3, &[(1, 1), (2, 2)]);
    // Issue #8 (21 décembre 2026) : sans `local`, l'export reste lisible par
    // une machine dans toutes les langues (virgule, point décimal) ; seuls
    // les en-têtes sont traduits.
    let r = get(s.port, "/lists/1/entries.csv", Some(&a)).await;
    assert_eq!(r.header("content-language"), Some("fr"));
    assert_eq!(r.header("vary"), Some("Cookie, Accept-Language"));
    assert_eq!(
        String::from_utf8(r.body().0).unwrap(),
        "\u{feff}N°,Libellé,Montant,Sens,Date\r\n1,\"'=1+1\",0.01,in,2026-12-08 14:05:09\r\n2,\"'+SUM(A1)\",0.02,out,2026-12-08 14:05:09\r\n3,\"'-2+3\",0.03,in,2026-12-08 14:05:09\r\n"
    );
    // `as csv local` : la forme de la langue, `;` en français. Un en-tête
    // qui porte le séparateur est entre guillemets ; en anglais, un en-tête
    // qui commence comme une formule est neutralisé.
    let r = get(s.port, "/lists.csv", Some(&a)).await;
    assert_eq!(r.body().0, "\u{feff}N°;\"Nom; court\"\r\n1;list 1\r\n".as_bytes());
    let en = format!("{a}; lingot_lang=en");
    let r = get(s.port, "/lists.csv", Some(&en)).await;
    assert_eq!(r.header("content-language"), Some("en"));
    assert_eq!(r.body().0, "\u{feff}No.,\"'=Name\"\r\n1,list 1\r\n".as_bytes());
    let r = send(
        s.port,
        "GET",
        "/lists/1/entries.csv",
        &[("cookie", &a), ("accept-language", "en-GB,en;q=0.9")],
        b"",
    )
    .await;
    let text = String::from_utf8(r.body().0).unwrap();
    assert!(
        text.starts_with("\u{feff}No.,Label,Amount,Direction,Date\r\n1,\"'=1+1\",0.01,in,"),
        "{text}"
    );
}

/// Un client qui demande un export puis ne lit plus rien : petite fenêtre
/// de réception, en-têtes lus seulement.
async fn stalled(port: u16, path: &str, cookie: &str) -> tokio::net::TcpStream {
    let sock = tokio::net::TcpSocket::new_v4().unwrap();
    sock.set_recv_buffer_size(4096).unwrap();
    let mut s = sock.connect(([127, 0, 0, 1], port).into()).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\ncookie: {cookie}\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut first = [0u8; 512];
    let n = s.read(&mut first).await.unwrap();
    assert!(
        first[..n].starts_with(b"HTTP/1.1 200"),
        "{}",
        String::from_utf8_lossy(&first[..n])
    );
    s
}

#[tokio::test]
async fn exports_at_once_are_bounded_per_caller_and_given_back() {
    let s = start("slots", TOML, &TEMPLATES, &[]).await;
    let a = signup(s.port, "a@example.com").await;
    let b = signup(s.port, "b@example.com").await;
    // Environ 6 Mo de CSV : plus que ce que les tampons du système gardent
    // pour un client qui ne lit pas.
    import(&s, 100_000, &[(1, 1), (2, 2)]);
    let path = "/lists/1/entries.csv";
    let one = stalled(s.port, path, &a).await;
    let two = stalled(s.port, path, &a).await;
    // Deux exports en cours pour ce compte : le troisième attend son tour.
    let r = get(s.port, path, Some(&a)).await;
    assert_eq!((r.status, r.error()), (503, Some("busy")), "{}", r.head);
    assert_eq!(r.header("retry-after"), Some("5"));
    // Un autre compte n'en pâtit pas.
    let r = get(s.port, "/lists/2/entries.csv", Some(&b)).await;
    assert_eq!(r.status, 200);
    assert!(r.body().1);
    // Le client parti rend sa place.
    drop(one);
    drop(two);
    let mut served = None;
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        let r = get(s.port, "/lists.csv", Some(&a)).await;
        if r.status == 200 {
            served = Some(r);
            break;
        }
    }
    assert!(served.is_some_and(|r| r.body().1), "the slots were not given back");
    // Et l'export entier passe ensuite.
    let r = get(s.port, path, Some(&a)).await;
    let (body, complete) = r.body();
    assert!(complete);
    assert_eq!(read_csv(&body[3..], ',').len(), 100_001);
}

/// #46 : `max_exports_per_client` relevé laisse passer le troisième export
/// d'un compte, et `max_exports` borne toujours l'ensemble.
#[tokio::test]
async fn the_places_of_exports_follow_the_settings() {
    let toml = TOML.replace(
        "port = 8080\n",
        "port = 8080\nmax_exports = 3\nmax_exports_per_client = 3\n",
    );
    let s = start("slots_set", &toml, &TEMPLATES, &[]).await;
    let a = signup(s.port, "a@example.com").await;
    let b = signup(s.port, "b@example.com").await;
    import(&s, 100_000, &[(1, 1), (2, 2)]);
    let path = "/lists/1/entries.csv";
    let _one = stalled(s.port, path, &a).await;
    let _two = stalled(s.port, path, &a).await;
    let _three = stalled(s.port, path, &a).await;
    for (path, who) in [(path, &a), ("/lists/2/entries.csv", &b)] {
        let r = get(s.port, path, Some(who)).await;
        assert_eq!((r.status, r.error()), (503, Some("busy")), "{}", r.head);
    }
}

/// Le chemin d'un dossier de test, pour les messages.
#[allow(dead_code)]
fn shown(p: &Path) -> String {
    p.display().to_string()
}

/// Issue #7 : demandé par un programme (sans `text/html` dans `Accept`), un
/// export refusé répond la forme des erreurs de l'API, noms de
/// `[api.errors]` compris ; un navigateur garde la page d'erreur.
#[tokio::test]
async fn a_refused_export_answers_a_program_in_the_form_of_the_api() {
    let toml = format!("{TOML}[api.errors]\ninvalid_param = \"invalid\"\n");
    let s = start("api_form", &toml, &TEMPLATES, &[]).await;
    let a = signup(s.port, "a@example.com").await;
    let b = signup(s.port, "b@example.com").await;
    import(&s, 5, &[(1, 1), (2, 2)]);
    let prog = |path: &'static str, cookie: String| {
        let port = s.port;
        async move { send(port, "GET", path, &[("cookie", &cookie), ("accept", "*/*")], b"").await }
    };
    let r = prog("/lists/abc/entries.csv", a.clone()).await;
    assert_eq!(r.status, 400, "{}", r.head);
    assert!(
        r.header("content-type").unwrap_or("").starts_with("application/json"),
        "{}",
        r.head
    );
    assert_eq!(
        r.text(),
        "{\"error\":{\"code\":\"invalid\",\"param\":\"list_id\",\"expected\":\"id (unsigned integer), required\"}}"
    );
    assert_eq!(r.error(), Some("invalid_param"));
    let r = prog("/lists/1/entries.csv?q=e", a.clone()).await;
    assert_eq!((r.status, r.error()), (400, Some("query_too_short")), "{}", r.head);
    assert!(
        r.text().starts_with("{\"error\":{\"code\":\"query_too_short\""),
        "{}",
        r.text()
    );
    let r = prog("/lists/1/entries.csv", b.clone()).await;
    assert_eq!(r.status, 403, "{}", r.head);
    assert!(
        r.text().starts_with("{\"error\":{\"code\":\"forbidden\""),
        "{}",
        r.text()
    );
    assert_eq!(r.header("cache-control"), Some("no-store"), "{}", r.head);
    // Un navigateur : la page d'erreur.
    let r = send(
        s.port,
        "GET",
        "/lists/abc/entries.csv",
        &[("cookie", &a), ("accept", "text/html,*/*;q=0.8")],
        b"",
    )
    .await;
    assert!(
        r.header("content-type").unwrap_or("").starts_with("text/html"),
        "{}",
        r.head
    );
    // Sans `Accept` : la page d'erreur, comme avant.
    let r = get(s.port, "/lists/abc/entries.csv", Some(&a)).await;
    assert!(
        r.header("content-type").unwrap_or("").starts_with("text/html"),
        "{}",
        r.head
    );
    // Le fichier lui-même ne change pas.
    let r = prog("/lists.csv", b.clone()).await;
    assert_eq!(r.status, 200, "{}", r.head);
}

/// Rapport n° 81, M1 : le code d'un `check` de vue est écrit par l'auteur ;
/// `[api.errors]` ne le renomme pas, même quand il porte le nom d'un code du
/// serveur. Une panne s'appelle `internal` ; un refus ne nomme pas la vue.
#[tokio::test]
async fn an_authored_check_code_is_not_renamed_in_the_json_form() {
    let toml = format!("{TOML}[api.errors]\nnot_found = \"missing\"\nforbidden = \"denied\"\n");
    let source = SOURCE.replace("else 'query_too_short'", "else 'not_found' status 404");
    let s = start_src("authored", &toml, &source, &TEMPLATES, &[]).await;
    let a = signup(s.port, "a@example.com").await;
    let b = signup(s.port, "b@example.com").await;
    import(&s, 5, &[(1, 1), (2, 2)]);
    let r = send(
        s.port,
        "GET",
        "/lists/1/entries.csv?q=e",
        &[("cookie", &a), ("accept", "*/*")],
        b"",
    )
    .await;
    assert_eq!(r.status, 404, "{}", r.head);
    assert!(
        r.text().starts_with("{\"error\":{\"code\":\"not_found\""),
        "{}",
        r.text()
    );
    // Un refus de règle : le nom du contrat, sans explication.
    let r = send(
        s.port,
        "GET",
        "/lists/1/entries.csv",
        &[("cookie", &b), ("accept", "*/*")],
        b"",
    )
    .await;
    assert_eq!(
        (r.status, r.text()),
        (403, "{\"error\":{\"code\":\"denied\"}}".to_string()),
        "{}",
        r.head
    );
}

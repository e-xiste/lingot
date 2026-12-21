//! Fichiers à la frontière d'une fonction d'extension, de bout en bout par
//! HTTP (11 décembre 2026) : un fichier envoyé passe à un module, un fichier
//! produit se range et se sert comme un fichier reçu, une route `download
//! ... through` exporte une vue. Un fichier produit est une entrée non
//! fiable : nom nettoyé, type lu au contenu, jamais servi comme HTML actif.
//! Modules : `crates/lingot-ext/fixtures/fichiers.wasm` (fautif) et celui de
//! l'exemple, `examples/extension/app`.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    head: String,
    body: Vec<u8>,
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
        String::from_utf8_lossy(&self.body).to_string()
    }
    fn hidden(&self, name: &str) -> String {
        let text = self.text();
        let key = format!("name=\"{name}\" value=\"");
        let at = text.find(&key).unwrap_or_else(|| panic!("no field {name}: {text}")) + key.len();
        text[at..].split('"').next().unwrap().to_string()
    }
    /// Code d'erreur d'une action, sans le détail.
    fn error(&self) -> Option<&str> {
        self.header("x-lingot-error").map(|e| e.split(';').next().unwrap())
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
        body: raw.get(at + 4..).unwrap_or(&[]).to_vec(),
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
    s.read_to_end(&mut raw).await.unwrap();
    parse(&raw)
}

const BOUNDARY: &str = "----LingotTestBoundary7f3a9c";
const MULTIPART: (&str, &str) = (
    "content-type",
    "multipart/form-data; boundary=----LingotTestBoundary7f3a9c",
);
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

/// Une partie : nom du champ, nom de fichier (pour un champ fichier), octets.
type Part<'a> = (&'a str, Option<&'a str>, &'a [u8]);

fn multipart(parts: &[Part]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, filename, data) in parts {
        out.extend_from_slice(format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"").as_bytes());
        if let Some(f) = filename {
            out.extend_from_slice(format!("; filename=\"{f}\"\r\nContent-Type: application/octet-stream").as_bytes());
        }
        out.extend_from_slice(b"\r\n\r\n");
        out.extend_from_slice(data);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    out
}

struct Served {
    port: u16,
    dir: PathBuf,
    store: Arc<Store>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
    app: Arc<App>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn serve(dir: PathBuf) -> Served {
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
        server,
        app,
    }
}

fn fresh(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-web-extfiles-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("ext")).unwrap();
    dir
}

/// Inscrit un utilisateur et rend son cookie de session.
async fn signup(port: u16, email: &str) -> String {
    let shown = send(port, "GET", "/signup", &[], b"").await;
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

async fn csrf(port: u16, cookie: &str) -> String {
    let shown = send(port, "GET", "/", &[("cookie", cookie)], b"").await;
    assert_eq!(shown.status, 200, "{}", shown.head);
    shown.hidden("_csrf")
}

/// Poste un formulaire `multipart` vers `action`, avec le jeton de la session.
async fn post(port: u16, cookie: &str, action: &str, parts: &[Part<'_>]) -> Resp {
    let token = csrf(port, cookie).await;
    let mut all: Vec<Part> = vec![("_csrf", None, token.as_bytes()), ("_back", None, b"/")];
    all.extend_from_slice(parts);
    send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[MULTIPART, ("cookie", cookie)],
        &multipart(&all),
    )
    .await
}

async fn post_plain(port: u16, cookie: &str, action: &str, fields: &str) -> Resp {
    let token = csrf(port, cookie).await;
    let body = format!("_csrf={token}&_back=%2F&{fields}");
    send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[FORM, ("cookie", cookie)],
        body.as_bytes(),
    )
    .await
}

async fn get(port: u16, cookie: &str, path: &str) -> Resp {
    send(port, "GET", path, &[("cookie", cookie)], b"").await
}

/// Les objets présents dans le magasin, référencés ou non.
fn objects(store: &Store) -> usize {
    let mut n = 0;
    store
        .objects()
        .list(&mut |_, _| {
            n += 1;
            true
        })
        .unwrap();
    n
}

/// Un fichier servi est une pièce jointe inerte : jamais du HTML actif.
fn assert_inert(r: &Resp) {
    assert_eq!(r.status, 200, "{}", r.head);
    let disposition = r.header("content-disposition").unwrap_or("");
    assert!(disposition.starts_with("attachment"), "{}", r.head);
    assert_eq!(r.header("x-content-type-options"), Some("nosniff"), "{}", r.head);
    let ty = r.header("content-type").unwrap_or("");
    assert!(
        !ty.contains("html") && !ty.contains("javascript") && !ty.contains("svg"),
        "{ty}"
    );
    let csp = r.header("content-security-policy").unwrap_or("");
    assert!(
        csp.contains("default-src 'none'") && csp.contains("sandbox"),
        "{}",
        r.head
    );
}

// ---- Module fautif ----

const TOML: &str = "name = \"fichiers\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/f.redb\"\n[uploads]\nmax_file_bytes = 100000\n[extensions]\nfile_bytes = 4096\nfuel = 1000000\nbudgets_per_minute = 100000\n";

const SOURCE: &str = "
table docs (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  doc file not null,
  label text not null
);
extern function made(kind int) returns file from \"fichiers.wasm\";
extern function weigh(doc file) returns int from \"fichiers.wasm\";
extern function copy(doc file) returns file from \"fichiers.wasm\";
extern function shout(doc json) returns file from \"fichiers.wasm\";

view my_docs() as
  select d.id, file_name(d.doc) as name, file_size(d.doc) as bytes, file_type(d.doc) as kind, d.label
  from docs d where d.owner = session.user_id order by d.id page 50;
view doc(id id) returns one as
  select d.doc from docs d where d.id = :id and d.owner = session.user_id;
action keep(kind int) as
begin
  let f = made(:kind);
  check :f is not null else 'nothing';
  insert into docs (doc, label) values (:f, file_name(:f));
end;
action refuse(kind int) as
begin
  let f = made(:kind);
  check :f is not null else 'nothing';
  check :kind < 0 else 'refused';
  insert into docs (doc, label) values (:f, 'never');
end;
action sized(doc file) as
begin
  let n = weigh(:doc);
  check :n is not null else 'nothing';
  insert into docs (doc, label) values (:doc, 'sized');
end;
action dup(doc file) as
begin
  let f = copy(:doc);
  check :f is not null else 'nothing';
  insert into docs (doc, label) values (:f, 'copy');
end;
policy my_docs: authenticated;
policy doc: authenticated;
policy keep: authenticated;
policy refuse: authenticated;
policy sized: authenticated;
policy dup: authenticated;
expose view my_docs as get \"/api/docs\";
download \"/docs/{id}\" (id id) from doc(id => :id);
download \"/export\" () from my_docs() through shout;
page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () load docs = my_docs() render \"home.html\";
";

const TEMPLATES: [(&str, &str); 3] = [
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
        "{{#each docs.rows as d}}[{{d.id}}|{{d.name}}|{{d.bytes}}|{{d.kind}}|{{d.label}}]{{/each}}
<form lingot-action=\"keep\"><input name=\"kind\"><button>ok</button></form>
<form lingot-action=\"refuse\"><input name=\"kind\"><button>ok</button></form>
<form lingot-action=\"sized\"><input type=\"file\" name=\"doc\"><button>ok</button></form>
<form lingot-action=\"dup\"><input type=\"file\" name=\"doc\"><button>ok</button></form>",
    ),
];

fn write_faulty(dir: &Path, toml: &str) {
    std::fs::write(dir.join("lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../lingot-ext/fixtures/fichiers.wasm"),
        dir.join("ext/fichiers.wasm"),
    )
    .unwrap();
}

async fn start(name: &str) -> Served {
    let dir = fresh(name);
    write_faulty(&dir, TOML);
    serve(dir).await
}

/// Les lignes de l'appelant, telles que la page les montre :
/// `[id|nom|octets|type|libellé]`.
async fn docs(port: u16, cookie: &str) -> String {
    let r = get(port, cookie, "/").await;
    assert_eq!(r.status, 200, "{}", r.head);
    let text = r.text();
    text.split("<form").next().unwrap_or("").to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_generated_file_is_stored_and_served_like_a_received_one() {
    let s = start("stored").await;
    let ana = signup(s.port, "ana@example.org").await;
    let done = post_plain(s.port, &ana, "keep", "kind=0").await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let listed = docs(s.port, &ana).await;
    assert!(listed.contains("[1|notes.txt|5||notes.txt]"), "{listed}");
    assert_eq!(objects(&s.store), 1);
    let file = get(s.port, &ana, "/docs/1").await;
    assert_inert(&file);
    assert_eq!(file.body, b"hello");
    assert!(
        file.header("content-disposition").unwrap().contains("notes.txt"),
        "{}",
        file.head
    );
    // La règle de la vue garde le fichier produit comme un fichier reçu.
    let bob = signup(s.port, "bob@example.org").await;
    assert_eq!(get(s.port, &bob, "/docs/1").await.status, 404);
    assert_eq!(send(s.port, "GET", "/docs/1", &[], b"").await.status, 303);
}

/// Ce qu'un module rend n'est pas cru : ni son nom, ni son type, ni sa
/// taille. Un résultat mal formé défait l'action et ne laisse aucun objet.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_file_made_by_a_module_is_an_untrusted_input() {
    let s = start("untrusted").await;
    let ana = signup(s.port, "ana@example.org").await;
    for (kind, code) in [
        // Pas de ligne de nom, pas de contenu, nom illisible, nom vide.
        (1, "extension_failed"),
        (2, "extension_failed"),
        (7, "extension_failed"),
        (8, "extension_failed"),
        // 3 Mio, sous une borne de 4 096 octets.
        (4, "too_costly"),
        // `null` : le `check` de l'action répond.
        (5, "nothing"),
    ] {
        let done = post_plain(s.port, &ana, "keep", &format!("kind={kind}")).await;
        assert_eq!(done.error(), Some(code), "kind {kind}: {}", done.head);
        assert_eq!(objects(&s.store), 0, "kind {kind}");
    }
    assert_eq!(docs(s.port, &ana).await.trim(), "");

    // Un nom hostile et du HTML : le nom est réduit à son dernier segment,
    // sans caractère de contrôle ; le contenu n'est jamais servi actif.
    let done = post_plain(s.port, &ana, "keep", "kind=3").await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let listed = docs(s.port, &ana).await;
    assert!(
        listed.contains("[1|passwd&lt;script&gt;.html|38||passwd&lt;script&gt;.html]"),
        "{listed}"
    );
    let file = get(s.port, &ana, "/docs/1").await;
    assert_inert(&file);
    assert!(file.text().contains("<script>alert(1)</script>"));
    assert_eq!(file.header("content-type"), Some("application/octet-stream"));

    // Un PNG nommé `.html` : le type vient des octets, pas du nom.
    let done = post_plain(s.port, &ana, "keep", "kind=6").await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert!(
        docs(s.port, &ana).await.contains("[2|page.html|12|png|page.html]"),
        "{}",
        docs(s.port, &ana).await
    );
    let file = get(s.port, &ana, "/docs/2").await;
    assert_inert(&file);
    assert_eq!(file.header("content-type"), Some("image/png"));
}

/// Le fichier produit est rangé avant la transaction ; l'action refusée
/// ensuite ne le laisse pas derrière elle.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_generated_file_does_not_outlive_a_refused_action() {
    let s = start("refused").await;
    let ana = signup(s.port, "ana@example.org").await;
    let done = post_plain(s.port, &ana, "refuse", "kind=0").await;
    assert_eq!(done.error(), Some("refused"), "{}", done.head);
    assert_eq!(objects(&s.store), 0);
    assert_eq!(docs(s.port, &ana).await.trim(), "");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_received_file_is_passed_within_the_declared_size() {
    let s = start("argument").await;
    let ana = signup(s.port, "ana@example.org").await;
    let small = vec![b'a'; 4096];
    let done = post(s.port, &ana, "sized", &[("doc", Some("a.txt"), &small)]).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    // Un octet de trop pour `[extensions] file_bytes` : refusé avant
    // l'appel, et le fichier reçu ne reste pas dans le magasin.
    let big = vec![b'b'; 4097];
    let done = post(s.port, &ana, "sized", &[("doc", Some("b.txt"), &big)]).await;
    assert_eq!(done.error(), Some("too_costly"), "{}", done.head);
    assert_eq!(objects(&s.store), 1);

    // Le module lit bien les octets reçus : la copie est rangée sous son
    // nom à lui, et rend le contenu envoyé.
    let mut content: Vec<u8> = (0..=255u8).collect();
    content.extend_from_slice(b"\r\n--fin\x00");
    let done = post(s.port, &ana, "dup", &[("doc", Some("source.bin"), &content)]).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let listed = docs(s.port, &ana).await;
    assert!(listed.contains("[2|copy.bin|264||copy]"), "{listed}");
    let file = get(s.port, &ana, "/docs/2").await;
    assert_inert(&file);
    assert_eq!(file.body, content);
    // Le fichier envoyé, lui, n'est gardé par aucune ligne.
    assert_eq!(objects(&s.store), 2);
}

/// `download ... through` : la règle de la vue d'abord, le module ensuite,
/// sous le partage entre appelants ; le fichier rendu est inerte.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_view_is_exported_through_a_module_under_its_rule_and_its_bounds() {
    let dir = fresh("through");
    write_faulty(
        &dir,
        &TOML.replace("budgets_per_minute = 100000", "budgets_per_minute = 2"),
    );
    let s = serve(dir).await;
    // Sans session : la connexion, et aucun appel.
    let anon = send(s.port, "GET", "/export", &[], b"").await;
    assert_eq!(anon.status, 303, "{}", anon.head);
    assert_eq!(anon.header("location"), Some("/login"), "{}", anon.head);

    let ana = signup(s.port, "ana@example.org").await;
    let bob = signup(s.port, "bob@example.org").await;
    let done = post_plain(s.port, &ana, "keep", "kind=0").await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);

    let file = get(s.port, &ana, "/export").await;
    assert_inert(&file);
    assert!(
        file.header("content-disposition").unwrap().contains("rows.html"),
        "{}",
        file.head
    );
    // Le document passé : la réponse de la vue, celle d'une route `expose`.
    assert_eq!(
        file.text(),
        "<script>alert(1)</script>{\"rows\":[{\"id\":1,\"name\":\"notes.txt\",\"bytes\":5,\"kind\":null,\"label\":\"notes.txt\"}]}"
    );
    // Les lignes d'un autre compte n'y sont pas.
    let other = get(s.port, &bob, "/export").await;
    assert_eq!(other.text(), "<script>alert(1)</script>{\"rows\":[]}");
    // Rien n'est rangé par un export.
    assert_eq!(objects(&s.store), 1);

    // La part d'un appelant : deux budgets par minute ; ensuite 429, et
    // l'autre compte passe toujours.
    let mut limited = None;
    for _ in 0..2000 {
        let r = get(s.port, &ana, "/export").await;
        if r.status != 200 {
            limited = Some(r);
            break;
        }
    }
    let limited = limited.expect("the caller is never limited");
    assert_eq!(limited.status, 429, "{}", limited.head);
    // Rapport n° 68 (m6) : le délai réel, ce qui reste de la minute, pas toujours 60.
    let wait: u64 = limited.header("retry-after").expect("Retry-After").parse().unwrap();
    assert!((1..=60).contains(&wait), "{wait}");
    assert!(limited.text().contains("extension_rate_limited"), "{}", limited.text());
    assert_eq!(get(s.port, &bob, "/export").await.status, 200);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_export_wider_than_the_declared_size_is_refused_before_the_call() {
    let dir = fresh("wide");
    write_faulty(&dir, &TOML.replace("file_bytes = 4096", "file_bytes = 1024"));
    let s = serve(dir).await;
    let ana = signup(s.port, "ana@example.org").await;
    for _ in 0..20 {
        let done = post_plain(s.port, &ana, "keep", "kind=0").await;
        assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    }
    // Vingt lignes pèsent plus de 1 024 octets de JSON.
    let r = get(s.port, &ana, "/export").await;
    assert_eq!(r.status, 400, "{}", r.head);
    assert!(r.text().contains("too_costly"), "{}", r.text());
}

// ---- L'exemple : import d'un CSV envoyé, export d'un fichier produit ----

fn copy_example(name: &str) -> PathBuf {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/extension/app");
    let dir = fresh(name);
    for sub in ["templates", "ext"] {
        for e in std::fs::read_dir(from.join(sub)).unwrap().flatten() {
            std::fs::copy(e.path(), dir.join(sub).join(e.file_name())).unwrap();
        }
    }
    for file in ["app.lingot", "lingot.toml"] {
        std::fs::copy(from.join(file), dir.join(file)).unwrap();
    }
    dir
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_example_imports_a_sent_csv_and_exports_a_generated_one() {
    let s = serve(copy_example("example")).await;
    let ana = signup(s.port, "ana@example.org").await;
    let csv = "\u{feff}reference;title;price;season\r\nP-1;\"Mas; \"\"Le Clos\"\"\";129,90;high\r\nP-2;Studio;abc;mid\r\nP-3;=SUM(A1);80;LOW\r\n";
    let done = post(
        s.port,
        &ana,
        "import_file",
        &[("doc", Some("partner.csv"), csv.as_bytes())],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);

    // Le fichier reçu et le compte rendu produit : deux colonnes `file`.
    let home = get(s.port, &ana, "/").await.text();
    assert!(
        home.contains("partner.csv") && home.contains("2 logements écrits"),
        "{home}"
    );
    assert!(home.contains("Mas; \"Le Clos\"") && home.contains("P-3"), "{home}");
    assert!(!home.contains("P-2"), "{home}");
    let sent = get(s.port, &ana, "/imports/1/file").await;
    assert_inert(&sent);
    assert_eq!(sent.body, csv.as_bytes());
    let report = get(s.port, &ana, "/imports/1/report").await;
    assert_inert(&report);
    assert!(
        report
            .header("content-disposition")
            .unwrap()
            .contains("import-report.txt"),
        "{}",
        report.head
    );
    assert_eq!(
        report.text(),
        "2 listing(s) read, 1 line(s) refused\nline 3: unreadable price\n"
    );

    // L'export : les lignes de la vue, passées au module, rendues en CSV ;
    // une cellule qui commence par `=` est neutralisée.
    let export = get(s.port, &ana, "/exports/listings.csv").await;
    assert_inert(&export);
    assert!(
        export.header("content-disposition").unwrap().contains("listings.csv"),
        "{}",
        export.head
    );
    assert_eq!(
        export.text(),
        "\u{feff}reference,title,price,season\r\nP-1,\"Mas; \"\"Le Clos\"\"\",129.90,high\r\nP-3,\"'=SUM(A1)\",80.00,low\r\n"
    );
    // Un autre compte : ni les fichiers, ni les lignes.
    let bob = signup(s.port, "bob@example.org").await;
    assert_eq!(get(s.port, &bob, "/imports/1/report").await.status, 404);
    assert_eq!(
        get(s.port, &bob, "/exports/listings.csv").await.text(),
        "\u{feff}reference,title,price,season\r\n"
    );
    // Sans session : la connexion.
    assert_eq!(send(s.port, "GET", "/exports/listings.csv", &[], b"").await.status, 303);

    // Un fichier qui n'est pas le flux attendu : le `check` de l'action
    // répond, rien n'est gardé.
    let before = objects(&s.store);
    let done = post(
        s.port,
        &ana,
        "import_file",
        &[("doc", Some("x.csv"), b"a;b\r\n1;2\r\n")],
    )
    .await;
    assert_eq!(done.error(), Some("bad_feed"), "{}", done.head);
    assert_eq!(objects(&s.store), before);
}

// ---- Sur un seau ----
//
// Contre un MinIO local, jamais un compte de nuage ; sauté si
// `LINGOT_TEST_S3` n'est pas posé (même voie que `tests/s3.rs`) :
//
// ```text
// docker run -d --rm -p 127.0.0.1:8103:9000 -e MINIO_ROOT_USER=lingottest \
//   -e MINIO_ROOT_PASSWORD=lingottestsecret cgr.dev/chainguard/minio server /data
// LINGOT_TEST_S3=http://localhost:8103 cargo test -p lingot-web --test extension_files
// ```

/// Le fichier envoyé est lu dans le seau pour le module ; le fichier produit
/// y est rangé avant la transaction, et retiré si l'action est refusée.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn on_a_bucket_files_cross_the_boundary_the_same_way() {
    use lingot_store::objects::ObjectStore;
    let Ok(endpoint) = std::env::var("LINGOT_TEST_S3") else {
        eprintln!("LINGOT_TEST_S3 is not set: bucket test skipped");
        return;
    };
    let endpoint = endpoint.trim_end_matches('/').to_string();
    let dir = fresh("bucket");
    let prefix = format!("extfiles-{}/", std::process::id());
    let storage = format!(
        "[storage]\nbackend = \"s3\"\nendpoint = \"{endpoint}\"\nregion = \"us-east-1\"\nbucket = \"lingot-test\"\nprefix = \"{prefix}\"\naccess_key = \"S3_ACCESS\"\nsecret_key = \"S3_SECRET\"\n"
    );
    write_faulty(&dir, &format!("{TOML}{storage}"));
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let data = dir.join("db.redb");
    let store = Arc::new(Store::open(&data, &program.schema.trees, 16 << 20).unwrap());
    let spool = lingot_store::objects::spool_of(&data);
    std::fs::create_dir_all(&spool).unwrap();
    let s3 = Arc::new(lingot_web::s3::S3Objects::new(
        program.config.storage.s3.clone().unwrap(),
        "lingottest".into(),
        "lingottestsecret".into(),
        spool,
    ));
    store.set_objects(s3.clone(), lingot_web::storage_quota(&program));
    {
        let s3 = s3.clone();
        tokio::task::spawn_blocking(move || s3.create_bucket())
            .await
            .unwrap()
            .unwrap();
    }
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store.clone(), program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    let s = Served {
        port,
        dir,
        store,
        server,
        app,
    };
    let in_bucket = |sha: lingot_store::objects::Sha| {
        let s3 = s3.clone();
        async move {
            tokio::task::spawn_blocking(move || s3.size(&sha))
                .await
                .unwrap()
                .unwrap()
        }
    };

    let ana = signup(port, "ana@example.org").await;
    let content: Vec<u8> = (0..2000u32).map(|i| (i % 251) as u8).collect();
    let done = post(port, &ana, "dup", &[("doc", Some("source.bin"), &content)]).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert!(docs(port, &ana).await.contains("[1|copy.bin|2000||copy]"));
    // La copie que le module a rendue est dans le seau, sous son empreinte.
    let sha = lingot_store::objects::sha256(&content);
    assert_eq!(in_bucket(sha).await, Some(2000));
    // Le téléchargement suit la voie d'un fichier reçu : une adresse signée.
    let got = get(port, &ana, "/docs/1").await;
    assert_eq!(got.status, 302, "{}", got.head);
    let url = got.header("location").unwrap();
    assert!(url.starts_with(&format!("{endpoint}/lingot-test/{prefix}")), "{url}");
    assert!(
        url.contains("response-content-type=application%2Foctet-stream"),
        "{url}"
    );

    // Un fichier produit puis refusé par l'action ne reste pas dans le seau.
    let done = post_plain(port, &ana, "refuse", "kind=0").await;
    assert_eq!(done.error(), Some("refused"), "{}", done.head);
    assert_eq!(in_bucket(lingot_store::objects::sha256(b"hello")).await, None);
    // Un export ne range rien : il est servi par le serveur.
    let file = get(port, &ana, "/export").await;
    assert_inert(&file);
    drop(s);
}

/// Issue #25 : une file pleine n'est pas un débit épuisé. Atlas a reçu
/// `extension_rate_limited` à 16 et 64 connexions, a relevé
/// `budgets_per_minute`, et rien n'a changé : c'était `caller_waiting`.
/// Le refus nomme maintenant ce réglage, et le relever lève le refus.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_full_queue_names_caller_waiting_and_raising_it_admits_the_export() {
    use lingot_web::extgate::{Caller, Share};
    // Relever la file seule fait attendre ; avec la part de tous les fils,
    // l'export passe à côté de la requête tenue.
    for (name, waiting, percent, admitted) in [("queue1", 1, 25, false), ("queue2", 2, 100, true)] {
        let dir = fresh(name);
        write_faulty(
            &dir,
            &format!("{TOML}caller_waiting = {waiting}\ncaller_share_percent = {percent}\n"),
        );
        let s = serve(dir).await;
        let ana = signup(s.port, "ana@example.org").await;
        assert_eq!(get(s.port, &ana, "/export").await.status, 200);
        // Une requête d'ana tient sa place (en cours) pendant l'export.
        let rule = Share {
            waiting,
            percent,
            ..Share::default()
        };
        let held = s
            .app
            .ext_gate()
            .enter_with(Caller::Account(1), false, u64::MAX, rule)
            .await
            .unwrap();
        let r = tokio::time::timeout(std::time::Duration::from_secs(20), get(s.port, &ana, "/export"))
            .await
            .expect("the export waits for the held place");
        if admitted {
            assert_eq!(r.status, 200, "{}", r.text());
        } else {
            assert_eq!(r.status, 429, "{}", r.head);
            assert!(r.text().contains("extension_queue_full"), "{}", r.text());
            assert!(r.text().contains("caller_waiting"), "{}", r.text());
            assert!(!r.text().contains("budgets_per_minute"), "{}", r.text());
            assert_eq!(r.header("retry-after"), Some("1"), "{}", r.head);
            // Rapport n° 78, m1 : une action refusée par la file, par
            // formulaire, dit aussi de revenir dans une seconde.
            let form = post_plain(s.port, &ana, "keep", "kind=0").await;
            assert_eq!(form.error(), Some("extension_queue_full"), "{}", form.head);
            assert_eq!(form.header("retry-after"), Some("1"), "{}", form.head);
        }
        drop(held);
        assert_eq!(get(s.port, &ana, "/export").await.status, 200);
    }
}

/// Issue #7 : `through f type "..."` sert le type déclaré, toujours en pièce
/// jointe inerte ; l'erreur d'un téléchargement demandé par un programme
/// (sans `text/html` dans `Accept`) prend la forme des erreurs de l'API, et
/// un navigateur garde la page d'erreur.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_produced_file_has_its_declared_type_and_errors_answer_a_program_in_json() {
    let dir = fresh("typed");
    write_faulty(&dir, &TOML.replace("file_bytes = 4096", "file_bytes = 1024"));
    std::fs::write(
        dir.join("app.lingot"),
        SOURCE.replace(
            "download \"/export\" () from my_docs() through shout;",
            "download \"/export\" () from my_docs() through shout type \"text/csv\";",
        ),
    )
    .unwrap();
    let s = serve(dir).await;
    let ana = signup(s.port, "ana@example.org").await;
    let done = post_plain(s.port, &ana, "keep", "kind=0").await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);

    let file = get(s.port, &ana, "/export").await;
    assert_inert(&file);
    assert_eq!(
        file.header("content-type"),
        Some("text/csv; charset=utf-8"),
        "{}",
        file.head
    );

    // Vingt lignes de plus pèsent plus de 1 024 octets de JSON : 400.
    for _ in 0..20 {
        post_plain(s.port, &ana, "keep", "kind=0").await;
    }
    let program = send(s.port, "GET", "/export", &[("cookie", &ana), ("accept", "*/*")], b"").await;
    assert_eq!(program.status, 400, "{}", program.head);
    assert!(
        program
            .header("content-type")
            .unwrap_or("")
            .starts_with("application/json"),
        "{}",
        program.head
    );
    assert!(
        program
            .text()
            .starts_with("{\"error\":{\"code\":\"too_costly\",\"why\":\"the rows of the view"),
        "{}",
        program.text()
    );
    assert_eq!(program.error(), Some("too_costly"), "{}", program.head);
    assert!(
        program.header("vary").unwrap_or("").contains("Accept"),
        "{}",
        program.head
    );
    let browser = send(
        s.port,
        "GET",
        "/export",
        &[
            ("cookie", &ana),
            ("accept", "text/html,application/xhtml+xml,*/*;q=0.8"),
        ],
        b"",
    )
    .await;
    assert_eq!(browser.status, 400, "{}", browser.head);
    assert!(
        browser.header("content-type").unwrap_or("").starts_with("text/html"),
        "{}",
        browser.head
    );
    assert!(
        browser.header("vary").unwrap_or("").contains("Accept"),
        "{}",
        browser.head
    );
    // Un anonyme est toujours renvoyé à la connexion, programme ou non.
    let anon = send(s.port, "GET", "/export", &[("accept", "application/json")], b"").await;
    assert_eq!(anon.status, 303, "{}", anon.head);
}

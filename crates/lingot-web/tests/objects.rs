//! Magasin d'objets (10 décembre 2026), de bout en bout : un fichier
//! téléversé va dans le magasin sous son empreinte SHA-256, la base n'en
//! garde que la référence ; il est servi en flux, empreinte vérifiée, avec
//! `ETag`, 304 et `Range`, sous la règle de sa vue ; les quotas défont
//! l'action ; le ramasse-miettes retire ce qu'aucune ligne ne référence.

use lingot_store::Store;
use lingot_store::objects::{LocalObjects, ObjectStore, Quota, hex, sha256};
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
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
        let at = text.find(&key).unwrap_or_else(|| panic!("no field {name}")) + key.len();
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

/// Le corps qu'envoie un navigateur.
fn multipart(parts: &[Part]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, filename, data) in parts {
        out.extend_from_slice(format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"").as_bytes());
        if let Some(f) = filename {
            out.extend_from_slice(b"; filename=\"");
            out.extend_from_slice(f.as_bytes());
            out.extend_from_slice(b"\"\r\nContent-Type: application/octet-stream");
        }
        out.extend_from_slice(b"\r\n\r\n");
        out.extend_from_slice(data);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    out
}

const TOML: &str = "name = \"obj\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/o.redb\"\n[uploads]\nmax_file_bytes = 4000000\n";

const SOURCE: &str = "
table docs (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  doc file not null
);
action add(doc file) as begin insert into docs (owner, doc) values (session.user_id, :doc); end;
policy add: authenticated;
action remove(id id) as begin delete from docs where id = :id and owner = session.user_id; end;
policy remove: authenticated;
view doc_file(id id) returns one as select d.doc from docs d where d.id = :id;
policy doc_file: exists (select 1 from docs d where d.id = :id and d.owner = session.user_id);
download \"/docs/{id}\" (id id) from doc_file(id => :id);
download \"/pics/{id}\" (id id) from doc_file(id => :id) as image;
page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () authenticated render \"home.html\";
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
        "<p>e={{request.error}}</p><form lingot-action=\"add\"><input type=\"file\" name=\"doc\"></form><form lingot-action=\"remove\"><input name=\"id\"></form>",
    ),
];

struct Served {
    port: u16,
    dir: PathBuf,
    store: Arc<Store>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn start(name: &str, quota: Quota) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-objects-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap();
    let data = dir.join("db.redb");
    let store = Arc::new(Store::open(&data, &program.schema.trees, 16 << 20).unwrap());
    store.set_objects(Arc::new(LocalObjects::beside(&data)), quota);
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store.clone(), program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served {
        port,
        dir,
        store,
        server,
    }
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

/// Jeton CSRF de la session, lu dans une page qu'elle peut afficher.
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

/// Poste un formulaire ordinaire.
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

async fn add(port: u16, cookie: &str, name: &str, bytes: &[u8]) -> Resp {
    post(port, cookie, "add", &[("doc", Some(name), bytes)]).await
}

fn content(n: usize, seed: u8) -> Vec<u8> {
    (0..n).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect()
}

/// Le contenu va au magasin sous son empreinte ; deux envois du même
/// contenu ne le rangent qu'une fois ; la base n'en garde que la
/// référence.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_lives_in_the_store_under_its_fingerprint() {
    let s = start("store", Quota::default()).await;
    let ana = signup(s.port, "ana@example.org").await;
    let pdf = [b"%PDF-1.7\n".as_slice(), &content(700_000, 3)].concat();
    for _ in 0..2 {
        let done = add(s.port, &ana, "a.pdf", &pdf).await;
        assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    }
    let sha = sha256(&pdf);
    let objects = LocalObjects::beside(&s.dir.join("db.redb"));
    let path = objects.path_of(&sha);
    assert_eq!(std::fs::read(&path).unwrap(), pdf);
    assert!(
        path.ends_with(format!("{}/{}", &hex(&sha)[..2], hex(&sha))),
        "{}",
        path.display()
    );
    let u = lingot_store::objects::usage(&s.store.read().unwrap()).unwrap();
    assert_eq!((u.refs, u.objects, u.bytes, u.legacy), (2, 1, pdf.len() as u64, 0));
    // Rien ne reste dans le dossier d'attente.
    let spool: Vec<_> = std::fs::read_dir(objects.spool_dir()).unwrap().flatten().collect();
    assert!(spool.is_empty(), "{spool:?}");

    // Servi en flux : les octets exacts, l'empreinte pour `ETag`.
    let got = send(s.port, "GET", "/docs/1", &[("cookie", &ana)], b"").await;
    assert_eq!(got.status, 200, "{}", got.head);
    assert_eq!(got.body, pdf);
    let etag = format!("\"{}\"", hex(&sha));
    assert_eq!(got.header("etag"), Some(etag.as_str()));
    assert_eq!(got.header("accept-ranges"), Some("bytes"));
    assert_eq!(got.header("content-length"), Some(pdf.len().to_string().as_str()));
    assert_eq!(got.header("x-content-type-options"), Some("nosniff"));
    assert!(got.header("content-disposition").unwrap().starts_with("attachment; "));

    // 304 pour qui a déjà ce contenu.
    let again = send(
        s.port,
        "GET",
        "/docs/2",
        &[("cookie", &ana), ("if-none-match", &etag)],
        b"",
    )
    .await;
    assert_eq!((again.status, again.body.len()), (304, 0), "{}", again.head);

    // Plages : 206, 416, `If-Range`.
    let part = send(
        s.port,
        "GET",
        "/docs/1",
        &[("cookie", &ana), ("range", "bytes=100-199")],
        b"",
    )
    .await;
    assert_eq!(part.status, 206, "{}", part.head);
    assert_eq!(part.body, &pdf[100..200]);
    assert_eq!(
        part.header("content-range"),
        Some(format!("bytes 100-199/{}", pdf.len()).as_str())
    );
    let tail = send(
        s.port,
        "GET",
        "/docs/1",
        &[("cookie", &ana), ("range", "bytes=-10")],
        b"",
    )
    .await;
    assert_eq!((tail.status, tail.body.as_slice()), (206, &pdf[pdf.len() - 10..]));
    let out = send(
        s.port,
        "GET",
        "/docs/1",
        &[("cookie", &ana), ("range", "bytes=99999999-")],
        b"",
    )
    .await;
    assert_eq!(out.status, 416, "{}", out.head);
    assert_eq!(
        out.header("content-range"),
        Some(format!("bytes */{}", pdf.len()).as_str())
    );
    let changed = send(
        s.port,
        "GET",
        "/docs/1",
        &[("cookie", &ana), ("range", "bytes=0-9"), ("if-range", "\"other\"")],
        b"",
    )
    .await;
    assert_eq!((changed.status, changed.body.len()), (200, pdf.len()));
    // `HEAD` : les en-têtes, aucun octet.
    let head = send(s.port, "HEAD", "/docs/1", &[("cookie", &ana)], b"").await;
    assert_eq!(head.status, 200);
    assert!(head.body.is_empty());
    assert_eq!(head.header("content-length"), Some(pdf.len().to_string().as_str()));
    // Un PDF n'est jamais une image affichée, même par une route `as image`.
    let pic = send(s.port, "GET", "/pics/1", &[("cookie", &ana)], b"").await;
    assert_eq!(pic.status, 404);
}

/// La règle de la vue est jugée à chaque requête, plage comprise.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_served_only_under_the_rule_of_its_row() {
    let s = start("rule", Quota::default()).await;
    let ana = signup(s.port, "ana@example.org").await;
    let bob = signup(s.port, "bob@example.org").await;
    let bytes = content(5000, 1);
    let done = add(s.port, &ana, "a.bin", &bytes).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    for headers in [
        vec![("cookie", bob.as_str())],
        vec![("cookie", bob.as_str()), ("range", "bytes=0-9")],
    ] {
        let r = send(s.port, "GET", "/docs/1", &headers, b"").await;
        assert_eq!(r.status, 403, "{}", r.head);
        assert!(!r.body.windows(8).any(|w| w == &bytes[..8]));
    }
    let anon = send(s.port, "GET", "/docs/1", &[], b"").await;
    assert_eq!(anon.status, 303);
}

/// Un objet altéré sur le disque n'est jamais servi entier : la réponse
/// est coupée avant sa fin.
#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_object_is_cut_before_its_end() {
    let s = start("damaged", Quota::default()).await;
    let ana = signup(s.port, "ana@example.org").await;
    let bytes = content(600_000, 9);
    let done = add(s.port, &ana, "a.bin", &bytes).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let path = LocalObjects::beside(&s.dir.join("db.redb")).path_of(&sha256(&bytes));
    let mut bad = bytes.clone();
    bad[1000] ^= 1;
    std::fs::write(&path, &bad).unwrap();
    let got = send(s.port, "GET", "/docs/1", &[("cookie", &ana)], b"").await;
    assert!(got.body.len() < bytes.len(), "{} of {}", got.body.len(), bytes.len());
    let part = send(
        s.port,
        "GET",
        "/docs/1",
        &[("cookie", &ana), ("range", "bytes=0-9")],
        b"",
    )
    .await;
    assert!(part.body.is_empty(), "{}", part.head);
}

/// `[storage] max_bytes` et `max_account_bytes` : l'action est défaite avec
/// `quota_exceeded` ; un contenu déjà rangé ne compte qu'une fois pour
/// l'application.
#[tokio::test(flavor = "multi_thread")]
async fn quotas_undo_the_action() {
    let s = start(
        "quota",
        Quota {
            max_bytes: Some(25_000),
            max_account_bytes: Some(30_000),
        },
    )
    .await;
    let ana = signup(s.port, "ana@example.org").await;
    let bob = signup(s.port, "bob@example.org").await;
    let a = content(10_000, 1);
    for (who, bytes, want) in [
        (&ana, a.clone(), None),
        (&ana, a.clone(), None),
        (&ana, content(10_000, 2), None),
        // Ana : 30 000 octets à son compte, la borne est atteinte.
        (&ana, content(10, 3), Some("quota_exceeded")),
        // Bob : l'application a 20 000 octets distincts ; 10 000 de plus
        // dépassent 25 000.
        (&bob, content(10_000, 4), Some("quota_exceeded")),
        (&bob, content(4_000, 5), None),
    ] {
        let done = add(s.port, who, "f.bin", &bytes).await;
        assert_eq!(done.error(), want, "{}", done.head);
    }
    let u = lingot_store::objects::usage(&s.store.read().unwrap()).unwrap();
    assert_eq!((u.refs, u.objects, u.bytes), (4, 3, 24_000));
}

/// Le ramasse-miettes retire l'objet d'une ligne supprimée, garde ceux qui
/// sont référencés, ceux trop récents et ceux d'un envoi en cours.
#[tokio::test(flavor = "multi_thread")]
async fn the_collector_removes_only_unreferenced_objects() {
    let s = start("gc", Quota::default()).await;
    let ana = signup(s.port, "ana@example.org").await;
    let (a, b) = (content(3000, 1), content(3000, 2));
    for bytes in [&a, &b] {
        let done = add(s.port, &ana, "f.bin", bytes).await;
        assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    }
    let done = post_plain(s.port, &ana, "remove", "id=1").await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let objects = LocalObjects::beside(&s.dir.join("db.redb"));
    let inflight = s.store.inflight();
    // Règle changée le 10 décembre 2026 (rapport n° 60, G1) : l'objet d'une
    // ligne supprimée part dès la validation, sans attendre le
    // ramasse-miettes. Celui-ci garde les restes d'un envoi abandonné ou
    // d'un arrêt brutal : l'essai remet donc l'objet, sans ligne, comme un
    // tel reste, et la suite est inchangée.
    for _ in 0..100 {
        if !objects.path_of(&sha256(&a)).exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        !objects.path_of(&sha256(&a)).exists(),
        "removed with its last reference"
    );
    objects.put_bytes(&sha256(&a), &a).unwrap();
    let collect = |grace: Duration| {
        lingot_store::objects::collect(&s.store, &objects, &inflight, grace, SystemTime::now()).unwrap()
    };
    // Trop récent : gardé.
    let c = collect(Duration::from_secs(3600));
    assert_eq!((c.seen, c.deleted), (2, 0));
    // Pris par un envoi en cours : gardé.
    let held = inflight.hold(&sha256(&a));
    let c = collect(Duration::ZERO);
    assert_eq!((c.deleted, c.kept), (0, 1));
    drop(held);
    let c = collect(Duration::ZERO);
    assert_eq!((c.seen, c.deleted), (2, 1));
    assert!(!objects.path_of(&sha256(&a)).exists());
    assert_eq!(std::fs::read(objects.path_of(&sha256(&b))).unwrap(), b);
    let got = send(s.port, "GET", "/docs/2", &[("cookie", &ana)], b"").await;
    assert_eq!((got.status, got.body.as_slice()), (200, b.as_slice()));
}

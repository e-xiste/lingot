//! Rapport n° 60 (10 décembre 2026), stockage sur le disque local : un
//! objet part avec sa dernière référence (G1), un envoi refusé ne laisse
//! rien quand plusieurs comptes envoient ensemble (G2), un objet manquant
//! ou altéré est une erreur et non un 200 au corps vide (m11, m13).

use lingot_store::Store;
use lingot_store::objects::{LocalObjects, ObjectStore, Quota, sha256};
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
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

const TOML: &str = "name = \"obj\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/o.redb\"\n[uploads]\nmax_file_bytes = ";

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
action add_fail(doc file) as begin check 1 = 2 else 'nope'; insert into docs (owner, doc) values (session.user_id, :doc); end;
policy add_fail: authenticated;
action replace(id id, doc file) as begin update docs set doc = :doc where id = :id and owner = session.user_id; end;
policy replace: authenticated;
action add_ruled(doc file, n id) as begin insert into docs (owner, doc) values (session.user_id, :doc); end;
policy add_ruled: exists (select 1 from docs x where x.id = :n and x.owner = session.user_id);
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
        "<p>e={{request.error}}</p><form lingot-action=\"add\"><input type=\"file\" name=\"doc\"></form><form lingot-action=\"remove\"><input name=\"id\"></form><form lingot-action=\"add_fail\"><input type=\"file\" name=\"doc\"></form><form lingot-action=\"replace\"><input name=\"id\"><input type=\"file\" name=\"doc\"></form><form lingot-action=\"add_ruled\"><input name=\"n\"><input type=\"file\" name=\"doc\"></form>",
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
    start_app(name, quota, 4_000_000).await
}

/// `max_file` : `[uploads] max_file_bytes`.
async fn start_app(name: &str, quota: Quota, max_file: usize) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-r60-app-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), format!("{TOML}{max_file}\n")).unwrap();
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

async fn add(port: u16, cookie: &str, name: &str, bytes: &[u8]) -> Resp {
    post(port, cookie, "add", &[("doc", Some(name), bytes)]).await
}

fn content(n: usize, seed: u8) -> Vec<u8> {
    (0..n).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect()
}

/// Les objets du magasin local : (nombre, octets), hors fichiers d'attente.
fn on_disk(s: &Served) -> (usize, u64) {
    let local = LocalObjects::beside(&s.dir.join("db.redb"));
    let root = local.local_root().unwrap();
    let mut n = 0;
    let mut bytes = 0;
    for d in std::fs::read_dir(root).into_iter().flatten().flatten() {
        if d.file_name().len() != 2 {
            continue;
        }
        for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
            n += 1;
            bytes += f.metadata().map_or(0, |m| m.len());
        }
    }
    (n, bytes)
}

/// Attend que le magasin ne tienne plus que `want` objets (les retraits se
/// font hors de la requête), au plus cinq secondes.
async fn settles_at(s: &Served, want: usize) -> (usize, u64) {
    for _ in 0..100 {
        if on_disk(s).0 == want {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    on_disk(s)
}

fn refs(s: &Served) -> u64 {
    let r = s.store.read().unwrap();
    lingot_store::objects::usage(&r).unwrap().refs
}

/// G1 : un compte sous son quota ne remplit plus le disque en envoyant puis
/// en supprimant, ou en remplaçant. Avant : chaque objet déréférencé
/// attendait le ramasse-miettes (118 Mo en 2,2 s pour un quota de 2 Mio).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g1_an_object_leaves_with_its_last_reference() {
    let quota = Quota {
        max_bytes: Some(5 << 20),
        max_account_bytes: Some(2 << 20),
    };
    let s = start("g1", quota).await;
    let ana = signup(s.port, "ana@example.org").await;
    let mut peak = 0;
    for k in 0..12u8 {
        let done = add(s.port, &ana, "c.bin", &content(1_900_000, k)).await;
        assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
        let id = (k as u32 + 1).to_string();
        let token = csrf(s.port, &ana).await;
        let gone = send(
            s.port,
            "POST",
            "/_action/remove",
            &[FORM, ("cookie", &ana)],
            format!("_csrf={token}&_back=%2F&id={id}").as_bytes(),
        )
        .await;
        assert_eq!((gone.status, gone.error()), (303, None), "{}", gone.head);
        peak = peak.max(on_disk(&s).1);
    }
    assert_eq!(refs(&s), 0);
    assert_eq!(settles_at(&s, 0).await, (0, 0));
    // Remplacement : l'ancien contenu part quand le nouveau est attaché.
    let done = add(s.port, &ana, "c.bin", &content(1_900_000, 100)).await;
    assert_eq!(done.status, 303, "{}", done.head);
    for k in 0..12u8 {
        let done = post(
            s.port,
            &ana,
            "replace",
            &[
                ("id", None, b"13"),
                ("doc", Some("c.bin"), &content(1_900_000, 101 + k)),
            ],
        )
        .await;
        assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
        peak = peak.max(on_disk(&s).1);
    }
    assert_eq!(refs(&s), 1);
    assert_eq!(settles_at(&s, 1).await, (1, 1_900_000));
    // Jamais plus que le quota de l'application sur le disque, à un envoi
    // en cours près : 24 envois de 1,9 Mo en faisaient 45 Mo.
    assert!(peak <= (5 << 20) + 2 * 1_900_000, "{peak} bytes at the peak");

    // Le même contenu tenu par deux lignes ne part qu'avec la seconde.
    let same = content(50_000, 7);
    for _ in 0..2 {
        assert_eq!(add(s.port, &ana, "s.bin", &same).await.error(), None);
    }
    let token = csrf(s.port, &ana).await;
    let body = format!("_csrf={token}&_back=%2F&id=14");
    send(
        s.port,
        "POST",
        "/_action/remove",
        &[FORM, ("cookie", &ana)],
        body.as_bytes(),
    )
    .await;
    assert_eq!(settles_at(&s, 2).await.0, 2);
    let got = send(s.port, "GET", "/docs/15", &[("cookie", &ana)], b"").await;
    assert!(got.status == 200 && got.body == same);
}

/// G2 : les objets d'envois refusés ne restent pas quand plusieurs comptes
/// envoient en même temps. Avant : `discard` abandonnait dès qu'un autre
/// retrait tenait le verrou (un objet refusé sur trois restait).
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn g2_refused_uploads_leave_nothing_under_concurrency() {
    let quota = Quota {
        max_bytes: Some(1_000_000),
        max_account_bytes: None,
    };
    let s = start("g2", quota).await;
    let first = signup(s.port, "first@example.org").await;
    assert_eq!(add(s.port, &first, "full.bin", &content(900_000, 1)).await.status, 303);
    let mut accounts = Vec::new();
    for k in 0..16 {
        accounts.push(signup(s.port, &format!("u{k}@example.org")).await);
    }
    let mut refused = 0;
    for round in 0..4u8 {
        let mut tasks = Vec::new();
        for (k, cookie) in accounts.iter().enumerate() {
            let (port, cookie) = (s.port, cookie.clone());
            let bytes = content(300_000, round.wrapping_mul(16).wrapping_add(k as u8).wrapping_add(50));
            tasks.push(tokio::spawn(async move {
                let r = add(port, &cookie, "s.bin", &bytes).await;
                r.error().map(str::to_string)
            }));
        }
        for t in tasks {
            if t.await.unwrap().as_deref() == Some("quota_exceeded") {
                refused += 1;
            }
        }
    }
    assert_eq!(refused, 64);
    assert_eq!(refs(&s), 1);
    assert_eq!(settles_at(&s, 1).await, (1, 900_000));
    assert_eq!(s.store.inflight().orphans(), 0);
}

/// G2, pendant une sauvegarde qui recopie les objets : rien n'est retiré
/// tant qu'elle dure, et le retrait remis se fait ensuite.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn g2_a_removal_put_off_by_a_backup_is_done_after_it() {
    let s = start("g2-backup", Quota::default()).await;
    let ana = signup(s.port, "ana@example.org").await;
    // La sauvegarde : un fil qui tient la pause jusqu'au signal.
    let inflight = s.store.inflight();
    let (taken_tx, taken_rx) = std::sync::mpsc::channel::<()>();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let backup = std::thread::spawn(move || {
        let _paused = inflight.pause();
        taken_tx.send(()).unwrap();
        let _ = wait.recv();
    });
    taken_rx.recv().unwrap();
    let refused = post(s.port, &ana, "add_fail", &[("doc", Some("a.bin"), &content(50_000, 3))]).await;
    assert_eq!(refused.error(), Some("nope"), "{}", refused.head);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(on_disk(&s).0, 1, "kept while the backup copies the store");
    release.send(()).unwrap();
    backup.join().unwrap();
    let store = s.store.clone();
    let removed = tokio::task::spawn_blocking(move || {
        let objects = store.objects();
        lingot_store::objects::reap(&store, &*objects).unwrap()
    })
    .await
    .unwrap();
    assert_eq!(removed, 1);
    assert_eq!(on_disk(&s).0, 0);
}

/// m11 et m13 : un objet manquant ou altéré reçoit 500 `storage` avant le
/// premier en-tête, sans un octet. Avant : 200 et corps vide pour un objet
/// manquant ; au-delà de 4 Mio, un objet altéré partait presque entier.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn m11_m13_a_missing_or_damaged_object_is_an_error_not_an_empty_200() {
    let s = start_app("m11", Quota::default(), 8_000_000).await;
    let ana = signup(s.port, "ana@example.org").await;
    let small = content(100_000, 1);
    let big = content(5_000_000, 2);
    assert_eq!(add(s.port, &ana, "small.bin", &small).await.status, 303);
    assert_eq!(add(s.port, &ana, "big.bin", &big).await.status, 303);
    let local = LocalObjects::beside(&s.dir.join("db.redb"));
    // Sains : servis.
    let got = send(s.port, "GET", "/docs/2", &[("cookie", &ana)], b"").await;
    assert!(got.status == 200 && got.body == big);

    // 5 Mo altérés (plus que l'ancien seuil de 4 Mio) : rien ne part.
    let path = local.path_of(&sha256(&big));
    let mut bad = big.clone();
    bad[4_500_000] ^= 1;
    std::fs::write(&path, &bad).unwrap();
    for range in [None, Some("bytes=0-9")] {
        let mut headers = vec![("cookie", ana.as_str())];
        if let Some(r) = range {
            headers.push(("range", r));
        }
        let got = send(s.port, "GET", "/docs/2", &headers, b"").await;
        assert_eq!((got.status, got.error()), (500, Some("storage")), "{}", got.head);
        assert!(got.body.is_empty());
    }
    // Remis en état : resservi.
    std::fs::write(&path, &big).unwrap();
    let got = send(s.port, "GET", "/docs/2", &[("cookie", &ana)], b"").await;
    assert!(got.status == 200 && got.body == big);

    // Manquant : 500 pour `GET`, une plage et `HEAD`.
    std::fs::remove_file(local.path_of(&sha256(&small))).unwrap();
    for (method, range) in [("GET", None), ("GET", Some("bytes=0-9")), ("HEAD", None)] {
        let mut headers = vec![("cookie", ana.as_str())];
        if let Some(r) = range {
            headers.push(("range", r));
        }
        let got = send(s.port, method, "/docs/1", &headers, b"").await;
        assert_eq!(
            (got.status, got.error()),
            (500, Some("storage")),
            "{method} {}",
            got.head
        );
        assert!(got.body.is_empty());
    }
    // La règle passe toujours avant : un autre compte ne l'apprend pas.
    let bob = signup(s.port, "bob@example.org").await;
    let other = send(s.port, "GET", "/docs/1", &[("cookie", &bob)], b"").await;
    assert_eq!(other.status, 403);
}

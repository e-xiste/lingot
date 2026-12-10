//! Rapport n° 59 (10 décembre 2026) : réception `multipart` bornée et sans
//! récursion (G1), quotas jugés avant et pendant la réception (G2), service
//! d'un fichier sans fil par client (G3), marque de vérification liée à
//! l'objet (M1).

use lingot_store::Store;
use lingot_store::objects::{LocalObjects, ObjectStore, Quota, sha256};
use lingot_web::app::App;
use lingot_web::multipart::{self, Refusal, Splitter};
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
    let dir = std::env::temp_dir().join(format!("lingot-web-r59-app-{}-{name}", std::process::id()));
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

/// Comme `send`, mais le serveur peut répondre et fermer avant d'avoir lu
/// tout le corps : une écriture ou une lecture coupée n'est pas une erreur.
async fn send_cut(port: u16, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!(
        "POST {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncontent-length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    let (mut rd, mut wr) = s.split();
    let write = async {
        let _ = wr.write_all(req.as_bytes()).await;
        let _ = wr.write_all(body).await;
    };
    let read = async {
        let mut raw = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match rd.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => raw.extend_from_slice(&buf[..n]),
            }
        }
        raw
    };
    let (_, raw) = tokio::join!(write, read);
    parse(&raw)
}

fn spool_files(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |d| d.flatten().count())
}

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-web-r59-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// G1 : dix mille parties fichier dans un seul paquet. Avant : deux cadres
/// de pile et une copie du reste du paquet par partie (débordement de pile
/// vers 5 000), un fichier d'attente et un `fsync` par partie. Après : une
/// boucle, et rien d'écrit pour une partie vide.
#[test]
fn g1_ten_thousand_parts_in_one_packet_neither_recurse_nor_write() {
    let dir = tmp("g1-many");
    let mut body = Vec::new();
    for i in 0..10_000 {
        body.extend_from_slice(
            format!("--x\r\nContent-Disposition: form-data; name=\"f{i}\"; filename=\"f\"\r\n\r\n\r\n").as_bytes(),
        );
    }
    body.extend_from_slice(b"--x--\r\n");
    let mut s = Splitter::new("x", &dir, |_: &str| Some(1000)).max_parts(20_000);
    s.feed(&body).unwrap();
    assert_eq!(s.files.len(), 10_000);
    assert!(s.files.iter().all(|f| f.size == 0 && f.done.is_none() && !f.over));
    assert_eq!(spool_files(&dir), 0, "an empty part wrote a file");
    assert_eq!(multipart::parse(&s.skeleton, "x", 20_000).unwrap().len(), 10_000);
    let _ = std::fs::remove_dir_all(&dir);
}

/// G1 : le nombre de parties est borné pendant le découpage, pas à la fin
/// du corps, et un second fichier du même champ est refusé avant d'ouvrir
/// son fichier d'attente.
#[test]
fn g1_parts_are_bounded_while_the_body_is_split() {
    let dir = tmp("g1-bound");
    // La reproduction du testeur : 6 000 fois le même champ, un octet.
    let part = b"--x\r\nContent-Disposition: form-data; name=\"avatar\"; filename=\"f\"\r\n\r\nX\r\n";
    let mut body = part.repeat(6000);
    body.extend_from_slice(b"--x--\r\n");
    let mut s = Splitter::new("x", &dir, |_: &str| Some(1000));
    match s.feed(&body) {
        Err(Refusal::Malformed(why)) => assert_eq!(why, multipart::SAME_NAME),
        other => panic!("{other:?}"),
    }
    assert_eq!(s.files.len(), 1);
    assert!(spool_files(&dir) <= 1);
    drop(s);
    // Des champs tous différents : arrêt à la borne.
    let mut body = Vec::new();
    for i in 0..6000 {
        body.extend_from_slice(
            format!("--x\r\nContent-Disposition: form-data; name=\"f{i}\"; filename=\"f\"\r\n\r\nX\r\n").as_bytes(),
        );
    }
    body.extend_from_slice(b"--x--\r\n");
    for step in [1usize, 77, 4096, body.len()] {
        let mut s = Splitter::new("x", &dir, |_: &str| Some(1000)).max_parts(5);
        let refused = body.chunks(step).find_map(|c| s.feed(c).err());
        match refused {
            Some(Refusal::Malformed(why)) => assert_eq!(why, multipart::TOO_MANY_PARTS, "{step}"),
            other => panic!("{step}: {other:?}"),
        }
        assert!(s.files.len() <= 5, "{step}");
        assert!(spool_files(&dir) <= 5, "{step}");
    }
    // Les champs texte comptent aussi.
    let mut body = Vec::new();
    for i in 0..100 {
        body.extend_from_slice(format!("--x\r\nContent-Disposition: form-data; name=\"t{i}\"\r\n\r\nv\r\n").as_bytes());
    }
    let mut s = Splitter::new("x", &dir, |_: &str| Some(1000)).max_parts(8);
    assert!(matches!(s.feed(&body), Err(Refusal::Malformed(_))));
    drop(s);
    assert_eq!(spool_files(&dir), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// G1 : la boucle rend les mêmes fichiers et le même squelette quelle que
/// soit la taille des paquets, délimiteur à cheval compris.
#[test]
fn g1_the_split_does_not_depend_on_packet_sizes() {
    let dir = tmp("g1-steps");
    // Des débuts de délimiteur partout, jamais le délimiteur entier.
    let a: Vec<u8> = b"\r\n--XY\r-\r\n-\r\n--X".iter().copied().cycle().take(700).collect();
    let b = content(5000, 9);
    let mut body = Vec::new();
    body.extend_from_slice(b"--XYZ\r\nContent-Disposition: form-data; name=\"_csrf\"\r\n\r\ntok\r\n");
    body.extend_from_slice(b"--XYZ\r\nContent-Disposition: form-data; name=\"a\"; filename=\"a.bin\"\r\n\r\n");
    body.extend_from_slice(&a);
    body.extend_from_slice(b"\r\n--XYZ\r\nContent-Disposition: form-data; name=\"note\"\r\n\r\nhello\r\n-\r\n");
    body.extend_from_slice(b"\r\n--XYZ\r\nContent-Disposition: form-data; name=\"e\"; filename=\"\"\r\n\r\n");
    body.extend_from_slice(b"\r\n--XYZ\r\nContent-Disposition: form-data; name=\"b\"; filename=\"b.bin\"\r\n\r\n");
    body.extend_from_slice(&b);
    body.extend_from_slice(b"\r\n--XYZ--\r\n");
    let mut whole: Option<Vec<u8>> = None;
    for step in (1..=40).chain([63, 64, 100, 2047, 2048, 2049, 4096, body.len()]) {
        let mut s = Splitter::new("XYZ", &dir, |n: &str| ["a", "b", "e"].contains(&n).then_some(100_000));
        for chunk in body.chunks(step) {
            s.feed(chunk).unwrap();
        }
        assert_eq!(s.files.len(), 3, "{step}");
        let read = |i: usize| std::fs::read(s.files[i].done.as_ref().unwrap().path()).unwrap();
        assert_eq!(read(0), a, "{step}");
        assert_eq!(s.files[0].done.as_ref().unwrap().sha, sha256(&a), "{step}");
        assert_eq!((s.files[1].size, s.files[1].done.is_none()), (0, true), "{step}");
        assert_eq!(read(2), b, "{step}");
        let parts = multipart::parse(&s.skeleton, "XYZ", 8).unwrap();
        let names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["_csrf", "a", "note", "e", "b"], "{step}");
        assert_eq!(parts[2].data, b"hello\r\n-\r\n", "{step}");
        match &whole {
            None => whole = Some(s.skeleton.clone()),
            Some(w) => assert_eq!(&s.skeleton, w, "{step}"),
        }
    }
    assert_eq!(spool_files(&dir), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// G1 : un contrôle posé avant le premier fichier (le jeton CSRF) arrête
/// le corps sans rien écrire.
#[test]
fn g1_a_refused_gate_stops_before_the_file_is_written() {
    let dir = tmp("g1-gate");
    let body = b"--x\r\nContent-Disposition: form-data; name=\"_csrf\"\r\n\r\nbad\r\n--x\r\nContent-Disposition: form-data; name=\"doc\"; filename=\"f\"\r\n\r\nDATA\r\n--x--\r\n";
    for (token, refused) in [("bad", false), ("good", true)] {
        let gate: multipart::Gate = Box::new(move |start: &[u8]| {
            let (parts, _) = multipart::parse_prefix(start, "x", 8).ok()?;
            let t = parts.iter().find(|p| p.name == "_csrf")?;
            Some(t.data == token.as_bytes())
        });
        let mut s = Splitter::new("x", &dir, |n: &str| (n == "doc").then_some(100)).gate(gate);
        let got = s.feed(body);
        assert_eq!(matches!(got, Err(Refusal::Denied)), refused, "{token}");
        if refused {
            assert_eq!(spool_files(&dir), 0);
            assert!(s.files.is_empty());
        } else {
            assert_eq!(s.files[0].size, 4);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// G1, par HTTP : la reproduction du testeur (6 000 parties `doc`, 400 Ko,
/// jeton faux) reçoit un refus, n'écrit rien, et le serveur répond encore.
#[tokio::test(flavor = "multi_thread")]
async fn g1_a_body_of_thousands_of_parts_is_refused_and_the_server_lives() {
    let s = start("g1", Quota::default()).await;
    let ana = signup(s.port, "ana@example.org").await;
    let spool = LocalObjects::beside(&s.dir.join("db.redb")).spool_dir().to_path_buf();
    let ct = ("content-type", "multipart/form-data; boundary=x");
    let part = b"--x\r\nContent-Disposition: form-data; name=\"doc\"; filename=\"f\"\r\n\r\nX\r\n";
    for n in [3000usize, 6000, 20_000] {
        let mut body = part.repeat(n);
        body.extend_from_slice(b"--x--\r\n");
        let started = std::time::Instant::now();
        let got = send_cut(s.port, "/_action/add", &[ct, ("cookie", &ana)], &body).await;
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{n}: {:?}",
            started.elapsed()
        );
        // La réponse peut être perdue si le serveur ferme pendant l'envoi.
        assert!(matches!(got.status, 400 | 0), "{n}: {}", got.head);
        if got.status == 400 {
            assert!(got.text().contains("bad_body"), "{n}: {}", got.text());
        }
        assert_eq!(spool_files(&spool), 0, "{n}");
    }
    // Des champs tous différents : la borne du formulaire (un paramètre,
    // quatre champs de Lingot).
    let mut body = Vec::new();
    for i in 0..6000 {
        body.extend_from_slice(format!("--x\r\nContent-Disposition: form-data; name=\"t{i}\"\r\n\r\nv\r\n").as_bytes());
    }
    body.extend_from_slice(b"--x--\r\n");
    let got = send_cut(s.port, "/_action/add", &[ct, ("cookie", &ana)], &body).await;
    assert!(matches!(got.status, 400 | 0), "{}", got.head);
    // Un jeton faux placé avant le fichier : refusé avant d'écrire.
    let token_then_file = multipart(&[("_csrf", None, b"wrong"), ("doc", Some("a.bin"), &content(300_000, 1))]);
    let got = send_cut(s.port, "/_action/add", &[MULTIPART, ("cookie", &ana)], &token_then_file).await;
    assert!(matches!(got.status, 403 | 0), "{}", got.head);
    assert_eq!(spool_files(&spool), 0);
    assert!(lingot_store::objects::all_contents(&s.store).unwrap().is_empty());
    // Le serveur vit, et un envoi ordinaire passe (jeton après le fichier
    // compris).
    let done = add(s.port, &ana, "a.bin", &content(10_000, 2)).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let token = csrf(s.port, &ana).await;
    let late = multipart(&[
        ("doc", Some("b.bin"), &content(10_000, 3)),
        ("_csrf", None, token.as_bytes()),
    ]);
    let done = send(s.port, "POST", "/_action/add", &[MULTIPART, ("cookie", &ana)], &late).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(spool_files(&spool), 0);
}

/// Objets présents dans le magasin local (hors fichiers d'attente).
fn objects_on_disk(s: &Served) -> usize {
    let mut n = 0;
    LocalObjects::beside(&s.dir.join("db.redb"))
        .list(&mut |_, _| {
            n += 1;
            true
        })
        .unwrap();
    n
}

const MIB: usize = 1 << 20;

fn quota_5_2() -> Quota {
    Quota {
        max_bytes: Some(5 * MIB as u64),
        max_account_bytes: Some(2 * MIB as u64),
    }
}

/// G2 : l'objet d'une action refusée ne reste pas sur le disque. Avant : il
/// attendait le ramasse-miettes, une à deux heures ; un compte au quota
/// plein remplissait le disque à la vitesse de ses envois.
#[tokio::test(flavor = "multi_thread")]
async fn g2_the_object_of_a_refused_action_is_removed_at_once() {
    let s = start("g2-refused", quota_5_2()).await;
    let ana = signup(s.port, "ana@example.org").await;
    let spool = LocalObjects::beside(&s.dir.join("db.redb")).spool_dir().to_path_buf();
    let first = content(MIB + MIB / 2, 1);
    let done = add(s.port, &ana, "a.bin", &first).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(objects_on_disk(&s), 1);
    // Quota du compte dépassé : action défaite, objet retiré.
    for seed in 2..6 {
        let done = add(s.port, &ana, "b.bin", &content(MIB, seed)).await;
        assert_eq!(done.error(), Some("quota_exceeded"), "{}", done.head);
        assert_eq!(objects_on_disk(&s), 1, "seed {seed}");
    }
    // Un `check` en échec, une règle qui refuse, une action qui n'écrit rien.
    for seed in 6..9 {
        let done = post(
            s.port,
            &ana,
            "add_fail",
            &[("doc", Some("c.bin"), &content(1000, seed))],
        )
        .await;
        assert_eq!(done.error(), Some("nope"), "{}", done.head);
        assert_eq!(objects_on_disk(&s), 1, "seed {seed}");
    }
    let ruled = post(
        s.port,
        &ana,
        "add_ruled",
        &[("doc", Some("d.bin"), &content(1000, 9)), ("n", None, b"999")],
    )
    .await;
    assert_eq!(ruled.status, 403, "{}", ruled.head);
    let noop = post(
        s.port,
        &ana,
        "replace",
        &[("doc", Some("e.bin"), &content(1000, 10)), ("id", None, b"999")],
    )
    .await;
    assert_eq!((noop.status, noop.error()), (303, None), "{}", noop.head);
    // La sortie avant l'action (règle) retire sans attendre la réponse.
    for _ in 0..200 {
        if objects_on_disk(&s) == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(objects_on_disk(&s), 1);
    assert_eq!(spool_files(&spool), 0);
    // Un contenu déjà rangé par une ligne n'est jamais retiré par le refus
    // d'un autre envoi du même contenu.
    let again = post(s.port, &ana, "add_fail", &[("doc", Some("a.bin"), &first)]).await;
    assert_eq!(again.error(), Some("nope"), "{}", again.head);
    assert_eq!(objects_on_disk(&s), 1);
    let got = send(s.port, "GET", "/docs/1", &[("cookie", &ana)], b"").await;
    assert_eq!((got.status, got.body == first), (200, true), "{}", got.head);
    let u = lingot_store::objects::usage(&s.store.read().unwrap()).unwrap();
    assert_eq!((u.refs, u.objects, u.bytes), (1, 1, first.len() as u64));
}

/// G2 : un fichier plus grand que le quota n'est pas écrit sur le disque.
/// Avant : reçu en entier, rangé, puis refusé (3,18 Go en 10 s pour un
/// quota de 2 Mio).
#[tokio::test(flavor = "multi_thread")]
async fn g2_a_file_larger_than_the_quota_is_never_written() {
    let s = start("g2-cap", quota_5_2()).await;
    let ana = signup(s.port, "ana@example.org").await;
    let root = LocalObjects::beside(&s.dir.join("db.redb"));
    let spool = root.spool_dir().to_path_buf();
    // 3 Mio : sous `max_file_bytes` (4 000 000), au-dessus du quota du
    // compte. Le plus gros fichier d'attente vu pendant l'envoi reste sous
    // le quota.
    let big = content(3 * MIB, 4);
    let watching = spool.clone();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = stop.clone();
    let watch = std::thread::spawn(move || {
        let mut peak = 0u64;
        while !seen.load(std::sync::atomic::Ordering::Relaxed) {
            if let Ok(d) = std::fs::read_dir(&watching) {
                for e in d.flatten() {
                    peak = peak.max(e.metadata().map_or(0, |m| m.len()));
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        peak
    });
    let done = add(s.port, &ana, "big.bin", &big).await;
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let peak = watch.join().unwrap();
    assert_eq!(done.error(), Some("quota_exceeded"), "{}", done.head);
    assert!(peak <= 2 * MIB as u64, "{peak} bytes were spooled");
    assert_eq!((objects_on_disk(&s), spool_files(&spool)), (0, 0));
    // Plus grand que la borne du formulaire et que le quota : le corps est
    // coupé, même code.
    let huge = content(4_200_000, 5);
    let done = add(s.port, &ana, "huge.bin", &huge).await;
    assert_eq!(done.error(), Some("quota_exceeded"), "{}", done.head);
    assert_eq!((objects_on_disk(&s), spool_files(&spool)), (0, 0));
    // Sous le quota : admis.
    let done = add(s.port, &ana, "ok.bin", &content(MIB, 6)).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
}

/// m3 : remplacer un fichier par un autre de même taille, près du quota du
/// compte, passe : l'ancien rend sa place avant que le nouveau soit compté.
#[tokio::test(flavor = "multi_thread")]
async fn m3_replacing_a_file_near_the_quota_is_accepted() {
    let s = start("m3", quota_5_2()).await;
    let ana = signup(s.port, "ana@example.org").await;
    let size = MIB + MIB / 2;
    let done = add(s.port, &ana, "a.bin", &content(size, 1)).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let next = content(size, 2);
    let done = post(
        s.port,
        &ana,
        "replace",
        &[("id", None, b"1"), ("doc", Some("b.bin"), &next)],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let got = send(s.port, "GET", "/docs/1", &[("cookie", &ana)], b"").await;
    assert_eq!((got.status, got.body == next), (200, true), "{}", got.head);
    let r = s.store.read().unwrap();
    let u = lingot_store::objects::usage(&r).unwrap();
    assert_eq!((u.refs, u.objects, u.bytes), (1, 1, size as u64));
    assert_eq!(lingot_store::objects::account_bytes(&r, 1).unwrap(), size as u64);
    drop(r);
    // Le quota vaut toujours : un second fichier ne tient pas.
    let done = add(s.port, &ana, "c.bin", &content(MIB, 3)).await;
    assert_eq!(done.error(), Some("quota_exceeded"), "{}", done.head);
}

/// Ouvre un téléchargement et n'en lit que la ligne de statut : le tampon
/// de réception est petit, le serveur ne peut bientôt plus rien écrire.
async fn stall(port: u16, path: &str, cookie: &str) -> (u16, tokio::net::TcpStream) {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.set_recv_buffer_size(4096).unwrap();
    let mut s = socket.connect(([127, 0, 0, 1], port).into()).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\ncookie: {cookie}\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut line = [0u8; 12];
    s.read_exact(&mut line).await.unwrap();
    let status = std::str::from_utf8(&line[9..12]).unwrap().parse().unwrap();
    (status, s)
}

/// G3 : des lecteurs qui ne lisent pas ne tiennent aucun fil du serveur, et
/// leur nombre est borné par client. Avant : un fil bloquant par
/// téléchargement, tenu tant que le client ne lisait pas ; le réservoir
/// épuisé, plus aucun envoi ni téléchargement n'aboutissait. Ici le
/// réservoir n'a que quatre fils.
#[test]
fn g3_slow_readers_hold_no_thread_and_are_bounded_per_client() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(4)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let s = start_app("g3", Quota::default(), 40_000_000).await;
        let ana = signup(s.port, "ana@example.org").await;
        let big = content(24 * MIB, 7);
        let done = add(s.port, &ana, "big.bin", &big).await;
        assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
        let mut stalled = Vec::new();
        for i in 0..lingot_web::serve::PER_CLIENT {
            let (status, conn) = stall(s.port, "/docs/1", &ana).await;
            assert_eq!(status, 200, "reader {i}");
            stalled.push(conn);
        }
        // Le suivant est refusé tout de suite, sans rien lire du magasin.
        let over = send(s.port, "GET", "/docs/1", &[("cookie", &ana)], b"").await;
        assert_eq!(over.status, 503, "{}", over.head);
        assert_eq!(over.header("retry-after"), Some("5"));
        assert!(over.text().contains("busy"), "{}", over.text());
        // `HEAD` et 304 ne prennent pas de place.
        let head = send(s.port, "HEAD", "/docs/1", &[("cookie", &ana)], b"").await;
        assert_eq!(head.status, 200, "{}", head.head);
        let etag = head.header("etag").unwrap().to_string();
        let fresh = send(
            s.port,
            "GET",
            "/docs/1",
            &[("cookie", &ana), ("if-none-match", &etag)],
            b"",
        )
        .await;
        assert_eq!(fresh.status, 304, "{}", fresh.head);
        // Un envoi, qui a besoin d'un fil bloquant pour ranger son fichier,
        // aboutit pendant que tous ces lecteurs attendent.
        let small = content(100_000, 8);
        let done = tokio::time::timeout(Duration::from_secs(20), add(s.port, &ana, "small.bin", &small))
            .await
            .expect("an upload is stuck behind slow readers");
        assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
        // Les lecteurs partis, leurs places sont rendues.
        drop(stalled);
        let mut got = None;
        for _ in 0..500 {
            let r = send(s.port, "GET", "/docs/2", &[("cookie", &ana)], b"").await;
            if r.status == 200 {
                got = Some(r);
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(got.expect("the slots were not given back").body == small);
        let whole = send(s.port, "GET", "/docs/1", &[("cookie", &ana)], b"").await;
        assert!(whole.status == 200 && whole.body == big, "{}", whole.head);
    });
}

fn alter(s: &Served, bytes: &[u8], at: u64) -> u8 {
    use std::io::{Read, Seek, SeekFrom, Write};
    let path = LocalObjects::beside(&s.dir.join("db.redb")).path_of(&sha256(bytes));
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path).unwrap();
    let mut old = [0u8; 1];
    f.seek(SeekFrom::Start(at)).unwrap();
    f.read_exact(&mut old).unwrap();
    f.seek(SeekFrom::Start(at)).unwrap();
    f.write_all(&[old[0] ^ 0xff]).unwrap();
    f.sync_all().unwrap();
    old[0]
}

/// M1 : une plage d'un objet altéré après sa vérification n'est plus
/// servie. Avant : l'empreinte vérifiée une fois était retenue pour
/// toujours, et la plage servait les octets faux (206), même après une
/// lecture entière qui avait vu le défaut.
#[tokio::test(flavor = "multi_thread")]
async fn m1_a_range_of_an_object_altered_after_its_check_is_cut() {
    let s = start_app("m1", Quota::default(), 40_000_000).await;
    let ana = signup(s.port, "ana@example.org").await;
    // Plus grand que `VERIFY_FIRST` : vérifié au passage quand il est lu en
    // entier.
    let big = content(5 * MIB, 3);
    let done = add(s.port, &ana, "big.bin", &big).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let range = |r: &'static str| {
        let (port, ana) = (s.port, ana.clone());
        async move { send(port, "GET", "/docs/1", &[("cookie", &ana), ("range", r)], b"").await }
    };
    let first = range("bytes=0-9").await;
    assert_eq!((first.status, first.body.as_slice()), (206, &big[..10]));
    // Un octet changé sur le disque, après la vérification.
    alter(&s, &big, 500_000);
    let part = range("bytes=499990-500009").await;
    assert!(part.body.is_empty(), "altered bytes were served: {:?}", part.body);
    // La lecture entière est coupée avant sa fin, et la plage reste coupée.
    let whole = send(s.port, "GET", "/docs/1", &[("cookie", &ana)], b"").await;
    assert!(whole.body.len() < big.len(), "{}", whole.body.len());
    let part = range("bytes=499990-500009").await;
    assert!(part.body.is_empty(), "{:?}", part.body);
    let clean = range("bytes=0-9").await;
    assert!(clean.body.is_empty(), "a range of a damaged object was served");
    // L'objet remis en état est servi de nouveau.
    alter(&s, &big, 500_000);
    let part = range("bytes=499990-500009").await;
    assert_eq!((part.status, part.body.as_slice()), (206, &big[499_990..500_010]));
    let whole = send(s.port, "GET", "/docs/1", &[("cookie", &ana)], b"").await;
    assert!(whole.status == 200 && whole.body == big);
}

/// m1 : rien d'un petit objet altéré ne part. Avant : 92 % d'un fichier de
/// 3 Mio, octet altéré compris, étaient livrés avant la coupure.
#[tokio::test(flavor = "multi_thread")]
async fn m1_nothing_of_a_small_damaged_object_is_sent() {
    let s = start("m1-small", Quota::default()).await;
    let ana = signup(s.port, "ana@example.org").await;
    let doc = content(3 * MIB, 5);
    let done = add(s.port, &ana, "a.bin", &doc).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    alter(&s, &doc, 1000);
    let whole = send(s.port, "GET", "/docs/1", &[("cookie", &ana)], b"").await;
    assert!(
        whole.body.is_empty(),
        "{} bytes of a damaged object were sent",
        whole.body.len()
    );
    alter(&s, &doc, 1000);
    let whole = send(s.port, "GET", "/docs/1", &[("cookie", &ana)], b"").await;
    assert!(whole.status == 200 && whole.body == doc);
    // Vérifié, puis altéré : la lecture entière suivante ne livre rien non
    // plus.
    alter(&s, &doc, 2 * MIB as u64);
    let whole = send(s.port, "GET", "/docs/1", &[("cookie", &ana)], b"").await;
    assert!(whole.body.is_empty(), "{}", whole.body.len());
}

//! Refonte du stockage (10 décembre 2026) : avec un seau, les octets ne
//! passent plus par le serveur. Un téléchargement est une redirection vers
//! une adresse signée de courte durée, une fois la règle jugée ; un fichier
//! de formulaire part directement au seau, après admission, puis il est
//! confirmé. Sans JavaScript, le serveur relaie comme avant.
//!
//! Les essais qui parlent à un seau tournent contre un MinIO local, jamais
//! un compte de nuage, et sont sautés si `LINGOT_TEST_S3` n'est pas posé
//! (même voie que `tests/s3.rs`) :
//!
//! ```text
//! docker run -d --rm -p 127.0.0.1:8102:9000 -e MINIO_ROOT_USER=lingottest \
//!   -e MINIO_ROOT_PASSWORD=lingottestsecret cgr.dev/chainguard/minio server /data
//! LINGOT_TEST_S3=http://localhost:8102 cargo test -p lingot-web --test storage_direct
//! ```
//!
//! Les essais qui n'ont pas besoin d'un seau qui répond (politique des
//! pages, seau injoignable, disque local inchangé) tournent toujours.

use lingot_store::Store;
use lingot_store::objects::{Direct, LocalObjects, ObjectStore};
use lingot_web::app::App;
use lingot_web::s3::S3Objects;
use std::path::PathBuf;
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
        let at = text.find(&key).unwrap_or_else(|| panic!("no field {name}")) + key.len();
        text[at..].split('"').next().unwrap().to_string()
    }
    fn error(&self) -> Option<&str> {
        self.header("x-lingot-error").map(|e| e.split(';').next().unwrap())
    }
    /// Une valeur de chaîne d'une réponse JSON plate.
    fn json(&self, key: &str) -> Option<String> {
        let text = self.text();
        let at = text.find(&format!("\"{key}\":\""))? + key.len() + 4;
        Some(text[at..].split('"').next()?.to_string())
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
    if !body.is_empty() || method == "PUT" {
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

/// Une requête à une adresse du seau (`http://localhost:<port>/...`), comme
/// le navigateur la ferait : sans cookie, sans rien d'autre que l'adresse.
async fn bucket(method: &str, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Resp {
    let rest = url.strip_prefix("http://localhost:").expect("a local bucket address");
    let (port, path) = rest.split_once('/').unwrap();
    let mut resp = send(port.parse().unwrap(), method, &format!("/{path}"), headers, body).await;
    // MinIO répond parfois par morceaux : le corps brut suffit aux essais
    // qui comparent des octets seulement quand la longueur est annoncée.
    if resp.header("transfer-encoding").is_some() {
        resp.body = Vec::new();
    }
    resp
}

const BOUNDARY: &str = "----LingotTestBoundary7f3a9c";
const MULTIPART: (&str, &str) = (
    "content-type",
    "multipart/form-data; boundary=----LingotTestBoundary7f3a9c",
);
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");
const OCTETS: (&str, &str) = ("content-type", "application/octet-stream");
const UPLOAD: (&str, &str) = ("x-lingot-upload", "1");

type Part<'a> = (&'a str, Option<&'a str>, &'a [u8]);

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

fn toml(storage: &str) -> String {
    format!(
        "name = \"direct\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/o.redb\"\n[uploads]\nmax_file_bytes = 4000000\n{storage}"
    )
}

const SOURCE: &str = "
table docs (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  doc file not null
);
action add(doc file) as begin insert into docs (owner, doc) values (session.user_id, :doc); end;
policy add: authenticated;
action add_picture(doc file as image(64)) as begin insert into docs (owner, doc) values (session.user_id, :doc); end;
policy add_picture: authenticated;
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
        "<html><body><form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form></body></html>",
    ),
    (
        "signup.html",
        "<html><body><form lingot-action=\"auth_signup\"><input name=\"email\"><input name=\"password\"><button>ok</button></form></body></html>",
    ),
    (
        "home.html",
        "<html><body><p>e={{request.error}} f={{request.error_field}}</p><form lingot-action=\"add\"><input type=\"file\" name=\"doc\"></form><form lingot-action=\"add_picture\"><input type=\"file\" name=\"doc\"></form><form lingot-action=\"remove\"><input name=\"id\"></form></body></html>",
    ),
];

struct Served {
    port: u16,
    dir: PathBuf,
    store: Arc<Store>,
    /// Le seau, quand l'application en a un.
    s3: Option<Arc<S3Objects>>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Le seau d'essai : `None` si `LINGOT_TEST_S3` n'est pas posé.
fn minio() -> Option<String> {
    let endpoint = std::env::var("LINGOT_TEST_S3").ok()?;
    Some(endpoint.trim_end_matches('/').to_string())
}

/// `[storage]` pour un seau à l'adresse `endpoint`, sous un préfixe propre
/// à l'essai.
fn s3_storage(endpoint: &str, name: &str, more: &str) -> String {
    format!(
        "[storage]\nbackend = \"s3\"\nendpoint = \"{endpoint}\"\nregion = \"us-east-1\"\nbucket = \"lingot-test\"\nprefix = \"direct-{}-{name}/\"\naccess_key = \"S3_ACCESS\"\nsecret_key = \"S3_SECRET\"\n{more}",
        std::process::id()
    )
}

async fn start(name: &str, storage: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-direct-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), toml(storage)).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap();
    let data = dir.join("db.redb");
    let store = Arc::new(Store::open(&data, &program.schema.trees, 16 << 20).unwrap());
    let quota = lingot_web::storage_quota(&program);
    let s3 = program.config.storage.s3.clone().map(|cfg| {
        let spool = lingot_store::objects::spool_of(&data);
        std::fs::create_dir_all(&spool).unwrap();
        Arc::new(
            S3Objects::new(cfg, "lingottest".into(), "lingottestsecret".into(), spool)
                .with_ttl(program.config.storage.signed_url_seconds),
        )
    });
    match &s3 {
        Some(s3) => store.set_objects(s3.clone(), quota),
        None => store.set_objects(Arc::new(LocalObjects::beside(&data)), quota),
    }
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store.clone(), program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served {
        port,
        dir,
        store,
        s3,
        server,
    }
}

/// Démarre l'application sur le seau d'essai, créé au besoin.
async fn start_on_minio(name: &str, more: &str) -> Option<Served> {
    let endpoint = minio()?;
    let served = start(name, &s3_storage(&endpoint, name, more)).await;
    let s3 = served.s3.clone().unwrap();
    tokio::task::spawn_blocking(move || s3.create_bucket())
        .await
        .unwrap()
        .unwrap();
    Some(served)
}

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

/// Poste le formulaire `multipart` de `action` : le serveur relaie.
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

/// La demande d'admission d'un envoi direct, comme le module `upload`.
async fn admit(port: u16, cookie: &str, action: &str, size: u64, name: &str) -> Resp {
    let token = csrf(port, cookie).await;
    let body = format!("_csrf={token}&_back=%2F&_upload=doc&_upload_size={size}&_upload_name={name}");
    send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[FORM, UPLOAD, ("cookie", cookie)],
        body.as_bytes(),
    )
    .await
}

/// Le formulaire part avec le jeton à la place du fichier.
async fn confirm(port: u16, cookie: &str, token: &str) -> Resp {
    post(port, cookie, "add", &[("doc", None, token.as_bytes())]).await
}

fn pdf(n: usize, seed: u8) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    out.extend((0..n).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)));
    out
}

fn rows(store: &Store) -> u64 {
    let r = store.read().unwrap();
    lingot_store::objects::usage(&r).unwrap().refs
}

fn stored(s3: &Arc<S3Objects>) -> usize {
    let mut n = 0;
    s3.list(&mut |_, _| {
        n += 1;
        true
    })
    .unwrap();
    n
}

/// Téléchargement : la règle d'abord, puis une redirection vers une adresse
/// signée qui fixe le type, le nom et la durée ; rien d'autre ne sort.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_download_is_a_redirect_to_a_signed_address_once_the_rule_is_judged() {
    let Some(served) = start_on_minio("download", "").await else {
        eprintln!("LINGOT_TEST_S3 is not set: bucket test skipped");
        return;
    };
    let port = served.port;
    let s3 = served.s3.clone().unwrap();
    let a = signup(port, "a@example.org").await;
    let b = signup(port, "b@example.org").await;
    let content = pdf(300_000, 1);
    // Sans JavaScript : le serveur relaie l'envoi vers le seau.
    let sent = post(port, &a, "add", &[("doc", Some("été rapport.pdf"), &content)]).await;
    assert_eq!((sent.status, sent.error()), (303, None), "{}", sent.head);

    // Le propriétaire : une redirection, sans corps, que rien ne garde.
    let got = send(port, "GET", "/docs/1", &[("cookie", &a)], b"").await;
    assert_eq!(got.status, 302, "{}", got.head);
    assert!(got.body.is_empty());
    assert_eq!(got.header("cache-control"), Some("private, no-store"));
    assert_eq!(got.header("referrer-policy"), Some("no-referrer"));
    let url = got.header("location").unwrap().to_string();
    let prefix = format!("direct-{}-download/", std::process::id());
    assert!(
        url.starts_with(&format!("{}/lingot-test/{prefix}", minio().unwrap())),
        "{url}"
    );
    assert!(url.contains("X-Amz-Expires=60&"), "{url}");
    assert!(url.contains("response-content-type=application%2Fpdf"), "{url}");
    assert!(url.contains("response-cache-control=private%2C%20no-store"), "{url}");
    assert!(!url.contains("lingottestsecret"));

    // Le seau sert l'objet, avec le type et le nom que la signature fixe.
    let obj = bucket("GET", &url, &[], b"").await;
    assert_eq!(obj.status, 200, "{}", obj.head);
    assert!(obj.body == content);
    assert_eq!(obj.header("content-type"), Some("application/pdf"));
    let disp = obj.header("content-disposition").unwrap();
    assert!(disp.starts_with("attachment; filename=\"_t__rapport.pdf\""), "{disp}");
    assert!(disp.contains("filename*=UTF-8''%C3%A9t%C3%A9%20rapport.pdf"), "{disp}");
    assert_eq!(obj.header("cache-control"), Some("private, no-store"));
    // Une plage : servie par le seau.
    let part = bucket("GET", &url, &[("range", "bytes=10-19")], b"").await;
    assert_eq!(part.status, 206);
    assert!(part.body == content[10..20]);

    // Une adresse retouchée (un autre type) n'est plus signée.
    let forged = url.replace(
        "response-content-type=application%2Fpdf",
        "response-content-type=text%2Fhtml",
    );
    assert_eq!(bucket("GET", &forged, &[], b"").await.status, 403);
    // Une adresse signée il y a une heure a expiré.
    let r = served.store.read().unwrap();
    let sha = match lingot_store::objects::locate(&r, 1).unwrap() {
        lingot_store::objects::Located::Object(f) => f.sha,
        other => panic!("{other:?}"),
    };
    drop(r);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let old = s3.get_url(
        &sha,
        "application/pdf",
        "attachment; filename=\"x.pdf\"",
        "private, no-store",
        now - 3600,
    );
    assert_eq!(bucket("GET", &old, &[], b"").await.status, 403);
    // Sans signature : le seau est privé.
    let bare = url.split('?').next().unwrap();
    assert_eq!(bucket("GET", bare, &[], b"").await.status, 403);

    // Un autre compte, un anonyme : la règle, et aucune adresse du seau.
    let other = send(port, "GET", "/docs/1", &[("cookie", &b)], b"").await;
    assert_eq!(other.status, 403);
    assert_eq!(other.header("location"), None);
    let anon = send(port, "GET", "/docs/1", &[], b"").await;
    assert_eq!(anon.status, 303);
    assert!(anon.header("location").unwrap().starts_with("/login"));

    // `HEAD` et 304 se répondent sans le seau.
    let head = send(port, "HEAD", "/docs/1", &[("cookie", &a)], b"").await;
    assert_eq!(head.status, 200, "{}", head.head);
    assert_eq!(head.header("content-length"), Some(content.len().to_string().as_str()));
    assert_eq!(head.header("location"), None);
    let etag = head.header("etag").unwrap().to_string();
    let fresh = send(port, "GET", "/docs/1", &[("cookie", &a), ("if-none-match", &etag)], b"").await;
    assert_eq!(fresh.status, 304);
    // Une plage demandée au serveur : la même redirection (le navigateur
    // redemande la plage au seau).
    let ranged = send(port, "GET", "/docs/1", &[("cookie", &a), ("range", "bytes=0-9")], b"").await;
    assert_eq!(ranged.status, 302);

    // Une route d'image ne redirige que pour une image.
    let not = send(port, "GET", "/pics/1", &[("cookie", &a)], b"").await;
    assert_eq!((not.status, not.error()), (404, Some("not_an_image")));
    let mut png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    png.extend_from_slice(&pdf(5000, 9));
    let sent = post(port, &a, "add", &[("doc", Some("p.png"), &png)]).await;
    assert_eq!(sent.status, 303, "{}", sent.head);
    let pic = send(port, "GET", "/pics/2", &[("cookie", &a)], b"").await;
    assert_eq!(pic.status, 302);
    let pic_url = pic.header("location").unwrap().to_string();
    assert!(
        pic_url.contains("response-cache-control=private%2C%20max-age%3D30"),
        "{pic_url}"
    );
    let shown = bucket("GET", &pic_url, &[], b"").await;
    assert_eq!(shown.status, 200);
    assert_eq!(shown.header("content-type"), Some("image/png"));
    assert!(shown.header("content-disposition").unwrap().starts_with("inline;"));
    // Deux demandes proches reçoivent la même adresse : le navigateur
    // reconnaît ce qu'il a en cache. (Hors du changement de fenêtre.)
    let again = send(port, "GET", "/pics/2", &[("cookie", &a)], b"").await;
    let again_url = again.header("location").unwrap();
    let date = |u: &str| u.split("X-Amz-Date=").nth(1).unwrap()[..16].to_string();
    assert!(again_url == pic_url || date(again_url) != date(&pic_url));

    // Rapport n° 59, m2 : un objet abîmé dans le seau est réparé par un
    // nouvel envoi du même contenu.
    let damaged = s3.clone();
    tokio::task::spawn_blocking(move || damaged.put_bytes(&sha, b"damaged"))
        .await
        .unwrap()
        .unwrap();
    let got = send(port, "GET", "/docs/1", &[("cookie", &a)], b"").await;
    let bad = bucket("GET", got.header("location").unwrap(), &[], b"").await;
    assert!(bad.body == b"damaged");
    let sent = post(port, &a, "add", &[("doc", Some("again.pdf"), &content)]).await;
    assert_eq!(sent.status, 303);
    let got = send(port, "GET", "/docs/1", &[("cookie", &a)], b"").await;
    let good = bucket("GET", got.header("location").unwrap(), &[], b"").await;
    assert!(good.body == content);
}

/// Envoi direct : admis par le serveur (règle, taille, quota), envoyé au
/// seau pour la taille signée, confirmé une fois, attaché à la ligne.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_file_goes_straight_to_the_bucket_and_is_confirmed_once() {
    let Some(served) = start_on_minio("upload", "max_account_bytes = 1500000\n").await else {
        eprintln!("LINGOT_TEST_S3 is not set: bucket test skipped");
        return;
    };
    let port = served.port;
    let s3 = served.s3.clone().unwrap();
    let a = signup(port, "a@example.org").await;
    let b = signup(port, "b@example.org").await;
    let content = pdf(700_000, 3);
    let size = content.len() as u64;

    // Ce que le serveur refuse avant de signer quoi que ce soit.
    let token = csrf(port, &a).await;
    let body = format!("_csrf=wrong&_upload=doc&_upload_size={size}&_upload_name=a.pdf");
    let no_csrf = send(
        port,
        "POST",
        "/_action/add",
        &[FORM, UPLOAD, ("cookie", &a)],
        body.as_bytes(),
    )
    .await;
    assert_eq!((no_csrf.status, no_csrf.error()), (403, Some("csrf")));
    let body = format!("_csrf={token}&_upload=doc&_upload_size={size}&_upload_name=a.pdf");
    let elsewhere = send(
        port,
        "POST",
        "/_action/add",
        &[FORM, UPLOAD, ("cookie", &a), ("origin", "https://evil.example")],
        body.as_bytes(),
    )
    .await;
    assert_eq!((elsewhere.status, elsewhere.error()), (403, Some("origin")));
    let anon = send(port, "GET", "/login", &[], b"").await;
    let anon_cookie = format!("lingot_anon={}", anon.cookie("lingot_anon").unwrap());
    let body = format!(
        "_csrf={}&_upload=doc&_upload_size={size}&_upload_name=a.pdf",
        anon.hidden("_csrf")
    );
    let nobody = send(
        port,
        "POST",
        "/_action/add",
        &[FORM, UPLOAD, ("cookie", &anon_cookie)],
        body.as_bytes(),
    )
    .await;
    assert_eq!(nobody.status, 401, "{}", nobody.head);
    assert_eq!(nobody.json("url"), None);
    // Une image à réduire passe par le serveur, qui la décode.
    let image = admit(port, &a, "add_picture", size, "a.png").await;
    assert_eq!((image.status, image.error()), (404, Some("no_direct_upload")));
    assert_eq!(stored(&s3), 0);

    // Admis : un jeton et une adresse d'envoi vers une clé d'attente.
    let admitted = admit(port, &a, "add", size, "contrat.pdf").await;
    assert_eq!(admitted.status, 200, "{} {}", admitted.head, admitted.text());
    let token = admitted.json("token").unwrap();
    let url = admitted.json("url").unwrap();
    assert!(token.starts_with("lingot-upload:") && token.len() == 46, "{token}");
    assert!(
        url.contains(&format!("/direct-{}-upload/tmp/", std::process::id())),
        "{url}"
    );
    assert!(url.contains("X-Amz-SignedHeaders=content-length%3Bcontent-type%3Bhost"));

    // Taille mentie : le seau refuse tout autre envoi que celui admis.
    let short = bucket("PUT", &url, &[OCTETS], &content[..1000]).await;
    assert_eq!(short.status, 403, "{}", short.head);
    let mut long = content.clone();
    long.extend_from_slice(b"more");
    assert_eq!(bucket("PUT", &url, &[OCTETS], &long).await.status, 403);
    // L'adresse d'envoi ne lit rien : le seau la refuse pour un `GET` (400
    // chez MinIO, les en-têtes signés manquent ; 403 ailleurs).
    let read = bucket("GET", &url, &[], b"").await.status;
    assert!(read == 400 || read == 403, "{read}");

    // Confirmer avant d'avoir envoyé : rien n'est attaché, le jeton est usé.
    let early = admit(port, &a, "add", size, "early.pdf").await;
    let early_token = early.json("token").unwrap();
    let none = confirm(port, &a, &early_token).await;
    assert_eq!(none.error(), Some("invalid_param"), "{}", none.head);
    assert_eq!(rows(&served.store), 0);

    // L'envoi admis, à la bonne taille.
    let admitted = admit(port, &a, "add", size, "contrat.pdf").await;
    let token = admitted.json("token").unwrap();
    let url = admitted.json("url").unwrap();
    let put = bucket("PUT", &url, &[OCTETS], &content).await;
    assert_eq!(put.status, 200, "{}", put.head);
    // Rien n'est encore un objet de l'application.
    assert_eq!(stored(&s3), 0);

    // Un autre compte ne confirme pas ce jeton, qui reste valable.
    let theft = confirm(port, &b, &token).await;
    assert_eq!(theft.error(), Some("invalid_param"));
    assert_eq!(rows(&served.store), 0);

    // Confirmation : la ligne, un objet sous un nom que le serveur a tiré.
    let done = confirm(port, &a, &token).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!((rows(&served.store), stored(&s3)), (1, 1));
    let got = send(port, "GET", "/docs/1", &[("cookie", &a)], b"").await;
    assert_eq!(got.status, 302, "{}", got.head);
    let read = got.header("location").unwrap().to_string();
    // Le type vient des octets relus dans le seau, le nom du formulaire.
    assert!(read.contains("response-content-type=application%2Fpdf"), "{read}");
    assert!(read.contains("contrat.pdf"), "{read}");
    assert!(!read.contains("/tmp/"));
    let obj = bucket("GET", &read, &[], b"").await;
    assert!(obj.status == 200 && obj.body == content);

    // Course entre deux confirmations : le jeton ne sert qu'une fois.
    let twice = confirm(port, &a, &token).await;
    assert_eq!(twice.error(), Some("invalid_param"));
    assert_eq!(rows(&served.store), 1);

    // Remplacement après confirmation : l'adresse d'envoi, encore valable,
    // ne nomme que la clé d'attente ; l'objet attaché ne change pas.
    let mut other = content.clone();
    other[100] ^= 0xff;
    assert_eq!(bucket("PUT", &url, &[OCTETS], &other).await.status, 200);
    let obj = bucket("GET", &read, &[], b"").await;
    assert!(obj.body == content);
    // L'objet d'attente ainsi recréé est pris par le ramasse-miettes.
    let sweeper = s3.clone();
    let swept = tokio::task::spawn_blocking(move || sweeper.sweep_pending(&|_| false))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(swept, 1);
    assert_eq!(stored(&s3), 1);

    // Type menti : du HTML nommé `.png` n'est ni une image ni du HTML.
    let html = b"<html><script>alert(1)</script></html>".repeat(40);
    let admitted = admit(port, &a, "add", html.len() as u64, "photo.png").await;
    let url = admitted.json("url").unwrap();
    assert_eq!(bucket("PUT", &url, &[OCTETS], &html).await.status, 200);
    let done = confirm(port, &a, &admitted.json("token").unwrap()).await;
    assert_eq!(done.status, 303, "{}", done.head);
    let pic = send(port, "GET", "/pics/2", &[("cookie", &a)], b"").await;
    assert_eq!((pic.status, pic.error()), (404, Some("not_an_image")));
    let doc = send(port, "GET", "/docs/2", &[("cookie", &a)], b"").await;
    let loc = doc.header("location").unwrap();
    assert!(
        loc.contains("response-content-type=application%2Foctet-stream"),
        "{loc}"
    );
    assert!(loc.contains("response-content-disposition=attachment"), "{loc}");

    // Quota du compte (1 500 000 octets), jugé avant de signer : un
    // fichier qui ne tiendra jamais n'obtient pas d'adresse, et le
    // formulaire le dit au champ.
    let too_big = admit(port, &a, "add", 1_600_000, "big.bin").await;
    assert_eq!(too_big.status, 200);
    assert_eq!(too_big.json("url"), None);
    let refused = confirm(port, &a, &too_big.json("token").unwrap()).await;
    assert_eq!(refused.error(), Some("quota_exceeded"), "{}", refused.head);
    let huge = admit(port, &a, "add", 5_000_000, "huge.bin").await;
    assert_eq!(huge.json("url"), None);
    let refused = confirm(port, &a, &huge.json("token").unwrap()).await;
    assert_eq!(refused.error(), Some("file_too_large"));
    let empty = admit(port, &a, "add", 0, "empty.bin").await;
    let refused = confirm(port, &a, &empty.json("token").unwrap()).await;
    assert_eq!(refused.error(), Some("file_empty"));

    // Quota exact, jugé dans la transaction : un second fichier de 700 Ko
    // dépasse ce que le compte a déjà. L'action est défaite, et l'objet
    // copié est retiré aussitôt du seau.
    let before = stored(&s3);
    let second = pdf(800_000, 5);
    let admitted = admit(port, &a, "add", second.len() as u64, "second.pdf").await;
    let url = admitted.json("url").unwrap();
    assert_eq!(bucket("PUT", &url, &[OCTETS], &second).await.status, 200);
    let over = confirm(port, &a, &admitted.json("token").unwrap()).await;
    assert_eq!(over.error(), Some("quota_exceeded"), "{}", over.head);
    assert_eq!(rows(&served.store), 2);
    assert_eq!(stored(&s3), before);
    let sweeper = s3.clone();
    let left = tokio::task::spawn_blocking(move || sweeper.sweep_pending(&|_| false))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(left, 0, "the pending object of a confirmed upload is gone");

    // Le contrôle du magasin : présents, de la bonne taille ; un objet
    // envoyé directement n'a pas d'empreinte à comparer.
    let store = served.store.clone();
    let objects = s3.clone();
    let (n, damaged) = tokio::task::spawn_blocking(move || {
        let r = store.read().unwrap();
        lingot_store::objects::verify(&r, &*objects, true).unwrap()
    })
    .await
    .unwrap();
    assert_eq!((n, damaged.len()), (2, 0));
}

/// Rapport n° 59, G3 côté seau : un téléchargement ne tient plus rien du
/// serveur. Cent lecteurs qui ne lisent pas reçoivent chacun leur
/// redirection ; avec le relais, 32 étaient admis par adresse.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_downloads_at_once_hold_nothing_of_the_server() {
    let Some(served) = start_on_minio("many", "").await else {
        eprintln!("LINGOT_TEST_S3 is not set: bucket test skipped");
        return;
    };
    let port = served.port;
    let a = signup(port, "a@example.org").await;
    let sent = post(port, &a, "add", &[("doc", Some("a.pdf"), &pdf(2_000_000, 1))]).await;
    assert_eq!(sent.status, 303, "{}", sent.head);
    // Cent connexions ouvertes ensemble, chacune garde sa réponse.
    let mut open = Vec::new();
    for _ in 0..100 {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let req = format!("GET /docs/1 HTTP/1.1\r\nhost: localhost:{port}\r\ncookie: {a}\r\n\r\n");
        s.write_all(req.as_bytes()).await.unwrap();
        open.push(s);
    }
    let mut redirected = 0;
    for s in &mut open {
        let mut buf = vec![0u8; 4096];
        let n = tokio::time::timeout(std::time::Duration::from_secs(10), s.read(&mut buf))
            .await
            .expect("an answer")
            .unwrap();
        if buf[..n].starts_with(b"HTTP/1.1 302") {
            redirected += 1;
        }
    }
    assert_eq!(redirected, 100);
}

/// La politique de contenu admet l'hôte du seau, et le module d'envoi ne
/// part que sur les pages qui ont un formulaire à fichier. Ne demande pas
/// de seau qui réponde.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pages_admit_the_bucket_and_load_the_upload_module() {
    let served = start("policy", &s3_storage("http://localhost:8102", "policy", "")).await;
    let port = served.port;
    let a = signup(port, "a@example.org").await;
    let home = send(port, "GET", "/", &[("cookie", &a)], b"").await;
    assert_eq!(home.status, 200, "{}", home.head);
    assert_eq!(
        home.header("content-security-policy"),
        Some(
            "default-src 'self'; img-src 'self' http://localhost:8102; media-src 'self' http://localhost:8102; connect-src 'self' http://localhost:8102; frame-ancestors 'none'"
        )
    );
    let text = home.text();
    let at = text
        .find("<script type=\"module\" src=\"/_lingot/upload.")
        .expect("the upload module");
    let path = text[at + 27..].split('"').next().unwrap().to_string();
    let js = send(port, "GET", &path, &[], b"").await;
    assert_eq!(js.status, 200, "{}", js.head);
    assert_eq!(js.header("content-type"), Some("text/javascript; charset=utf-8"));
    assert!(js.header("cache-control").unwrap().contains("immutable"));
    assert!(js.text().contains("X-Lingot-Upload"));
    // Une page sans formulaire à fichier : ni module ni `connect-src`.
    let login = send(port, "GET", "/login", &[], b"").await;
    assert_eq!(
        login.header("content-security-policy"),
        Some(
            "default-src 'self'; img-src 'self' http://localhost:8102; media-src 'self' http://localhost:8102; frame-ancestors 'none'"
        )
    );
    assert!(!login.text().contains("/_lingot/upload."));

    // Le disque local reste ce qu'il était : politique par défaut, pas de
    // module, pas d'admission, et le fichier est servi par Lingot.
    let local = start("policy-local", "").await;
    let port = local.port;
    let a = signup(port, "a@example.org").await;
    let home = send(port, "GET", "/", &[("cookie", &a)], b"").await;
    assert_eq!(
        home.header("content-security-policy"),
        Some("default-src 'self'; frame-ancestors 'none'")
    );
    assert!(!home.text().contains("/_lingot/upload."));
    assert_eq!(send(port, "GET", &path, &[], b"").await.status, 404);
    let no = admit(port, &a, "add", 1000, "a.pdf").await;
    assert_eq!((no.status, no.error()), (404, Some("no_direct_upload")));
    let content = pdf(50_000, 2);
    let sent = post(port, &a, "add", &[("doc", Some("a.pdf"), &content)]).await;
    assert_eq!(sent.status, 303, "{}", sent.head);
    let got = send(port, "GET", "/docs/1", &[("cookie", &a)], b"").await;
    assert_eq!(got.status, 200, "{}", got.head);
    assert!(got.body == content);
    assert_eq!(got.header("location"), None);
    // Un jeton d'envoi direct n'a pas de sens sans seau.
    let forged = confirm(port, &a, "lingot-upload:00000000000000000000000000000000").await;
    assert_eq!(forged.error(), Some("invalid_param"), "{}", forged.head);
}

/// Rapport n° 59, m8 : un seau qui ne répond pas se voit. L'envoi relayé
/// reçoit `503 storage`, la cause nomme l'opération et le seau, et un
/// téléchargement reste une redirection (signer n'appelle pas le seau).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_bucket_that_does_not_answer_is_named() {
    // Le port 9 de la machine locale : rien n'y écoute.
    let served = start("down", &s3_storage("http://localhost:9", "down", "")).await;
    let port = served.port;
    let a = signup(port, "a@example.org").await;
    let sent = post(port, &a, "add", &[("doc", Some("a.pdf"), &pdf(10_000, 1))]).await;
    assert_eq!((sent.status, sent.error()), (503, Some("storage")), "{}", sent.head);
    assert_eq!(sent.header("retry-after"), Some("5"));
    assert_eq!(rows(&served.store), 0);
    let s3 = served.s3.clone().unwrap();
    let e = tokio::task::spawn_blocking(move || s3.size(&[1u8; 32]))
        .await
        .unwrap()
        .unwrap_err()
        .to_string();
    assert!(
        e.starts_with("S3 HEAD failed on bucket `lingot-test` at `http://localhost:9`"),
        "{e}"
    );
    assert!(!e.contains("lingottestsecret"));
}

/// Rapport n° 60, G1 et G2 côté seau : l'objet d'une ligne supprimée quitte
/// le seau dès la validation, qu'il soit venu par le relais ou par envoi
/// direct ; le quota ne laisse donc rien s'accumuler dans le seau.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_object_leaves_the_bucket_with_its_last_reference() {
    let Some(served) = start_on_minio("leave", "max_account_bytes = 1500000\n").await else {
        eprintln!("LINGOT_TEST_S3 is not set: bucket test skipped");
        return;
    };
    let port = served.port;
    let s3 = served.s3.clone().unwrap();
    let a = signup(port, "a@example.org").await;
    assert_eq!(stored(&s3), 0);
    // Six fois le quota en ajouts et retraits : trois par le relais, trois
    // en direct.
    for round in 0..3u8 {
        let relayed = pdf(1_000_000, round);
        let done = post(port, &a, "add", &[("doc", Some("r.pdf"), &relayed)]).await;
        assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
        let direct = pdf(400_000, 100 + round);
        let admitted = admit(port, &a, "add", direct.len() as u64, "d.pdf").await;
        let url = admitted.json("url").unwrap();
        assert_eq!(bucket("PUT", &url, &[OCTETS], &direct).await.status, 200);
        let done = confirm(port, &a, &admitted.json("token").unwrap()).await;
        assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
        assert_eq!(rows(&served.store), 2);
        for id in [round as u64 * 2 + 1, round as u64 * 2 + 2] {
            let token = csrf(port, &a).await;
            let body = format!("_csrf={token}&_back=%2F&id={id}");
            let gone = send(
                port,
                "POST",
                "/_action/remove",
                &[FORM, ("cookie", &a)],
                body.as_bytes(),
            )
            .await;
            assert_eq!((gone.status, gone.error()), (303, None), "{}", gone.head);
        }
        assert_eq!(rows(&served.store), 0);
    }
    let mut left = stored(&s3);
    for _ in 0..100 {
        if left == 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        left = stored(&s3);
    }
    assert_eq!(left, 0, "nothing stays in the bucket once the rows are gone");
}

/// Rapport n° 61, G1 : l'adresse d'envoi reste valable après la
/// confirmation, et un second `PUT` recréait l'objet d'attente pour 24 h
/// (26,6 Mo en 2,7 s pour un quota de 1,5 Mo). Une adresse signée ne se
/// révoque pas : l'envoi clos reste compté tant qu'elle vaut, son objet est
/// retiré de nouveau à son expiration, et le balayage retire ce que la
/// table ne suit pas.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r61_a_pending_object_does_not_outlive_its_upload_address() {
    let more = "max_account_bytes = 1500000\nsigned_url_seconds = 10\n";
    let Some(served) = start_on_minio("r61", more).await else {
        eprintln!("LINGOT_TEST_S3 is not set: bucket test skipped");
        return;
    };
    let port = served.port;
    let s3 = served.s3.clone().unwrap();
    let pending = |s3: &Arc<S3Objects>| {
        let s3 = s3.clone();
        async move {
            tokio::task::spawn_blocking(move || s3.pending_usage())
                .await
                .unwrap()
                .unwrap()
        }
    };
    let a = signup(port, "a@example.org").await;
    let content = pdf(1_400_000, 7);
    let size = content.len() as u64;
    assert_eq!(
        s3.put_ttl(),
        10,
        "an upload address never lives longer than a read address"
    );

    // Admission, envoi, confirmation, retrait de la ligne, second envoi
    // sur la même adresse : l'attaque du testeur.
    let admitted = admit(port, &a, "add", size, "a.pdf").await;
    let url = admitted.json("url").unwrap();
    assert_eq!(bucket("PUT", &url, &[OCTETS], &content).await.status, 200);
    let done = confirm(port, &a, &admitted.json("token").unwrap()).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let token = csrf(port, &a).await;
    let body = format!("_csrf={token}&_back=%2F&id=1");
    let gone = send(
        port,
        "POST",
        "/_action/remove",
        &[FORM, ("cookie", &a)],
        body.as_bytes(),
    )
    .await;
    assert_eq!((gone.status, gone.error()), (303, None), "{}", gone.head);
    assert_eq!(bucket("PUT", &url, &[OCTETS], &content).await.status, 200);
    assert_eq!(
        pending(&s3).await,
        (1, size),
        "the address cannot be revoked: the object is back"
    );

    // Second cycle : admis (deux formulaires au plus sous adresse valable).
    // Le troisième n'obtient plus d'adresse : 503, le formulaire part par
    // le relais.
    let second = admit(port, &a, "add", size, "b.pdf").await;
    assert_eq!(second.status, 200, "{}", second.head);
    let third = admit(port, &a, "add", size, "c.pdf").await;
    assert_eq!((third.status, third.error()), (503, Some("busy")), "{}", third.head);
    assert_eq!(third.json("url"), None);
    // Un autre compte n'en souffre pas.
    let b = signup(port, "b@example.org").await;
    let small = pdf(991, 1);
    let other = admit(port, &b, "add", small.len() as u64, "o.pdf").await;
    assert_eq!(other.status, 200, "{}", other.head);
    let put = bucket("PUT", &other.json("url").unwrap(), &[OCTETS], &small).await;
    assert_eq!(put.status, 200);

    // L'adresse expirée (10 s, 5 s de marge), le serveur retire de nouveau
    // l'objet recréé, sans qu'on le lui demande. L'envoi de `b`, admis et
    // pas encore confirmé, garde le sien.
    let waiting = (1, small.len() as u64);
    let mut left = pending(&s3).await;
    for _ in 0..300 {
        if left == waiting {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        left = pending(&s3).await;
    }
    assert_eq!(
        left, waiting,
        "only the upload still waiting for its confirmation stays"
    );
    // Le compte retrouve sa place.
    let again = admit(port, &a, "add", size, "d.pdf").await;
    assert_eq!(again.status, 200, "{}", again.head);

    // Balayage : ce que la table ne suit pas est retiré, le reste gardé.
    let kept = lingot_web::direct::parse_token(&other.json("token").unwrap()).unwrap();
    let sweeper = s3.clone();
    let swept = tokio::task::spawn_blocking(move || sweeper.sweep_pending(&|id| *id == kept))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(swept, 0);
    assert_eq!(pending(&s3).await, waiting);
    let sweeper = s3.clone();
    let swept = tokio::task::spawn_blocking(move || sweeper.sweep_pending(&|_| false))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(swept, 1, "out of service nothing is kept: `lingot storage gc`");
    assert_eq!(pending(&s3).await, (0, 0));
}

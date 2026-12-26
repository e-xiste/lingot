//! Images envoyées affichées dans une page (`download ... as image`), de
//! bout en bout : un vrai formulaire d'envoi, la page qui porte `<img src>`,
//! puis la route d'image. Types admis, polyglottes, règle de la vue, `HEAD`,
//! `ETag` et 304, et jamais de cache partagé pour une image privée.

use lingot_store::Store;
use lingot_web::app::App;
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

async fn get(port: u16, path: &str, cookie: Option<&str>, extra: &[(&str, &str)]) -> Resp {
    let mut headers: Vec<(&str, &str)> = extra.to_vec();
    if let Some(c) = cookie {
        headers.push(("cookie", c));
    }
    send(port, "GET", path, &headers, b"").await
}

const BOUNDARY: &str = "----LingotImageBoundary41c2";
const MULTIPART: (&str, &str) = (
    "content-type",
    "multipart/form-data; boundary=----LingotImageBoundary41c2",
);
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

type Part<'a> = (&'a str, Option<&'a str>, &'a [u8]);

fn multipart(parts: &[Part]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, filename, data) in parts {
        out.extend_from_slice(format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"").as_bytes());
        if let Some(f) = filename {
            out.extend_from_slice(b"; filename=\"");
            out.extend_from_slice(f.as_bytes());
            // Le type annoncé ment : il n'est jamais lu.
            out.extend_from_slice(b"\"\r\nContent-Type: image/png");
        }
        out.extend_from_slice(b"\r\n\r\n");
        out.extend_from_slice(data);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    out
}

const TOML: &str = "name = \"pics\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/p.redb\"\n";

/// Aucun `check file_type(...)` dans `add_photo` : la route d'image doit
/// tenir seule devant un fichier qui n'est pas une image.
const SOURCE: &str = "
table photos (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  pic file not null
);

action add_photo(pic file) as begin insert into photos (pic) values (:pic); end;
policy add_photo: authenticated;
action replace_photo(id id, pic file) as begin update photos set pic = :pic where id = :id; end;
policy replace_photo: exists (select 1 from photos p where p.id = :id and p.owner = session.user_id);

view my_photos() as
  select p.id, file_name(p.pic) as name from photos p where p.owner = session.user_id order by p.id limit 50;
policy my_photos: authenticated;

view photo_file(id id) returns one as select p.pic from photos p where p.id = :id;
policy photo_file: exists (select 1 from photos p where p.id = :id and p.owner = session.user_id);
download \"/photos/{id}\" (id id) from photo_file(id => :id) as image;
download \"/files/{id}\" (id id) from photo_file(id => :id);

view cover_file(id id) returns one as select p.pic from photos p where p.id = :id;
policy cover_file: public;
download \"/covers/{id}\" (id id) from cover_file(id => :id) as image;

view own_cover() returns one as
  select p.pic from photos p where p.id = 1 and p.owner = session.user_id;
policy own_cover: public;
download \"/me/cover\" () from own_cover() as image;

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () authenticated load photos = my_photos() render \"home.html\";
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
        "<ul>{{#each photos.rows as p}}<li><img src=\"/photos/{{p.id}}\" alt=\"{{p.name}}\"></li>{{/each}}</ul>
<form lingot-action=\"add_photo\"><input type=\"file\" name=\"pic\"><button>Envoyer</button></form>
<form lingot-action=\"replace_photo\"><input name=\"id\"><input type=\"file\" name=\"pic\"><button>Remplacer</button></form>",
    ),
];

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

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-images-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served { port, dir, server }
}

async fn signup(port: u16, email: &str) -> String {
    let shown = get(port, "/signup", None, &[]).await;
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

/// Envoie `pic` par le formulaire de la page d'accueil, comme un navigateur :
/// la page d'abord, son jeton, puis le corps `multipart`.
async fn upload(port: u16, cookie: &str, action: &str, id: Option<&str>, name: &str, pic: &[u8]) -> Resp {
    let home = get(port, "/", Some(cookie), &[]).await;
    assert_eq!(home.status, 200, "{}", home.head);
    let html = home.text();
    assert!(html.contains("enctype=\"multipart/form-data\""), "{html}");
    let token = home.hidden("_csrf");
    let mut parts: Vec<Part> = vec![("_csrf", None, token.as_bytes()), ("_back", None, b"/")];
    if let Some(id) = id {
        parts.push(("id", None, id.as_bytes()));
    }
    parts.push(("pic", Some(name), pic));
    send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[MULTIPART, ("cookie", cookie)],
        &multipart(&parts),
    )
    .await
}

/// Une image PNG de 1×1 pixel, complète.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49,
    0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D,
    0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// En-têtes d'une image servie : affichée, jamais devinée ni exécutée.
#[track_caller]
fn assert_image_headers(r: &Resp, ctype: &str) {
    assert_eq!(r.header("content-type"), Some(ctype), "{}", r.head);
    assert_eq!(r.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(r.header("content-security-policy"), Some("default-src 'none'; sandbox"));
    assert_eq!(r.header("cross-origin-resource-policy"), Some("same-origin"));
    assert!(
        r.header("content-disposition").unwrap().starts_with("inline; "),
        "{}",
        r.head
    );
    assert!(r.header("etag").is_some(), "{}", r.head);
}

/// Le chemin complet : formulaire d'envoi, page qui affiche l'image, image
/// servie, revalidation par `ETag`, `HEAD`, remplacement.
#[tokio::test(flavor = "multi_thread")]
async fn an_uploaded_image_is_shown_in_the_page() {
    let s = start("e2e").await;
    let port = s.port;
    let ana = signup(port, "ana@example.org").await;
    let done = upload(port, &ana, "add_photo", None, "moi.png", PNG).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);

    // La page porte l'image.
    let home = get(port, "/", Some(&ana), &[]).await;
    assert!(
        home.text().contains("<img src=\"/photos/1\" alt=\"moi.png\">"),
        "{}",
        home.text()
    );

    // L'image : les octets exacts, en ligne, privée, revalidée.
    let img = get(port, "/photos/1", Some(&ana), &[]).await;
    assert_eq!((img.status, img.body.as_slice()), (200, PNG), "{}", img.head);
    assert_image_headers(&img, "image/png");
    assert_eq!(img.header("cache-control"), Some("private, no-cache"));
    assert_eq!(
        img.header("content-disposition"),
        Some("inline; filename=\"moi.png\"; filename*=UTF-8''moi.png")
    );
    assert_eq!(img.header("content-length"), Some(PNG.len().to_string().as_str()));
    let etag = img.header("etag").unwrap().to_string();
    assert!(etag.starts_with('"') && etag.ends_with('"'), "{etag}");

    // Revalidation : 304 sans corps, même `ETag`, mêmes règles de cache.
    for tag in [
        etag.clone(),
        format!("W/{etag}"),
        format!("\"x\", {etag}"),
        "*".to_string(),
    ] {
        let again = get(port, "/photos/1", Some(&ana), &[("if-none-match", &tag)]).await;
        assert_eq!(again.status, 304, "{tag}: {}", again.head);
        assert!(again.body.is_empty());
        assert_eq!(again.header("etag"), Some(etag.as_str()));
        assert_eq!(again.header("cache-control"), Some("private, no-cache"));
    }
    let stale = get(
        port,
        "/photos/1",
        Some(&ana),
        &[("if-none-match", "\"i1-0000000000000000\"")],
    )
    .await;
    assert_eq!((stale.status, stale.body.as_slice()), (200, PNG));

    // `HEAD` suit `GET` : mêmes en-têtes, aucun corps.
    let head = send(port, "HEAD", "/photos/1", &[("cookie", &ana)], b"").await;
    assert_eq!(head.status, 200);
    assert!(head.body.is_empty());
    assert_image_headers(&head, "image/png");
    assert_eq!(head.header("content-length"), Some(PNG.len().to_string().as_str()));
    let head = send(
        port,
        "HEAD",
        "/photos/1",
        &[("cookie", &ana), ("if-none-match", &etag)],
        b"",
    )
    .await;
    assert_eq!(head.status, 304);

    // Remplacer la colonne change l'`ETag` : l'ancien ne vaut plus 304.
    let mut other = PNG.to_vec();
    other.extend_from_slice(b"trailing bytes");
    let done = upload(port, &ana, "replace_photo", Some("1"), "autre.png", &other).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let img = get(port, "/photos/1", Some(&ana), &[("if-none-match", &etag)]).await;
    assert_eq!((img.status, img.body.as_slice()), (200, other.as_slice()));
    assert_ne!(img.header("etag"), Some(etag.as_str()));

    // La même ligne, par la route en pièce jointe : inchangée.
    let file = get(port, "/files/1", Some(&ana), &[]).await;
    assert_eq!(file.status, 200);
    assert!(file.header("content-disposition").unwrap().starts_with("attachment; "));
    assert_eq!(file.header("cache-control"), Some("private, no-store"));
    // Depuis le magasin d'objets (10 décembre 2026, changement délibéré) :
    // la pièce jointe porte aussi l'`ETag` du contenu, son empreinte
    // SHA-256, pour reprendre un téléchargement (`If-Range`).
    assert_eq!(file.header("etag"), img.header("etag"));
}

/// Seuls png, jpeg, gif et webp, reconnus au contenu, s'affichent. Un
/// polyglotte (début PNG, puis du HTML et du script) reste une image que
/// le navigateur ne devine ni n'exécute.
#[tokio::test(flavor = "multi_thread")]
async fn only_images_are_shown_and_never_run() {
    let s = start("types").await;
    let port = s.port;
    let ana = signup(port, "ana@example.org").await;
    let mut polyglot = PNG[..8].to_vec();
    polyglot.extend_from_slice(b"<html><body><script>alert(document.cookie)</script></body></html>");
    let mut webp = b"RIFF\x1a\0\0\0WEBPVP8L".to_vec();
    webp.extend_from_slice(&[0u8; 14]);
    let files: [(&str, Vec<u8>, Option<&str>); 9] = [
        ("poly.png", polyglot.clone(), Some("image/png")),
        ("a.jpg", b"\xFF\xD8\xFF\xE0\0\x10JFIF\0".to_vec(), Some("image/jpeg")),
        ("a.gif", b"GIF89a\x01\0\x01\0\0\0\0;".to_vec(), Some("image/gif")),
        ("a.webp", webp, Some("image/webp")),
        ("doc.png", b"%PDF-1.7\n%\xE2\xE3\n".to_vec(), None),
        (
            "x.svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>".to_vec(),
            None,
        ),
        ("x.png", b"<!doctype html><script>alert(1)</script>".to_vec(), None),
        ("x.bin", b"\0\x01\x02 unknown".to_vec(), None),
        // Un PNG tronqué avant sa signature complète n'en est pas un.
        ("short.png", PNG[..7].to_vec(), None),
    ];
    for (i, (name, bytes, ctype)) in files.iter().enumerate() {
        let done = upload(port, &ana, "add_photo", None, name, bytes).await;
        assert_eq!((done.status, done.error()), (303, None), "{name}: {}", done.head);
        let path = format!("/photos/{}", i + 1);
        let r = get(port, &path, Some(&ana), &[]).await;
        match ctype {
            Some(ctype) => {
                assert_eq!((r.status, r.body.as_slice()), (200, bytes.as_slice()), "{name}");
                assert_image_headers(&r, ctype);
            }
            None => {
                // Absent pour la route d'image ; rien du contenu ne sort.
                assert_eq!(r.status, 404, "{name}: {}", r.head);
                assert_eq!(r.error(), Some("not_an_image"), "{name}");
                assert!(!r.body.windows(6).any(|w| w == b"alert("), "{name}");
                assert_eq!(r.header("etag"), None);
                assert_eq!(r.header("cache-control"), Some("no-store"));
                // Toujours téléchargeable en pièce jointe.
                let f = get(port, &format!("/files/{}", i + 1), Some(&ana), &[]).await;
                assert_eq!((f.status, f.body.as_slice()), (200, bytes.as_slice()), "{name}");
                assert!(f.header("content-disposition").unwrap().starts_with("attachment; "));
            }
        }
        // Jamais du HTML, jamais le type annoncé à l'envoi.
        assert!(!r.header("content-type").unwrap_or("").contains("html") || r.status == 404);
        assert!(!r.header("content-type").unwrap_or("").contains("svg"));
    }
    // Le polyglotte : servi comme PNG, `nosniff`, bac à sable, en ligne.
    let poly = get(port, "/photos/1", Some(&ana), &[]).await;
    assert_eq!(poly.header("content-type"), Some("image/png"));
    assert_eq!(poly.header("x-content-type-options"), Some("nosniff"));
    assert!(poly.header("content-security-policy").unwrap().contains("sandbox"));
}

/// La règle de la vue s'applique à chaque requête, revalidation comprise ;
/// une image privée n'est jamais marquée `public`.
#[tokio::test(flavor = "multi_thread")]
async fn the_view_policy_applies_and_private_images_stay_private() {
    let s = start("access").await;
    let port = s.port;
    let ana = signup(port, "ana@example.org").await;
    let bob = signup(port, "bob@example.org").await;
    let done = upload(port, &ana, "add_photo", None, "a.png", PNG).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let mine = get(port, "/photos/1", Some(&ana), &[]).await;
    let etag = mine.header("etag").unwrap().to_string();

    // Anonyme : renvoyé à la connexion, sans un octet ; même avec l'`ETag`.
    for extra in [vec![], vec![("if-none-match", etag.as_str())]] {
        let anon = get(port, "/photos/1", None, &extra).await;
        assert_eq!(
            (anon.status, anon.header("location")),
            (303, Some("/login")),
            "{}",
            anon.head
        );
        assert!(!anon.body.windows(4).any(|w| w == b"\x89PNG"));
        assert_eq!(anon.header("etag"), None);
        // Un autre utilisateur : 403, jamais 304.
        let other = get(port, "/photos/1", Some(&bob), &extra).await;
        assert_eq!(other.status, 403, "{}", other.head);
        assert!(!other.body.windows(4).any(|w| w == b"\x89PNG"));
        assert_eq!(other.header("etag"), None);
        assert_eq!(other.header("cache-control"), Some("no-store"));
    }
    // Ligne absente : la règle refuse (403) ; paramètre mal formé : 400.
    assert_eq!(get(port, "/photos/99", Some(&ana), &[]).await.status, 403);
    // Règle changée le 26 décembre 2026 (suite de #3) : un segment du chemin illisible répond 404, raison `invalid_param` gardée.
    assert_eq!(get(port, "/photos/abc", Some(&ana), &[]).await.status, 404);

    // Vue `public` qui ne lit pas l'appelant : un cache partagé peut garder
    // l'image (et la revalide).
    let cover = get(port, "/covers/1", None, &[]).await;
    assert_eq!((cover.status, cover.body.as_slice()), (200, PNG), "{}", cover.head);
    assert_eq!(cover.header("cache-control"), Some("public, no-cache"));
    assert_image_headers(&cover, "image/png");
    let cover = get(port, "/covers/1", None, &[("if-none-match", &etag)]).await;
    assert_eq!(cover.status, 304);
    assert_eq!(cover.header("cache-control"), Some("public, no-cache"));
    // Aucune ligne : 404.
    assert_eq!(get(port, "/covers/99", None, &[]).await.status, 404);

    // Vue `public` qui lit l'appelant : le même chemin rend l'image de
    // chacun ; jamais `public`.
    let own = get(port, "/me/cover", Some(&ana), &[]).await;
    assert_eq!((own.status, own.body.as_slice()), (200, PNG));
    assert_eq!(own.header("cache-control"), Some("private, no-cache"));
    assert_eq!(get(port, "/me/cover", Some(&bob), &[]).await.status, 404);
    assert_eq!(get(port, "/me/cover", None, &[]).await.status, 404);

    // Aucune réponse d'une route privée ne porte `public`.
    for (path, who) in [
        ("/photos/1", Some(&ana)),
        ("/photos/1", Some(&bob)),
        ("/photos/1", None),
        ("/me/cover", Some(&ana)),
        ("/files/1", Some(&ana)),
    ] {
        for method in ["GET", "HEAD"] {
            let mut h = Vec::new();
            if let Some(c) = who {
                h.push(("cookie", c.as_str()));
            }
            let r = send(port, method, path, &h, b"").await;
            assert!(
                !r.header("cache-control").unwrap_or("").contains("public"),
                "{method} {path}: {}",
                r.head
            );
        }
    }
}

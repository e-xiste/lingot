//! Envois de fichiers, suite du 8 décembre 2026, de bout en bout :
//!
//! 1. un fichier plus gros que la borne du formulaire (une photo de
//!    téléphone de 3 Mo pour 2 Mio admis) ramène au formulaire avec
//!    `file_too_large`, comme les autres erreurs : le surplus est lu et jeté
//!    jusqu'à la borne dure `[uploads] max_request_bytes`, seulement après
//!    un jeton CSRF juste ; au-delà, ou sans jeton, 413 ;
//! 2. une action dont les paramètres `file` sont tous facultatifs s'expose
//!    en JSON : l'API ne fournit jamais le fichier, et un champ JSON du même
//!    nom est refusé (400 `invalid_param`).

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
    /// Texte de l'élément `id="..."`.
    fn text_of(&self, id: &str) -> Option<String> {
        let text = self.text();
        let key = format!("id=\"{id}\">");
        let at = text.find(&key)? + key.len();
        Some(text[at..].split('<').next().unwrap().to_string())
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
    // Le serveur peut répondre (413) avant d'avoir tout lu : l'écriture peut
    // alors échouer, la réponse reste lisible.
    let _ = s.write_all(&bytes).await;
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw).await;
    parse(&raw)
}

async fn get(port: u16, path: &str, cookie: &str) -> Resp {
    send(port, "GET", path, &[("cookie", cookie)], b"").await
}

const BOUNDARY: &str = "----LingotUploadsBoundary9d1e";
const MULTIPART: (&str, &str) = (
    "content-type",
    "multipart/form-data; boundary=----LingotUploadsBoundary9d1e",
);
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");
const JSON: (&str, &str) = ("content-type", "application/json");

type Part<'a> = (&'a str, Option<&'a str>, &'a [u8]);

fn part_head(name: &str, filename: Option<&str>) -> Vec<u8> {
    let mut out = format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"").into_bytes();
    if let Some(f) = filename {
        out.extend_from_slice(format!("; filename=\"{f}\"\r\nContent-Type: image/jpeg").as_bytes());
    }
    out.extend_from_slice(b"\r\n\r\n");
    out
}

fn multipart(parts: &[Part]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, filename, data) in parts {
        out.extend_from_slice(&part_head(name, *filename));
        out.extend_from_slice(data);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    out
}

/// Borne dure de l'essai : 4 Mio (32 Mio par défaut), pour qu'un envoi
/// au-delà reste court.
const HARD: usize = 4 << 20;
const TOML: &str = "name = \"fil\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/f.redb\"\n[uploads]\nmax_request_bytes = 4194304\n";

/// Une seule action `publish`, pour la page (avec photo) et pour l'API.
const SOURCE: &str = "
table posts (
  id id primary key,
  author id not null default session.user_id references auth_user(id) on delete cascade,
  body text not null,
  photo file,
  created_at timestamp not null default now()
);

action publish(body text, photo file = null) as
begin
  check length(trim(:body)) between 1 and 280 else 'body_length';
  check file_size(:photo) is null or file_type(:photo) in ('png', 'jpeg', 'gif', 'webp')
    else 'not_an_image';
  let id = insert into posts (body, photo) values (:body, :photo) returning id;
  return :id as id;
end;
policy publish: authenticated;

view my_posts() as
  select p.id, p.body, file_size(p.photo) as bytes from posts p
  where p.author = session.user_id order by p.id limit 50;
policy my_posts: authenticated;

view post(id id) returns one as
  select p.id, p.body, file_size(p.photo) as bytes from posts p
  where p.id = :id and p.author = session.user_id;
policy post: authenticated;

view photo_file(id id) returns one as select p.photo from posts p where p.id = :id;
policy photo_file: exists (select 1 from posts p where p.id = :id and p.author = session.user_id);
download \"/photos/{id}\" (id id) from photo_file(id => :id) as image;

expose action publish as post \"/api/posts\" status 201 returns post(id => id);

page \"/login\" () render \"login.html\" layout \"layout.html\";
page \"/signup\" () render \"signup.html\" layout \"layout.html\";
page \"/settings\" () authenticated render \"settings.html\" layout \"layout.html\";
page \"/\" () authenticated load posts = my_posts() render \"home.html\" layout \"layout.html\";
";

const TEMPLATES: [(&str, &str); 5] = [
    (
        "layout.html",
        "<!doctype html><title>Fil</title><header id=\"layout\">Fil</header>{{> content}}",
    ),
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "settings.html",
        "{{#if request.result.token}}<code id=\"t\">{{request.result.token}}</code>{{/if}}<form lingot-action=\"auth_create_token\" lingot-then=\"/settings\"><input name=\"label\"><button>ok</button></form>",
    ),
    (
        "home.html",
        "{{#if request.error}}<p id=\"error\">{{request.error}}</p>{{/if}}{{#if request.error_field}}<p id=\"field\">{{request.error_field}}</p>{{/if}}
<form lingot-action=\"publish\"><textarea name=\"body\">{{request.input.body}}</textarea><input type=\"file\" name=\"photo\"><button>Publier</button></form>
<ul>{{#each posts.rows as p}}<li>{{p.body}} ({{p.bytes}})<img src=\"/photos/{{p.id}}\" alt=\"\"></li>{{/each}}</ul>",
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

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-uploads-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap();
    assert_eq!(program.config.max_request_bytes, HARD);
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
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

/// Fichiers rangés. Comptés par le magasin d'objets depuis le 10 décembre
/// 2026 (changement délibéré : les contenus ne sont plus dans l'arbre
/// `files`, seules leurs références sont dans la base).
fn blobs(store: &Store) -> usize {
    let r = store.read().unwrap();
    let u = lingot_store::objects::usage(&r).unwrap();
    (u.refs + u.legacy) as usize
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

/// Le jeton CSRF de la page d'accueil, comme un navigateur le lit.
async fn csrf(port: u16, cookie: &str) -> String {
    let home = get(port, "/", cookie).await;
    assert_eq!(home.status, 200, "{}", home.head);
    assert!(home.text().contains("enctype=\"multipart/form-data\""));
    home.hidden("_csrf")
}

/// Le formulaire de la page d'accueil, dans l'ordre d'un navigateur :
/// champs cachés que Lingot écrit en tête, texte, puis la photo.
async fn publish_form(port: u16, cookie: &str, body: &str, photo: Option<(&str, &[u8])>) -> Resp {
    let token = csrf(port, cookie).await;
    let mut parts: Vec<Part> = vec![
        ("_csrf", None, token.as_bytes()),
        ("_back", None, b"/"),
        ("body", None, body.as_bytes()),
    ];
    if let Some((name, data)) = photo {
        parts.push(("photo", Some(name), data));
    }
    send(
        port,
        "POST",
        "/_action/publish",
        &[MULTIPART, ("cookie", cookie)],
        &multipart(&parts),
    )
    .await
}

/// La page où ramène un formulaire refusé, avec son message.
async fn back_page(port: u16, cookie: &str, done: &Resp) -> Resp {
    let flash = format!("{cookie}; lingot_flash={}", done.cookie("lingot_flash").expect("flash"));
    get(port, done.header("location").unwrap(), &flash).await
}

/// Un JPEG de `n` octets : en-tête reconnu, puis du remplissage.
fn jpeg(n: usize) -> Vec<u8> {
    let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0];
    v.extend((0..n.saturating_sub(4)).map(|i| (i % 251) as u8));
    v
}

/// Une photo de téléphone de 3 Mo pour 2 Mio admis : retour au formulaire
/// avec `file_too_large`, le texte saisi réécrit, dans la mise en page ;
/// rien n'est écrit. La même chose juste sous la borne dure.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_photo_too_large_comes_back_to_the_form() {
    let s = start("phone").await;
    let port = s.port;
    let ana = signup(port, "ana@example.org").await;

    // Sous la limite : publié, photo comprise.
    let ok = publish_form(port, &ana, "petite photo", Some(("ok.jpg", &jpeg(200_000)))).await;
    assert_eq!((ok.status, ok.error()), (303, None), "{}", ok.head);
    assert_eq!(blobs(&s.store), 1);

    for size in [3_000_000, 2_097_153 + 65_536, HARD - 4096] {
        let done = publish_form(port, &ana, "Au marché ce matin", Some(("IMG_2024.jpg", &jpeg(size)))).await;
        assert_eq!(
            (done.status, done.error()),
            (303, Some("file_too_large")),
            "{size}: {}",
            done.head
        );
        assert_eq!(done.header("location"), Some("/"));
        let shown = back_page(port, &ana, &done).await;
        assert_eq!(shown.status, 200);
        assert_eq!(shown.text_of("layout").as_deref(), Some("Fil"), "in the layout");
        assert_eq!(shown.text_of("error").as_deref(), Some("file_too_large"));
        assert_eq!(shown.text_of("field").as_deref(), Some("photo"));
        // Le texte saisi revient dans le champ.
        assert!(
            shown.text().contains(">Au marché ce matin</textarea>"),
            "{}",
            shown.text()
        );
        // Rien d'écrit : ni message, ni fichier.
        assert!(!shown.text().contains("<li>Au marché"), "{}", shown.text());
        assert_eq!(blobs(&s.store), 1);
    }

    // La règle passe avant le message : un anonyme est renvoyé à la
    // connexion sans que le corps soit lu (inchangé).
    let anon = send(port, "GET", "/login", &[], b"").await;
    let anon = format!("lingot_anon={}", anon.cookie("lingot_anon").unwrap());
    let done = send(
        port,
        "POST",
        "/_action/publish",
        &[MULTIPART, ("cookie", &anon)],
        &multipart(&[("photo", Some("a.jpg"), &jpeg(3_000_000))]),
    )
    .await;
    assert_eq!((done.status, done.header("location")), (303, Some("/login")));
}

/// Au-delà de la borne dure : 413, sans lire le corps si sa longueur est
/// annoncée, sinon dès que la lecture dépasse la borne.
#[tokio::test(flavor = "multi_thread")]
async fn beyond_the_hard_bound_the_answer_is_413() {
    let s = start("hard").await;
    let port = s.port;
    let ana = signup(port, "ana@example.org").await;
    let token = csrf(port, &ana).await;

    // Longueur annoncée : refusé avant tout octet du corps.
    let mut c = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = format!(
        "POST /_action/publish HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncookie: {ana}\r\ncontent-type: multipart/form-data; boundary={BOUNDARY}\r\ncontent-length: {}\r\n\r\n",
        HARD + 1
    );
    c.write_all(head.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    tokio::time::timeout(std::time::Duration::from_secs(5), c.read_to_end(&mut raw))
        .await
        .expect("answer without the body")
        .unwrap();
    let r = parse(&raw);
    assert_eq!((r.status, r.error()), (413, Some("body_too_large")), "{}", r.head);

    // Un vrai corps d'une taille au-delà de la borne, longueur annoncée.
    let done = publish_form(port, &ana, "trop", Some(("big.jpg", &jpeg(HARD + 10)))).await;
    assert_eq!(
        (done.status, done.error()),
        (413, Some("body_too_large")),
        "{}",
        done.head
    );
    assert!(done.cookie("lingot_flash").is_none());

    // Sans longueur annoncée (`chunked`), jeton juste : la lecture continue
    // jusqu'à la borne dure, puis s'arrête.
    let mut c = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = format!(
        "POST /_action/publish HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncookie: {ana}\r\ncontent-type: multipart/form-data; boundary={BOUNDARY}\r\ntransfer-encoding: chunked\r\n\r\n"
    );
    c.write_all(head.as_bytes()).await.unwrap();
    let mut start = multipart(&[("_csrf", None, token.as_bytes()), ("_back", None, b"/")]);
    start.truncate(start.len() - format!("--{BOUNDARY}--\r\n").len());
    start.extend_from_slice(&part_head("photo", Some("endless.jpg")));
    c.write_all(format!("{:x}\r\n", start.len()).as_bytes()).await.unwrap();
    c.write_all(&start).await.unwrap();
    c.write_all(b"\r\n").await.unwrap();
    let chunk = [b'a'; 65_536];
    let mut sent = 0usize;
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    while sent < 4 * HARD {
        if c.write_all(b"10000\r\n").await.is_err()
            || c.write_all(&chunk).await.is_err()
            || c.write_all(b"\r\n").await.is_err()
        {
            break;
        }
        sent += chunk.len();
        if let Ok(Ok(n)) = tokio::time::timeout(std::time::Duration::from_millis(1), c.read(&mut buf)).await {
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
            if raw.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
    }
    if raw.is_empty() {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), c.read_to_end(&mut raw)).await;
    }
    let r = parse(&raw);
    assert_eq!(r.status, 413, "{}", String::from_utf8_lossy(&raw));
    assert!(sent >= HARD - 65_536, "read up to the hard bound: {sent}");
    assert!(sent < 2 * HARD, "the server read {sent} bytes");
    assert_eq!(blobs(&s.store), 0);
}

/// Sans jeton CSRF juste, rien n'est lu au-delà de la borne du formulaire :
/// 413, jamais de message ni de retour. De même quand la partie coupée
/// n'est pas un fichier de l'action.
///
/// Changement délibéré du 10 décembre 2026 (rapport n° 59, G1) : un jeton
/// faux placé **avant** le fichier est refusé dès les en-têtes du fichier,
/// 403 `csrf`, avant d'écrire un octet et sans lire jusqu'à la borne. Les
/// deux cas concernés attendaient 413 ; ils attendent 403.
#[tokio::test(flavor = "multi_thread")]
async fn without_a_valid_token_nothing_is_read_past_the_form_bound() {
    let s = start("csrf").await;
    let port = s.port;
    let ana = signup(port, "ana@example.org").await;
    let token = csrf(port, &ana).await;
    let big = jpeg(3_000_000);
    let cases: Vec<(&str, Vec<u8>)> = vec![
        (
            "wrong token",
            multipart(&[
                ("_csrf", None, b"forged"),
                ("_back", None, b"/"),
                ("photo", Some("a.jpg"), &big),
            ]),
        ),
        (
            "no token",
            multipart(&[("_back", None, b"/"), ("photo", Some("a.jpg"), &big)]),
        ),
        (
            "token after the file",
            multipart(&[("photo", Some("a.jpg"), &big), ("_csrf", None, token.as_bytes())]),
        ),
        (
            "a text field cut",
            multipart(&[("_csrf", None, token.as_bytes()), ("body", None, &big)]),
        ),
        (
            "a part that is not a field",
            multipart(&[("_csrf", None, token.as_bytes()), ("other", Some("a.jpg"), &big)]),
        ),
        (
            "a file where a text is expected",
            multipart(&[("_csrf", None, token.as_bytes()), ("body", Some("a.jpg"), &big)]),
        ),
        ("not multipart at all", vec![b'a'; 3_000_000]),
    ];
    for (what, body) in cases {
        let done = send(port, "POST", "/_action/publish", &[MULTIPART, ("cookie", &ana)], &body).await;
        let want = if what == "wrong token" { 403 } else { 413 };
        assert_eq!(done.status, want, "{what}: {}", done.head);
        assert!(done.cookie("lingot_flash").is_none(), "{what}");
        assert!(done.header("location").is_none(), "{what}");
    }
    // Le jeton d'un autre navigateur ne vaut pas.
    let bob = signup(port, "bob@example.org").await;
    let other = csrf(port, &bob).await;
    let done = send(
        port,
        "POST",
        "/_action/publish",
        &[MULTIPART, ("cookie", &ana)],
        &multipart(&[("_csrf", None, other.as_bytes()), ("photo", Some("a.jpg"), &big)]),
    )
    .await;
    assert_eq!(done.status, 403, "{}", done.head);
    assert_eq!(blobs(&s.store), 0);
}

/// Crée un jeton d'API par le formulaire des réglages.
async fn api_token(port: u16, session: &str) -> String {
    let shown = get(port, "/settings", session).await;
    let body = format!("_csrf={}&_back=%2Fsettings&label=cli", shown.hidden("_csrf"));
    let made = send(
        port,
        "POST",
        "/_action/auth_create_token",
        &[FORM, ("cookie", session)],
        body.as_bytes(),
    )
    .await;
    let shown = back_page(port, session, &made).await;
    format!("Bearer {}", shown.text_of("t").expect("a token"))
}

/// Point 2 : une seule action `publish` pour la page (avec photo) et pour
/// `POST /api/posts` (sans). Le JSON ne fournit jamais le fichier.
#[tokio::test(flavor = "multi_thread")]
async fn one_action_serves_the_form_with_a_photo_and_the_json_api_without() {
    let s = start("api").await;
    let port = s.port;
    let ana = signup(port, "ana@example.org").await;
    let bearer = api_token(port, &ana).await;
    let auth = ("authorization", bearer.as_str());

    // L'API : publié sans photo, réponse de la vue `post`.
    let r = send(port, "POST", "/api/posts", &[auth, JSON], br#"{"body":"par l'API"}"#).await;
    assert_eq!(r.status, 201, "{}", r.text());
    assert_eq!(r.text(), r#"{"id":1,"body":"par l'API","bytes":null}"#);

    // Un champ JSON qui porte le nom du paramètre `file` : refusé, quelle
    // que soit sa valeur, `null` compris. Rien n'est écrit.
    for body in [
        r#"{"body":"x","photo":"iVBORw0KGgo="}"#,
        r#"{"body":"x","photo":null}"#,
        r#"{"body":"x","photo":{"name":"a.png","content":"AAAA"}}"#,
        r#"{"body":"x","photo":["a"]}"#,
        r#"{"body":"x","photo":""}"#,
    ] {
        let r = send(port, "POST", "/api/posts", &[auth, JSON], body.as_bytes()).await;
        assert_eq!(r.status, 400, "{body}: {}", r.text());
        assert_eq!(
            r.text(),
            r#"{"error":{"code":"invalid_param","param":"photo","expected":"no value: a `file` is sent by a form of a page (`multipart/form-data`), never through the JSON API"}}"#,
            "{body}"
        );
    }
    // Sans jeton, 401 avant d'en rien dire (la règle n'est pas `public`).
    let r = send(port, "POST", "/api/posts", &[JSON], br#"{"body":"x","photo":"a"}"#).await;
    assert_eq!(r.status, 401, "{}", r.text());
    // Un envoi `multipart` à l'API : refusé (415), comme tout corps non JSON.
    let r = send(
        port,
        "POST",
        "/api/posts",
        &[auth, MULTIPART],
        &multipart(&[("body", None, b"x"), ("photo", Some("a.jpg"), &jpeg(100))]),
    )
    .await;
    assert_eq!(r.status, 415, "{}", r.text());

    // Le formulaire : la même action, avec la photo.
    let done = publish_form(port, &ana, "avec photo", Some(("p.jpg", &jpeg(5_000)))).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let home = get(port, "/", &ana).await;
    assert!(
        home.text().contains("<li>par l&#39;API ()") || home.text().contains("<li>par l'API ()"),
        "{}",
        home.text()
    );
    assert!(home.text().contains("<li>avec photo (5000)"), "{}", home.text());
    let img = get(port, "/photos/2", &ana).await;
    assert_eq!((img.status, img.header("content-type")), (200, Some("image/jpeg")));
    assert_eq!(img.body, jpeg(5_000));
    // Et sans photo, par le formulaire.
    let done = publish_form(port, &ana, "sans photo", None).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(blobs(&s.store), 1);
    // L'API lit la ligne publiée avec photo, sans le contenu.
    let r = send(port, "POST", "/api/posts", &[auth, JSON], br#"{"body":"encore"}"#).await;
    assert_eq!(r.text(), r#"{"id":4,"body":"encore","bytes":null}"#);
}

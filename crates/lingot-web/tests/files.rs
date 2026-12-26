//! Fichiers téléversés, de bout en bout : envoi par un formulaire
//! `multipart/form-data`, liste, téléchargement, accès, limites, suppression
//! avec la ligne, redémarrage.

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

const MAX: usize = 1000;

const TOML: &str = "name = \"resa\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/r.redb\"\n[uploads]\nmax_file_bytes = 1000\n";

/// L'exemple cible de la tranche, puis ce qu'il faut pour l'éprouver.
const SOURCE: &str = "
table bookings (
  id id primary key,
  client id not null references auth_user(id) on delete cascade,
  label text not null
);
table staff (id id primary key, user_id id not null references auth_user(id) on delete cascade, unique (user_id));

predicate owns_booking(booking_id id) as
  exists (select 1 from bookings b where b.id = :booking_id and b.client = session.user_id);
predicate can_see_booking(booking_id id) as
  exists (select 1 from bookings b where b.id = :booking_id and b.client = session.user_id)
  or exists (select 1 from staff s where s.user_id = session.user_id);

table attachments (
  id id primary key,
  booking_id id not null references bookings(id) on delete cascade,
  doc file not null,
  created_at timestamp not null default now()
);

action attach(booking_id id, doc file) as
begin
  check file_type(:doc) in ('pdf', 'png', 'jpeg') else 'file_type';
  check length(file_name(:doc)) between 1 and 100 else 'file_name';
  let n = select count(*) from attachments a where a.booking_id = :booking_id;
  check :n < 3 else 'too_many';
  insert into attachments (booking_id, doc) values (:booking_id, :doc);
end;
policy attach: owns_booking(:booking_id);

view booking_attachments(booking_id id) as
  select a.id, file_name(a.doc) as name, file_size(a.doc) as bytes, file_type(a.doc) as kind
  from attachments a where a.booking_id = :booking_id order by a.id limit 10;
policy booking_attachments: can_see_booking(:booking_id);

view attachment_file(id id) returns one as
  select a.doc from attachments a where a.id = :id;
policy attachment_file: exists (select 1 from attachments a where a.id = :id and can_see_booking(a.booking_id));

download \"/attachments/{id}\" (id id) from attachment_file(id => :id);

-- Autour de l'exemple.
action book(label text) as begin insert into bookings (client, label) values (session.user_id, :label); end;
policy book: authenticated;
action cancel(booking_id id) as begin delete from bookings where id = :booking_id and client = session.user_id; end;
policy cancel: authenticated;
action detach(id id) as begin delete from attachments where id = :id and owns_booking(booking_id); end;
policy detach: authenticated;
action swap(booking_id id, id id, doc file) as
begin
  update attachments set doc = :doc where id = :id and booking_id = :booking_id;
end;
policy swap: owns_booking(:booking_id);
action attach_then_fail(booking_id id, doc file) as
begin
  insert into attachments (booking_id, doc) values (:booking_id, :doc);
  check file_size(:doc) < 0 else 'refused';
end;
policy attach_then_fail: owns_booking(:booking_id);

table memos (
  id id primary key,
  booking_id id not null references bookings(id) on delete cascade,
  body text not null,
  scan file
);
action memo(booking_id id, body text, scan file = null) as
begin
  insert into memos (booking_id, body, scan) values (:booking_id, :body, :scan);
end;
policy memo: owns_booking(:booking_id);
action unscan(booking_id id) as begin update memos set scan = null where booking_id = :booking_id; end;
policy unscan: owns_booking(:booking_id);
view booking_memos(booking_id id) as
  select m.id, m.body, file_name(m.scan) as name, file_size(m.scan) as bytes, file_type(m.scan) as kind
  from memos m where m.booking_id = :booking_id order by m.id limit 50;
policy booking_memos: owns_booking(:booking_id);
view memo_scan(id id) returns one as select m.scan from memos m where m.id = :id;
policy memo_scan: exists (select 1 from memos m where m.id = :id and owns_booking(m.booking_id));
download \"/memos/{id}/scan\" (id id) from memo_scan(id => :id);

view booking(id id) returns one as
  select b.id, b.label from bookings b where b.id = :id and b.client = session.user_id;
policy booking: authenticated;
page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () authenticated render \"home.html\";
page \"/bookings/{id}\" (id id)
  load booking = booking(id => :id)
  load files = booking_attachments(booking_id => :id)
  load memos = booking_memos(booking_id => :id)
  render \"booking.html\";
";

const TEMPLATES: [(&str, &str); 4] = [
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
        "<form lingot-action=\"book\"><input name=\"label\"><button>ok</button></form>",
    ),
    (
        "booking.html",
        "<p>e={{request.error}}</p>
{{#each files.rows as f}}<a href=\"/attachments/{{f.id}}\">[{{f.name}}|{{f.bytes}}|{{f.kind}}]</a>{{/each}}
{{#each memos.rows as m}}<i>({{m.body}}|{{m.name}}|{{m.bytes}}|{{m.kind}})</i>{{/each}}
<form lingot-action=\"attach\">
  <input type=\"hidden\" name=\"booking_id\" value=\"{{booking.id}}\">
  <input type=\"file\" name=\"doc\">
  <button>Joindre</button>
</form>
<form lingot-action=\"swap\"><input type=\"hidden\" name=\"booking_id\" value=\"{{booking.id}}\"><input name=\"id\"><input type=\"file\" name=\"doc\"></form>
<form lingot-action=\"attach_then_fail\"><input type=\"hidden\" name=\"booking_id\" value=\"{{booking.id}}\"><input type=\"file\" name=\"doc\"></form>
<form lingot-action=\"memo\"><input type=\"hidden\" name=\"booking_id\" value=\"{{booking.id}}\"><input name=\"body\"><input type=\"file\" name=\"scan\"></form>
<form lingot-action=\"unscan\"><input type=\"hidden\" name=\"booking_id\" value=\"{{booking.id}}\"></form>
<form lingot-action=\"cancel\" lingot-then=\"/\"><input type=\"hidden\" name=\"booking_id\" value=\"{{booking.id}}\"></form>
<form lingot-action=\"detach\"><input name=\"id\"></form>",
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

fn write_app(dir: &Path, source: &str) {
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), source).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
}

/// Ouvre la base de `dir` et sert l'application.
async fn serve(dir: PathBuf) -> Served {
    let program = lingot_web::load_program(&dir).unwrap();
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

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-files-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    write_app(&dir, SOURCE);
    serve(dir).await
}

/// Les contenus rangés : (référence, octets), dans l'ordre des références.
/// Lus par le magasin d'objets depuis le 10 décembre 2026 (changement
/// délibéré : les contenus ne sont plus dans l'arbre `files`).
fn blobs(store: &Store) -> Vec<(u64, Vec<u8>)> {
    lingot_store::objects::all_contents(store).unwrap()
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
    let mut all: Vec<Part> = vec![("_csrf", None, token.as_bytes()), ("_back", None, b"/bookings/1")];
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

/// Un utilisateur et sa réservation n° 1.
async fn owner(port: u16) -> String {
    let ana = signup(port, "ana@example.org").await;
    let done = post_plain(port, &ana, "book", "label=Salle").await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    ana
}

async fn page(port: u16, cookie: &str) -> String {
    let r = send(port, "GET", "/bookings/1", &[("cookie", cookie)], b"").await;
    assert_eq!(r.status, 200, "{}", r.head);
    r.text()
}

fn pdf(len: usize) -> Vec<u8> {
    let mut v = b"%PDF-1.7\n".to_vec();
    v.extend((0..=255u8).cycle().take(len - v.len()));
    v
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

/// Envoi puis téléchargement : mêmes octets, en-têtes exacts.
#[tokio::test(flavor = "multi_thread")]
async fn upload_then_download_is_byte_exact() {
    let s = start("roundtrip").await;
    let port = s.port;
    let ana = owner(port).await;
    // Le formulaire porte son encodage ; les autres n'en ont pas.
    let shown = page(port, &ana).await;
    assert_eq!(shown.matches("enctype=\"multipart/form-data\"").count(), 4, "{shown}");
    assert!(
        shown.contains("<form method=\"post\" action=\"/_action/attach\" enctype=\"multipart/form-data\">"),
        "{shown}"
    );
    assert!(
        shown.contains("<form method=\"post\" action=\"/_action/detach\">"),
        "{shown}"
    );
    // Tous les octets, des sauts de ligne, une frontière presque entière, et
    // la frontière sans le saut de ligne qui en ferait un délimiteur.
    let mut content = pdf(700);
    content
        .extend_from_slice(format!("\r\n--{}\r\n\r\n\n--{BOUNDARY}\n--{BOUNDARY}--\r\n", &BOUNDARY[..20]).as_bytes());
    let name = "Résumé (final).pdf";
    let done = post(
        port,
        &ana,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some(name), &content)],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(done.header("location"), Some("/bookings/1"));

    let shown = page(port, &ana).await;
    assert!(
        shown.contains(&format!(
            "<a href=\"/attachments/1\">[Résumé (final).pdf|{}|pdf]</a>",
            content.len()
        )),
        "{shown}"
    );
    let got = send(port, "GET", "/attachments/1", &[("cookie", &ana)], b"").await;
    assert_eq!(got.status, 200, "{}", got.head);
    assert_eq!(got.body, content);
    let expected = [
        ("content-type", "application/pdf".to_string()),
        (
            "content-disposition",
            "attachment; filename=\"R_sum___final_.pdf\"; filename*=UTF-8''R%C3%A9sum%C3%A9%20%28final%29.pdf"
                .to_string(),
        ),
        ("x-content-type-options", "nosniff".to_string()),
        ("content-security-policy", "default-src 'none'; sandbox".to_string()),
        ("cache-control", "private, no-store".to_string()),
        ("content-length", content.len().to_string()),
    ];
    for (k, v) in &expected {
        assert_eq!(got.header(k), Some(v.as_str()), "{k}\n{}", got.head);
        assert_eq!(
            got.head.lines().filter(|l| l.starts_with(&format!("{k}: "))).count(),
            1,
            "{k}"
        );
    }
    // `HEAD` : les mêmes en-têtes, sans corps.
    let head = send(port, "HEAD", "/attachments/1", &[("cookie", &ana)], b"").await;
    assert_eq!(head.status, 200, "{}", head.head);
    assert!(head.body.is_empty());
    for (k, v) in &expected {
        assert_eq!(head.header(k), Some(v.as_str()), "{k}\n{}", head.head);
    }
    // Aucune autre méthode.
    for method in ["POST", "PUT", "DELETE"] {
        let r = send(port, method, "/attachments/1", &[("cookie", &ana)], b"").await;
        assert!(matches!(r.status, 404 | 405), "{method}: {}", r.status);
    }
    // Le contenu est rangé une fois, hors de la ligne.
    let stored = blobs(&s.store);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].1, content);
}

/// Le type vient du contenu, jamais du nom ni du type annoncé.
#[tokio::test(flavor = "multi_thread")]
async fn the_type_is_read_from_the_content() {
    let s = start("types").await;
    let port = s.port;
    let ana = owner(port).await;
    // Un PNG nommé `x.pdf` est un PNG.
    let done = post(
        port,
        &ana,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some("x.pdf"), PNG)],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert!(page(port, &ana).await.contains(&format!("[x.pdf|{}|png]", PNG.len())));
    let got = send(port, "GET", "/attachments/1", &[("cookie", &ana)], b"").await;
    assert_eq!(got.header("content-type"), Some("image/png"));
    // Du HTML nommé `x.png` n'a pas de type : l'action le refuse.
    let html: &[u8] = b"<!doctype html><html><script>alert(1)</script></html>";
    let done = post(
        port,
        &ana,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some("x.png"), html)],
    )
    .await;
    assert_eq!(done.error(), Some("file_type"), "{}", done.head);
    assert_eq!(blobs(&s.store).len(), 1);
    // Rangé par une action qui ne regarde pas le type, il n'est jamais servi
    // sous un type que le navigateur exécuterait.
    for (i, (name, content, kind, served)) in [
        ("x.png", html, "", "application/octet-stream"),
        ("page.html", html, "", "application/octet-stream"),
        (
            "a.svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>1</script></svg>".as_slice(),
            "",
            "application/octet-stream",
        ),
        ("a.txt", b"\xff\xd8\xff\xe0\0\x10JFIF".as_slice(), "jpeg", "image/jpeg"),
        ("a", b"GIF89a\x01\0\x01\0".as_slice(), "gif", "image/gif"),
        ("a", b"GIF87a\x01\0\x01\0".as_slice(), "gif", "image/gif"),
        ("a", b"RIFF\x24\0\0\0WEBPVP8 ".as_slice(), "webp", "image/webp"),
        (
            "a.webp",
            b"RIFF\x24\0\0\0WAVEfmt ".as_slice(),
            "",
            "application/octet-stream",
        ),
        ("a.pdf", b" %PDF-1.7".as_slice(), "", "application/octet-stream"),
        ("a.pdf", b"%PDF-".as_slice(), "pdf", "application/pdf"),
        ("a.png", b"\x89PNG".as_slice(), "", "application/octet-stream"),
    ]
    .into_iter()
    .enumerate()
    {
        let done = post(
            port,
            &ana,
            "memo",
            &[
                ("booking_id", None, b"1"),
                ("body", None, b"m"),
                ("scan", Some(name), content),
            ],
        )
        .await;
        assert_eq!((done.status, done.error()), (303, None), "{name}: {}", done.head);
        let got = send(port, "GET", &format!("/memos/{}/scan", i + 1), &[("cookie", &ana)], b"").await;
        assert_eq!(got.status, 200, "{name}");
        assert_eq!(got.header("content-type"), Some(served), "{name}");
        assert_eq!(got.body, content, "{name}");
        assert!(
            got.header("content-disposition").unwrap().starts_with("attachment; "),
            "{name}"
        );
        assert_eq!(got.header("x-content-type-options"), Some("nosniff"));
        assert_eq!(
            got.header("content-security-policy"),
            Some("default-src 'none'; sandbox")
        );
        assert!(
            page(port, &ana)
                .await
                .contains(&format!("(m|{name}|{}|{kind})", content.len())),
            "{name} {kind}"
        );
    }
}

/// Un nom hostile n'est qu'un texte : dernier segment, sans caractère de
/// contrôle, 255 caractères au plus ; l'en-tête de téléchargement est sûr.
#[tokio::test(flavor = "multi_thread")]
async fn hostile_names_are_only_text() {
    let s = start("names").await;
    let port = s.port;
    let ana = owner(port).await;
    let long = "é".repeat(300);
    let cases: Vec<(&str, String, String)> = vec![
        (
            "../../etc/passwd",
            "passwd".into(),
            "filename=\"passwd\"; filename*=UTF-8''passwd".into(),
        ),
        (
            "C:\\x\\y.pdf",
            "y.pdf".into(),
            "filename=\"y.pdf\"; filename*=UTF-8''y.pdf".into(),
        ),
        (
            "a\\\"b'<i>&.pdf",
            "a\"b'&lt;i&gt;&amp;.pdf".into(),
            "filename=\"a_b__i__.pdf\"; filename*=UTF-8''a%22b%27%3Ci%3E%26.pdf".into(),
        ),
        (
            "a\tb\x01c\x7f.pdf",
            "abc.pdf".into(),
            "filename=\"abc.pdf\"; filename*=UTF-8''abc.pdf".into(),
        ),
        (
            "été 文.pdf",
            "été 文.pdf".into(),
            "filename=\"_t___.pdf\"; filename*=UTF-8''%C3%A9t%C3%A9%20%E6%96%87.pdf".into(),
        ),
        (".htaccess", ".htaccess".into(), "filename=\"file.htaccess\"".into()),
        (
            "a; filename=b",
            "a; filename=b".into(),
            "filename=\"a__filename_b\"; filename*=UTF-8''a%3B%20filename%3Db".into(),
        ),
        // Règle changée le 24 décembre 2026 (issue #11) : le nom n'est plus
        // tronqué à 255 caractères, l'action le reçoit entier.
        (
            long.as_str(),
            "é".repeat(300),
            format!(
                "filename=\"{}\"; filename*=UTF-8''{}",
                "_".repeat(100),
                "%C3%A9".repeat(300)
            ),
        ),
    ];
    for (i, (sent, shown, disposition)) in cases.iter().enumerate() {
        let done = post(
            port,
            &ana,
            "memo",
            &[
                ("booking_id", None, b"1"),
                ("body", None, b"m"),
                ("scan", Some(sent), b"x"),
            ],
        )
        .await;
        assert_eq!((done.status, done.error()), (303, None), "{sent}: {}", done.head);
        let html = page(port, &ana).await;
        assert!(html.contains(&format!("(m|{shown}|1|)")), "{sent}\n{html}");
        let got = send(port, "GET", &format!("/memos/{}/scan", i + 1), &[("cookie", &ana)], b"").await;
        assert_eq!(
            got.header("content-disposition"),
            Some(format!("attachment; {disposition}").as_str()),
            "{sent}"
        );
        assert_eq!(got.body, b"x");
    }
    // Un retour chariot dans le nom casse l'en-tête de la partie : refusé.
    let before = blobs(&s.store).len();
    let done = post(
        port,
        &ana,
        "memo",
        &[
            ("booking_id", None, b"1"),
            ("body", None, b"m"),
            ("scan", Some("a\r\nX-Evil: 1\r\n\r\n.pdf"), b"x"),
        ],
    )
    .await;
    assert_eq!(done.status, 400, "{}", done.head);
    assert_eq!(blobs(&s.store).len(), before);
    // Un nom vide après nettoyage : l'action de l'exemple le refuse.
    let done = post(
        port,
        &ana,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some("dir/"), PNG)],
    )
    .await;
    assert_eq!(done.error(), Some("file_name"), "{}", done.head);
}

/// L'accès est celui de la règle de la vue, avec les réponses d'une page.
#[tokio::test(flavor = "multi_thread")]
async fn access_follows_the_policy_of_the_view() {
    let s = start("access").await;
    let port = s.port;
    let ana = owner(port).await;
    let bob = signup(port, "bob@example.org").await;
    let done = post(
        port,
        &ana,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some("a.png"), PNG)],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let done = post(
        port,
        &ana,
        "memo",
        &[("booking_id", None, b"1"), ("body", None, b"sans")],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);

    // Anonyme : renvoyé à la connexion, sans un octet du fichier.
    let anon = send(port, "GET", "/attachments/1", &[], b"").await;
    assert_eq!(
        (anon.status, anon.header("location")),
        (303, Some("/login")),
        "{}",
        anon.head
    );
    assert!(!anon.body.windows(4).any(|w| w == b"\x89PNG"));
    // Un autre utilisateur : 403.
    let other = send(port, "GET", "/attachments/1", &[("cookie", &bob)], b"").await;
    assert_eq!(other.status, 403);
    assert!(!other.body.windows(4).any(|w| w == b"\x89PNG"));
    assert_eq!(other.header("content-disposition"), None);
    // Le propriétaire : 200.
    let mine = send(port, "GET", "/attachments/1", &[("cookie", &ana)], b"").await;
    assert_eq!((mine.status, mine.body.as_slice()), (200, PNG));
    // Une ligne sans fichier : 404. Une ligne absente : la règle refuse.
    let none = send(port, "GET", "/memos/1/scan", &[("cookie", &ana)], b"").await;
    assert_eq!(none.status, 404, "{}", none.head);
    let missing = send(port, "GET", "/attachments/99", &[("cookie", &ana)], b"").await;
    assert_eq!(missing.status, 403);
    // Paramètre mal formé : 400, comme une page.
    let bad = send(port, "GET", "/attachments/abc", &[("cookie", &ana)], b"").await;
    // Règle changée le 26 décembre 2026 (suite de #3) : un segment du chemin illisible répond 404, raison `invalid_param` gardée.
    assert_eq!(bad.status, 404);
    // Un autre utilisateur n'envoie rien dans la réservation d'autrui.
    let done = post(
        port,
        &bob,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some("b.png"), PNG)],
    )
    .await;
    assert_eq!(done.status, 403, "{}", done.head);
    let done = post(
        port,
        &bob,
        "swap",
        &[
            ("booking_id", None, b"1"),
            ("id", None, b"1"),
            ("doc", Some("b.png"), PNG),
        ],
    )
    .await;
    assert_eq!(done.status, 403, "{}", done.head);
    assert_eq!(blobs(&s.store).len(), 1);
    // Ni lui ni un anonyme ne suppriment la pièce d'autrui.
    let done = post_plain(port, &bob, "detach", "id=1").await;
    assert_eq!(done.status, 303);
    assert_eq!(blobs(&s.store).len(), 1);
}

/// Tailles : la limite exacte passe, un octet de plus non ; un corps hors
/// borne est refusé sans être lu.
#[tokio::test(flavor = "multi_thread")]
async fn limits_are_enforced() {
    let s = start("limits").await;
    let port = s.port;
    let ana = owner(port).await;
    let exact = pdf(MAX);
    let done = post(
        port,
        &ana,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some("a.pdf"), &exact)],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let got = send(port, "GET", "/attachments/1", &[("cookie", &ana)], b"").await;
    assert_eq!(got.body, exact);

    let over = pdf(MAX + 1);
    let done = post(
        port,
        &ana,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some("a.pdf"), &over)],
    )
    .await;
    assert_eq!(
        (done.status, done.error()),
        (303, Some("file_too_large")),
        "{}",
        done.head
    );
    assert_eq!(done.header("location"), Some("/bookings/1"));
    // Le code revient dans la page, une fois.
    let flash = format!("{ana}; lingot_flash={}", done.cookie("lingot_flash").expect("flash"));
    assert!(page(port, &flash).await.contains("<p>e=file_too_large</p>"));
    // Un corps admis peut porter un fichier bien plus gros que la limite.
    let big = pdf(60_000);
    let done = post(
        port,
        &ana,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some("a.pdf"), &big)],
    )
    .await;
    assert_eq!(done.error(), Some("file_too_large"), "{}", done.head);

    // Fichier nommé de zéro octet.
    let done = post(
        port,
        &ana,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some("a.pdf"), b"")],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, Some("file_empty")), "{}", done.head);
    // Champ laissé vide : obligatoire ici, facultatif là.
    let done = post(
        port,
        &ana,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some(""), b"")],
    )
    .await;
    assert_eq!(
        (done.status, done.error()),
        (303, Some("invalid_param")),
        "{}",
        done.head
    );
    let done = post(port, &ana, "attach", &[("booking_id", None, b"1")]).await;
    assert_eq!(
        (done.status, done.error()),
        (303, Some("invalid_param")),
        "{}",
        done.head
    );
    let done = post(
        port,
        &ana,
        "memo",
        &[
            ("booking_id", None, b"1"),
            ("body", None, b"vide"),
            ("scan", Some(""), b""),
        ],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert!(page(port, &ana).await.contains("(vide|||)"));
    assert_eq!(blobs(&s.store).len(), 1);

    // Au-delà de la borne du corps : 413 sur la longueur annoncée, sans
    // qu'un octet du corps soit envoyé. Changé délibérément le 8 décembre
    // 2026 (docs/08, « Fichier trop gros : retour au formulaire ») : entre
    // la borne du formulaire et la borne dure (`max_request_bytes`, 32 Mio
    // par défaut), le corps est lu pour répondre `file_too_large` ; le refus
    // sans lecture vaut au-delà de la borne dure.
    let token = csrf(port, &ana).await;
    let limit = MAX + 65_536;
    let mut c = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = format!(
        "POST /_action/attach HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncookie: {ana}\r\ncontent-type: multipart/form-data; boundary={BOUNDARY}\r\ncontent-length: {}\r\n\r\n",
        (32 << 20) + 1
    );
    c.write_all(head.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    tokio::time::timeout(std::time::Duration::from_secs(5), c.read_to_end(&mut raw))
        .await
        .expect("answer without the body")
        .unwrap();
    assert_eq!(parse(&raw).status, 413, "{}", String::from_utf8_lossy(&raw));

    // Sans longueur annoncée : la lecture s'arrête à la borne.
    let mut c = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let head = format!(
        "POST /_action/attach HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncookie: {ana}\r\ncontent-type: multipart/form-data; boundary={BOUNDARY}\r\ntransfer-encoding: chunked\r\n\r\n"
    );
    c.write_all(head.as_bytes()).await.unwrap();
    let chunk = [b'a'; 8192];
    let mut sent = 0usize;
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    // Envoie sans fin : le serveur doit répondre peu après la borne.
    while sent < 4 * limit {
        if c.write_all(b"2000\r\n").await.is_err()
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
    assert_eq!(parse(&raw).status, 413, "{}", String::from_utf8_lossy(&raw));
    assert!(sent < 4 * limit, "the server read {sent} bytes");
    // Juste sous la borne, le corps est lu : il est mal formé, pas trop gros.
    let filler = vec![b'a'; limit - 600];
    let body = multipart(&[
        ("_csrf", None, token.as_bytes()),
        ("booking_id", None, b"1"),
        ("doc", Some("a.pdf"), &filler),
    ]);
    assert!(body.len() <= limit);
    let done = send(port, "POST", "/_action/attach", &[MULTIPART, ("cookie", &ana)], &body).await;
    assert_eq!(
        (done.status, done.error()),
        (303, Some("file_too_large")),
        "{}",
        done.head
    );
    // Une action sans fichier garde sa borne de 64 Kio.
    let fields = format!("label={}", "a".repeat(70_000));
    assert_eq!(post_plain(port, &ana, "book", &fields).await.status, 413);
    assert_eq!(blobs(&s.store).len(), 1);
}

/// Le jeton CSRF est exigé dans un corps `multipart` ; un corps qui n'a pas
/// la forme attendue est refusé, et rien n'est rangé.
#[tokio::test(flavor = "multi_thread")]
async fn forged_or_malformed_bodies_are_refused() {
    let s = start("forged").await;
    let port = s.port;
    let ana = owner(port).await;
    let token = csrf(port, &ana).await;
    let t = token.as_bytes();
    let raw = |body: Vec<u8>, ct: (&'static str, &'static str)| {
        let ana = ana.clone();
        async move { send(port, "POST", "/_action/attach", &[ct, ("cookie", &ana)], &body).await }
    };
    let id: Part = ("booking_id", None, b"1");
    let doc: Part = ("doc", Some("a.png"), PNG);
    // Sans jeton, avec un mauvais jeton, sans session.
    assert_eq!(raw(multipart(&[id, doc]), MULTIPART).await.status, 403);
    assert_eq!(
        raw(multipart(&[("_csrf", None, b"nope"), id, doc]), MULTIPART)
            .await
            .status,
        403
    );
    let anon = send(
        port,
        "POST",
        "/_action/attach",
        &[MULTIPART],
        &multipart(&[("_csrf", None, t), id, doc]),
    )
    .await;
    assert_eq!(anon.status, 403, "{}", anon.head);
    // Le jeton dans la chaîne de requête ne compte pas.
    let r = send(
        port,
        "POST",
        &format!("/_action/attach?_csrf={token}"),
        &[MULTIPART, ("cookie", &ana)],
        &multipart(&[id, doc]),
    )
    .await;
    assert_eq!(r.status, 403);
    // Une origine étrangère.
    let r = send(
        port,
        "POST",
        "/_action/attach",
        &[MULTIPART, ("cookie", &ana), ("origin", "https://evil.example")],
        &multipart(&[("_csrf", None, t), id, doc]),
    )
    .await;
    assert_eq!(r.status, 403);
    // Le bon corps passe.
    assert_eq!(
        raw(multipart(&[("_csrf", None, t), id, doc]), MULTIPART).await.status,
        303
    );
    assert_eq!(blobs(&s.store).len(), 1);

    // Mauvais encodage pour cette action, et l'inverse.
    let plain = format!("_csrf={token}&booking_id=1&doc=abc").into_bytes();
    assert_eq!(raw(plain, FORM).await.status, 415);
    let r = send(
        port,
        "POST",
        "/_action/book",
        &[MULTIPART, ("cookie", &ana)],
        &multipart(&[("_csrf", None, t), ("label", None, b"x")]),
    )
    .await;
    assert_eq!(r.status, 415);
    // Frontière absente, trop longue, mal écrite.
    for ct in [
        "multipart/form-data",
        "multipart/form-data; boundary=",
        "multipart/form-data; boundary=a b",
        "multipart/form-data; boundary=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ] {
        let r = send(
            port,
            "POST",
            "/_action/attach",
            &[("content-type", ct), ("cookie", &ana)],
            &multipart(&[("_csrf", None, t), id, doc]),
        )
        .await;
        assert_eq!(r.status, 400, "{ct}");
        assert_eq!(r.error(), Some("bad_body"), "{ct}");
    }
    // Corps mal formés.
    let good = multipart(&[("_csrf", None, t), id, doc]);
    let truncated = good[..good.len() - 10].to_vec();
    let other_boundary = String::from_utf8_lossy(&good)
        .replace(BOUNDARY, "----other")
        .into_bytes();
    let extra_header = String::from_utf8_lossy(&multipart(&[("_csrf", None, t), id]))
        .replace("name=\"booking_id\"", "name=\"booking_id\"\r\nX-Extra: 1")
        .into_bytes();
    // Borne relevée à 8 Kio le 24 décembre 2026 (rapport n° 84, m9).
    let long_header = multipart(&[("_csrf", None, t), id, ("doc", Some(&"n".repeat(9000)), PNG)]);
    for (what, body) in [
        ("empty", b"--".to_vec()),
        ("truncated", truncated),
        ("other boundary", other_boundary),
        ("extra header", extra_header),
        ("long header", long_header),
        // Deux fois le même champ, fichier ou non.
        ("duplicate file", multipart(&[("_csrf", None, t), id, doc, doc])),
        ("duplicate field", multipart(&[("_csrf", None, t), id, id, doc])),
        (
            "duplicate token",
            multipart(&[("_csrf", None, t), ("_csrf", None, t), id, doc]),
        ),
        // Un fichier là où un texte est attendu, et l'inverse.
        (
            "file for a text field",
            multipart(&[("_csrf", None, t), ("booking_id", Some("a.txt"), b"1"), doc]),
        ),
        (
            "text for a file field",
            multipart(&[("_csrf", None, t), id, ("doc", None, PNG)]),
        ),
        (
            "text that is not UTF-8",
            multipart(&[("_csrf", None, t), ("booking_id", None, b"\xff"), doc]),
        ),
    ] {
        let r = raw(body, MULTIPART).await;
        assert_eq!((r.status, r.error()), (400, Some("bad_body")), "{what}: {}", r.head);
    }
    assert_eq!(blobs(&s.store).len(), 1);
    // Règle changée le 24 décembre 2026 (issue #11) : une partie qui n'est
    // pas un champ du formulaire est ignorée, texte ou fichier, et le
    // fichier qu'elle porte n'est pas rangé.
    for body in [
        multipart(&[("_csrf", None, t), id, doc, ("other", None, b"1")]),
        multipart(&[
            ("_csrf", None, t),
            id,
            doc,
            ("other", Some("b.png"), b"\x89PNG\r\n\x1a\nother"),
        ]),
    ] {
        let r = raw(body, MULTIPART).await;
        assert_eq!(r.status, 303, "{}", r.head);
    }
    assert!(
        blobs(&s.store)
            .iter()
            .all(|(_, b)| !b.windows(5).any(|w| w == b"other")),
        "an ignored part is never stored"
    );
}

/// Le contenu vit et meurt avec sa ligne, dans la transaction de l'action.
#[tokio::test(flavor = "multi_thread")]
async fn content_is_deleted_with_its_row() {
    let s = start("delete").await;
    let port = s.port;
    let ana = owner(port).await;
    let (a, b, c) = (pdf(100), pdf(200), pdf(300));
    for content in [&a, &b] {
        let done = post(
            port,
            &ana,
            "attach",
            &[("booking_id", None, b"1"), ("doc", Some("a.pdf"), content)],
        )
        .await;
        assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    }
    let done = post(
        port,
        &ana,
        "memo",
        &[
            ("booking_id", None, b"1"),
            ("body", None, b"m"),
            ("scan", Some("c.pdf"), &c),
        ],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let sizes = |store: &Store| -> Vec<usize> { blobs(store).iter().map(|b| b.1.len()).collect() };
    assert_eq!(sizes(&s.store), [100, 200, 300]);

    // Une action qui échoue après l'insertion ne laisse rien.
    let done = post(
        port,
        &ana,
        "attach_then_fail",
        &[("booking_id", None, b"1"), ("doc", Some("z.pdf"), &pdf(400))],
    )
    .await;
    assert_eq!(done.error(), Some("refused"), "{}", done.head);
    assert_eq!(sizes(&s.store), [100, 200, 300]);
    // La limite de l'exemple : trois pièces par réservation.
    let done = post(
        port,
        &ana,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some("a.pdf"), &pdf(50))],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let done = post(
        port,
        &ana,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some("a.pdf"), &pdf(60))],
    )
    .await;
    assert_eq!(done.error(), Some("too_many"), "{}", done.head);
    assert_eq!(sizes(&s.store), [100, 200, 300, 50]);

    // `delete` : la ligne et son contenu.
    let done = post_plain(port, &ana, "detach", "id=1").await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(sizes(&s.store), [200, 300, 50]);
    assert_eq!(
        send(port, "GET", "/attachments/1", &[("cookie", &ana)], b"")
            .await
            .status,
        403
    );

    // `update` qui remplace : l'ancien contenu part, le nouveau arrive.
    let d = pdf(500);
    let done = post(
        port,
        &ana,
        "swap",
        &[
            ("booking_id", None, b"1"),
            ("id", None, b"2"),
            ("doc", Some("d.pdf"), &d),
        ],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(sizes(&s.store), [300, 50, 500]);
    let got = send(port, "GET", "/attachments/2", &[("cookie", &ana)], b"").await;
    assert_eq!(got.body, d);
    assert!(
        got.header("content-disposition")
            .unwrap()
            .contains("filename=\"d.pdf\"")
    );
    assert!(page(port, &ana).await.contains("[d.pdf|500|pdf]"));
    // Un `update` qui ne touche aucune ligne ne range rien.
    let done = post(
        port,
        &ana,
        "swap",
        &[
            ("booking_id", None, b"1"),
            ("id", None, b"77"),
            ("doc", Some("e.pdf"), &pdf(70)),
        ],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(sizes(&s.store), [300, 50, 500]);

    // `update ... = null` sur une colonne facultative.
    let done = post_plain(port, &ana, "unscan", "booking_id=1").await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(sizes(&s.store), [50, 500]);
    assert_eq!(
        send(port, "GET", "/memos/1/scan", &[("cookie", &ana)], b"")
            .await
            .status,
        404
    );
    let done = post(
        port,
        &ana,
        "memo",
        &[
            ("booking_id", None, b"1"),
            ("body", None, b"m"),
            ("scan", Some("c.pdf"), &c),
        ],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(sizes(&s.store), [50, 500, 300]);

    // `on delete cascade` : la réservation emporte pièces, notes et contenus.
    let done = post_plain(port, &ana, "cancel", "booking_id=1").await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(sizes(&s.store), Vec::<usize>::new());
}

/// Après un redémarrage, le fichier est là ; un schéma dont la colonne a
/// changé de forme est refusé.
#[tokio::test(flavor = "multi_thread")]
async fn files_survive_a_restart() {
    let mut s = start("restart").await;
    let port = s.port;
    let ana = owner(port).await;
    let content = pdf(900);
    let done = post(
        port,
        &ana,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some("a.pdf"), &content)],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);

    // Arrêt : le serveur et la base sont fermés.
    let dir = s.dir.clone();
    s.server.abort();
    let _ = (&mut s.server).await;
    s.dir = dir.join("nothing");
    drop(s);
    let mut reopened = None;
    for _ in 0..200 {
        let program = lingot_web::load_program(&dir).unwrap();
        match Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20) {
            Ok(store) => {
                reopened = Some(store);
                break;
            }
            Err(_) => tokio::time::sleep(std::time::Duration::from_millis(20)).await,
        }
    }
    let store = reopened.expect("the data file is released");
    assert_eq!(blobs(&store).len(), 1);
    drop(store);
    let s = serve(dir.clone()).await;
    let port = s.port;
    let got = send(port, "GET", "/attachments/1", &[("cookie", &ana)], b"").await;
    assert_eq!(got.status, 200, "{}", got.head);
    assert_eq!(got.body, content);
    assert_eq!(got.header("content-type"), Some("application/pdf"));
    assert!(page(port, &ana).await.contains("[a.pdf|900|pdf]"));
    // Un second envoi prend une nouvelle référence.
    let done = post(
        port,
        &ana,
        "attach",
        &[("booking_id", None, b"1"), ("doc", Some("b.png"), PNG)],
    )
    .await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let stored = blobs(&s.store);
    assert_eq!(stored.len(), 2);
    assert!(stored[0].0 < stored[1].0);

    // Le schéma changé : refusé au démarrage, avant de servir.
    let changed = dir.join("changed");
    write_app(
        &changed,
        &SOURCE.replace(
            "table memos (\n  id id primary key,\n  booking_id id not null references bookings(id) on delete cascade,\n  body text not null,\n  scan file\n);",
            "table memos (\n  id id primary key,\n  booking_id id not null references bookings(id) on delete cascade,\n  body text not null,\n  scan text\n);",
        )
        .replace("scan file = null", "scan text = null")
        .replace("select m.id, m.body, file_name(m.scan) as name, file_size(m.scan) as bytes, file_type(m.scan) as kind", "select m.id, m.body, m.scan as name, m.id as bytes, m.body as kind")
        .replace("view memo_scan(id id) returns one as select m.scan from memos m where m.id = :id;", "view memo_scan(id id) returns one as select m.id from memos m where m.id = :id;")
        .replace("download \"/memos/{id}/scan\" (id id) from memo_scan(id => :id);", ""),
    );
    std::fs::write(
        changed.join("templates/booking.html"),
        TEMPLATES[3]
            .1
            .replace("<input type=\"file\" name=\"scan\">", "<input name=\"scan\">"),
    )
    .unwrap();
    let program = lingot_web::load_program(&changed).unwrap();
    let refused = lingot_web::sync_schema(&s.store, &program, false);
    assert!(refused.is_err_and(|e| e.contains("differ from the tables of the data file")));
    let rebuilt = lingot_web::sync_schema(&s.store, &program, true);
    assert!(rebuilt.is_err(), "not even in dev mode");
}

/// `lingot import` ne charge pas de fichier, et le dit.
#[tokio::test(flavor = "multi_thread")]
async fn import_refuses_file_columns() {
    let s = start("import").await;
    let port = s.port;
    let ana = owner(port).await;
    let program = lingot_web::load_program(&s.dir).unwrap();
    let hash = |p: &[String]| p.to_vec();
    let import = |name: &str, file: &str, csv: &str| {
        let dir = s.dir.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(file), csv).unwrap();
        lingot_store::import::import_dir(&s.store, &program.schema, &dir, &hash).map_err(|e| e.0)
    };
    // Colonne facultative absente du CSV : `null`.
    import("ok", "memos.csv", "id,booking_id,body\n1,1,importee\n").unwrap();
    assert!(page(port, &ana).await.contains("(importee|||)"));
    assert_eq!(
        send(port, "GET", "/memos/1/scan", &[("cookie", &ana)], b"")
            .await
            .status,
        404
    );
    // Colonne `file` dans le CSV, ou colonne obligatoire. Changé
    // délibérément le 8 décembre 2026 (docs/08, « Import et export des
    // fichiers ») : la colonne `file` est admise et donne un chemin sous
    // `files/` ; `abc` n'en est pas un.
    let e = import("col", "memos.csv", "id,booking_id,body,scan\n2,1,x,abc\n").unwrap_err();
    assert!(e.contains("import_file_path: column `scan`, `abc`"), "{e}");
    let e = import("req", "attachments.csv", "id,booking_id\n1,1\n").unwrap_err();
    assert!(e.contains("`doc file not null`"), "{e}");
    assert!(blobs(&s.store).is_empty());
}

/// Envoie les en-têtes d'un formulaire à fichier et le début du corps, puis
/// se tait : rend la réponse, ou `None` si rien n'arrive dans le délai.
async fn stalled(port: u16, cookie: Option<&str>, wait_secs: u64) -> Option<Resp> {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!(
        "POST /_action/attach HTTP/1.1\r\nhost: localhost:{port}\r\ncontent-length: 900\r\n{}: {}\r\n",
        MULTIPART.0, MULTIPART.1
    );
    if let Some(c) = cookie {
        req.push_str(&format!("cookie: {c}\r\n"));
    }
    req.push_str("\r\n--partial");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    let read = async {
        let mut buf = [0u8; 4096];
        loop {
            let n = s.read(&mut buf).await.unwrap_or(0);
            raw.extend_from_slice(&buf[..n]);
            if n == 0 || raw.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(wait_secs), read)
        .await
        .ok()?;
    Some(parse(&raw))
}

/// Rapport n° 8 du testeur : le corps n'est lu ni pour un client sans cookie,
/// ni pour un anonyme quand l'action demande une session ; un envoi qui
/// s'arrête est abandonné au lieu de retenir la connexion et la mémoire.
#[tokio::test(flavor = "multi_thread")]
async fn a_body_is_read_only_for_a_known_client_and_never_forever() {
    let served = start("stalled").await;
    let port = served.port;
    // Sans cookie : pas de jeton CSRF possible, réponse sans attendre le corps.
    let resp = stalled(port, None, 3).await.expect("answer before the body");
    assert_eq!(resp.status, 403);
    // Anonyme avec son cookie, action réservée : renvoyé à la connexion.
    let anon = send(port, "GET", "/login", &[], b"")
        .await
        .cookie("lingot_anon")
        .unwrap();
    let resp = stalled(port, Some(&format!("lingot_anon={anon}")), 3)
        .await
        .expect("answer before the body");
    assert_eq!((resp.status, resp.header("location")), (303, Some("/login")));
    // Utilisateur connecté dont l'envoi s'arrête : rien avant le délai, puis 408.
    let cookie = owner(port).await;
    assert!(stalled(port, Some(&cookie), 3).await.is_none());
    let resp = stalled(port, Some(&cookie), 30)
        .await
        .expect("the stalled body is dropped");
    assert_eq!(resp.status, 408);
}

// Rapport n° 13 du testeur : sur une action à fichier, le compte que la
// règle écarte reçoit 403 quoi que porte son envoi.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_account_learns_nothing_from_a_faulty_upload() {
    let s = start("refused-upload").await;
    let port = s.port;
    let ana = owner(port).await;
    let bob = signup(port, "bob@example.org").await;
    let cases: [&[Part]; 4] = [
        &[("booking_id", None, b"1")],
        &[("booking_id", None, b"1"), ("doc", Some("a.png"), b"")],
        &[
            ("booking_id", None, b"1"),
            ("doc", Some("a.png"), PNG),
            ("zzz", None, b"1"),
        ],
        &[("booking_id", None, b"1"), ("doc", Some("a.png"), PNG)],
    ];
    for (i, parts) in cases.iter().enumerate() {
        let refused = post(port, &bob, "attach", parts).await;
        assert_eq!(refused.status, 403, "cas {i} {}", refused.head);
    }
    // La propriétaire garde le détail de ce qui n'allait pas.
    let done = post(port, &ana, "attach", cases[0]).await;
    assert_eq!(
        (done.status, done.error()),
        (303, Some("invalid_param")),
        "{}",
        done.head
    );
    let done = post(port, &ana, "attach", cases[1]).await;
    assert_eq!((done.status, done.error()), (303, Some("file_empty")), "{}", done.head);
    // Règle changée le 24 décembre 2026 (issue #11) : le champ en trop est
    // ignoré, l'envoi réussit.
    let done = post(port, &ana, "attach", cases[2]).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let done = post(port, &ana, "attach", cases[3]).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
}

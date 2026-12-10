//! Réduction des images à l'envoi (`photo file as image(n)`), de bout en
//! bout, par le formulaire d'une page : l'image reçue est décodée, réduite,
//! redressée, débarrassée de ses métadonnées (position GPS comprise) et
//! réencodée avant que l'action ne la voie ; ce qui n'est pas une image
//! lisible revient au formulaire avec `not_an_image`, ce qui est trop grand
//! avec `file_too_large`. La réduction se fait ici sur un fil bloquant (pas
//! de binaire `lingot` dans un essai de crate) ; le processus à part est
//! essayé sur le vrai binaire (`lingot-cli/tests/image_reduce.rs`).

use lingot_store::Store;
use lingot_web::app::App;
use std::io::Cursor;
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
    let _ = s.write_all(&bytes).await;
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw).await;
    parse(&raw)
}

async fn get(port: u16, path: &str, cookie: &str) -> Resp {
    send(port, "GET", path, &[("cookie", cookie)], b"").await
}

const BOUNDARY: &str = "----LingotImagesBoundary4c2a";
const MULTIPART: (&str, &str) = (
    "content-type",
    "multipart/form-data; boundary=----LingotImagesBoundary4c2a",
);
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

type Part<'a> = (&'a str, Option<&'a str>, &'a [u8]);

fn multipart(parts: &[Part]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, filename, data) in parts {
        out.extend_from_slice(format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"").as_bytes());
        if let Some(f) = filename {
            out.extend_from_slice(format!("; filename=\"{f}\"\r\nContent-Type: image/jpeg").as_bytes());
        }
        out.extend_from_slice(b"\r\n\r\n");
        out.extend_from_slice(data);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    out
}

/// 100 000 octets par fichier stocké ; une image reçue jusqu'à 1 Mio ; corps
/// jusqu'à 4 Mio.
const MAX_FILE: usize = 100_000;
const TOML: &str = "name = \"photos\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/p.redb\"\n[uploads]\nmax_file_bytes = 100000\nmax_image_input_bytes = 1048576\nmax_request_bytes = 4194304\n";

const SOURCE: &str = "
table posts (
  id id primary key,
  author id not null default session.user_id references auth_user(id) on delete cascade,
  body text not null,
  photo file,
  created_at timestamp not null default now()
);

action publish(body text, photo file as image(64) = null) as
begin
  check length(trim(:body)) between 1 and 280 else 'body_length';
  let id = insert into posts (body, photo) values (:body, :photo) returning id;
  return :id as id;
end;
policy publish: authenticated;

action cover(id id, pic file as image(2048)) as
begin
  update posts set photo = :pic where id = :id;
end;
policy cover: exists (select 1 from posts p where p.id = :id and p.author = session.user_id);

view my_posts() as
  select p.id, p.body, file_name(p.photo) as name, file_size(p.photo) as bytes, file_type(p.photo) as kind
  from posts p where p.author = session.user_id order by p.id limit 50;
policy my_posts: authenticated;

view post(id id) returns one as select p.id, p.body from posts p where p.id = :id and p.author = session.user_id;
policy post: authenticated;

view photo_file(id id) returns one as select p.photo from posts p where p.id = :id;
policy photo_file: exists (select 1 from posts p where p.id = :id and p.author = session.user_id);
download \"/photos/{id}\" (id id) from photo_file(id => :id) as image;

expose action publish as post \"/api/posts\" status 201 returns post(id => id);

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () authenticated load posts = my_posts() render \"home.html\";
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
        "{{#if request.error}}<p id=\"error\">{{request.error}}</p>{{/if}}{{#if request.error_field}}<p id=\"field\">{{request.error_field}}</p>{{/if}}
<form lingot-action=\"publish\"><textarea name=\"body\">{{request.input.body}}</textarea><input type=\"file\" name=\"photo\"><button>Publier</button></form>
<ul>{{#each posts.rows as p}}<li id=\"p{{p.id}}\">{{p.body}}|{{p.name}}|{{p.bytes}}|{{p.kind}}</li>
<form lingot-action=\"cover\"><input type=\"hidden\" name=\"id\" value=\"{{p.id}}\"><input type=\"file\" name=\"pic\"><button>Couverture</button></form>{{/each}}</ul>",
    ),
];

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

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-image-reduce-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap();
    assert_eq!(program.config.max_image_input_bytes, 1 << 20);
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

async fn publish(port: u16, cookie: &str, body: &str, photo: Option<(&str, &[u8])>) -> Resp {
    let home = get(port, "/", cookie).await;
    assert_eq!(home.status, 200, "{}", home.head);
    let token = home.hidden("_csrf");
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

async fn cover(port: u16, cookie: &str, id: u64, name: &str, pic: &[u8]) -> Resp {
    let home = get(port, "/", cookie).await;
    let token = home.hidden("_csrf");
    let id = id.to_string();
    let parts: Vec<Part> = vec![
        ("_csrf", None, token.as_bytes()),
        ("_back", None, b"/"),
        ("id", None, id.as_bytes()),
        ("pic", Some(name), pic),
    ];
    send(
        port,
        "POST",
        "/_action/cover",
        &[MULTIPART, ("cookie", cookie)],
        &multipart(&parts),
    )
    .await
}

async fn back_page(port: u16, cookie: &str, done: &Resp) -> Resp {
    let flash = format!("{cookie}; lingot_flash={}", done.cookie("lingot_flash").expect("flash"));
    get(port, done.header("location").unwrap(), &flash).await
}

// ---- Images ----

/// Bruit déterministe (xorshift) : une image qui se compresse mal, comme
/// une photo très détaillée.
fn noise(w: u32, h: u32, seed: u32) -> Vec<u8> {
    let mut s = seed | 1;
    (0..w * h * 3)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s >> 24) as u8
        })
        .collect()
}

/// Bloc EXIF : orientation, fabricant `SECRETPHONE`, et un répertoire GPS
/// dont la latitude est écrite en clair (`LAT48.8566N`, pour la retrouver).
fn exif(orientation: u16) -> Vec<u8> {
    let mut t: Vec<u8> = b"II*\0".to_vec();
    t.extend_from_slice(&8u32.to_le_bytes());
    let make = b"SECRETPHONE\0";
    let make_at = 8 + 2 + 3 * 12 + 4;
    let gps_at = make_at + make.len();
    let entry = |t: &mut Vec<u8>, tag: u16, ty: u16, n: u32, v: u32| {
        t.extend_from_slice(&tag.to_le_bytes());
        t.extend_from_slice(&ty.to_le_bytes());
        t.extend_from_slice(&n.to_le_bytes());
        t.extend_from_slice(&v.to_le_bytes());
    };
    t.extend_from_slice(&3u16.to_le_bytes());
    entry(&mut t, 0x010F, 2, make.len() as u32, make_at as u32);
    entry(&mut t, 0x0112, 3, 1, u32::from(orientation));
    entry(&mut t, 0x8825, 4, 1, gps_at as u32);
    t.extend_from_slice(&0u32.to_le_bytes());
    t.extend_from_slice(make);
    let area = b"LAT48.8566N\0";
    let area_at = gps_at + 2 + 12 + 4;
    t.extend_from_slice(&1u16.to_le_bytes());
    entry(&mut t, 0x001C, 7, area.len() as u32, area_at as u32);
    t.extend_from_slice(&0u32.to_le_bytes());
    t.extend_from_slice(area);
    [b"Exif\0\0".as_slice(), &t].concat()
}

fn jpeg(data: &[u8], w: u32, h: u32, quality: u8, app1: Option<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = jpeg_encoder::Encoder::new(&mut out, quality);
    if let Some(a) = app1 {
        e.add_app_segment(1, a).unwrap();
    }
    e.encode(data, w as u16, h as u16, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    out
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// La ligne `<li>` d'un message : corps, nom, taille, type.
fn row(home: &Resp, id: u64) -> Vec<String> {
    home.text_of(&format!("p{id}"))
        .unwrap_or_else(|| panic!("no post {id}: {}", home.text()))
        .split('|')
        .map(String::from)
        .collect()
}

/// Une photo de téléphone de 600 × 400, plus lourde que `max_file_bytes`,
/// tournée (EXIF 6) et géolocalisée : l'action reçoit l'image réduite à
/// 64 px, droite, sans EXIF ni GPS ; elle est servie telle quelle.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_photo_is_reduced_before_the_action_sees_it() {
    let s = start("phone").await;
    let port = s.port;
    let ana = signup(port, "ana@example.org").await;
    let photo = jpeg(&noise(600, 400, 7), 600, 400, 100, Some(exif(6)));
    assert!(photo.len() > MAX_FILE && photo.len() < 1 << 20, "{}", photo.len());
    assert!(contains(&photo, b"SECRETPHONE") && contains(&photo, b"LAT48.8566N"));

    let done = publish(port, &ana, "Au marché", Some(("IMG_0042.HEIC", &photo))).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(blobs(&s.store), 1);
    let home = get(port, "/", &ana).await;
    let r = row(&home, 1);
    assert_eq!(r[0], "Au marché");
    // Nom d'origine avec l'extension du format produit, type lu au contenu.
    assert_eq!(r[1], "IMG_0042.jpg");
    assert_eq!(r[3], "jpeg");
    let stored: usize = r[2].parse().unwrap();
    assert!(stored < 20_000, "{stored}");

    let img = get(port, "/photos/1", &ana).await;
    assert_eq!(img.status, 200, "{}", img.head);
    assert_eq!(img.header("content-type"), Some("image/jpeg"));
    assert_eq!(img.body.len(), stored);
    assert!(!contains(&img.body, b"SECRETPHONE"));
    assert!(!contains(&img.body, b"LAT48.8566N"));
    assert!(!contains(&img.body, b"Exif"));
    let mut d = jpeg_decoder::Decoder::new(Cursor::new(&img.body));
    d.decode().unwrap();
    let info = d.info().unwrap();
    // 600 × 400 tient dans 64 : 64 × 43, puis redressé d'un quart.
    assert_eq!((info.width, info.height), (43, 64));

    // Sans photo : rien à réduire.
    let done = publish(port, &ana, "Sans photo", None).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(blobs(&s.store), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transparent_png_stays_a_png() {
    let s = start("png").await;
    let port = s.port;
    let ana = signup(port, "ana@example.org").await;
    let mut rgba = Vec::new();
    for y in 0..100u32 {
        for x in 0..200u32 {
            rgba.extend_from_slice(&[(x % 256) as u8, (y % 256) as u8, 90, if x < 100 { 0 } else { 255 }]);
        }
    }
    let mut png = Vec::new();
    {
        let mut e = png::Encoder::new(&mut png, 200, 100);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().unwrap();
        w.write_image_data(&rgba).unwrap();
        w.finish().unwrap();
    }
    let done = publish(port, &ana, "Autocollant", Some(("sticker.png", &png))).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let home = get(port, "/", &ana).await;
    let r = row(&home, 1);
    assert_eq!((r[1].as_str(), r[3].as_str()), ("sticker.png", "png"));
    let img = get(port, "/photos/1", &ana).await;
    assert_eq!(img.header("content-type"), Some("image/png"));
    let mut reader = png::Decoder::new(Cursor::new(&img.body)).read_info().unwrap();
    assert_eq!((reader.info().width, reader.info().height), (64, 32));
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut buf).unwrap();
    assert_eq!(buf[3], 0, "transparent stays transparent");
}

/// Ce qui n'est pas une image lisible revient au formulaire avec
/// `not_an_image`, le champ nommé et le texte réécrit ; une image trop
/// grande avec `file_too_large`. Rien n'est écrit.
#[tokio::test(flavor = "multi_thread")]
async fn hostile_files_come_back_to_the_form() {
    let s = start("hostile").await;
    let port = s.port;
    let ana = signup(port, "ana@example.org").await;
    let good = jpeg(&noise(80, 60, 3), 80, 60, 90, None);
    // PNG de 50 000 × 50 000 en 67 octets.
    let mut bomb = Vec::new();
    {
        let mut e = png::Encoder::new(&mut bomb, 1, 1);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().unwrap();
        w.write_image_data(&[1, 2, 3, 4]).unwrap();
        w.finish().unwrap();
    }
    bomb[16..20].copy_from_slice(&50_000u32.to_be_bytes());
    bomb[20..24].copy_from_slice(&50_000u32.to_be_bytes());
    let crc = {
        let mut c = 0xFFFF_FFFFu32;
        for &b in &bomb[12..29] {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    };
    bomb[29..33].copy_from_slice(&crc.to_be_bytes());
    let mut liar = vec![0xFF, 0xD8, 0xFF, 0xE0];
    liar.extend((0..3000).map(|i| (i * 13 % 256) as u8));
    let cases: Vec<(&str, Vec<u8>, &str)> = vec![
        (
            "anim.gif",
            b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;".to_vec(),
            "not_an_image",
        ),
        ("photo.jpg", b"%PDF-1.7 not a photo".to_vec(), "not_an_image"),
        ("cut.jpg", good[..good.len() / 2].to_vec(), "not_an_image"),
        ("liar.jpg", liar, "not_an_image"),
        (
            "vector.svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>".to_vec(),
            "not_an_image",
        ),
        ("bomb.png", bomb, "file_too_large"),
    ];
    for (name, data, code) in cases {
        let done = publish(port, &ana, "Essai", Some((name, &data))).await;
        assert_eq!((done.status, done.error()), (303, Some(code)), "{name}: {}", done.head);
        let shown = back_page(port, &ana, &done).await;
        assert_eq!(shown.text_of("error").as_deref(), Some(code), "{name}");
        assert_eq!(shown.text_of("field").as_deref(), Some("photo"), "{name}");
        assert!(shown.text().contains(">Essai</textarea>"), "{name}");
        assert!(!shown.text().contains("id=\"p1\""), "{name}: nothing written");
        assert_eq!(blobs(&s.store), 0, "{name}");
    }
    // Le fichier sain passe.
    let done = publish(port, &ana, "Essai", Some(("ok.jpg", &good))).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
}

/// La borne d'entrée d'une image est `max_image_input_bytes` (1 Mio ici),
/// pas `max_file_bytes` ; et l'image réduite doit encore tenir dans
/// `max_file_bytes`.
#[tokio::test(flavor = "multi_thread")]
async fn input_and_output_bounds() {
    let s = start("bounds").await;
    let port = s.port;
    let ana = signup(port, "ana@example.org").await;

    // 2 Mio : au-delà de la borne d'entrée, lu et jeté, retour au formulaire.
    let mut big = jpeg(&noise(64, 64, 5), 64, 64, 90, None);
    big.truncate(big.len() - 2);
    big.resize(2 << 20, 0x55);
    let done = publish(port, &ana, "Trop lourde", Some(("big.jpg", &big))).await;
    assert_eq!(
        (done.status, done.error()),
        (303, Some("file_too_large")),
        "{}",
        done.head
    );
    assert!(
        done.header("x-lingot-error").unwrap().contains("1048576"),
        "{}",
        done.head
    );
    assert_eq!(blobs(&s.store), 0);

    // Un message, puis une couverture de 500 × 500 très détaillée : réduite
    // à 2048 px, elle garde sa taille et pèse plus de 100 000 octets.
    let done = publish(port, &ana, "Avec couverture", None).await;
    assert_eq!(done.status, 303);
    let detailed = jpeg(&noise(500, 500, 11), 500, 500, 98, None);
    assert!(detailed.len() < 1 << 20);
    let done = cover(port, &ana, 1, "cover.jpg", &detailed).await;
    assert_eq!(
        (done.status, done.error()),
        (303, Some("file_too_large")),
        "{}",
        done.head
    );
    assert!(
        done.header("x-lingot-error").unwrap().contains("reduced to"),
        "{}",
        done.head
    );
    let shown = back_page(port, &ana, &done).await;
    assert_eq!(shown.text_of("field").as_deref(), Some("pic"));
    assert_eq!(blobs(&s.store), 0);

    // Une couverture plus simple tient.
    let plain = jpeg(&vec![120; 500 * 500 * 3], 500, 500, 98, None);
    let done = cover(port, &ana, 1, "cover.jpg", &plain).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(blobs(&s.store), 1);
}

/// La règle de l'action est jugée avant tout décodage : un compte qu'elle
/// écarte reçoit 403 sans que l'image soit lue. Le réducteur est ici rendu
/// inutilisable (binaire absent : 503) pour le prouver.
#[tokio::test(flavor = "multi_thread")]
async fn the_rule_is_judged_before_any_decoding() {
    let s = start("rule").await;
    let port = s.port;
    let ana = signup(port, "ana@example.org").await;
    let bob = signup(port, "bob@example.org").await;
    let done = publish(port, &ana, "À Ana", None).await;
    assert_eq!(done.status, 303);
    s.app.images.set_worker(Some(PathBuf::from("/nonexistent/lingot")));
    let pic = jpeg(&noise(40, 40, 9), 40, 40, 90, None);

    let refused = cover(port, &bob, 1, "x.jpg", &pic).await;
    assert_eq!(refused.status, 403, "{}", refused.head);
    // Le propriétaire passe la règle : le réducteur est appelé, et absent.
    let busy = cover(port, &ana, 1, "x.jpg", &pic).await;
    assert_eq!((busy.status, busy.error()), (503, Some("busy")), "{}", busy.head);
    assert_eq!(busy.header("retry-after"), Some("5"));
    assert_eq!(blobs(&s.store), 0);

    s.app.images.set_worker(None);
    let done = cover(port, &ana, 1, "x.jpg", &pic).await;
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    assert_eq!(blobs(&s.store), 1);
}

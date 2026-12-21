//! Réduction des images à l'envoi sur le vrai binaire : `lingot serve`
//! réduit chaque image dans un processus à part (`lingot __reduce-image`),
//! le même binaire. Une photo géolocalisée et tournée arrive réduite,
//! droite et sans EXIF ; un fichier tronqué ou d'un autre format revient au
//! formulaire avec `not_an_image`. Le processus de réduction se lance aussi
//! seul, l'image sur son entrée.

#![cfg(unix)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_lingot");

const SOURCE: &str = "
table posts (
  id id primary key,
  author id not null default session.user_id references auth_user(id) on delete cascade,
  body text not null,
  photo file
);
action publish(body text, photo file as image(256) = null) as
begin
  insert into posts (body, photo) values (:body, :photo);
end;
policy publish: authenticated;
view my_posts() as
  select p.id, file_name(p.photo) as name, file_size(p.photo) as bytes from posts p
  where p.author = session.user_id order by p.id limit 50;
policy my_posts: authenticated;
view photo_file(id id) returns one as select p.photo from posts p where p.id = :id;
policy photo_file: exists (select 1 from posts p where p.id = :id and p.author = session.user_id);
download \"/photos/{id}\" (id id) from photo_file(id => :id) as image;
page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () authenticated load posts = my_posts() render \"home.html\";
";

struct Served {
    child: Child,
    port: u16,
    dir: PathBuf,
}

impl Drop for Served {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn serve(name: &str) -> Served {
    serve_with(std::path::Path::new(BIN), name)
}

fn serve_with(bin: &std::path::Path, name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-cli-image-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let toml = format!(
        "name = \"photos\"\n[server]\nport = {port}\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/p.redb\"\n[uploads]\nmax_file_bytes = 100000\nmax_image_input_bytes = 4194304\n"
    );
    std::fs::write(dir.join("app/lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app/app.lingot"), SOURCE).unwrap();
    let form = |a: &str| {
        format!("<form lingot-action=\"{a}\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>")
    };
    std::fs::write(dir.join("app/templates/login.html"), form("auth_login")).unwrap();
    std::fs::write(dir.join("app/templates/signup.html"), form("auth_signup")).unwrap();
    std::fs::write(
        dir.join("app/templates/home.html"),
        "{{#if request.error}}<p id=\"error\">{{request.error}}</p>{{/if}}<form lingot-action=\"publish\"><input name=\"body\"><input type=\"file\" name=\"photo\"><button>ok</button></form>{{#each posts.rows as p}}<p id=\"p{{p.id}}\">{{p.name}}|{{p.bytes}}</p>{{/each}}",
    )
    .unwrap();
    let child = Command::new(bin)
        .arg("serve")
        .arg("app")
        .current_dir(&dir)
        .env("LINGOT_LOG", "off")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let served = Served { child, port, dir };
    let t = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(t.elapsed() < Duration::from_secs(20), "the server did not listen");
        std::thread::sleep(Duration::from_millis(50));
    }
    served
}

struct Resp {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Resp {
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(": ")?;
            k.eq_ignore_ascii_case(name).then(|| v.to_string())
        })
    }
    fn cookie(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(": ")?;
            if !k.eq_ignore_ascii_case("set-cookie") {
                return None;
            }
            let v = v.strip_prefix(name)?.strip_prefix('=')?;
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
    fn error(&self) -> Option<String> {
        self.header("x-lingot-error")
            .map(|e| e.split(';').next().unwrap().to_string())
    }
}

fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Resp {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncontent-length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    let mut bytes = req.into_bytes();
    bytes.extend_from_slice(body);
    // Une réponse 503 peut venir avant la fin du corps.
    let _ = s.write_all(&bytes);
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw);
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..at]).to_string();
    Resp {
        status: head.get(9..12).and_then(|s| s.parse().ok()).unwrap_or(0),
        head,
        body: raw.get(at + 4..).unwrap_or(&[]).to_vec(),
    }
}

fn signup(port: u16) -> String {
    let shown = send(port, "GET", "/signup", &[], b"");
    let anon = format!("lingot_anon={}", shown.cookie("lingot_anon").unwrap());
    let body = format!(
        "_csrf={}&_back=%2Fsignup&email=ana%40example.org&password=motdepasse",
        shown.hidden("_csrf")
    );
    let done = send(
        port,
        "POST",
        "/_action/auth_signup",
        &[("content-type", "application/x-www-form-urlencoded"), ("cookie", &anon)],
        body.as_bytes(),
    );
    assert_eq!(done.status, 303, "{}", done.head);
    format!("lingot_session={}", done.cookie("lingot_session").unwrap())
}

const BOUNDARY: &str = "----LingotCliImages";

fn publish(port: u16, cookie: &str, name: &str, photo: &[u8]) -> Resp {
    let home = send(port, "GET", "/", &[("cookie", cookie)], b"");
    let token = home.hidden("_csrf");
    let mut body = Vec::new();
    for (k, v) in [("_csrf", token.as_str()), ("_back", "/"), ("body", "Bonjour")] {
        body.extend_from_slice(
            format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes(),
        );
    }
    body.extend_from_slice(
        format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"{name}\"\r\nContent-Type: image/jpeg\r\n\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(photo);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    let ct = format!("multipart/form-data; boundary={BOUNDARY}");
    send(
        port,
        "POST",
        "/_action/publish",
        &[("content-type", &ct), ("cookie", cookie)],
        &body,
    )
}

/// Bloc EXIF : orientation 8 (un quart dans le sens antihoraire) et le
/// fabricant `SECRETPHONE`.
fn exif() -> Vec<u8> {
    let mut t: Vec<u8> = b"II*\0\x08\0\0\0".to_vec();
    t.extend_from_slice(&2u16.to_le_bytes());
    let make_at = 8 + 2 + 2 * 12 + 4;
    t.extend_from_slice(&[0x0F, 0x01, 2, 0]);
    t.extend_from_slice(&12u32.to_le_bytes());
    t.extend_from_slice(&(make_at as u32).to_le_bytes());
    t.extend_from_slice(&[0x12, 0x01, 3, 0]);
    t.extend_from_slice(&1u32.to_le_bytes());
    t.extend_from_slice(&8u32.to_le_bytes());
    t.extend_from_slice(&0u32.to_le_bytes());
    t.extend_from_slice(b"SECRETPHONE\0");
    [b"Exif\0\0".as_slice(), &t].concat()
}

/// Une photo 1200 × 900, détaillée, plus lourde que `max_file_bytes`.
fn photo() -> Vec<u8> {
    let (w, h) = (1200u32, 900u32);
    let mut s = 12345u32;
    let px: Vec<u8> = (0..w * h * 3)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s >> 24) as u8
        })
        .collect();
    let mut out = Vec::new();
    let mut e = jpeg_encoder::Encoder::new(&mut out, 95);
    e.add_app_segment(1, exif()).unwrap();
    e.encode(&px, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).unwrap();
    out
}

/// Dimensions lues dans le segment SOF0 d'un JPEG.
fn jpeg_size(b: &[u8]) -> (u16, u16) {
    let at = b.windows(2).position(|w| w == [0xFF, 0xC0]).expect("SOF0");
    let h = u16::from_be_bytes([b[at + 5], b[at + 6]]);
    let w = u16::from_be_bytes([b[at + 7], b[at + 8]]);
    (w, h)
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn the_served_binary_reduces_images_in_a_separate_process() {
    let s = serve("serve");
    let ana = signup(s.port);
    let src = photo();
    assert!(src.len() > 100_000 && contains(&src, b"SECRETPHONE"));

    let done = publish(s.port, &ana, "IMG_7.jpeg", &src);
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let home = send(s.port, "GET", "/", &[("cookie", &ana)], b"");
    assert!(home.text().contains("id=\"p1\">IMG_7.jpg|"), "{}", home.text());
    let img = send(s.port, "GET", "/photos/1", &[("cookie", &ana)], b"");
    assert_eq!(img.status, 200, "{}", img.head);
    assert_eq!(img.header("content-type").as_deref(), Some("image/jpeg"));
    // 1200 × 900 dans 256 : 256 × 192, puis tourné d'un quart (8).
    assert_eq!(jpeg_size(&img.body), (192, 256));
    assert!(!contains(&img.body, b"SECRETPHONE") && !contains(&img.body, b"Exif"));

    // Tronqué, ou d'un autre format : retour au formulaire.
    for (name, bad) in [
        ("cut.jpg", src[..src.len() / 3].to_vec()),
        ("anim.gif", b"GIF89a\x01\0\x01\0\0\0\0;".to_vec()),
    ] {
        let done = publish(s.port, &ana, name, &bad);
        assert_eq!(
            (done.status, done.error().as_deref()),
            (303, Some("not_an_image")),
            "{name}: {}",
            done.head
        );
    }
    let home = send(s.port, "GET", "/", &[("cookie", &ana)], b"");
    assert!(!home.text().contains("id=\"p2\""), "{}", home.text());

    // Plusieurs envois à la fois : chacun réduit, aucun perdu.
    let threads: Vec<_> = (0..6)
        .map(|_| {
            let (port, cookie, src) = (s.port, ana.clone(), src.clone());
            std::thread::spawn(move || publish(port, &cookie, "x.jpg", &src))
        })
        .collect();
    for t in threads {
        let done = t.join().unwrap();
        // Deux envois à la fois par client : les autres reçoivent 503.
        assert!(
            (done.status == 303 && done.error().is_none()) || done.status == 503,
            "{}",
            done.head
        );
    }
}

/// `lingot __reduce-image <côté> <taille produite au plus> <octets reçus>` :
/// l'image sur l'entrée, un octet de tête puis le résultat sur la sortie.
/// Changé délibérément le 8 décembre 2026 (rapport n° 45, D3) : l'enfant
/// reçoit aussi la taille du fichier produit au plus, et la longueur exacte
/// de l'image, qu'il lit sans recopie.
#[test]
fn the_reducer_process_reads_stdin_and_answers_on_stdout() {
    let run = |input: &[u8], side: &str| {
        let mut child = Command::new(BIN)
            .arg("__reduce-image")
            .arg(side)
            .arg("1000000")
            .arg(input.len().to_string())
            .env_clear()
            // Comme le serveur (issue #2) : la réserve de l'allocateur.
            .env("MIMALLOC_ARENA_RESERVE", lingot_web::images::CHILD_ARENAS)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let out = child.wait_with_output().unwrap();
        (out.status.code(), out.stdout, out.stderr)
    };
    let (code, out, err) = run(&photo(), "100");
    assert_eq!(code, Some(0));
    assert!(err.is_empty());
    assert_eq!(out[0], b'j');
    assert_eq!(jpeg_size(&out[1..]), (75, 100));
    let (code, out, _) = run(b"%PDF-1.7", "100");
    assert_eq!((code, out[0]), (Some(0), b'n'));
    let (code, _, _) = run(b"", "not-a-number");
    assert_eq!(code, Some(2));
}

/// Une PNG valide de `side` × `side` en RVBA de pixels aléatoires, sans
/// compression (blocs « stockés ») : plus de 4 octets par pixel.
fn noisy_png(side: u32) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(kind);
        out.extend(data);
        out.extend(crc32(&out[start..]).to_be_bytes());
    }
    fn crc32(b: &[u8]) -> u32 {
        let mut c = !0u32;
        for &x in b {
            c ^= x as u32;
            for _ in 0..8 {
                c = if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
            }
        }
        !c
    }
    let mut s = 12345u32;
    // Chaque ligne : l'octet de filtre (0, aucun) puis les pixels.
    let row = (side * 4 + 1) as usize;
    let raw: Vec<u8> = (0..row * side as usize)
        .map(|i| {
            if i % row == 0 {
                return 0;
            }
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s >> 24) as u8
        })
        .collect();
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let n = block.len() as u16;
        z.extend(n.to_le_bytes());
        z.extend((!n).to_le_bytes());
        z.extend(*block);
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend(side.to_be_bytes());
    ihdr.extend(side.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Issue #2, contre-essai : une image de plus de 32 Mo (admise quand
/// l'application relève sa taille d'entrée) se réduit dans le processus à
/// part, avec la réserve d'adresses que le serveur lui donne. Avec une
/// réserve de 32 Mio, le décodage d'une PNG de 3000 × 3000 (36 Mo de
/// pixels) échouait (« memory allocation of 36000000 bytes failed »,
/// code 134) et l'envoi recevait `not_an_image`.
#[test]
fn the_reducer_process_decodes_an_image_larger_than_32_mib() {
    let input = noisy_png(3000);
    assert!(input.len() > 36_000_000);
    let mut child = Command::new(BIN)
        .args(["__reduce-image", "100", "1000000"])
        .arg(input.len().to_string())
        .env_clear()
        .env("MIMALLOC_ARENA_RESERVE", lingot_web::images::CHILD_ARENAS)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let feed = std::thread::spawn(move || stdin.write_all(&input));
    let out = child.wait_with_output().unwrap();
    feed.join().unwrap().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.stdout[0], b'p', "{}", String::from_utf8_lossy(&out.stdout));
}

/// Une limite de `/proc/<pid>/limits` : (souple, dure).
fn limit(limits: &str, name: &str) -> (String, String) {
    let line = limits
        .lines()
        .find(|l| l.starts_with(name))
        .unwrap_or_else(|| panic!("{name}: {limits}"));
    let mut f = line[name.len()..].split_whitespace();
    (f.next().unwrap().to_string(), f.next().unwrap().to_string())
}

/// Rapport n° 45 (D2, D6) : avant de lire l'image, l'enfant se borne lui-
/// même. Aucun nouveau privilège ; espace d'adresses et données à la mesure
/// de l'image annoncée ; 11 s de processeur ; trois descripteurs ; aucun
/// fichier écrit ni image mémoire. Vu de `/proc` pendant qu'il attend son
/// entrée.
#[cfg(target_os = "linux")]
#[test]
fn the_reducer_confines_itself_before_reading() {
    let mut child = Command::new(BIN)
        .args(["__reduce-image", "1600", "2097152", "1000000"])
        .env_clear()
        .env("MIMALLOC_ARENA_RESERVE", lingot_web::images::CHILD_ARENAS)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    // Les bornes sont posées avant la première lecture : attendre qu'elles
    // paraissent (au plus 5 s).
    let t = Instant::now();
    let limits = loop {
        let l = std::fs::read_to_string(format!("/proc/{pid}/limits")).unwrap();
        if limit(&l, "Max open files").0 == "3" || t.elapsed() > Duration::from_secs(5) {
            break l;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    let _ = child.kill();
    let _ = child.wait();
    assert!(status.lines().any(|l| l == "NoNewPrivs:\t1"), "{status}");
    // 32 Mio de base, l'image (1 000 000 octets), 64 Mio de réduction et
    // 32 Mio de marge.
    let memory = ((128u64 << 20) + 1_000_000).to_string();
    assert_eq!(limit(&limits, "Max address space"), (memory.clone(), memory));
    let data = ((112u64 << 20) + 1_000_000).to_string();
    assert_eq!(limit(&limits, "Max data size"), (data.clone(), data));
    assert_eq!(limit(&limits, "Max cpu time"), ("11".into(), "12".into()));
    assert_eq!(limit(&limits, "Max open files"), ("3".into(), "3".into()));
    assert_eq!(limit(&limits, "Max file size"), ("0".into(), "0".into()));
    assert_eq!(limit(&limits, "Max core file size"), ("0".into(), "0".into()));
}

/// Rapport n° 45 (D6, D7) : le serveur n'est pas lisible par un autre
/// processus du même utilisateur (`/proc/<pid>/environ`, sa mémoire), et
/// il relance la réduction par `/proc/self/exe` : un binaire remplacé ou
/// supprimé pendant qu'il sert réduit encore.
#[cfg(target_os = "linux")]
#[test]
fn the_server_hides_from_its_user_and_survives_its_binary() {
    let dir = std::env::temp_dir().join(format!("lingot-cli-image-bin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let copy = dir.join("lingot");
    std::fs::copy(BIN, &copy).unwrap();
    let s = serve_with(&copy, "deleted");
    std::fs::remove_file(&copy).unwrap();
    let pid = s.child.id();
    let environ = std::fs::read(format!("/proc/{pid}/environ"));
    assert_eq!(
        environ.as_ref().map_err(|e| e.kind()).err(),
        Some(std::io::ErrorKind::PermissionDenied),
        "/proc/{pid}/environ is readable"
    );
    let ana = signup(s.port);
    let done = publish(s.port, &ana, "IMG_8.jpg", &photo());
    assert_eq!((done.status, done.error()), (303, None), "{}", done.head);
    let img = send(s.port, "GET", "/photos/1", &[("cookie", &ana)], b"");
    assert_eq!(jpeg_size(&img.body), (192, 256));
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

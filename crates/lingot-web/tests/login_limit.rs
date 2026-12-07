//! Limite de connexion sous concurrence et derrière un mandataire (rapport
//! n° 28 du testeur) : réservation avant le hachage, file de hachage bornée,
//! clé bornée, `X-Forwarded-For` avec port, clients IPv6 par /64.
//!
//! La Todo de référence est servie avec `[server] proxies = 1` : chaque test
//! choisit son client par `X-Forwarded-For`.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

struct Resp {
    status: u16,
    head: String,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
    }
    fn error(&self) -> &str {
        self.header("x-lingot-error").unwrap_or("")
    }
    fn signed_in(&self) -> bool {
        self.head.lines().any(|l| l.starts_with("set-cookie: lingot_session="))
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), target).unwrap();
        }
    }
}

async fn start(name: &str) -> u16 {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("lingot-web-limit-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(&root.join("reference/todo/app"), &dir.join("app"));
    let toml = std::fs::read_to_string(dir.join("app/lingot.toml")).unwrap();
    let toml = toml.replace("[server]\n", "[server]\nproxies = 1\n");
    assert!(toml.contains("proxies = 1"), "{toml}");
    std::fs::write(dir.join("app/lingot.toml"), toml).unwrap();
    let program = lingot_web::load_program(&dir.join("app")).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::new(store, program, None, false).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(lingot_web::serve_on(app, listener));
    port
}

fn request(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> String {
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\ncontent-length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    req
}

async fn read(mut s: TcpStream) -> (Resp, String) {
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let lowered: Vec<String> = head
        .lines()
        .map(|l| match l.split_once(": ") {
            Some((k, v)) => format!("{}: {v}", k.to_lowercase()),
            None => l.to_string(),
        })
        .collect();
    let resp = Resp {
        status: head[9..12].parse().unwrap(),
        head: lowered.join("\n"),
    };
    (resp, body.to_string())
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (Resp, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(request(port, method, path, headers, body).as_bytes())
        .await
        .unwrap();
    read(s).await
}

/// Le cookie anonyme et le jeton CSRF d'une page de formulaire.
async fn csrf(port: u16, page: &str) -> (String, String) {
    let (r, body) = send(port, "GET", page, &[], "").await;
    assert_eq!(r.status, 200, "{}", r.head);
    let anon = r
        .head
        .lines()
        .find_map(|l| l.strip_prefix("set-cookie: lingot_anon="))
        .and_then(|v| v.split(';').next())
        .expect("anonymous cookie")
        .to_string();
    let key = "name=\"_csrf\" value=\"";
    let at = body.find(key).expect("csrf field") + key.len();
    let token = body[at..].split('"').next().unwrap().to_string();
    (format!("lingot_anon={anon}"), token)
}

const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");
const PASSWORD: &str = "motdepasse";

async fn signup(port: u16, email: &str) {
    let (cookie, token) = csrf(port, "/signup").await;
    let body = format!("_csrf={token}&_back=%2Fsignup&_then=%2F&email={email}&password={PASSWORD}");
    let (r, _) = send(
        port,
        "POST",
        "/_action/auth_signup",
        &[FORM, ("cookie", &cookie), ("x-forwarded-for", "192.0.2.250")],
        &body,
    )
    .await;
    assert!(r.signed_in(), "{}", r.head);
}

/// Une tentative de connexion depuis le client `client` (`X-Forwarded-For`).
async fn login(port: u16, client: &str, email: &str, password: &str) -> Resp {
    let (cookie, token) = csrf(port, "/login").await;
    let body = format!("_csrf={token}&_back=%2Flogin&_then=%2F&email={email}&password={password}");
    send(
        port,
        "POST",
        "/_action/auth_login",
        &[FORM, ("cookie", &cookie), ("x-forwarded-for", client)],
        &body,
    )
    .await
    .0
}

/// `n` tentatives écrites d'un coup : toutes les connexions sont ouvertes
/// d'abord, puis toutes les requêtes écrites, avant la fin du premier
/// hachage. Rend le compte de chaque code d'erreur.
async fn burst(
    port: u16,
    client: &str,
    emails: &[String],
    password: &str,
) -> std::collections::BTreeMap<String, usize> {
    let (cookie, token) = csrf(port, "/login").await;
    let mut streams = Vec::new();
    for _ in emails {
        streams.push(TcpStream::connect(("127.0.0.1", port)).await.unwrap());
    }
    let reqs: Vec<String> = emails
        .iter()
        .map(|email| {
            let body = format!("_csrf={token}&_back=%2Flogin&_then=%2F&email={email}&password={password}");
            request(
                port,
                "POST",
                "/_action/auth_login",
                &[FORM, ("cookie", &cookie), ("x-forwarded-for", client)],
                &body,
            )
        })
        .collect();
    let mut tasks = Vec::new();
    for (mut s, req) in streams.into_iter().zip(reqs) {
        tasks.push(tokio::spawn(async move {
            s.write_all(req.as_bytes()).await.unwrap();
            read(s).await.0.error().to_string()
        }));
    }
    let mut seen = std::collections::BTreeMap::new();
    for t in tasks {
        *seen.entry(t.await.unwrap()).or_insert(0) += 1;
    }
    seen
}

/// H1 : soixante tentatives simultanées sur un même couple (adresse,
/// client), limite 10 : au plus dix mots de passe vérifiés. Sans la
/// réservation avant le hachage, toutes passaient le contrôle.
#[tokio::test(flavor = "multi_thread")]
async fn simultaneous_attempts_cannot_overrun_the_limit() {
    let port = start("parallel").await;
    signup(port, "target%40example.org").await;
    let emails = vec!["target%40example.org".to_string(); 60];
    let seen = burst(port, "198.51.100.10", &emails, "mauvais-mot").await;
    let checked = seen.get("invalid_credentials").copied().unwrap_or(0);
    let refused = seen.get("rate_limited").copied().unwrap_or(0);
    assert!(checked <= 10, "{seen:?}");
    assert_eq!(checked + refused, 60, "{seen:?}");
    // Les places sont prises : même le bon mot de passe est refusé...
    let blocked = login(port, "198.51.100.10", "target%40example.org", PASSWORD).await;
    assert_eq!(blocked.error(), "rate_limited", "{}", blocked.head);
    // ... mais pas depuis un autre client.
    let other = login(port, "198.51.100.11", "target%40example.org", PASSWORD).await;
    assert!(other.signed_in(), "{}", other.head);
}

/// Une connexion réussie ne prend pas de place ; un échec, si. Et une
/// réussite ne remet rien à zéro.
#[tokio::test(flavor = "multi_thread")]
async fn a_success_takes_no_place_a_failure_does() {
    let port = start("success").await;
    signup(port, "ana%40example.org").await;
    let me = "198.51.100.20";
    for _ in 0..9 {
        let r = login(port, me, "ana%40example.org", "mauvais-mot").await;
        assert_eq!(r.error(), "invalid_credentials", "{}", r.head);
    }
    for _ in 0..5 {
        let r = login(port, me, "ana%40example.org", PASSWORD).await;
        assert!(r.signed_in(), "{}", r.head);
    }
    // La dixième place est encore libre : un échec la prend.
    let r = login(port, me, "ana%40example.org", "mauvais-mot").await;
    assert_eq!(r.error(), "invalid_credentials", "{}", r.head);
    let r = login(port, me, "ana%40example.org", PASSWORD).await;
    assert_eq!(r.error(), "rate_limited", "{}", r.head);
}

/// File de hachage bornée : au-delà de la borne, `rate_limited` tout de
/// suite, même pour des adresses que la limite par couple laisse passer.
#[tokio::test(flavor = "multi_thread")]
async fn a_full_hash_queue_refuses_at_once() {
    let port = start("queue").await;
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    // Borne du serveur : huit hachages par place, 64 au moins.
    let bound = (cores * 8).max(64);
    let n = bound * 3;
    let emails: Vec<String> = (0..n).map(|i| format!("inconnu{i}%40example.org")).collect();
    let seen = burst(port, "198.51.100.30", &emails, "mauvais-mot").await;
    let checked = seen.get("invalid_credentials").copied().unwrap_or(0);
    let refused = seen.get("rate_limited").copied().unwrap_or(0);
    assert_eq!(checked + refused, n, "{seen:?}");
    // Chaque adresse n'est essayée qu'une fois : tout refus vient de la file.
    assert!(refused > 0, "{seen:?}");
    assert!(checked >= bound.min(n) / 2, "{seen:?}");
    // La file se vide : la tentative suivante est hachée.
    let after = login(port, "198.51.100.31", "encore%40example.org", "mauvais-mot").await;
    assert_eq!(after.error(), "invalid_credentials", "{}", after.head);
}

/// Clé bornée : une adresse de plus de 254 octets ne désigne aucun compte,
/// elle est refusée sans hachage et sans entrée dans le limiteur (onze
/// essais de suite ne sont jamais `rate_limited`). Une adresse de 60 000
/// caractères suit le même chemin.
#[tokio::test(flavor = "multi_thread")]
async fn overlong_addresses_are_invalid_without_a_limiter_entry() {
    let port = start("long").await;
    let long = format!("{}%40example.org", "a".repeat(250));
    for _ in 0..11 {
        let r = login(port, "198.51.100.40", &long, "mauvais-mot").await;
        assert_eq!(r.error(), "invalid_credentials", "{}", r.head);
    }
    let huge = format!("{}%40example.org", "b".repeat(60_000));
    for _ in 0..11 {
        let r = login(port, "198.51.100.40", &huge, "mauvais-mot").await;
        assert_eq!(r.error(), "invalid_credentials", "{}", r.head);
    }
    // 254 octets pile : une adresse possible, comptée comme les autres.
    let edge = format!("{}%40example.org", "c".repeat(254 - "@example.org".len()));
    for _ in 0..10 {
        let r = login(port, "198.51.100.41", &edge, "mauvais-mot").await;
        assert_eq!(r.error(), "invalid_credentials", "{}", r.head);
    }
    let r = login(port, "198.51.100.41", &edge, "mauvais-mot").await;
    assert_eq!(r.error(), "rate_limited", "{}", r.head);
}

/// M2 : derrière un mandataire, `ip:port` et `[v6]:port` désignent le
/// client, pas le mandataire. B3 : deux adresses du même /64 sont un seul
/// client.
#[tokio::test(flavor = "multi_thread")]
async fn forwarded_ports_and_ipv6_blocks() {
    let port = start("forwarded").await;
    signup(port, "bob%40example.org").await;
    signup(port, "eve%40example.org").await;
    for _ in 0..10 {
        let r = login(port, "198.51.100.1:5555", "bob%40example.org", "mauvais-mot").await;
        assert_eq!(r.error(), "invalid_credentials", "{}", r.head);
    }
    // Le même client, avec ou sans port : bloqué.
    for client in ["198.51.100.1", "198.51.100.1:6666", "::ffff:198.51.100.1"] {
        let r = login(port, client, "bob%40example.org", PASSWORD).await;
        assert_eq!(r.error(), "rate_limited", "{client}: {}", r.head);
    }
    // Les autres visiteurs du mandataire ne partagent pas son compteur.
    for client in ["198.51.100.2:5555", "unknown"] {
        let r = login(port, client, "bob%40example.org", PASSWORD).await;
        assert!(r.signed_in(), "{client}: {}", r.head);
    }

    for _ in 0..10 {
        let r = login(port, "[2001:db8:1:2::1]:443", "eve%40example.org", "mauvais-mot").await;
        assert_eq!(r.error(), "invalid_credentials", "{}", r.head);
    }
    for client in ["2001:db8:1:2:abcd::9", "[2001:db8:1:2:ffff:ffff:ffff:ffff]:80"] {
        let r = login(port, client, "eve%40example.org", PASSWORD).await;
        assert_eq!(r.error(), "rate_limited", "{client}: {}", r.head);
    }
    let r = login(port, "[2001:db8:1:3::1]:443", "eve%40example.org", PASSWORD).await;
    assert!(r.signed_in(), "{}", r.head);
}

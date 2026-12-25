//! Limite de connexion sous concurrence et derrière un mandataire (rapport
//! n° 28 du testeur) : réservation avant le hachage, file de hachage bornée,
//! clé bornée, `X-Forwarded-For` avec port, clients IPv6 par /64. Puis le
//! contre-essai : places de la file par client, attente bornée d'une place,
//! limite d'inscription par client. Puis le second contre-essai : places et
//! inscriptions bornées aussi par /48 en IPv6, inscription comptée une fois
//! sa place obtenue.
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
    start_with(name, "").await
}

/// Comme `start`, avec des lignes ajoutées sous `[auth]`.
async fn start_with(name: &str, auth: &str) -> u16 {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("lingot-web-limit-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(&root.join("reference/todo/app"), &dir.join("app"));
    let toml = std::fs::read_to_string(dir.join("app/lingot.toml")).unwrap();
    let toml = toml.replace("[server]\n", "[server]\nproxies = 1\n");
    assert!(toml.contains("proxies = 1"), "{toml}");
    let toml = toml.replace("[auth]\n", &format!("[auth]\n{auth}"));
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

/// File de hachage bornée : un client au-delà de ses places reçoit
/// `rate_limited` tout de suite, même pour des adresses que la limite par
/// couple laisse passer.
///
/// Aligné après le contre-essai du rapport n° 28 : la rafale vient d'un seul
/// client, qui tient désormais dix places au plus ; elle ne remplit plus la
/// file globale (ce cas est couvert par les tests suivants).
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
    assert!(checked >= PLACES_PER_CLIENT, "{seen:?}");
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

/// Places de la file des hachages par client (`HASH_PLACES_PER_CLIENT`).
const PLACES_PER_CLIENT: usize = 10;

/// Pendant `secs` secondes, `n` requêtes de connexion en vol depuis le
/// client `client`, chacune avec une adresse inconnue jamais essayée (la
/// limite par couple ne les arrête donc jamais). Rend le compte de chaque
/// code d'erreur, et sous `rate_limited at once` celui des refus rendus en
/// moins de 200 ms (sans attente d'une place).
fn flood(
    port: u16,
    client: &'static str,
    n: usize,
    secs: u64,
) -> tokio::task::JoinHandle<std::collections::BTreeMap<String, usize>> {
    tokio::spawn(async move {
        let (cookie, token) = csrf(port, "/login").await;
        let until = tokio::time::Instant::now() + std::time::Duration::from_secs(secs);
        let mut tasks = Vec::new();
        for t in 0..n {
            let (cookie, token) = (cookie.clone(), token.clone());
            tasks.push(tokio::spawn(async move {
                let mut seen = std::collections::BTreeMap::new();
                let mut i = 0;
                while tokio::time::Instant::now() < until {
                    let body = format!(
                        "_csrf={token}&_back=%2Flogin&_then=%2F&email=x{t}-{i}-{client}%40example.org&password=mauvais-mot"
                    );
                    i += 1;
                    let req = request(
                        port,
                        "POST",
                        "/_action/auth_login",
                        &[FORM, ("cookie", &cookie), ("x-forwarded-for", client)],
                        &body,
                    );
                    let started = std::time::Instant::now();
                    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
                    s.write_all(req.as_bytes()).await.unwrap();
                    let error = read(s).await.0.error().to_string();
                    if error == "rate_limited" {
                        // Refus de la limite par client : tout de suite. Refus
                        // de la file : après l'attente d'une seconde.
                        let waited = started.elapsed();
                        if waited < std::time::Duration::from_millis(200) {
                            *seen.entry("rate_limited at once".to_string()).or_insert(0) += 1;
                        } else if waited >= std::time::Duration::from_millis(950) {
                            *seen.entry("rate_limited after the wait".to_string()).or_insert(0) += 1;
                        }
                    }
                    *seen.entry(error).or_insert(0) += 1;
                }
                seen
            }));
        }
        let mut seen = std::collections::BTreeMap::new();
        for t in tasks {
            for (k, v) in t.await.unwrap() {
                *seen.entry(k).or_insert(0) += v;
            }
        }
        seen
    })
}

/// N1 (contre-essai) : un seul client qui garde 150 connexions en vol, avec
/// des adresses inconnues toutes différentes, ne prend que ses dix places ;
/// un autre client obtient toutes ses connexions. Sans les places par
/// client, la file globale était pleine et le visiteur recevait presque
/// toujours `rate_limited` (6 réussites sur 39 dans le contre-essai).
#[tokio::test(flavor = "multi_thread")]
async fn one_client_cannot_hold_the_hash_queue() {
    let port = start("one-client").await;
    signup(port, "bob%40example.org").await;
    let attack = flood(port, "198.51.100.60", 150, 4);
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let mut signed_in = 0;
    let mut errors = Vec::new();
    for _ in 0..10 {
        let r = login(port, "198.51.100.61", "bob%40example.org", PASSWORD).await;
        if r.signed_in() {
            signed_in += 1;
        } else {
            errors.push(r.error().to_string());
        }
    }
    let seen = attack.await.unwrap();
    // Toutes les connexions du visiteur passent.
    assert_eq!(signed_in, 10, "{errors:?}; attacker: {seen:?}");
    // L'attaquant est refusé au-delà de ses places, tout de suite (sans
    // attendre une place), mais il est servi.
    assert!(seen.get("rate_limited at once").copied().unwrap_or(0) > 100, "{seen:?}");
    assert!(seen.get("invalid_credentials").copied().unwrap_or(0) > 0, "{seen:?}");
}

/// File pleine par plusieurs clients, chacun dans ses places : la connexion
/// d'un visiteur attend une place (au plus une seconde, dans l'ordre
/// d'arrivée) au lieu d'être refusée tout de suite, et passe. Le refus au
/// bout du délai est vérifié par le test unitaire de la file
/// (`limiter::tests::a_full_queue_waits_then_gives_up`) : le provoquer par
/// HTTP demanderait des centaines de requêtes en vol et dépendrait de la
/// vitesse de la machine.
#[tokio::test(flavor = "multi_thread")]
async fn a_full_hash_queue_makes_a_visitor_wait() {
    let port = start("wait").await;
    signup(port, "bob%40example.org").await;
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    let bound = (cores * 8).max(64);
    // Assez de clients pour dépasser la borne de deux clients pleins.
    const CLIENTS: [&str; 40] = [
        "203.0.113.1",
        "203.0.113.2",
        "203.0.113.3",
        "203.0.113.4",
        "203.0.113.5",
        "203.0.113.6",
        "203.0.113.7",
        "203.0.113.8",
        "203.0.113.9",
        "203.0.113.10",
        "203.0.113.11",
        "203.0.113.12",
        "203.0.113.13",
        "203.0.113.14",
        "203.0.113.15",
        "203.0.113.16",
        "203.0.113.17",
        "203.0.113.18",
        "203.0.113.19",
        "203.0.113.20",
        "203.0.113.21",
        "203.0.113.22",
        "203.0.113.23",
        "203.0.113.24",
        "203.0.113.25",
        "203.0.113.26",
        "203.0.113.27",
        "203.0.113.28",
        "203.0.113.29",
        "203.0.113.30",
        "203.0.113.31",
        "203.0.113.32",
        "203.0.113.33",
        "203.0.113.34",
        "203.0.113.35",
        "203.0.113.36",
        "203.0.113.37",
        "203.0.113.38",
        "203.0.113.39",
        "203.0.113.40",
    ];
    let clients = (bound / PLACES_PER_CLIENT + 2).min(CLIENTS.len());
    let floods: Vec<_> = CLIENTS[..clients]
        .iter()
        .map(|c| flood(port, c, PLACES_PER_CLIENT, 4))
        .collect();
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let mut signed_in = 0;
    let mut errors = Vec::new();
    for _ in 0..10 {
        let r = login(port, "198.51.100.62", "bob%40example.org", PASSWORD).await;
        if r.signed_in() {
            signed_in += 1;
        } else {
            errors.push(r.error().to_string());
        }
    }
    let mut seen = std::collections::BTreeMap::new();
    for f in floods {
        for (k, v) in f.await.unwrap() {
            *seen.entry(k).or_insert(0) += v;
        }
    }
    assert_eq!(signed_in, 10, "{errors:?}; floods: {seen:?}");
    // Chaque client reste dans ses places : la limite par client ne le refuse pas. Une
    // limite fautive refuserait l'essentiel des envois au-delà des places ; seule une attente
    // de plus d'une seconde dans la file, sur une machine lente (intégration continue à deux
    // cœurs), peut refuser quelques envois.
    // Essai corrigé le 25 décembre 2026 (issue #36) : il comptait tous les
    // refus. Dans la suite complète, sur 4 cœurs chargés, l'attente dans la
    // file dépasse parfois la seconde, et la file refuse alors comme prévu
    // (`limiter::tests::a_full_queue_waits_then_gives_up`) : 9 à 10 refus sur
    // environ 165 envois, aucun « at once ». Le défaut que l'essai garde est
    // une limite par client qui refuserait un client dans ses places : ce
    // refus-là part tout de suite. Les refus après l'attente ne comptent donc
    // pas ; les autres restent sous 5 %.
    let total: usize = seen.values().sum();
    let refused = seen.get("rate_limited").copied().unwrap_or(0);
    let at_once = seen.get("rate_limited at once").copied().unwrap_or(0);
    let waited = seen.get("rate_limited after the wait").copied().unwrap_or(0);
    assert_eq!(at_once, 0, "a client within its places was refused at once: {seen:?}");
    assert!((refused - waited) * 20 <= total, "{seen:?}");
}

/// Une inscription depuis le client `client`. Rend la réponse.
async fn signup_from(port: u16, client: &str, email: &str) -> Resp {
    let (cookie, token) = csrf(port, "/signup").await;
    let body = format!("_csrf={token}&_back=%2Fsignup&_then=%2F&email={email}&password={PASSWORD}");
    send(
        port,
        "POST",
        "/_action/auth_signup",
        &[FORM, ("cookie", &cookie), ("x-forwarded-for", client)],
        &body,
    )
    .await
    .0
}

/// Inscription limitée par client : dix tentatives par minute (réussies ou
/// non), puis `rate_limited` ; un autre client n'est pas touché. Le
/// contre-essai créait 1869 comptes en 12 s depuis une adresse. La limite
/// est réglée à dix : le défaut est passé à 300 (les suites d'acceptation
/// inscrivent jusqu'à 125 comptes par minute depuis une adresse).
#[tokio::test(flavor = "multi_thread")]
async fn signups_are_limited_per_client() {
    let port = start_with("signups", "signups_per_minute = 10\n").await;
    let me = "198.51.100.70";
    for i in 0..9 {
        let r = signup_from(port, me, &format!("u{i}%40example.org")).await;
        assert!(r.signed_in(), "{i}: {}", r.head);
    }
    // Une tentative refusée (adresse prise) compte aussi.
    let r = signup_from(port, me, "u0%40example.org").await;
    assert_eq!(r.error(), "email_taken", "{}", r.head);
    let r = signup_from(port, me, "u10%40example.org").await;
    assert_eq!(r.error(), "rate_limited", "{}", r.head);
    // Le même client, autrement écrit : refusé.
    let r = signup_from(port, "::ffff:198.51.100.70", "u11%40example.org").await;
    assert_eq!(r.error(), "rate_limited", "{}", r.head);
    // Un autre client s'inscrit.
    let r = signup_from(port, "198.51.100.71", "v0%40example.org").await;
    assert!(r.signed_in(), "{}", r.head);
    // Le compte refusé n'existe pas.
    let r = login(port, "198.51.100.72", "u10%40example.org", PASSWORD).await;
    assert_eq!(r.error(), "invalid_credentials", "{}", r.head);
}

/// P1 (second contre-essai) : quarante /64 d'un même /48, dix requêtes en
/// vol chacun, ne tiennent ensemble que les places de leur /48
/// (`HASH_PLACES_PER_GROUP`, vingt ; le compte exact est vérifié par
/// `limiter::tests::a_48_block_holds_at_most_its_places`). Le reste est
/// refusé tout de suite, et un visiteur IPv4 obtient toutes ses connexions.
/// Sans l'agrégat par /48, chaque /64 restait dans ses dix places : aucun
/// refus immédiat, 400 requêtes en vol, et un visiteur refusé au bout d'une
/// seconde d'attente.
#[tokio::test(flavor = "multi_thread")]
async fn one_ipv6_subscriber_cannot_hold_the_hash_queue() {
    let port = start("ipv6-48").await;
    signup(port, "bob%40example.org").await;
    let clients: Vec<&'static str> = (1..=40)
        .map(|i| &*Box::leak(format!("2001:db8:77:{i:x}::1").into_boxed_str()))
        .collect();
    let floods: Vec<_> = clients.iter().map(|c| flood(port, c, PLACES_PER_CLIENT, 4)).collect();
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let mut signed_in = 0;
    let mut errors = Vec::new();
    for _ in 0..10 {
        let r = login(port, "198.51.100.63", "bob%40example.org", PASSWORD).await;
        if r.signed_in() {
            signed_in += 1;
        } else {
            errors.push(r.error().to_string());
        }
    }
    let mut seen = std::collections::BTreeMap::new();
    for f in floods {
        for (k, v) in f.await.unwrap() {
            *seen.entry(k).or_insert(0) += v;
        }
    }
    assert_eq!(signed_in, 10, "{errors:?}; floods: {seen:?}");
    // Le /48 est refusé au-delà de ses places, sans attendre, mais servi.
    let at_once = seen.get("rate_limited at once").copied().unwrap_or(0);
    let served = seen.get("invalid_credentials").copied().unwrap_or(0);
    assert!(at_once > served, "{seen:?}");
    assert!(served > 0, "{seen:?}");
    // Un /64 d'un autre /48 n'est pas touché.
    let r = login(port, "2001:db8:78:1::1", "bob%40example.org", PASSWORD).await;
    assert!(r.signed_in(), "{}", r.head);
}

/// P2 (second contre-essai) : la limite d'inscription compte aussi par /48.
/// Des /64 tous différents d'un même /48 sont refusés au-delà de la limite ;
/// un autre /48 et une adresse IPv4 ne sont pas touchés. Sans l'agrégat, le
/// contre-essai créait 684 comptes en 15 s sans refus.
#[tokio::test(flavor = "multi_thread")]
async fn signups_are_limited_per_48_block() {
    let port = start_with("signups-48", "signups_per_minute = 10\n").await;
    for i in 0..10 {
        let client = format!("2001:db8:aa:{i:x}::1");
        let r = signup_from(port, &client, &format!("w{i}%40example.org")).await;
        assert!(r.signed_in(), "{client}: {}", r.head);
    }
    for i in 10..13 {
        let client = format!("[2001:db8:aa:{i:x}::1]:443");
        let r = signup_from(port, &client, &format!("w{i}%40example.org")).await;
        assert_eq!(r.error(), "rate_limited", "{client}: {}", r.head);
    }
    let r = signup_from(port, "2001:db8:ab:1::1", "x0%40example.org").await;
    assert!(r.signed_in(), "{}", r.head);
    let r = signup_from(port, "198.51.100.73", "x1%40example.org").await;
    assert!(r.signed_in(), "{}", r.head);
}

/// B7 (second contre-essai) : une inscription refusée faute de place de
/// client n'est pas décomptée de `signups_per_minute`. Soixante-dix
/// inscriptions simultanées d'une adresse, limite 60 : seules celles qui ont
/// obtenu une place comptent, et des inscriptions séquentielles passent
/// ensuite jusqu'à la limite, pas au-delà. Sans la correction, la rafale
/// prenait les soixante tentatives de la minute.
#[tokio::test(flavor = "multi_thread")]
async fn signups_refused_for_a_place_are_not_counted() {
    const LIMIT: usize = 60;
    let port = start_with("signups-burst", &format!("signups_per_minute = {LIMIT}\n")).await;
    let me = "198.51.100.74";
    let (cookie, token) = csrf(port, "/signup").await;
    let mut streams = Vec::new();
    for _ in 0..70 {
        streams.push(TcpStream::connect(("127.0.0.1", port)).await.unwrap());
    }
    let mut tasks = Vec::new();
    for (i, mut s) in streams.into_iter().enumerate() {
        let body = format!("_csrf={token}&_back=%2Fsignup&_then=%2F&email=b{i}%40example.org&password={PASSWORD}");
        let req = request(
            port,
            "POST",
            "/_action/auth_signup",
            &[FORM, ("cookie", &cookie), ("x-forwarded-for", me)],
            &body,
        );
        tasks.push(tokio::spawn(async move {
            s.write_all(req.as_bytes()).await.unwrap();
            let r = read(s).await.0;
            if r.signed_in() {
                "created".to_string()
            } else {
                r.error().to_string()
            }
        }));
    }
    let mut seen = std::collections::BTreeMap::new();
    for t in tasks {
        *seen.entry(t.await.unwrap()).or_insert(0) += 1;
    }
    let created = seen.get("created").copied().unwrap_or(0);
    let refused = seen.get("rate_limited").copied().unwrap_or(0);
    assert_eq!(created + refused, 70, "{seen:?}");
    // La rafale dépasse les places du client : des refus pour place, et
    // moins de comptes créés que la limite.
    assert!((PLACES_PER_CLIENT..LIMIT).contains(&created), "{seen:?}");
    // Seules les inscriptions créées ont compté : les suivantes passent
    // jusqu'à la limite, puis la suivante est refusée.
    for i in created..LIMIT {
        let r = signup_from(port, me, &format!("s{i}%40example.org")).await;
        assert!(r.signed_in(), "{i} after {seen:?}: {}", r.head);
    }
    let r = signup_from(port, me, "over%40example.org").await;
    assert_eq!(r.error(), "rate_limited", "{}", r.head);
}

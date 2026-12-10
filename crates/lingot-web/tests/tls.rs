//! TLS natif (9 décembre 2026) : HTTPS servi par Lingot, en-tête HSTS,
//! redirection du port HTTP, certificat rechargé sans redémarrer.
//!
//! Les paires `tests/tls/test-only-{a,b}.{crt,key}` sont des certificats
//! autosignés pour `localhost`, faits pour ces essais seulement (`openssl
//! req -x509 -newkey ec`, P-256, cent ans).

use lingot_store::Store;
use lingot_web::app::App;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::rustls;
use tokio_rustls::rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::rustls::{DigitallySignedStruct, SignatureScheme};

const SOURCE: &str = "page \"/login\" () render \"login.html\";\n";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tls").join(name)
}

/// Accepte tout certificat et garde celui que le serveur a présenté : les
/// essais regardent lequel il sert.
#[derive(Debug)]
struct Seen {
    cert: Mutex<Vec<u8>>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for Seen {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        *self.cert.lock().unwrap() = end_entity.to_vec();
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// Le certificat (DER) d'un fichier PEM.
fn der(name: &str) -> Vec<u8> {
    use rustls::pki_types::pem::PemObject;
    CertificateDer::from_pem_file(fixture(name)).unwrap().to_vec()
}

/// Une requête `GET` en HTTPS ; rend l'en-tête de la réponse et le
/// certificat présenté.
async fn get_tls(port: u16, path: &str) -> (String, Vec<u8>) {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let seen = Arc::new(Seen {
        cert: Mutex::new(Vec::new()),
        provider: provider.clone(),
    });
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(seen.clone())
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut s = connector
        .connect(ServerName::try_from("localhost").unwrap(), tcp)
        .await
        .unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw).await;
    let text = String::from_utf8_lossy(&raw).to_string();
    let head = text.split("\r\n\r\n").next().unwrap_or("").to_ascii_lowercase();
    let cert = seen.cert.lock().unwrap().clone();
    (head, cert)
}

/// Une requête en clair ; rend la réponse entière (vide si la connexion
/// est fermée sans réponse).
async fn get_plain(port: u16, request: &str) -> String {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(request.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(15), s.read_to_end(&mut raw)).await;
    String::from_utf8_lossy(&raw).to_string()
}

struct Served {
    dir: PathBuf,
    port: u16,
    redirect: u16,
    tls: Arc<lingot_web::tls::Tls>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Served {
    fn drop(&mut self) {
        let _ = self.stop.take().map(|s| s.send(()));
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn start(name: &str, hsts: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-tls-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    // Les fichiers du certificat sont des copies, que les essais remplacent.
    std::fs::copy(fixture("test-only-a.crt"), dir.join("cert.pem")).unwrap();
    std::fs::copy(fixture("test-only-a.key"), dir.join("key.pem")).unwrap();
    let main = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let redirect = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (port, redirect_port) = (main.local_addr().unwrap().port(), redirect.local_addr().unwrap().port());
    let toml = format!(
        "name = \"tls\"\n[server]\nport = {port}\ntls_cert = \"{}\"\ntls_key = \"{}\"\nhttp_redirect_port = {redirect_port}\n{hsts}[auth]\nlogin_page = \"/login\"\n[data]\npath = \"{}\"\n",
        dir.join("cert.pem").display(),
        dir.join("key.pem").display(),
        dir.join("db.redb").display(),
    );
    std::fs::write(dir.join("lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("templates/login.html"), "<p>login</p>").unwrap();
    let program = lingot_web::load_program(&dir).unwrap();
    let tls = lingot_web::tls::Tls::new(program.config.tls.as_ref().unwrap()).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, false, None).unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let ports = lingot_web::Ports {
        main,
        redirect: Some(redirect),
    };
    let served = tls.clone();
    let server = tokio::spawn(async move {
        let stop = async move {
            let _ = stopped.await;
        };
        let _ = lingot_web::serve_with(app, ports, Some(served), stop, |_| false, Duration::from_secs(1)).await;
    });
    Served {
        dir,
        port,
        redirect: redirect_port,
        tls,
        stop: Some(stop),
        server,
    }
}

#[tokio::test]
async fn https_is_served_with_hsts_and_the_certificate_reloads_without_a_restart() {
    let s = start("serve", "").await;
    let (head, cert) = get_tls(s.port, "/login").await;
    assert!(head.starts_with("http/1.1 200"), "{head}");
    assert!(head.contains("strict-transport-security: max-age=31536000"), "{head}");
    assert_eq!(cert, der("test-only-a.crt"));

    // Rien n'a changé : pas de relecture.
    assert!(!s.tls.changed());
    // Une paire dont la clé ne va pas avec le certificat : refusée, l'ancien
    // reste servi.
    std::fs::copy(fixture("test-only-b.crt"), s.dir.join("cert.pem")).unwrap();
    assert!(s.tls.changed());
    let e = s.tls.reload().unwrap_err();
    assert!(e.contains("does not go with the certificate"), "{e}");
    assert!(
        !s.tls.changed(),
        "the refused pair is not read again until a file changes"
    );
    assert_eq!(get_tls(s.port, "/login").await.1, der("test-only-a.crt"));
    // La clé arrive : la nouvelle paire est servie aux connexions suivantes.
    std::fs::copy(fixture("test-only-b.key"), s.dir.join("key.pem")).unwrap();
    assert!(s.tls.changed());
    s.tls.reload().unwrap();
    let (head, cert) = get_tls(s.port, "/login").await;
    assert!(head.starts_with("http/1.1 200"), "{head}");
    assert_eq!(cert, der("test-only-b.crt"));
}

#[tokio::test]
async fn plain_http_on_the_tls_port_gets_no_page() {
    let s = start("plain", "hsts_max_age = 0\n").await;
    let got = get_plain(s.port, "GET /login HTTP/1.1\r\nhost: localhost\r\n\r\n").await;
    assert!(!got.contains("login"), "{got}");
    // Le serveur sert toujours ; sans HSTS (`hsts_max_age = 0`).
    let (head, _) = get_tls(s.port, "/login").await;
    assert!(head.starts_with("http/1.1 200"), "{head}");
    assert!(!head.contains("strict-transport-security"), "{head}");
}

#[tokio::test]
async fn the_redirect_port_sends_every_request_to_https() {
    let s = start("redirect", "").await;
    let got = get_plain(
        s.redirect,
        "POST /a/b?c=1 HTTP/1.1\r\nhost: example.com\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
    )
    .await;
    assert!(got.starts_with("HTTP/1.1 308"), "{got}");
    let location = format!("location: https://example.com:{}/a/b?c=1\r\n", s.port);
    assert!(got.to_ascii_lowercase().contains(&location), "{got}");
    // Sans `acme_webroot`, le défi ACME n'est pas servi.
    let got = get_plain(
        s.redirect,
        "GET /.well-known/acme-challenge/abc HTTP/1.1\r\nhost: example.com\r\nconnection: close\r\n\r\n",
    )
    .await;
    assert!(got.starts_with("HTTP/1.1 404"), "{got}");
}

/// Rapport n° 55 : un certificat expiré ne remplace pas le certificat
/// servi (m1) ; une clé remplacée par une FIFO ou un fichier énorme est
/// refusée sans bloquer le serveur (M1) ; du HTTP en clair sur le port TLS
/// reçoit un 400 lisible (m6).
#[tokio::test]
async fn rapport_55_an_expired_or_unreadable_pair_leaves_the_served_one() {
    let s = start("r55", "").await;
    std::fs::copy(fixture("test-only-expired.crt"), s.dir.join("cert.pem")).unwrap();
    std::fs::copy(fixture("test-only-expired.key"), s.dir.join("key.pem")).unwrap();
    let e = s.tls.reload().unwrap_err();
    assert!(e.contains("expired on 2020-02-01"), "{e}");
    assert_eq!(get_tls(s.port, "/login").await.1, der("test-only-a.crt"));

    // Une FIFO à la place de la clé : refusée aussitôt, sans l'ouvrir.
    std::fs::copy(fixture("test-only-b.crt"), s.dir.join("cert.pem")).unwrap();
    std::fs::remove_file(s.dir.join("key.pem")).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(s.dir.join("key.pem"))
        .status()
        .is_ok_and(|st| st.success());
    if made {
        let started = std::time::Instant::now();
        s.tls.reload_off_thread("SIGHUP").await;
        assert!(started.elapsed() < Duration::from_secs(2));
        let e = s.tls.reload().unwrap_err();
        assert!(e.contains("is not a regular file"), "{e}");
        assert_eq!(get_tls(s.port, "/login").await.1, der("test-only-a.crt"));
        std::fs::remove_file(s.dir.join("key.pem")).unwrap();
    }
    // Un fichier énorme : refusé sans être lu en entier.
    let big = std::fs::File::create(s.dir.join("key.pem")).unwrap();
    big.set_len(64 << 20).unwrap();
    let e = s.tls.reload().unwrap_err();
    assert!(e.contains("larger than 1024 KiB"), "{e}");
    assert_eq!(get_tls(s.port, "/login").await.1, der("test-only-a.crt"));

    let got = get_plain(s.port, "GET /login HTTP/1.1\r\nhost: localhost\r\n\r\n").await;
    assert!(got.starts_with("HTTP/1.1 400 Bad Request\r\n"), "{got}");
    assert!(got.contains("plain HTTP request"), "{got}");
    let (head, _) = get_tls(s.port, "/login").await;
    assert!(head.starts_with("http/1.1 200"), "{head}");
}

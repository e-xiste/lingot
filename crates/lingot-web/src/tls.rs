//! TLS servi par Lingot lui-même (9 décembre 2026), facultatif.
//!
//! Le cas recommandé reste un mandataire TLS devant Lingot (Caddy, un CDN) :
//! il obtient et renouvelle les certificats. `[server] tls_cert` et
//! `tls_key` font servir HTTPS directement, avec rustls (fournisseur `ring`,
//! déjà compilé pour les appels sortants : aucune crate de plus).
//!
//! Le certificat se recharge sans redémarrer : au signal SIGHUP, et quand la
//! date ou la taille d'un des deux fichiers change (relevées toutes les
//! `WATCH` secondes). Une paire illisible ou dont la clé ne va pas avec le
//! certificat est refusée : l'ancienne reste servie, et le refus est écrit.
//! Les connexions ouvertes gardent leur session ; les suivantes reçoivent le
//! nouveau certificat.
//!
//! Le port `http_redirect_port` répond à toute requête en clair par une
//! redirection 308 vers la même adresse en `https://` ; sous
//! `/.well-known/acme-challenge/`, il sert les fichiers de `acme_webroot`
//! (le `--webroot` de certbot), et rien d'autre.

use http_body_util::Full;
use hyper::body::Bytes;
use hyper::header::{self, HeaderValue};
use hyper::{Response, StatusCode};
use lingot_check::ir::TlsConfig;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::crypto::CryptoProvider;
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio_rustls::rustls::server::{ClientHello, ResolvesServerCert};
use tokio_rustls::rustls::sign::CertifiedKey;
use tokio_rustls::rustls::{ServerConfig, version};

/// Intervalle entre deux relevés des fichiers du certificat.
pub const WATCH: Duration = Duration::from_secs(10);

/// Délai laissé au client pour finir la poignée de main TLS.
pub const HANDSHAKE: Duration = Duration::from_secs(10);

/// Le certificat servi, remplaçable pendant la marche.
#[derive(Debug)]
struct Current(RwLock<Arc<CertifiedKey>>);

impl ResolvesServerCert for Current {
    fn resolve(&self, _hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(self.0.read().unwrap_or_else(|p| p.into_inner()).clone())
    }
}

/// Date de modification et taille d'un fichier : ce qui dit qu'il a changé.
type Stamp = Option<(SystemTime, u64)>;

fn stamp(path: &Path) -> Stamp {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// TLS d'un serveur : l'accepteur, le certificat courant et ses fichiers.
pub struct Tls {
    pub acceptor: TlsAcceptor,
    current: Arc<Current>,
    provider: Arc<CryptoProvider>,
    cert: PathBuf,
    key: PathBuf,
    stamps: Mutex<(Stamp, Stamp)>,
    /// `Strict-Transport-Security`, ou `None` (`hsts_max_age = 0`).
    pub hsts: Option<HeaderValue>,
}

/// Lit une paire PEM : la chaîne (le certificat du site d'abord) et la clé.
/// Refuse une clé qui ne va pas avec le certificat.
fn load(cert: &Path, key: &Path, provider: &CryptoProvider) -> Result<CertifiedKey, String> {
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(cert)
        .map_err(|e| format!("cannot read the certificate `{}`: {e}", cert.display()))?
        .collect::<Result<_, _>>()
        .map_err(|e| format!("cannot read the certificate `{}`: {e}", cert.display()))?;
    if chain.is_empty() {
        return Err(format!(
            "`{}` holds no certificate (`-----BEGIN CERTIFICATE-----`)",
            cert.display()
        ));
    }
    let der = PrivateKeyDer::from_pem_file(key)
        .map_err(|e| format!("cannot read the private key `{}`: {e}", key.display()))?;
    CertifiedKey::from_der(chain, der, provider).map_err(|e| {
        format!(
            "the private key `{}` does not go with the certificate `{}`: {e}",
            key.display(),
            cert.display()
        )
    })
}

impl Tls {
    /// Lit le certificat et prépare l'accepteur. Une erreur dit quoi corriger.
    pub fn new(config: &TlsConfig) -> Result<Arc<Tls>, String> {
        // `ring`, comme les appels sortants (`client.rs`) : déprécié par
        // rustls 0.23.48 faute d'échange de clés post-quantique ; l'autre
        // fournisseur (aws-lc-rs) exige cmake. Choix assumé, à revoir.
        #[allow(deprecated)]
        let provider = Arc::new(tokio_rustls::rustls::crypto::ring::default_provider());
        let (cert, key) = (PathBuf::from(&config.cert), PathBuf::from(&config.key));
        let stamps = (stamp(&cert), stamp(&key));
        let pair = load(&cert, &key, &provider).map_err(|e| {
            format!(
                "error[tls]: {e}\n  fix: give `[server] tls_cert` the certificate chain (`fullchain.pem`) and `tls_key` its private key (`privkey.pem`), both in PEM and readable by the server's account; or remove both keys and put a TLS proxy (Caddy) in front of Lingot"
            )
        })?;
        let current = Arc::new(Current(RwLock::new(Arc::new(pair))));
        let mut server = ServerConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&version::TLS13, &version::TLS12])
            .map_err(|e| format!("error[tls]: {e}"))?
            .with_no_client_auth()
            .with_cert_resolver(current.clone());
        // HTTP/1.1 seulement, comme le serveur.
        server.alpn_protocols = vec![b"http/1.1".to_vec()];
        // Reprise de session TLS 1.3 par ticket (clé tournante, en mémoire).
        if let Ok(t) = tokio_rustls::rustls::crypto::ring::Ticketer::new() {
            server.ticketer = t;
        }
        let hsts = (config.hsts_max_age > 0)
            .then(|| HeaderValue::from_str(&format!("max-age={}", config.hsts_max_age)).ok())
            .flatten();
        Ok(Arc::new(Tls {
            acceptor: TlsAcceptor::from(Arc::new(server)),
            current,
            provider,
            cert,
            key,
            stamps: Mutex::new(stamps),
            hsts,
        }))
    }

    /// Relit la paire de fichiers. Refusée, l'ancienne reste servie.
    pub fn reload(&self) -> Result<(), String> {
        let stamps = (stamp(&self.cert), stamp(&self.key));
        *self.stamps.lock().unwrap_or_else(|p| p.into_inner()) = stamps;
        let pair = load(&self.cert, &self.key, &self.provider)?;
        *self.current.0.write().unwrap_or_else(|p| p.into_inner()) = Arc::new(pair);
        Ok(())
    }

    /// Vrai si un des deux fichiers a changé depuis la dernière lecture.
    pub fn changed(&self) -> bool {
        let now = (stamp(&self.cert), stamp(&self.key));
        *self.stamps.lock().unwrap_or_else(|p| p.into_inner()) != now
    }

    /// Relit le certificat et dit pourquoi : `SIGHUP` ou un fichier changé.
    pub fn reload_saying(&self, why: &str) -> bool {
        match self.reload() {
            Ok(()) => {
                eprintln!("lingot: certificate reloaded ({why})");
                true
            }
            Err(e) => {
                eprintln!("lingot: certificate not reloaded ({why}), the previous one is still served: {e}");
                false
            }
        }
    }
}

/// Le nom d'hôte d'un en-tête `Host`, s'il est bien formé : lettres,
/// chiffres, `-` et `.`, ou une adresse IPv6 entre crochets ; le port est
/// retiré.
fn host_name(host: &str) -> Option<&str> {
    let name = if host.starts_with('[') {
        let end = host.find(']')?;
        let v6 = &host[..=end];
        v6[1..end]
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
            .then_some(v6)?
    } else {
        let name = host.split(':').next()?;
        (name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.'))
        .then_some(name)?
    };
    (!name.is_empty() && name.len() <= 253).then_some(name)
}

/// Une réponse courte, sans cache.
fn plain(status: StatusCode, body: &'static str) -> Response<Full<Bytes>> {
    let mut r = Response::new(Full::new(Bytes::from_static(body.as_bytes())));
    *r.status_mut() = status;
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

/// Réponse du port de redirection : 308 vers `https://<hôte>[:port]<cible>`,
/// ou le fichier de défi ACME demandé.
pub fn redirect<B>(req: &hyper::Request<B>, https_port: u16, webroot: Option<&Path>) -> Response<Full<Bytes>> {
    let path = req.uri().path();
    if let Some(token) = path.strip_prefix("/.well-known/acme-challenge/") {
        return challenge(webroot, token);
    }
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .and_then(host_name);
    let Some(host) = host else {
        return plain(StatusCode::BAD_REQUEST, "bad request: a `Host` header is needed\n");
    };
    let target = req.uri().path_and_query().map_or("/", |p| p.as_str());
    let location = if https_port == 443 {
        format!("https://{host}{target}")
    } else {
        format!("https://{host}:{https_port}{target}")
    };
    let Ok(location) = HeaderValue::from_str(&location) else {
        return plain(StatusCode::BAD_REQUEST, "bad request\n");
    };
    let mut r = plain(StatusCode::PERMANENT_REDIRECT, "");
    r.headers_mut().insert(header::LOCATION, location);
    r
}

/// Un fichier de défi HTTP-01 : nom en base64url (lettres, chiffres, `-`,
/// `_`), fichier ordinaire du dossier (jamais un lien), 4 Kio au plus.
fn challenge(webroot: Option<&Path>, token: &str) -> Response<Full<Bytes>> {
    let not_found = || plain(StatusCode::NOT_FOUND, "not found\n");
    let Some(root) = webroot else {
        return not_found();
    };
    let ok = (1..=256).contains(&token.len())
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !ok {
        return not_found();
    }
    let file = root.join(".well-known").join("acme-challenge").join(token);
    let regular = std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file() && m.len() <= 4096);
    match std::fs::read(&file) {
        Ok(body) if regular => {
            let mut r = Response::new(Full::new(Bytes::from(body)));
            r.headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain"));
            r.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            r
        }
        _ => not_found(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(host: Option<&str>, target: &str) -> hyper::Request<()> {
        let mut b = hyper::Request::builder().uri(target);
        if let Some(h) = host {
            b = b.header("host", h);
        }
        b.body(()).unwrap()
    }

    fn location(r: &Response<Full<Bytes>>) -> &str {
        r.headers().get("location").unwrap().to_str().unwrap()
    }

    #[test]
    fn plain_http_is_sent_to_the_same_address_in_https() {
        let r = redirect(&req(Some("example.com"), "/a/b?x=1"), 443, None);
        assert_eq!(r.status(), StatusCode::PERMANENT_REDIRECT);
        assert_eq!(location(&r), "https://example.com/a/b?x=1");
        let r = redirect(&req(Some("example.com:8080"), "/"), 8443, None);
        assert_eq!(location(&r), "https://example.com:8443/");
        let r = redirect(&req(Some("[::1]:80"), "/x"), 443, None);
        assert_eq!(location(&r), "https://[::1]/x");
    }

    #[test]
    fn a_strange_or_missing_host_is_refused() {
        for h in [
            None,
            Some(""),
            Some("evil.com/x"),
            Some("a b"),
            Some("[zz]"),
            Some("ex\"ample"),
        ] {
            let r = redirect(&req(h, "/"), 443, None);
            assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{h:?}");
        }
    }

    #[test]
    fn the_acme_challenge_is_read_from_the_webroot_and_nothing_else() {
        let root = std::env::temp_dir().join(format!("lingot-acme-{}", std::process::id()));
        let dir = root.join(".well-known").join("acme-challenge");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tok_EN-1"), "tok_EN-1.key").unwrap();
        std::fs::write(root.join("secret"), "no").unwrap();
        let get = |t: &str| redirect(&req(Some("example.com"), t), 443, Some(&root));
        let r = get("/.well-known/acme-challenge/tok_EN-1");
        assert_eq!(r.status(), StatusCode::OK);
        for t in [
            "/.well-known/acme-challenge/missing",
            "/.well-known/acme-challenge/..%2Fsecret",
            "/.well-known/acme-challenge/../../secret",
            "/.well-known/acme-challenge/",
        ] {
            assert_eq!(get(t).status(), StatusCode::NOT_FOUND, "{t}");
        }
        // Sans dossier : rien n'est servi.
        let r = redirect(
            &req(Some("example.com"), "/.well-known/acme-challenge/tok_EN-1"),
            443,
            None,
        );
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_or_mismatched_pair_is_refused_with_a_fix() {
        let config = TlsConfig {
            cert: "/nonexistent/cert.pem".into(),
            key: "/nonexistent/key.pem".into(),
            redirect_port: None,
            hsts_max_age: 0,
            acme_webroot: None,
        };
        let e = Tls::new(&config).err().unwrap();
        assert!(e.starts_with("error[tls]: cannot read the certificate"), "{e}");
        assert!(e.contains("fix:"), "{e}");
    }
}

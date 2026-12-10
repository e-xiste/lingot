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
//!
//! Rapport n° 55 : les deux fichiers ne sont lus que s'ils sont des fichiers
//! ordinaires d'au plus `PEM_MAX` (jamais une FIFO, un périphérique, un
//! dossier) ; le rechargement se fait hors des fils du serveur, borné à
//! `RELOAD_LIMIT`. Un certificat expiré ou pas encore valide n'en remplace
//! pas un autre ; au démarrage il est signalé, comme une échéance proche,
//! une clé lisible par d'autres comptes et un nom demandé (SNI) que le
//! certificat ne couvre pas.

use http_body_util::Full;
use hyper::body::Bytes;
use hyper::header::{self, HeaderValue};
use hyper::{Response, StatusCode};
use lingot_check::ir::TlsConfig;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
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

/// Taille maximale d'un fichier PEM lu (rapport n° 55, M1). Une chaîne
/// réelle fait moins de 10 Kio.
pub const PEM_MAX: u64 = 1 << 20;

/// Durée maximale d'un rechargement ; au-delà, l'ancien certificat reste
/// servi (un système de fichiers bloqué ne retient pas le serveur).
pub const RELOAD_LIMIT: Duration = Duration::from_secs(10);

/// Une échéance plus proche est signalée.
const SOON: i64 = 14 * 86_400;

/// Le certificat servi, remplaçable pendant la marche, et les noms qu'il
/// couvre.
#[derive(Debug)]
struct Current(RwLock<(Arc<CertifiedKey>, Vec<String>)>, AtomicBool);

impl ResolvesServerCert for Current {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let current = self.0.read().unwrap_or_else(|p| p.into_inner());
        // Un nom demandé que le certificat ne couvre pas : dit une fois par
        // certificat (rapport n° 55, m1). Sans SNI (une adresse IP), rien.
        if let Some(name) = hello.server_name()
            && !current.1.is_empty()
            && !current.1.iter().any(|n| covers(n, name))
            && !self.1.swap(true, Ordering::Relaxed)
        {
            eprintln!(
                "lingot: warning: a client asked for `{name}`, which the certificate does not cover (it covers {}); browsers will refuse it",
                current.1.join(", ")
            );
        }
        Some(current.0.clone())
    }
}

/// Vrai si le nom du certificat `pattern` (`*.example.com` compris) couvre
/// `name`.
fn covers(pattern: &str, name: &str) -> bool {
    let (p, n) = (pattern.to_ascii_lowercase(), name.to_ascii_lowercase());
    match p.strip_prefix("*.") {
        Some(base) => n
            .split_once('.')
            .is_some_and(|(first, rest)| !first.is_empty() && rest == base),
        None => p == n,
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
    /// Un rechargement est en cours.
    reloading: AtomicBool,
}

/// Dit ce que couvre une paire, et l'avertit d'une échéance passée, proche
/// ou à venir, et d'une clé lisible par d'autres comptes. Rend les noms du
/// certificat.
fn describe(pair: &CertifiedKey, key: &Path, when: &str) -> Vec<String> {
    let der = pair
        .end_entity_cert()
        .ok()
        .map(|c| c.as_ref().to_vec())
        .unwrap_or_default();
    let names = names_of(&der);
    if let Some((from, until)) = validity(&der) {
        let now = unix_now();
        if until < now {
            eprintln!(
                "lingot: warning: the certificate expired on {} ({when}); browsers refuse it: renew it, then send SIGHUP",
                day(until)
            );
        } else if from > now {
            eprintln!(
                "lingot: warning: the certificate is not valid before {} ({when}); browsers refuse it until then",
                day(from)
            );
        } else if until - now < SOON {
            eprintln!(
                "lingot: warning: the certificate expires on {}, in less than 14 days: renew it",
                day(until)
            );
        }
    }
    #[cfg(unix)]
    if let Ok(m) = std::fs::metadata(key) {
        use std::os::unix::fs::PermissionsExt;
        let mode = m.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            eprintln!(
                "lingot: warning: the private key `{}` can be read by other users of this system (mode {mode:o}); with it they can impersonate the site: run `chmod 600 {}`",
                key.display(),
                key.display()
            );
        }
    }
    #[cfg(not(unix))]
    let _ = key;
    names
}

// ---------------------------------------------------------------------------
// Lecture DER minimale du certificat : sa validité et ses noms (pas de
// dépendance pour cinquante lignes).

/// Un élément DER à `at` : son étiquette, le début et la fin de son contenu.
fn tlv(b: &[u8], at: usize) -> Option<(u8, usize, usize)> {
    let tag = *b.get(at)?;
    let first = *b.get(at + 1)? as usize;
    let (len, start) = if first < 0x80 {
        (first, at + 2)
    } else {
        let n = first & 0x7f;
        if n == 0 || n > 4 {
            return None;
        }
        let mut len = 0usize;
        for i in 0..n {
            len = (len << 8) | *b.get(at + 2 + i)? as usize;
        }
        (len, at + 2 + n)
    };
    let end = start.checked_add(len)?;
    (end <= b.len()).then_some((tag, start, end))
}

/// Les éléments du `TBSCertificate` : (étiquette, début, fin) de chacun.
fn tbs_items(der: &[u8]) -> Option<Vec<(u8, usize, usize)>> {
    let (_, cert, _) = tlv(der, 0)?;
    let (_, mut at, end) = tlv(der, cert)?;
    let mut items = Vec::new();
    while at < end {
        let (tag, s, e) = tlv(der, at)?;
        items.push((tag, s, e));
        at = e;
    }
    Some(items)
}

/// `notBefore` et `notAfter`, en secondes Unix.
fn validity(der: &[u8]) -> Option<(i64, i64)> {
    let items = tbs_items(der)?;
    // [0] version facultative, puis numéro, algorithme, émetteur, validité.
    let skip = usize::from(items.first()?.0 == 0xa0);
    let (_, s, _) = *items.get(skip + 3)?;
    let (t1, s1, e1) = tlv(der, s)?;
    let (t2, s2, e2) = tlv(der, e1)?;
    Some((time(t1, &der[s1..e1])?, time(t2, &der[s2..e2])?))
}

/// `UTCTime` (`YYMMDDHHMMSSZ`) ou `GeneralizedTime` (`YYYYMMDDHHMMSSZ`).
fn time(tag: u8, v: &[u8]) -> Option<i64> {
    let t = std::str::from_utf8(v).ok()?.strip_suffix('Z')?;
    let (year, rest) = match tag {
        0x17 if t.len() == 12 => {
            let y: i64 = t[..2].parse().ok()?;
            (if y < 50 { 2000 + y } else { 1900 + y }, &t[2..])
        }
        0x18 if t.len() == 14 => (t[..4].parse().ok()?, &t[4..]),
        _ => return None,
    };
    let n = |i: usize| rest.get(i..i + 2)?.parse::<i64>().ok();
    let (mo, d, h, mi, se) = (n(0)?, n(2)?, n(4)?, n(6)?, n(8)?);
    // Jours depuis le 1er janvier 1970 (algorithme de H. Hinnant).
    let y = if mo <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if mo > 2 { mo - 3 } else { mo + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + mi * 60 + se)
}

/// Les noms DNS de l'extension `subjectAltName`.
fn names_of(der: &[u8]) -> Vec<String> {
    const SAN: &[u8] = &[0x06, 0x03, 0x55, 0x1d, 0x11];
    let mut out = Vec::new();
    let Some(items) = tbs_items(der) else {
        return out;
    };
    // Les extensions : `[3]`, une suite d'extensions.
    let Some(&(_, s, _)) = items.iter().find(|i| i.0 == 0xa3) else {
        return out;
    };
    let Some((_, mut at, end)) = tlv(der, s) else {
        return out;
    };
    while at < end {
        let Some((_, es, ee)) = tlv(der, at) else { break };
        at = ee;
        if !der[es..ee].starts_with(SAN) {
            continue;
        }
        // OID, critique facultatif, puis l'OCTET STRING.
        let mut i = es + SAN.len();
        while let Some((tag, vs, ve)) = tlv(der, i) {
            i = ve;
            if tag != 0x04 {
                continue;
            }
            let Some((_, mut g, gend)) = tlv(der, vs) else { break };
            while g < gend {
                let Some((gt, gs, ge)) = tlv(der, g) else { break };
                if gt == 0x82
                    && let Ok(n) = std::str::from_utf8(&der[gs..ge])
                {
                    out.push(n.to_string());
                }
                g = ge;
            }
            break;
        }
    }
    out
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// `AAAA-MM-JJ` d'un instant Unix.
fn day(t: i64) -> String {
    let days = t.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Lit un fichier PEM : un fichier ordinaire (le lien est suivi, comme
/// `live/` de certbot) d'au plus `PEM_MAX`. Une FIFO, un périphérique ou un
/// dossier est refusé avant d'être ouvert, et revérifié sur le descripteur.
fn read_pem(path: &Path, what: &str) -> Result<Vec<u8>, String> {
    let cannot = |e: &dyn std::fmt::Display| format!("cannot read the {what} `{}`: {e}", path.display());
    let not_file = || {
        format!(
            "the {what} `{}` is not a regular file (a FIFO, a device or a folder); give the PEM file itself",
            path.display()
        )
    };
    let too_big = || {
        format!(
            "the {what} `{}` is larger than {} KiB; a PEM certificate chain or key takes a few KiB",
            path.display(),
            PEM_MAX / 1024
        )
    };
    let meta = std::fs::metadata(path).map_err(|e| cannot(&e))?;
    if !meta.is_file() {
        return Err(not_file());
    }
    if meta.len() > PEM_MAX {
        return Err(too_big());
    }
    let file = std::fs::File::open(path).map_err(|e| cannot(&e))?;
    if !file.metadata().map_err(|e| cannot(&e))?.is_file() {
        return Err(not_file());
    }
    let mut bytes = Vec::new();
    file.take(PEM_MAX + 1).read_to_end(&mut bytes).map_err(|e| cannot(&e))?;
    if bytes.len() as u64 > PEM_MAX {
        return Err(too_big());
    }
    Ok(bytes)
}

/// Une erreur de lecture PEM, dite en clair (rapport n° 55, m3).
fn pem_why(e: &tokio_rustls::rustls::pki_types::pem::Error) -> String {
    use tokio_rustls::rustls::pki_types::pem::Error;
    match e {
        Error::MissingSectionEnd { end_marker } => format!(
            "the file is cut or damaged: a `-----BEGIN` block has no `-----END {}-----` line",
            String::from_utf8_lossy(end_marker)
        ),
        Error::IllegalSectionStart { .. } => "a `-----BEGIN` line is malformed".into(),
        Error::Base64Decode(_) => "the text between `-----BEGIN` and `-----END` is not valid base64".into(),
        Error::NoItemsFound => "it holds no PEM block of the expected kind".into(),
        other => other.to_string(),
    }
}

/// Lit une paire PEM : la chaîne (le certificat du site d'abord) et la clé.
/// Refuse une clé illisible, ou qui ne va pas avec le certificat.
fn load(cert: &Path, key: &Path, provider: &CryptoProvider) -> Result<CertifiedKey, String> {
    let bytes = read_pem(cert, "certificate")?;
    let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(&bytes)
        .collect::<Result<_, _>>()
        .map_err(|e| format!("cannot read the certificate `{}`: {}", cert.display(), pem_why(&e)))?;
    if chain.is_empty() {
        return Err(format!(
            "`{}` holds no certificate (`-----BEGIN CERTIFICATE-----`)",
            cert.display()
        ));
    }
    let bytes = read_pem(key, "private key")?;
    let der = PrivateKeyDer::from_pem_slice(&bytes)
        .map_err(|e| format!("cannot read the private key `{}`: {}", key.display(), pem_why(&e)))?;
    let signing = provider.key_provider.load_private_key(der).map_err(|_| {
        format!(
            "the private key `{}` cannot be used: rustls takes RSA keys of 2048 bits or more, ECDSA keys on P-256 or P-384, and Ed25519 keys",
            key.display()
        )
    })?;
    let pair = CertifiedKey::new(chain, signing);
    pair.keys_match().map_err(|_| {
        format!(
            "the private key `{}` does not go with the certificate `{}`: they are not a pair (check that both come from the same issuance)",
            key.display(),
            cert.display()
        )
    })?;
    Ok(pair)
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
        // Au démarrage, rien n'est refusé : on dit seulement (rapport n° 55,
        // m1, m2).
        let names = describe(&pair, &key, "starting");
        let current = Arc::new(Current(RwLock::new((Arc::new(pair), names)), AtomicBool::new(false)));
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
            reloading: AtomicBool::new(false),
        }))
    }

    /// Relit la paire de fichiers. Refusée (illisible, clé d'une autre
    /// paire, certificat expiré ou pas encore valide), l'ancienne reste
    /// servie.
    pub fn reload(&self) -> Result<(), String> {
        let stamps = (stamp(&self.cert), stamp(&self.key));
        *self.stamps.lock().unwrap_or_else(|p| p.into_inner()) = stamps;
        let pair = load(&self.cert, &self.key, &self.provider)?;
        if let Some((from, until)) = pair.end_entity_cert().ok().and_then(|c| validity(c)) {
            let now = unix_now();
            if until < now {
                return Err(format!(
                    "the certificate `{}` expired on {}",
                    self.cert.display(),
                    day(until)
                ));
            }
            if from > now {
                return Err(format!(
                    "the certificate `{}` is not valid before {}",
                    self.cert.display(),
                    day(from)
                ));
            }
        }
        let names = describe(&pair, &self.key, "reloaded");
        *self.current.0.write().unwrap_or_else(|p| p.into_inner()) = (Arc::new(pair), names);
        self.current.1.store(false, Ordering::Relaxed);
        Ok(())
    }

    /// Recharge hors des fils du serveur, `RELOAD_LIMIT` au plus ; un seul
    /// rechargement à la fois (un précédent encore bloqué fait passer
    /// celui-ci).
    pub async fn reload_off_thread(self: &Arc<Self>, why: &'static str) {
        if self.reloading.swap(true, Ordering::SeqCst) {
            eprintln!(
                "lingot: certificate not reloaded ({why}): a previous reload is still reading the files; the previous certificate is still served"
            );
            return;
        }
        let tls = self.clone();
        let job = tokio::task::spawn_blocking(move || {
            tls.reload_saying(why);
            tls.reloading.store(false, Ordering::SeqCst);
        });
        if tokio::time::timeout(RELOAD_LIMIT, job).await.is_err() {
            eprintln!(
                "lingot: certificate not reloaded ({why}): reading the files took more than {} s; the previous certificate is still served",
                RELOAD_LIMIT.as_secs()
            );
        }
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
    // Le port, s'il y en a un : des chiffres seulement.
    let port_ok = |p: &str| p.is_empty() || (p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()));
    let name = if host.starts_with('[') {
        let end = host.find(']')?;
        let v6 = &host[..=end];
        // Après `]`, rien, ou `:<port>` (rapport n° 55, m4 : `[::1]evil`).
        let rest = &host[end + 1..];
        if !(rest.is_empty() || rest.strip_prefix(':').is_some_and(port_ok)) {
            return None;
        }
        v6[1..end]
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
            .then_some(v6)?
    } else {
        let (name, port) = host.split_once(':').unwrap_or((host, ""));
        if !port_ok(port) {
            return None;
        }
        // Des étiquettes DNS : non vides, sans `-` au bord (un point final
        // est admis).
        let labels = name.strip_suffix('.').unwrap_or(name);
        let good = labels.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        });
        good.then_some(name)?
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
        if req.method() != hyper::Method::GET && req.method() != hyper::Method::HEAD {
            let mut r = plain(StatusCode::METHOD_NOT_ALLOWED, "method not allowed\n");
            r.headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
            return r;
        }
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
    // La forme astérisque (`OPTIONS *`) n'est pas une adresse : `/`.
    let target = match req.uri().path_and_query().map(|p| p.as_str()) {
        None | Some("*") => "/",
        Some(t) => t,
    };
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
/// `_`), fichier ordinaire du dossier (jamais un lien, ni lui ni les
/// dossiers `.well-known` et `acme-challenge`), 4 Kio au plus. Le fichier
/// ouvert est revérifié sur son descripteur : un lien mis à sa place entre
/// la vérification et la lecture n'est pas suivi (rapport n° 55, m5).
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
    let well_known = root.join(".well-known");
    let dir = well_known.join("acme-challenge");
    let real_dir = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    if !real_dir(&well_known) || !real_dir(&dir) {
        return not_found();
    }
    let file = dir.join(token);
    let Ok(before) = std::fs::symlink_metadata(&file) else {
        return not_found();
    };
    if !before.is_file() || before.len() > 4096 {
        return not_found();
    }
    let read = std::fs::File::open(&file).and_then(|f| {
        let opened = f.metadata()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if (opened.dev(), opened.ino()) != (before.dev(), before.ino()) {
                return Err(std::io::Error::other("replaced"));
            }
        }
        if !opened.is_file() {
            return Err(std::io::Error::other("not a file"));
        }
        let mut body = Vec::new();
        f.take(4097).read_to_end(&mut body)?;
        Ok(body)
    });
    match read {
        Ok(body) if body.len() <= 4096 => {
            let mut r = Response::new(Full::new(Bytes::from(body)));
            let h = r.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain"));
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
            r
        }
        _ => not_found(),
    }
}

/// Réponse à une requête HTTP en clair reçue sur le port TLS (rapport
/// n° 55, m6) : un 400 lisible au lieu d'une alerte TLS de 7 octets.
pub const PLAIN_ON_TLS: &[u8] = b"HTTP/1.1 400 Bad Request\r\ncontent-type: text/plain; charset=utf-8\r\ncache-control: no-store\r\nconnection: close\r\ncontent-length: 61\r\n\r\nThis port speaks HTTPS: a plain HTTP request was sent to it.\n";

/// Vrai si le premier octet reçu sur le port TLS commence une requête HTTP
/// en clair (une lettre majuscule : `GET`, `POST`...) ; un ClientHello
/// commence par 0x16.
pub fn looks_like_plain_http(first: u8) -> bool {
    first.is_ascii_uppercase()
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

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lingot-tls-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Rapport n° 55, M1 : ni FIFO, ni dossier, ni fichier énorme ; rien
    /// n'est ouvert avant d'être vu comme un fichier ordinaire.
    #[test]
    fn pem_files_are_small_regular_files() {
        let dir = scratch("pem");
        let e = read_pem(&dir, "certificate").unwrap_err();
        assert!(e.contains("is not a regular file"), "{e}");
        let fifo = dir.join("fifo");
        let made = std::process::Command::new("mkfifo").arg(&fifo).status();
        if made.is_ok_and(|s| s.success()) {
            let started = std::time::Instant::now();
            let e = read_pem(&fifo, "private key").unwrap_err();
            assert!(e.contains("private key") && e.contains("is not a regular file"), "{e}");
            assert!(started.elapsed() < Duration::from_secs(1));
        }
        let big = dir.join("big.pem");
        std::fs::write(&big, vec![b'a'; PEM_MAX as usize + 1]).unwrap();
        let e = read_pem(&big, "certificate").unwrap_err();
        assert!(e.contains("larger than 1024 KiB"), "{e}");
        // m3 : un PEM coupé est dit en clair, pas en octets décimaux.
        let cut = dir.join("cut.pem");
        std::fs::write(&cut, "-----BEGIN CERTIFICATE-----\nMIIB\n").unwrap();
        #[allow(deprecated)]
        let provider = tokio_rustls::rustls::crypto::ring::default_provider();
        let e = load(&cut, &cut, &provider).unwrap_err();
        assert!(
            e.contains("the file is cut or damaged") && e.contains("-----END CERTIFICATE-----"),
            "{e}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_validity_and_the_names_are_read_from_the_certificate() {
        let pem = include_bytes!("../tests/tls/test-only-a.crt");
        let der = CertificateDer::pem_slice_iter(pem).next().unwrap().unwrap();
        let (from, until) = validity(der.as_ref()).unwrap();
        assert_eq!((day(from), day(until)), ("2026-12-09".into(), "2126-11-15".into()));
        assert_eq!(from % 86_400, 19 * 3600 + 28 * 60 + 32);
        assert_eq!(names_of(der.as_ref()), vec!["localhost".to_string()]);
        let pem = include_bytes!("../tests/tls/test-only-expired.crt");
        let der = CertificateDer::pem_slice_iter(pem).next().unwrap().unwrap();
        let (from, until) = validity(der.as_ref()).unwrap();
        assert_eq!((day(from), day(until)), ("2020-01-01".into(), "2020-02-01".into()));
        assert_eq!(validity(b"\x30\x03\x02\x01"), None);
        assert!(covers("*.example.com", "a.Example.com"));
        assert!(!covers("*.example.com", "example.com"));
        assert!(!covers("*.example.com", "a.b.example.com"));
        assert!(covers("localhost", "LOCALHOST"));
    }

    /// Rapport n° 55, m4 : un nom qui n'est pas un nom DNS ni une adresse,
    /// ou suivi d'autre chose qu'un port, reçoit 400 ; `OPTIONS *` va à `/`.
    #[test]
    fn only_dns_names_and_addresses_are_redirected() {
        for h in [
            "[::1]evil",
            "..",
            "-",
            "a..b",
            "-a.com",
            "a-.com",
            "example.com:x",
            "example.com:99999999",
        ] {
            let r = redirect(&req(Some(h), "/p"), 443, None);
            assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{h}");
        }
        for (h, to) in [
            ("[::1]:8080", "https://[::1]/p"),
            ("example.com.", "https://example.com./p"),
            ("a-b.example.com:80", "https://a-b.example.com/p"),
        ] {
            assert_eq!(location(&redirect(&req(Some(h), "/p"), 443, None)), to, "{h}");
        }
        let star = hyper::Request::builder()
            .method("OPTIONS")
            .uri("*")
            .header("host", "localhost")
            .body(())
            .unwrap();
        assert_eq!(location(&redirect(&star, 8443, None)), "https://localhost:8443/");
    }

    /// Rapport n° 55, m5 : `nosniff`, GET et HEAD seulement, et aucun lien
    /// suivi, pas même un dossier intermédiaire.
    #[test]
    fn the_acme_challenge_is_plain_text_read_only_and_never_through_a_link() {
        let root = scratch("acme2");
        let dir = root.join(".well-known").join("acme-challenge");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tok"), "<script>x</script>").unwrap();
        let get = |root: &Path, method: &str| {
            let r = hyper::Request::builder()
                .method(method)
                .uri("/.well-known/acme-challenge/tok")
                .header("host", "example.com")
                .body(())
                .unwrap();
            redirect(&r, 443, Some(root))
        };
        let r = get(&root, "GET");
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers().get("x-content-type-options").unwrap(), "nosniff");
        assert_eq!(get(&root, "HEAD").status(), StatusCode::OK);
        let r = get(&root, "POST");
        assert_eq!(r.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(r.headers().get("allow").unwrap(), "GET, HEAD");
        // `.well-known` est un lien vers un autre dossier : rien n'est servi.
        #[cfg(unix)]
        {
            let other = scratch("acme2-link");
            std::os::unix::fs::symlink(root.join(".well-known"), other.join(".well-known")).unwrap();
            assert_eq!(get(&other, "GET").status(), StatusCode::NOT_FOUND);
            let _ = std::fs::remove_dir_all(&other);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn plain_http_on_the_tls_port_gets_a_whole_400() {
        let text = std::str::from_utf8(PLAIN_ON_TLS).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        assert!(head.starts_with("HTTP/1.1 400 Bad Request\r\n"));
        assert!(head.ends_with(&format!("content-length: {}", body.len())), "{head}");
        assert!(looks_like_plain_http(b'G') && looks_like_plain_http(b'P'));
        assert!(!looks_like_plain_http(0x16));
    }
}

//! Magasin d'objets compatible S3 (10 décembre 2026) : Scaleway Object
//! Storage, Cloudflare R2, MinIO.
//!
//! Un client HTTP/1.1 bloquant, écrit à la main, et la signature AWS SigV4
//! (HMAC-SHA-256 de `ring`, déjà compilé pour TLS) : pas de SDK. Adressage
//! par chemin (`/<seau>/<clé>`), une connexion par requête, TLS vérifié
//! contre les racines embarquées (`webpki-roots`) ; `http://` seulement vers
//! la machine locale (MinIO d'essai), comme un effet.
//!
//! Les clés d'objets sont `<préfixe><2 chiffres>/<empreinte>` : elles ne
//! dérivent que de l'empreinte du contenu. Le serveur **relaie** chaque
//! lecture (la règle de la vue est jugée à chaque requête) : aucune URL du
//! seau, signée ou non, ne part vers un navigateur.

use lingot_check::ir::S3Config;
use lingot_store::objects::{ObjectRead, ObjectStore, Sha, hex};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio_rustls::rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

/// Délai d'établissement d'une connexion.
const CONNECT: Duration = Duration::from_secs(10);
/// Délai sans octet reçu ou envoyé sur une connexion établie.
const IDLE: Duration = Duration::from_secs(30);
/// En-têtes d'une réponse, au plus.
const HEAD_MAX: usize = 64 * 1024;
/// Corps d'une réponse lue en entier (erreur, liste), au plus.
const SMALL_BODY_MAX: usize = 4 << 20;

/// Empreinte SHA-256 d'un corps vide.
const EMPTY_SHA: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// Un seau S3 et ses deux clés.
pub struct S3Objects {
    cfg: S3Config,
    access: String,
    secret: String,
    spool: PathBuf,
}

trait Conn: Read + Write + Send {}
impl<T: Read + Write + Send> Conn for T {}

fn tls_config() -> Option<Arc<ClientConfig>> {
    static CONFIG: OnceLock<Option<Arc<ClientConfig>>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let roots = RootCertStore {
                roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
            };
            // Même fournisseur que le client des effets (voir `client.rs`).
            #[allow(deprecated)]
            let provider = Arc::new(tokio_rustls::rustls::crypto::ring::default_provider());
            let config = ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .ok()?
                .with_root_certificates(roots)
                .with_no_client_auth();
            Some(Arc::new(config))
        })
        .clone()
}

/// Encode un segment de chemin ou une valeur de requête comme SigV4 le
/// veut : tout sauf `A-Z a-z 0-9 - _ . ~` (et `/` si `slash`).
fn uri_encode(s: &str, slash: bool, out: &mut String) {
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') || (slash && b == b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
}

fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    let k = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
    ring::hmac::sign(&k, data).as_ref().to_vec()
}

fn sha_hex(data: &[u8]) -> String {
    let d = ring::digest::digest(&ring::digest::SHA256, data);
    let mut a = [0u8; 32];
    a.copy_from_slice(d.as_ref());
    hex(&a)
}

/// L'instant d'une requête : `YYYYMMDDTHHMMSSZ`.
fn amz_date(micros: i64) -> String {
    lingot_store::backup::stamp(micros)
}

/// Une réponse : statut, en-têtes (noms en minuscules), et la connexion
/// pour lire le corps.
struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Body,
}

/// Le corps d'une réponse, borné par sa longueur ou découpé (`chunked`).
struct Body {
    conn: BufReader<Box<dyn Conn>>,
    left: Option<u64>,
    chunked: bool,
    chunk_left: u64,
    done: bool,
}

impl Read for Body {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.done || buf.is_empty() {
            return Ok(0);
        }
        if self.chunked {
            if self.chunk_left == 0 {
                let mut line = String::new();
                self.conn.read_line(&mut line)?;
                if line.trim().is_empty() {
                    line.clear();
                    self.conn.read_line(&mut line)?;
                }
                let size = line.trim().split(';').next().unwrap_or("");
                let n = u64::from_str_radix(size, 16).map_err(|_| io::Error::other("malformed chunk"))?;
                if n == 0 {
                    self.done = true;
                    return Ok(0);
                }
                self.chunk_left = n;
            }
            let want = buf.len().min(self.chunk_left as usize);
            let n = self.conn.read(&mut buf[..want])?;
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "truncated body"));
            }
            self.chunk_left -= n as u64;
            if self.chunk_left == 0 {
                let mut crlf = [0u8; 2];
                self.conn.read_exact(&mut crlf)?;
            }
            return Ok(n);
        }
        let want = match self.left {
            Some(0) => {
                self.done = true;
                return Ok(0);
            }
            Some(l) => buf.len().min(l as usize),
            None => buf.len(),
        };
        let n = self.conn.read(&mut buf[..want])?;
        if n == 0 {
            if self.left.is_some() {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "truncated body"));
            }
            self.done = true;
        }
        if let Some(l) = self.left.as_mut() {
            *l -= n as u64;
        }
        Ok(n)
    }
}

impl Response {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// Le corps entier, borné.
    fn text(mut self) -> io::Result<String> {
        let mut out = Vec::new();
        (&mut self.body).take(SMALL_BODY_MAX as u64).read_to_end(&mut out)?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
}

/// Le code d'une erreur S3 (`<Code>NoSuchKey</Code>`), pour les messages.
fn error_code(body: &str) -> String {
    xml_values(body, "Code").into_iter().next().unwrap_or_default()
}

/// Les valeurs de chaque `<tag>...</tag>` d'un document, entités XML
/// décodées. Assez pour `ListObjectsV2` et les erreurs : ni attributs ni
/// espaces de noms dans ces balises.
fn xml_values(doc: &str, tag: &str) -> Vec<String> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = doc[at..].find(&open) {
        let start = at + i + open.len();
        let Some(j) = doc[start..].find(&close) else { break };
        let raw = &doc[start..start + j];
        out.push(
            raw.replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&apos;", "'")
                .replace("&amp;", "&"),
        );
        at = start + j + close.len();
    }
    out
}

impl S3Objects {
    /// Le seau de `cfg`, avec les valeurs des deux secrets. `spool` : dossier
    /// local des fichiers en cours de réception.
    pub fn new(cfg: S3Config, access: String, secret: String, spool: PathBuf) -> S3Objects {
        S3Objects {
            cfg,
            access,
            secret,
            spool,
        }
    }

    fn key(&self, sha: &Sha) -> String {
        let h = hex(sha);
        format!("{}{}/{}", self.cfg.prefix, &h[..2], h)
    }

    fn host_header(&self) -> String {
        let default = if self.cfg.https { 443 } else { 80 };
        let host = if self.cfg.host.contains(':') {
            format!("[{}]", self.cfg.host)
        } else {
            self.cfg.host.clone()
        };
        if self.cfg.port == default {
            host
        } else {
            format!("{host}:{}", self.cfg.port)
        }
    }

    fn connect(&self) -> io::Result<Box<dyn Conn>> {
        let addrs = (self.cfg.host.as_str(), self.cfg.port).to_socket_addrs()?;
        let mut last = io::Error::other("no address");
        for addr in addrs {
            match TcpStream::connect_timeout(&addr, CONNECT) {
                Ok(tcp) => {
                    tcp.set_read_timeout(Some(IDLE))?;
                    tcp.set_write_timeout(Some(IDLE))?;
                    tcp.set_nodelay(true)?;
                    if !self.cfg.https {
                        return Ok(Box::new(tcp));
                    }
                    let config = tls_config().ok_or_else(|| io::Error::other("TLS is not available"))?;
                    let name = tokio_rustls::rustls::pki_types::ServerName::try_from(self.cfg.host.clone())
                        .map_err(|_| io::Error::other("invalid host name"))?;
                    let conn = ClientConnection::new(config, name).map_err(io::Error::other)?;
                    return Ok(Box::new(StreamOwned::new(conn, tcp)));
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Envoie une requête signée et lit les en-têtes de la réponse.
    /// `query` : paires déjà triées par clé. `payload` : empreinte du corps
    /// (hexadécimal) ; `body` : le corps et sa longueur.
    fn send(
        &self,
        method: &str,
        key: Option<&str>,
        query: &[(&str, String)],
        extra: &[(&str, String)],
        payload: &str,
        body: Option<(&mut dyn Read, u64)>,
    ) -> io::Result<Response> {
        let mut path = String::from("/");
        uri_encode(&self.cfg.bucket, false, &mut path);
        if let Some(k) = key {
            path.push('/');
            uri_encode(k, true, &mut path);
        }
        let mut qs = String::new();
        for (i, (k, v)) in query.iter().enumerate() {
            if i > 0 {
                qs.push('&');
            }
            uri_encode(k, false, &mut qs);
            qs.push('=');
            uri_encode(v, false, &mut qs);
        }
        let now = lingot_store::value::now_micros();
        let date = amz_date(now);
        let day = &date[..8];
        let host = self.host_header();
        let mut headers: Vec<(String, String)> = vec![
            ("host".into(), host.clone()),
            ("x-amz-content-sha256".into(), payload.to_string()),
            ("x-amz-date".into(), date.clone()),
        ];
        for (k, v) in extra {
            headers.push((k.to_ascii_lowercase(), v.trim().to_string()));
        }
        headers.sort();
        let signed: Vec<&str> = headers.iter().map(|(k, _)| k.as_str()).collect();
        let signed = signed.join(";");
        let mut canonical = format!("{method}\n{path}\n{qs}\n");
        for (k, v) in &headers {
            canonical.push_str(&format!("{k}:{v}\n"));
        }
        canonical.push_str(&format!("\n{signed}\n{payload}"));
        let scope = format!("{day}/{}/s3/aws4_request", self.cfg.region);
        let to_sign = format!("AWS4-HMAC-SHA256\n{date}\n{scope}\n{}", sha_hex(canonical.as_bytes()));
        let k_date = hmac(format!("AWS4{}", self.secret).as_bytes(), day.as_bytes());
        let k_region = hmac(&k_date, self.cfg.region.as_bytes());
        let k_service = hmac(&k_region, b"s3");
        let k_signing = hmac(&k_service, b"aws4_request");
        let signature = hmac(&k_signing, to_sign.as_bytes());
        let mut sig = String::with_capacity(64);
        for b in signature {
            sig.push_str(&format!("{b:02x}"));
        }
        let auth = format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={sig}",
            self.access
        );
        let target = if qs.is_empty() { path } else { format!("{path}?{qs}") };
        let mut head = format!("{method} {target} HTTP/1.1\r\n");
        for (k, v) in &headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str(&format!("authorization: {auth}\r\nconnection: close\r\n"));
        let mut conn = self.connect()?;
        match body {
            Some((rd, len)) => {
                head.push_str(&format!("content-length: {len}\r\n\r\n"));
                conn.write_all(head.as_bytes())?;
                let copied = io::copy(&mut rd.take(len), &mut conn)?;
                if copied != len {
                    return Err(io::Error::other("the object is shorter than announced"));
                }
            }
            None => {
                head.push_str(if method == "PUT" {
                    "content-length: 0\r\n\r\n"
                } else {
                    "\r\n"
                });
                conn.write_all(head.as_bytes())?;
            }
        }
        conn.flush()?;
        let mut reader = BufReader::with_capacity(1 << 16, conn);
        let mut raw = Vec::new();
        loop {
            let n = reader.read_until(b'\n', &mut raw)?;
            if n == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "no answer from the S3 endpoint",
                ));
            }
            if raw.ends_with(b"\r\n\r\n") || raw == b"\r\n" {
                break;
            }
            if raw.len() > HEAD_MAX {
                return Err(io::Error::other("the S3 answer headers are too long"));
            }
        }
        let text = String::from_utf8_lossy(&raw);
        let mut lines = text.split("\r\n");
        let status = lines
            .next()
            .and_then(|l| l.split(' ').nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| io::Error::other("malformed S3 answer"))?;
        let mut hs = Vec::new();
        for l in lines {
            if let Some((k, v)) = l.split_once(':') {
                hs.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
            }
        }
        let chunked = hs
            .iter()
            .any(|(k, v)| k == "transfer-encoding" && v.to_ascii_lowercase().contains("chunked"));
        let left = if method == "HEAD" || status == 204 || status == 304 {
            Some(0)
        } else {
            hs.iter()
                .find(|(k, _)| k == "content-length")
                .and_then(|(_, v)| v.parse::<u64>().ok())
        };
        Ok(Response {
            status,
            headers: hs,
            body: Body {
                conn: reader,
                left,
                chunked,
                chunk_left: 0,
                done: false,
            },
        })
    }

    fn failed(&self, what: &str, r: Response) -> io::Error {
        let status = r.status;
        let code = r.text().map(|t| error_code(&t)).unwrap_or_default();
        let kind = if status == 404 {
            io::ErrorKind::NotFound
        } else {
            io::ErrorKind::Other
        };
        io::Error::new(
            kind,
            format!(
                "S3 {what} answered {status}{}",
                if code.is_empty() {
                    String::new()
                } else {
                    format!(" ({code})")
                }
            ),
        )
    }

    fn put_reader(&self, sha: &Sha, size: u64, rd: &mut dyn Read) -> io::Result<()> {
        // Un objet de même empreinte est déjà là : rien à envoyer.
        if self.size(sha)? == Some(size) {
            return Ok(());
        }
        let key = self.key(sha);
        let r = self.send("PUT", Some(&key), &[], &[], &hex(sha), Some((rd, size)))?;
        if !(200..300).contains(&r.status) {
            return Err(self.failed("PUT", r));
        }
        Ok(())
    }

    /// Crée le seau (essais contre un MinIO local) ; un seau qui existe
    /// déjà et appartient à ces clés n'est pas une erreur.
    pub fn create_bucket(&self) -> io::Result<()> {
        let r = self.send("PUT", None, &[], &[], EMPTY_SHA, None)?;
        if (200..300).contains(&r.status) {
            return Ok(());
        }
        let status = r.status;
        let text = r.text()?;
        if status == 409 && error_code(&text) == "BucketAlreadyOwnedByYou" {
            return Ok(());
        }
        Err(io::Error::other(format!(
            "S3 create bucket answered {status} ({})",
            error_code(&text)
        )))
    }
}

impl ObjectStore for S3Objects {
    fn kind(&self) -> &'static str {
        "s3"
    }

    fn describe(&self) -> String {
        format!("bucket `{}` at `{}`", self.cfg.bucket, self.cfg.endpoint)
    }

    fn spool_dir(&self) -> &Path {
        &self.spool
    }

    fn put_spooled(&self, sha: &Sha, size: u64, spool: &Path) -> io::Result<()> {
        let mut f = std::fs::File::open(spool)?;
        self.put_reader(sha, size, &mut f)
    }

    fn put_bytes(&self, sha: &Sha, bytes: &[u8]) -> io::Result<()> {
        let mut rd = bytes;
        self.put_reader(sha, bytes.len() as u64, &mut rd)
    }

    fn read(&self, sha: &Sha, start: u64, len: u64) -> io::Result<ObjectRead> {
        if len == 0 {
            return Ok(Box::new(io::empty()));
        }
        let key = self.key(sha);
        let range = [("range", format!("bytes={start}-{}", start + len - 1))];
        let r = self.send("GET", Some(&key), &[], &range, EMPTY_SHA, None)?;
        if !(r.status == 200 || r.status == 206) {
            return Err(self.failed("GET", r));
        }
        // Un serveur qui ignore `Range` rend tout l'objet : sauter le début.
        let mut body = r.body;
        if r.status == 200 && start > 0 {
            io::copy(&mut (&mut body).take(start), &mut io::sink())?;
        }
        Ok(Box::new(body.take(len)))
    }

    fn size(&self, sha: &Sha) -> io::Result<Option<u64>> {
        let key = self.key(sha);
        let r = self.send("HEAD", Some(&key), &[], &[], EMPTY_SHA, None)?;
        match r.status {
            200 => Ok(r.header("content-length").and_then(|v| v.parse().ok())),
            404 => Ok(None),
            _ => Err(self.failed("HEAD", r)),
        }
    }

    fn delete(&self, sha: &Sha) -> io::Result<()> {
        let key = self.key(sha);
        let r = self.send("DELETE", Some(&key), &[], &[], EMPTY_SHA, None)?;
        if r.status == 404 || (200..300).contains(&r.status) {
            return Ok(());
        }
        Err(self.failed("DELETE", r))
    }

    fn list(&self, f: &mut dyn FnMut(Sha, i64) -> bool) -> io::Result<()> {
        let mut token: Option<String> = None;
        loop {
            let mut q: Vec<(&str, String)> = Vec::new();
            if let Some(t) = &token {
                q.push(("continuation-token", t.clone()));
            }
            q.push(("list-type", "2".into()));
            if !self.cfg.prefix.is_empty() {
                q.push(("prefix", self.cfg.prefix.clone()));
            }
            let r = self.send("GET", None, &q, &[], EMPTY_SHA, None)?;
            if r.status != 200 {
                return Err(self.failed("ListObjectsV2", r));
            }
            let doc = r.text()?;
            for item in xml_values(&doc, "Contents") {
                let key = xml_values(&item, "Key").into_iter().next().unwrap_or_default();
                let at = xml_values(&item, "LastModified")
                    .into_iter()
                    .next()
                    .and_then(|t| lingot_store::value::parse_timestamp(&t))
                    .unwrap_or(0);
                let Some(rest) = key.strip_prefix(self.cfg.prefix.as_str()) else {
                    continue;
                };
                let name = rest.rsplit('/').next().unwrap_or("");
                if let Some(sha) = lingot_store::objects::parse_hex(name).filter(|s| self.key(s) == key)
                    && !f(sha, at)
                {
                    return Ok(());
                }
            }
            let more = xml_values(&doc, "IsTruncated").first().is_some_and(|v| v == "true");
            token = xml_values(&doc, "NextContinuationToken").into_iter().next();
            if !more || token.is_none() {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L'exemple de la documentation d'AWS (« Signature Calculations for the
    /// Authorization Header », GET Object avec `Range`), recalculé pièce par
    /// pièce : la clé dérivée et la signature attendue.
    #[test]
    fn the_signing_key_follows_sigv4() {
        let secret = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
        let k_date = hmac(format!("AWS4{secret}").as_bytes(), b"20130524");
        let k_region = hmac(&k_date, b"us-east-1");
        let k_service = hmac(&k_region, b"s3");
        let k_signing = hmac(&k_service, b"aws4_request");
        let canonical = "GET\n/test.txt\n\nhost:examplebucket.s3.amazonaws.com\nrange:bytes=0-9\nx-amz-content-sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\nx-amz-date:20130524T000000Z\n\nhost;range;x-amz-content-sha256;x-amz-date\ne3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let to_sign = format!(
            "AWS4-HMAC-SHA256\n20130524T000000Z\n20130524/us-east-1/s3/aws4_request\n{}",
            sha_hex(canonical.as_bytes())
        );
        let sig: String = hmac(&k_signing, to_sign.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(sig, "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41");
    }

    #[test]
    fn keys_and_values_are_encoded_as_sigv4_wants() {
        let mut s = String::new();
        uri_encode("a b/c~d+é", false, &mut s);
        assert_eq!(s, "a%20b%2Fc~d%2B%C3%A9");
        let mut s = String::new();
        uri_encode("app/ab/cd", true, &mut s);
        assert_eq!(s, "app/ab/cd");
    }

    #[test]
    fn list_answers_are_read() {
        let doc = "<ListBucketResult><IsTruncated>true</IsTruncated><Contents><Key>a/b&amp;c</Key><LastModified>2026-12-10T10:00:00.000Z</LastModified></Contents><NextContinuationToken>x&lt;y</NextContinuationToken></ListBucketResult>";
        assert_eq!(xml_values(doc, "Key"), ["a/b&c"]);
        assert_eq!(xml_values(doc, "NextContinuationToken"), ["x<y"]);
        assert_eq!(error_code("<Error><Code>NoSuchKey</Code></Error>"), "NoSuchKey");
    }
}

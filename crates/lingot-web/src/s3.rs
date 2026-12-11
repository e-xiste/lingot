//! Magasin d'objets compatible S3 : Scaleway Object Storage, Cloudflare R2,
//! MinIO, AWS S3, et Google Cloud Storage par son interface compatible.
//!
//! Refonte du 10 décembre 2026. La signature AWS SigV4 et la lecture des
//! réponses XML sont celles de `rusty-s3`, une bibliothèque éprouvée qui ne
//! fait aucune entrée-sortie : elle signe une adresse, que ce module envoie
//! avec hyper, le client HTTP que Lingot emploie déjà (TLS vérifié contre
//! les racines embarquées, fournisseur `ring`). Le client écrit à la main
//! (lecture des en-têtes ligne par ligne, corps découpés, SigV4) a disparu,
//! et avec lui le rapport n° 59, m9.
//!
//! Deux usages :
//!
//! - **Le serveur parle au seau** (`ObjectStore`) : envoi relayé d'un
//!   formulaire sans JavaScript, images réduites, contrôle, export,
//!   ramasse-miettes. Les appels sont bloquants pour l'appelant et tournent
//!   sur deux fils propres à ce magasin ; chaque attente a un délai.
//! - **Le navigateur parle au seau** (`Direct`) : une adresse signée de
//!   courte durée pour lire un objet, une autre pour en envoyer un. Signer
//!   n'appelle pas le seau.
//!
//! Clés : `<préfixe><2 chiffres>/<64 chiffres>` pour un objet, qui ne dérive
//! que de son identifiant ; `<préfixe>tmp/<32 chiffres>` pour un envoi direct
//! en attente de confirmation. Adressage par chemin (`/<seau>/<clé>`) ;
//! `http://` seulement vers la machine locale (MinIO d'essai).

use hyper::body::{Body as _, Bytes, Frame, Incoming};
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use lingot_check::ir::S3Config;
use lingot_store::objects::{ADOPT_HEAD, Adopted, Direct, ObjectRead, ObjectStore, PendingId, Sha, hex};
use rusty_s3::actions::ListObjectsV2;
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};
use std::future::Future;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::rustls::{ClientConfig, RootCertStore};

/// Délai d'établissement d'une connexion (nom, TCP, TLS).
const CONNECT: Duration = Duration::from_secs(10);
/// Délai sans progrès sur une connexion établie : aucun octet envoyé ni
/// reçu. Un seau qui ne répond plus rend une erreur nommée, pas un fil tenu.
const IDLE: Duration = Duration::from_secs(30);
/// Corps d'une réponse lue en entier (erreur, liste, copie), au plus.
const SMALL_BODY_MAX: usize = 4 << 20;
/// Morceau d'un fichier envoyé au seau.
const CHUNK: usize = 256 * 1024;
/// Essais d'un appel qui échoue sans réponse ou par une panne passagère
/// du seau (500, 502, 503, 504).
const ATTEMPTS: u32 = 3;
/// Validité de la signature d'un appel du serveur lui-même.
const OWN_CALL: Duration = Duration::from_secs(300);

/// Un seau S3 et ses deux clés.
pub struct S3Objects {
    inner: Arc<Inner>,
    spool: PathBuf,
    origin: String,
    ttl: u64,
    /// Les fils des appels au seau, créés au premier appel.
    rt: Mutex<Option<tokio::runtime::Runtime>>,
    handle: OnceLock<tokio::runtime::Handle>,
}

struct Inner {
    cfg: S3Config,
    bucket: Bucket,
    cred: Credentials,
    tls: OnceLock<Option<TlsConnector>>,
}

/// Le corps d'une requête.
#[derive(Clone)]
enum Out {
    Empty,
    Bytes(Bytes),
    /// Un fichier local et sa taille, envoyé en flux.
    File(PathBuf, u64),
}

/// Corps de requête alimenté par un canal.
struct Chan {
    rx: tokio::sync::mpsc::Receiver<io::Result<Bytes>>,
    len: u64,
    progress: Arc<Progress>,
}

impl hyper::body::Body for Chan {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
        let polled = self.rx.poll_recv(cx);
        if polled.is_ready() {
            self.progress.touch();
        }
        polled.map(|o| o.map(|r| r.map(Frame::data)))
    }

    fn is_end_stream(&self) -> bool {
        self.len == 0
    }

    fn size_hint(&self) -> hyper::body::SizeHint {
        hyper::body::SizeHint::with_exact(self.len)
    }
}

/// L'instant du dernier progrès d'un échange.
struct Progress {
    start: Instant,
    last_ms: AtomicU64,
}

impl Progress {
    fn new() -> Arc<Progress> {
        Arc::new(Progress {
            start: Instant::now(),
            last_ms: AtomicU64::new(0),
        })
    }

    fn touch(&self) {
        self.last_ms
            .store(self.start.elapsed().as_millis() as u64, Ordering::Relaxed);
    }

    fn idle(&self) -> Duration {
        self.start
            .elapsed()
            .saturating_sub(Duration::from_millis(self.last_ms.load(Ordering::Relaxed)))
    }
}

fn timed_out(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        format!("{what}: no answer for {} s", IDLE.as_secs()),
    )
}

/// Le code d'une erreur S3 (`<Code>NoSuchKey</Code>`), pour les messages :
/// lettres et chiffres seulement, jamais le reste du corps.
fn error_code(body: &str) -> String {
    body.split_once("<Code>")
        .and_then(|(_, rest)| rest.split_once("</Code>"))
        .map(|(code, _)| code.chars().filter(|c| c.is_ascii_alphanumeric()).take(64).collect())
        .unwrap_or_default()
}

impl Inner {
    fn key(&self, sha: &Sha) -> String {
        let h = hex(sha);
        format!("{}{}/{}", self.cfg.prefix, &h[..2], h)
    }

    fn pending_prefix(&self) -> String {
        format!("{}tmp/", self.cfg.prefix)
    }

    fn pending_key(&self, id: &PendingId) -> String {
        let mut name = String::with_capacity(32);
        for b in id {
            name.push_str(&format!("{b:02x}"));
        }
        format!("{}{name}", self.pending_prefix())
    }

    fn describe(&self) -> String {
        format!("bucket `{}` at `{}`", self.cfg.bucket, self.cfg.endpoint)
    }

    /// Une erreur qui nomme l'opération et le seau (rapport n° 59, m8) :
    /// jamais une clé, jamais une adresse signée.
    fn fault(&self, op: &str, e: io::Error) -> io::Error {
        io::Error::new(e.kind(), format!("S3 {op} failed on {}: {e}", self.describe()))
    }

    fn tls(&self) -> Option<&TlsConnector> {
        self.tls
            .get_or_init(|| {
                let roots = RootCertStore {
                    roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
                };
                // Même fournisseur que le client des effets (voir `client.rs`).
                #[allow(deprecated)]
                let provider = Arc::new(tokio_rustls::rustls::crypto::ring::default_provider());
                let mut config = ClientConfig::builder_with_provider(provider)
                    .with_safe_default_protocol_versions()
                    .ok()?
                    .with_root_certificates(roots)
                    .with_no_client_auth();
                config.alpn_protocols = vec![b"http/1.1".to_vec()];
                Some(TlsConnector::from(Arc::new(config)))
            })
            .as_ref()
    }

    /// Envoie une requête à l'adresse signée `url` et rend la réponse, son
    /// corps pas encore lu. Une connexion par requête.
    async fn exchange(
        &self,
        method: &'static str,
        url: &str,
        headers: &[(&'static str, String)],
        body: Out,
    ) -> io::Result<Response<Incoming>> {
        let uri: hyper::Uri = url.parse().map_err(|_| io::Error::other("malformed address"))?;
        let authority = uri.authority().map(|a| a.as_str().to_string()).unwrap_or_default();
        let target = uri.path_and_query().map(|p| p.as_str()).unwrap_or("/").to_string();
        let progress = Progress::new();
        let (tx, rx) = tokio::sync::mpsc::channel::<io::Result<Bytes>>(2);
        let len = match body {
            Out::Empty => {
                drop(tx);
                0
            }
            Out::Bytes(b) => {
                let n = b.len() as u64;
                let _ = tx.try_send(Ok(b));
                drop(tx);
                n
            }
            Out::File(path, len) => {
                // Le fichier est lu sur un fil bloquant, un morceau d'avance.
                tokio::task::spawn_blocking(move || {
                    let mut f = match std::fs::File::open(&path) {
                        Ok(f) => f,
                        Err(e) => {
                            let _ = tx.blocking_send(Err(e));
                            return;
                        }
                    };
                    let mut left = len;
                    while left > 0 {
                        let mut buf = vec![0u8; CHUNK.min(left as usize)];
                        match f.read(&mut buf) {
                            Ok(0) => {
                                let _ = tx.blocking_send(Err(io::Error::other("the file is shorter than announced")));
                                return;
                            }
                            Ok(n) => {
                                buf.truncate(n);
                                left -= n as u64;
                                if tx.blocking_send(Ok(Bytes::from(buf))).is_err() {
                                    return;
                                }
                            }
                            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                            Err(e) => {
                                let _ = tx.blocking_send(Err(e));
                                return;
                            }
                        }
                    }
                });
                len
            }
        };
        let mut req = Request::builder().method(method).uri(target).header("host", authority);
        if method == "PUT" || len > 0 {
            req = req.header("content-length", len);
        }
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        let req = req
            .body(Chan {
                rx,
                len,
                progress: progress.clone(),
            })
            .map_err(|_| io::Error::other("malformed request"))?;
        let connect = async {
            let tcp = TcpStream::connect((self.cfg.host.as_str(), self.cfg.port)).await?;
            tcp.set_nodelay(true)?;
            if !self.cfg.https {
                let (tx, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tcp))
                    .await
                    .map_err(io::Error::other)?;
                return Ok::<_, io::Error>((tx, tokio::spawn(async move { conn.await.is_ok() })));
            }
            let tls = self.tls().ok_or_else(|| io::Error::other("TLS is not available"))?;
            let name =
                ServerName::try_from(self.cfg.host.clone()).map_err(|_| io::Error::other("invalid host name"))?;
            let stream = tls.connect(name, tcp).await?;
            let (tx, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
                .await
                .map_err(io::Error::other)?;
            Ok((tx, tokio::spawn(async move { conn.await.is_ok() })))
        };
        let (mut sender, _conn) = tokio::time::timeout(CONNECT, connect).await.map_err(|_| {
            io::Error::new(
                io::ErrorKind::TimedOut,
                format!("no connection after {} s", CONNECT.as_secs()),
            )
        })??;
        progress.touch();
        let sent = sender.send_request(req);
        tokio::pin!(sent);
        // Le corps d'un gros envoi peut durer : seul le silence est borné.
        loop {
            tokio::select! {
                r = &mut sent => return r.map_err(io::Error::other),
                _ = tokio::time::sleep(Duration::from_secs(1)) => {
                    if progress.idle() >= IDLE {
                        return Err(timed_out("the bucket stopped answering"));
                    }
                }
            }
        }
    }

    /// `exchange`, réessayé quand le seau n'a pas répondu ou a répondu une
    /// panne passagère.
    async fn call(
        &self,
        op: &'static str,
        method: &'static str,
        url: &str,
        headers: &[(&'static str, String)],
        body: Out,
    ) -> io::Result<Response<Incoming>> {
        let mut attempt = 1;
        loop {
            let r = self.exchange(method, url, headers, body.clone()).await;
            let retry = match &r {
                Ok(resp) => matches!(resp.status().as_u16(), 500 | 502 | 503 | 504),
                Err(_) => true,
            };
            if !retry || attempt >= ATTEMPTS {
                return r.map_err(|e| self.fault(op, e));
            }
            tokio::time::sleep(Duration::from_millis(200 * u64::from(attempt) * u64::from(attempt))).await;
            attempt += 1;
        }
    }

    /// Le corps entier d'une petite réponse, borné.
    async fn text(&self, op: &'static str, resp: Response<Incoming>) -> io::Result<String> {
        let mut body = resp.into_body();
        let mut out: Vec<u8> = Vec::new();
        while let Some(chunk) = next_chunk(&mut body).await.map_err(|e| self.fault(op, e))? {
            if out.len() + chunk.len() > SMALL_BODY_MAX {
                return Err(self.fault(op, io::Error::other("the answer is too long")));
            }
            out.extend_from_slice(&chunk);
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    /// L'erreur d'une réponse refusée : le statut et le code S3.
    async fn refused(&self, op: &'static str, resp: Response<Incoming>) -> io::Error {
        let status = resp.status().as_u16();
        let code = self.text(op, resp).await.map(|t| error_code(&t)).unwrap_or_default();
        let kind = if status == 404 {
            io::ErrorKind::NotFound
        } else {
            io::ErrorKind::Other
        };
        let code = if code.is_empty() {
            String::new()
        } else {
            format!(" ({code})")
        };
        self.fault(op, io::Error::new(kind, format!("the bucket answered {status}{code}")))
    }

    async fn put(&self, key: &str, body: Out) -> io::Result<()> {
        let url = self.bucket.put_object(Some(&self.cred), key).sign(OWN_CALL);
        let resp = self.call("PUT", "PUT", url.as_str(), &[], body).await?;
        if !resp.status().is_success() {
            return Err(self.refused("PUT", resp).await);
        }
        Ok(())
    }

    async fn size(&self, key: &str) -> io::Result<Option<u64>> {
        let url = self.bucket.head_object(Some(&self.cred), key).sign(OWN_CALL);
        let resp = self.call("HEAD", "HEAD", url.as_str(), &[], Out::Empty).await?;
        match resp.status().as_u16() {
            200 => Ok(resp
                .headers()
                .get("content-length")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok())),
            404 => Ok(None),
            _ => Err(self.refused("HEAD", resp).await),
        }
    }

    async fn delete(&self, key: &str) -> io::Result<()> {
        let url = self.bucket.delete_object(Some(&self.cred), key).sign(OWN_CALL);
        let resp = self.call("DELETE", "DELETE", url.as_str(), &[], Out::Empty).await?;
        if resp.status().as_u16() == 404 || resp.status().is_success() {
            return Ok(());
        }
        Err(self.refused("DELETE", resp).await)
    }

    /// Ouvre la lecture de `len` octets à partir de `start`. La réponse doit
    /// porter exactement cette plage (rapport n° 59, m9).
    async fn open(&self, key: &str, start: u64, len: u64) -> io::Result<Incoming> {
        let url = self.bucket.get_object(Some(&self.cred), key).sign(OWN_CALL);
        let last = start + len - 1;
        let range = [("range", format!("bytes={start}-{last}"))];
        let resp = self.call("GET", "GET", url.as_str(), &range, Out::Empty).await?;
        if resp.status().as_u16() != 206 {
            return Err(if resp.status().is_success() {
                self.fault("GET", io::Error::other("the bucket ignored the requested range"))
            } else {
                self.refused("GET", resp).await
            });
        }
        let want = format!("bytes {start}-{last}/");
        let given = resp.headers().get("content-range").and_then(|v| v.to_str().ok());
        if !given.is_some_and(|g| g.starts_with(&want)) {
            return Err(self.fault(
                "GET",
                io::Error::other("the bucket answered another range than the one requested"),
            ));
        }
        Ok(resp.into_body())
    }

    /// Chaque clé sous `prefix` et l'instant de sa dernière écriture.
    async fn list(&self, prefix: &str) -> io::Result<Vec<(String, i64, u64)>> {
        let mut out = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut action = self.bucket.list_objects_v2(Some(&self.cred));
            if !prefix.is_empty() {
                action.with_prefix(prefix.to_string());
            }
            if let Some(t) = token.take() {
                action.with_continuation_token(t);
            }
            let url = action.sign(OWN_CALL);
            let resp = self.call("list", "GET", url.as_str(), &[], Out::Empty).await?;
            if resp.status().as_u16() != 200 {
                return Err(self.refused("list", resp).await);
            }
            let doc = self.text("list", resp).await?;
            let page = ListObjectsV2::parse_response(&doc)
                .map_err(|_| self.fault("list", io::Error::other("the answer is not a list of objects")))?;
            for c in page.contents {
                let at = c
                    .last_modified
                    .as_deref()
                    .and_then(lingot_store::value::parse_timestamp)
                    .unwrap_or(0);
                out.push((c.key, at, c.size.unwrap_or(0)));
            }
            match page.next_continuation_token {
                Some(t) if !t.is_empty() => token = Some(t),
                _ => return Ok(out),
            }
        }
    }

    /// Copie `from` sous `to`, dans le seau : les octets ne sortent pas.
    /// `false` : `from` n'existe pas.
    async fn copy(&self, from: &str, to: &str) -> io::Result<bool> {
        // Les clés de Lingot ne portent que des caractères sans encodage
        // (préfixe contrôlé par E0130, chiffres hexadécimaux).
        let source = format!("/{}/{from}", self.cfg.bucket);
        let mut action = self.bucket.put_object(Some(&self.cred), to);
        action.headers_mut().insert("x-amz-copy-source", source.clone());
        let url = action.sign(OWN_CALL);
        let headers = [("x-amz-copy-source", source)];
        let resp = self.call("copy", "PUT", url.as_str(), &headers, Out::Empty).await?;
        if resp.status().as_u16() == 404 {
            return Ok(false);
        }
        if !resp.status().is_success() {
            return Err(self.refused("copy", resp).await);
        }
        // Une copie peut répondre 200 puis une erreur dans son corps.
        let doc = self.text("copy", resp).await?;
        if doc.contains("<Error>") {
            let code = error_code(&doc);
            if code == "NoSuchKey" {
                return Ok(false);
            }
            return Err(self.fault(
                "copy",
                io::Error::other(format!("the bucket answered an error ({code})")),
            ));
        }
        Ok(true)
    }
}

/// Le morceau suivant d'un corps de réponse ; `None` à la fin.
async fn next_chunk(body: &mut Incoming) -> io::Result<Option<Bytes>> {
    loop {
        let frame = std::future::poll_fn(|cx| Pin::new(&mut *body).poll_frame(cx));
        match tokio::time::timeout(IDLE, frame).await {
            Err(_) => return Err(timed_out("the bucket stopped sending")),
            Ok(None) => return Ok(None),
            Ok(Some(Err(e))) => return Err(io::Error::other(e)),
            Ok(Some(Ok(f))) => {
                if let Ok(data) = f.into_data()
                    && !data.is_empty()
                {
                    return Ok(Some(data));
                }
            }
        }
    }
}

/// La lecture d'un objet du seau, pour un appelant bloquant.
struct S3Read {
    handle: tokio::runtime::Handle,
    body: Option<Incoming>,
    buf: Bytes,
    left: u64,
    what: String,
}

impl Read for S3Read {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 || out.is_empty() {
            return Ok(0);
        }
        if self.buf.is_empty() {
            let Some(mut body) = self.body.take() else {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, self.what.clone()));
            };
            let (chunk, body) = run_on(&self.handle, async move {
                let chunk = next_chunk(&mut body).await;
                (chunk, body)
            })?;
            match chunk {
                Ok(Some(c)) => {
                    self.buf = c;
                    self.body = Some(body);
                }
                Ok(None) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        format!("{}: the object is shorter than its size", self.what),
                    ));
                }
                Err(e) => return Err(io::Error::new(e.kind(), format!("{}: {e}", self.what))),
            }
        }
        let n = out.len().min(self.buf.len()).min(self.left as usize);
        out[..n].copy_from_slice(&self.buf.split_to(n));
        self.left -= n as u64;
        Ok(n)
    }
}

/// Mène `fut` à son terme sur les fils du magasin et attend son résultat :
/// sûr depuis n'importe quel fil, y compris un fil asynchrone du serveur
/// (qu'il occupe alors le temps de l'appel, comme une lecture de disque).
fn run_on<T: Send + 'static>(
    handle: &tokio::runtime::Handle,
    fut: impl Future<Output = T> + Send + 'static,
) -> io::Result<T> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    handle.spawn(async move {
        let _ = tx.send(fut.await);
    });
    rx.recv().map_err(|_| io::Error::other("the storage task stopped"))
}

impl S3Objects {
    /// Le seau de `cfg`, avec les valeurs des deux secrets. `spool` : dossier
    /// local des fichiers en cours de réception.
    pub fn new(cfg: S3Config, access: String, secret: String, spool: PathBuf) -> S3Objects {
        // `cfg` vient de `lingot check` (E0130) : l'adresse est une URL
        // `http(s)://hôte[:port]` sans chemin. Bâtie à la main (essais),
        // une adresse impossible retombe sur la machine locale, où rien ne
        // répond : l'erreur vient au premier appel, nommée.
        let origin = cfg.origin();
        let bucket = origin
            .parse()
            .ok()
            .and_then(|url| Bucket::new(url, UrlStyle::Path, cfg.bucket.clone(), cfg.region.clone()).ok())
            .or_else(|| {
                "http://localhost:9"
                    .parse()
                    .ok()
                    .and_then(|url| Bucket::new(url, UrlStyle::Path, "invalid", "invalid").ok())
            });
        let Some(bucket) = bucket else {
            unreachable!("a literal local address is a valid bucket address")
        };
        S3Objects {
            inner: Arc::new(Inner {
                cfg,
                bucket,
                cred: Credentials::new(access, secret),
                tls: OnceLock::new(),
            }),
            spool,
            origin,
            ttl: lingot_check::ir::SIGNED_URL_DEFAULT,
            rt: Mutex::new(None),
            handle: OnceLock::new(),
        }
    }

    /// Durée de validité des adresses signées (`[storage]
    /// signed_url_seconds`).
    pub fn with_ttl(mut self, seconds: u64) -> S3Objects {
        self.ttl = seconds.clamp(1, lingot_check::ir::SIGNED_URL_MAX);
        self
    }

    fn handle(&self) -> io::Result<&tokio::runtime::Handle> {
        if let Some(h) = self.handle.get() {
            return Ok(h);
        }
        let mut slot = self.rt.lock().unwrap_or_else(|p| p.into_inner());
        if slot.is_none() {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .max_blocking_threads(8)
                .thread_name("lingot-s3")
                .enable_io()
                .enable_time()
                .build()?;
            let _ = self.handle.set(rt.handle().clone());
            *slot = Some(rt);
        }
        self.handle
            .get()
            .ok_or_else(|| io::Error::other("the storage runtime is missing"))
    }

    /// Mène un appel au seau à son terme, pour un appelant bloquant.
    fn run<T, F, Fut>(&self, f: F) -> io::Result<T>
    where
        T: Send + 'static,
        F: FnOnce(Arc<Inner>) -> Fut,
        Fut: Future<Output = io::Result<T>> + Send + 'static,
    {
        run_on(self.handle()?, f(self.inner.clone()))?
    }

    /// Crée le seau (essais contre un MinIO local) ; un seau qui existe
    /// déjà et appartient à ces clés n'est pas une erreur.
    pub fn create_bucket(&self) -> io::Result<()> {
        self.run(|s| async move {
            let url = s.bucket.create_bucket(&s.cred).sign(OWN_CALL);
            let resp = s.call("create bucket", "PUT", url.as_str(), &[], Out::Empty).await?;
            if resp.status().is_success() {
                return Ok(());
            }
            let status = resp.status().as_u16();
            let code = error_code(&s.text("create bucket", resp).await?);
            if status == 409 && code == "BucketAlreadyOwnedByYou" {
                return Ok(());
            }
            Err(s.fault(
                "create bucket",
                io::Error::other(format!("the bucket answered {status} ({code})")),
            ))
        })
    }
}

impl Drop for S3Objects {
    /// Les fils du magasin s'arrêtent sans attendre : lâcher le magasin
    /// depuis un fil asynchrone ne bloque pas.
    fn drop(&mut self) {
        if let Some(rt) = self.rt.lock().unwrap_or_else(|p| p.into_inner()).take() {
            rt.shutdown_background();
        }
    }
}

impl ObjectStore for S3Objects {
    fn kind(&self) -> &'static str {
        "s3"
    }

    fn describe(&self) -> String {
        self.inner.describe()
    }

    fn spool_dir(&self) -> &Path {
        &self.spool
    }

    /// Toujours envoyé, même si un objet de ce nom est là : un objet abîmé
    /// dans le seau est réparé par un nouvel envoi du même contenu, comme
    /// sur le disque (rapport n° 59, m2).
    fn put_spooled(&self, sha: &Sha, size: u64, spool: &Path) -> io::Result<()> {
        let (key, path) = (self.inner.key(sha), spool.to_path_buf());
        self.run(|s| async move { s.put(&key, Out::File(path, size)).await })
    }

    fn put_bytes(&self, sha: &Sha, bytes: &[u8]) -> io::Result<()> {
        let (key, body) = (self.inner.key(sha), Bytes::copy_from_slice(bytes));
        self.run(|s| async move { s.put(&key, Out::Bytes(body)).await })
    }

    fn read(&self, sha: &Sha, start: u64, len: u64) -> io::Result<ObjectRead> {
        if len == 0 {
            return Ok(Box::new(io::empty()));
        }
        let key = self.inner.key(sha);
        let body = self.run(|s| async move { s.open(&key, start, len).await })?;
        Ok(Box::new(S3Read {
            handle: self.handle()?.clone(),
            body: Some(body),
            buf: Bytes::new(),
            left: len,
            what: format!("S3 GET failed on {}", self.inner.describe()),
        }))
    }

    fn size(&self, sha: &Sha) -> io::Result<Option<u64>> {
        let key = self.inner.key(sha);
        self.run(|s| async move { s.size(&key).await })
    }

    fn delete(&self, sha: &Sha) -> io::Result<()> {
        let key = self.inner.key(sha);
        self.run(|s| async move { s.delete(&key).await })
    }

    fn list(&self, f: &mut dyn FnMut(Sha, i64) -> bool) -> io::Result<()> {
        let prefix = self.inner.cfg.prefix.clone();
        let all = self.run(|s| async move { s.list(&prefix).await })?;
        for (key, at, _) in all {
            let Some(rest) = key.strip_prefix(self.inner.cfg.prefix.as_str()) else {
                continue;
            };
            let name = rest.rsplit('/').next().unwrap_or("");
            if let Some(sha) = lingot_store::objects::parse_hex(name).filter(|s| self.inner.key(s) == key)
                && !f(sha, at)
            {
                return Ok(());
            }
        }
        Ok(())
    }

    fn direct(&self) -> Option<&dyn Direct> {
        Some(self)
    }
}

impl Direct for S3Objects {
    fn origin(&self) -> &str {
        &self.origin
    }

    fn ttl(&self) -> u64 {
        self.ttl
    }

    fn get_url(&self, sha: &Sha, content_type: &str, disposition: &str, cache: &str, now: i64) -> String {
        let key = self.inner.key(sha);
        let mut action = self.inner.bucket.get_object(Some(&self.inner.cred), &key);
        let q = action.query_mut();
        q.insert("response-content-type", content_type.to_string());
        q.insert("response-content-disposition", disposition.to_string());
        q.insert("response-cache-control", cache.to_string());
        // Signée à un instant ramené à la demi-durée : la même adresse pour
        // les demandes d'une même fenêtre (le navigateur reconnaît ce qu'il
        // a en cache), valable encore entre la moitié et la totalité de la
        // durée, jamais plus.
        let window = (self.ttl / 2).max(1) as i64;
        let at = now - now.rem_euclid(window);
        let ttl = Duration::from_secs(self.ttl);
        match jiff::Timestamp::from_second(at) {
            Ok(t) => action.sign_with_time(ttl, &t),
            Err(_) => action.sign(ttl),
        }
        .to_string()
    }

    fn put_url(&self, id: &PendingId, size: u64) -> String {
        let key = self.inner.pending_key(id);
        let mut action = self.inner.bucket.put_object(Some(&self.inner.cred), &key);
        // La taille et le type font partie de la signature : le seau refuse
        // tout autre envoi que celui qui a été admis.
        let h = action.headers_mut();
        h.insert("content-length", size.to_string());
        h.insert("content-type", "application/octet-stream");
        action.sign(Duration::from_secs(self.put_ttl())).to_string()
    }

    fn put_ttl(&self) -> u64 {
        self.ttl.min(UPLOAD_URL_SECONDS)
    }

    fn adopt(&self, id: &PendingId, sha: &Sha) -> io::Result<Option<Adopted>> {
        let (from, to) = (self.inner.pending_key(id), self.inner.key(sha));
        self.run(|s| async move {
            if !s.copy(&from, &to).await? {
                return Ok(None);
            }
            // La vérité se lit sur la copie : plus aucune adresse signée ne
            // peut la modifier.
            let Some(size) = s.size(&to).await? else {
                return Err(s.fault("copy", io::Error::other("the copied object is missing")));
            };
            let mut head = Vec::new();
            if size > 0 {
                let mut body = s.open(&to, 0, ADOPT_HEAD.min(size)).await?;
                while let Some(c) = next_chunk(&mut body).await.map_err(|e| s.fault("GET", e))? {
                    head.extend_from_slice(&c);
                    if head.len() as u64 >= ADOPT_HEAD {
                        break;
                    }
                }
                head.truncate(ADOPT_HEAD as usize);
            }
            // L'attente qui resterait est prise par le ramasse-miettes.
            let _ = s.delete(&from).await;
            Ok(Some(Adopted { size, head }))
        })
    }

    fn drop_pending(&self, id: &PendingId) -> io::Result<()> {
        let key = self.inner.pending_key(id);
        self.run(|s| async move { s.delete(&key).await })
    }

    fn sweep_pending(&self, keep: &dyn Fn(&PendingId) -> bool) -> io::Result<u64> {
        let prefix = self.inner.pending_prefix();
        let listed = {
            let prefix = prefix.clone();
            self.run(|s| async move { s.list(&prefix).await })?
        };
        let gone: Vec<String> = listed
            .into_iter()
            .filter(|(key, _, _)| pending_id(&prefix, key).is_some_and(|id| !keep(&id)))
            .map(|(key, _, _)| key)
            .collect();
        let n = gone.len() as u64;
        self.run(|s| async move {
            for key in gone {
                s.delete(&key).await?;
            }
            Ok(())
        })?;
        Ok(n)
    }

    fn pending_usage(&self) -> io::Result<(u64, u64)> {
        let prefix = self.inner.pending_prefix();
        let listed = {
            let prefix = prefix.clone();
            self.run(|s| async move { s.list(&prefix).await })?
        };
        Ok(listed
            .iter()
            .filter(|(key, _, _)| pending_id(&prefix, key).is_some())
            .fold((0, 0), |(n, b), (_, _, size)| (n + 1, b + size)))
    }
}

/// Durée d'une adresse d'envoi, au plus (rapport n° 61, G1) : le module
/// `upload` commence son envoi dès l'admission, et le seau ne juge la
/// signature qu'au début de la requête. Une adresse de lecture garde
/// `signed_url_seconds`.
pub const UPLOAD_URL_SECONDS: u64 = 60;

/// Le nom d'attente d'une clé du préfixe d'attente : trente-deux chiffres
/// hexadécimaux, rien d'autre (le balayage ne touche que ce que Lingot a
/// nommé).
fn pending_id(prefix: &str, key: &str) -> Option<PendingId> {
    let name = key.strip_prefix(prefix)?;
    if name.len() != 32 || !name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut id = [0u8; 16];
    for (i, out) in id.iter_mut().enumerate() {
        *out = u8::from_str_radix(&name[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(ttl: u64) -> S3Objects {
        S3Objects::new(
            S3Config {
                endpoint: "https://s3.example.org".into(),
                https: true,
                host: "s3.example.org".into(),
                port: 443,
                region: "fr-par".into(),
                bucket: "files".into(),
                prefix: "app/".into(),
                access_key: "S3_ACCESS".into(),
                secret_key: "S3_SECRET".into(),
            },
            "AKIDEXAMPLE".into(),
            "secret-value-never-shown".into(),
            std::env::temp_dir(),
        )
        .with_ttl(ttl)
    }

    #[test]
    fn a_read_address_fixes_the_type_the_name_and_a_short_life() {
        let s = store(60);
        let sha = [0xabu8; 32];
        let url = s.get_url(
            &sha,
            "application/pdf",
            "attachment; filename=\"a b.pdf\"",
            "private, no-store",
            1_800_000_017,
        );
        assert!(url.starts_with(&format!("https://s3.example.org/files/app/ab/{}?", hex(&sha))));
        assert!(url.contains("X-Amz-Expires=60&"), "{url}");
        assert!(url.contains("response-content-type=application%2Fpdf"), "{url}");
        assert!(url.contains("response-content-disposition=attachment%3B%20filename%3D%22a%20b.pdf%22"));
        assert!(url.contains("response-cache-control=private%2C%20no-store"));
        assert!(!url.contains("secret-value-never-shown"));
        // Même adresse dans la même demi-durée, une autre ensuite.
        let again = s.get_url(
            &sha,
            "application/pdf",
            "attachment; filename=\"a b.pdf\"",
            "private, no-store",
            1_800_000_029,
        );
        assert_eq!(url, again);
        let later = s.get_url(
            &sha,
            "application/pdf",
            "attachment; filename=\"a b.pdf\"",
            "private, no-store",
            1_800_000_030,
        );
        assert_ne!(url, later);
        // Tout ce qui est fixé est couvert par la signature.
        let forged = s.get_url(
            &sha,
            "text/html",
            "attachment; filename=\"a b.pdf\"",
            "private, no-store",
            1_800_000_017,
        );
        let sig = |u: &str| u.rsplit("X-Amz-Signature=").next().unwrap_or("").to_string();
        assert_ne!(sig(&url), sig(&forged));
    }

    #[test]
    fn an_upload_address_signs_the_size_and_names_a_pending_key_only() {
        let s = store(60);
        let id = [7u8; 16];
        let url = s.put_url(&id, 1234);
        assert!(url.starts_with("https://s3.example.org/files/app/tmp/07070707070707070707070707070707?"));
        assert!(
            url.contains("X-Amz-SignedHeaders=content-length%3Bcontent-type%3Bhost"),
            "{url}"
        );
        let sig = |u: &str| u.rsplit("X-Amz-Signature=").next().unwrap_or("").to_string();
        assert_ne!(sig(&url), sig(&s.put_url(&id, 1235)));
    }

    #[test]
    fn an_error_names_the_bucket_and_never_more_than_a_code() {
        assert_eq!(
            error_code("<Error><Code>NoSuchKey</Code><Message>x</Message></Error>"),
            "NoSuchKey"
        );
        assert_eq!(error_code("<Error><Code>a<b>c d</Code></Error>"), "abcd");
        assert_eq!(error_code("nothing"), "");
        let s = store(60);
        let e = s.inner.fault("PUT", timed_out("the bucket stopped answering"));
        assert_eq!(e.kind(), io::ErrorKind::TimedOut);
        let text = e.to_string();
        assert!(
            text.contains("S3 PUT failed on bucket `files` at `https://s3.example.org`"),
            "{text}"
        );
        assert!(text.contains("no answer for 30 s"), "{text}");
    }
}

//! Client HTTP des appels sortants : HTTP/1.1 sur hyper, TLS par rustls
//! (fournisseur `ring`, racines `webpki-roots`), une connexion par appel.
//!
//! Ce qu'il ne fait pas, par choix : suivre une redirection, garder une
//! connexion, parler HTTP/2, lire plus de `EFFECT_BODY_MAX` octets de réponse.
//! Aucune erreur ne cite un en-tête : il peut porter un secret.

use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::header::{self, HeaderName, HeaderValue};
use hyper::{Method, Request};
use hyper_util::rt::TokioIo;
use lingot_check::ir::{EFFECT_BODY_MAX, Method as Verb};
use lingot_exec::effects::{Outgoing, parse_retry_after};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::rustls::{ClientConfig, RootCertStore};

/// Une réponse : le statut, le début du corps, `Retry-After` en secondes.
#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    /// Au plus `EFFECT_BODY_MAX + 1` octets : un de plus dit que le corps a
    /// été coupé.
    pub body: Vec<u8>,
    pub retry_after: Option<u64>,
}

/// Pourquoi un appel n'a pas eu de réponse. Un mot, jamais une valeur.
pub type NoAnswer = &'static str;

#[derive(Default)]
pub struct Client {
    /// Configuration TLS, bâtie au premier appel `https`.
    tls: OnceLock<Option<TlsConnector>>,
}

/// Arrête la tâche de la connexion quand l'appel finit ou est abandonné.
struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Client {
    pub fn new() -> Client {
        Client::default()
    }

    fn tls(&self) -> Option<&TlsConnector> {
        self.tls
            .get_or_init(|| {
                let roots = RootCertStore {
                    roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
                };
                // Fournisseur nommé : aucun défaut de processus à installer.
                // `ring` se compile avec un simple compilateur C, sans cmake
                // ni NASM. rustls 0.23.48 le marque déprécié parce qu'il n'a
                // pas d'échange de clés post-quantique ; l'autre fournisseur
                // (aws-lc-rs) exige cmake. Choix assumé, à revoir avec rustls.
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

    /// Envoie la requête du travail `job`. Tout l'appel (résolution du nom,
    /// connexion, TLS, envoi, lecture du corps) tient dans `timeout`.
    pub async fn call(&self, out: &Outgoing, job: u64, timeout: Duration) -> Result<Answer, NoAnswer> {
        match tokio::time::timeout(timeout, self.exchange(out, job)).await {
            Ok(r) => r,
            Err(_) => Err("timeout"),
        }
    }

    async fn exchange(&self, out: &Outgoing, job: u64) -> Result<Answer, NoAnswer> {
        let req = request(out, job)?;
        self.connect_and_send(out.https, &out.host, out.port, req).await
    }

    /// Envoie une requête bâtie par le serveur lui-même (découverte, clés et
    /// jeton d'un fournisseur d'identité) : mêmes règles qu'un appel
    /// sortant (TLS vérifié, pas de redirection suivie, corps lu jusqu'à
    /// `EFFECT_BODY_MAX + 1` octets), tout l'appel dans `timeout`.
    pub async fn fetch(
        &self,
        https: bool,
        host: &str,
        port: u16,
        req: Request<Full<Bytes>>,
        timeout: Duration,
    ) -> Result<Answer, NoAnswer> {
        match tokio::time::timeout(timeout, self.connect_and_send(https, host, port, req)).await {
            Ok(r) => r,
            Err(_) => Err("timeout"),
        }
    }

    async fn connect_and_send(
        &self,
        https: bool,
        host: &str,
        port: u16,
        req: Request<Full<Bytes>>,
    ) -> Result<Answer, NoAnswer> {
        let addrs = tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| "name not resolved")?;
        let mut stream = None;
        for addr in addrs {
            if let Ok(s) = TcpStream::connect(addr).await {
                stream = Some(s);
                break;
            }
        }
        let stream = stream.ok_or("connection refused")?;
        let _ = stream.set_nodelay(true);
        if https {
            let connector = self.tls().ok_or("tls unavailable")?;
            let name = ServerName::try_from(host.to_string()).map_err(|_| "invalid host name")?;
            let stream = connector
                .connect(name, stream)
                .await
                .map_err(|_| "tls handshake failed")?;
            send(stream, req).await
        } else {
            send(stream, req).await
        }
    }
}

/// La requête HTTP : les en-têtes de Lingot, puis ceux de la source.
fn request(out: &Outgoing, job: u64) -> Result<Request<Full<Bytes>>, NoAnswer> {
    let method = match out.method {
        Verb::Get => Method::GET,
        Verb::Post => Method::POST,
        Verb::Put => Method::PUT,
        Verb::Delete => Method::DELETE,
        Verb::Patch => Method::PATCH,
    };
    let mut req = Request::builder()
        .method(method)
        .uri(out.target.as_str())
        .header(header::HOST, out.host_header())
        .header(header::USER_AGENT, "lingot")
        .header("idempotency-key", job.to_string())
        .header(header::CONNECTION, "close");
    if out.body.is_some() {
        req = req.header(header::CONTENT_TYPE, "application/json");
    }
    for (name, value) in &out.headers {
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| "invalid header")?;
        let mut value = HeaderValue::from_bytes(value.as_bytes()).map_err(|_| "invalid header")?;
        // hyper masque la valeur dans ses propres traces.
        value.set_sensitive(true);
        req = req.header(name, value);
    }
    req.body(Full::new(Bytes::from(out.body.clone().unwrap_or_default())))
        .map_err(|_| "invalid request")
}

async fn send<T>(stream: T, req: Request<Full<Bytes>>) -> Result<Answer, NoAnswer>
where
    T: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|_| "http handshake failed")?;
    let _conn = AbortOnDrop(tokio::spawn(async move {
        let _ = conn.await;
    }));
    let resp = sender.send_request(req).await.map_err(|_| "no http answer")?;
    let status = resp.status().as_u16();
    let retry_after = resp
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_retry_after);
    // Le corps est lu jusqu'à la limite, puis abandonné avec la connexion.
    let mut body = resp.into_body();
    let mut buf: Vec<u8> = Vec::new();
    while buf.len() <= EFFECT_BODY_MAX {
        match body.frame().await {
            Some(Ok(frame)) => {
                if let Ok(data) = frame.into_data() {
                    let room = EFFECT_BODY_MAX + 1 - buf.len();
                    buf.extend_from_slice(&data[..data.len().min(room)]);
                }
            }
            // Corps interrompu : le statut est connu, on garde ce qui est lu.
            Some(Err(_)) | None => break,
        }
    }
    Ok(Answer {
        status,
        body: buf,
        retry_after,
    })
}

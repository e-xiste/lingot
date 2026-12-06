//! Mise à jour en direct : une zone `lingot-live` d'une page se relit quand
//! une écriture est validée.
//!
//! Le serveur n'envoie aucune donnée par ce canal : `GET /_lingot/live` est
//! un flux d'événements qui dit seulement « quelque chose a changé ». Le
//! script servi par Lingot relit alors la page courante, sous ses règles
//! d'accès ordinaires, et remplace le contenu des zones.

use crate::app::{App, Resp};
use http_body_util::Full;
use hyper::body::{Bytes, Frame, Incoming, SizeHint};
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::sync::mpsc;

/// Le script, le même pour toutes les applications.
pub const SCRIPT: &str = include_str!("live.js");
/// Ce que Lingot ajoute à une page qui porte une zone `lingot-live`.
pub const SCRIPT_TAG: &str = "<script src=\"/_lingot/live.js\" defer></script>";
/// Flux ouverts en même temps ; au-delà, 503.
pub const MAX_STREAMS: usize = 10_000;
/// Délai minimal entre deux événements d'un flux : les écritures
/// rapprochées n'en font qu'un.
const QUIET: Duration = Duration::from_secs(1);
/// Ligne de maintien, pour que les mandataires gardent le flux ouvert.
const KEEP_ALIVE: Duration = Duration::from_secs(25);

/// Corps d'une réponse : entier, ou flux d'événements.
pub enum Body {
    Full(Full<Bytes>),
    Stream(mpsc::Receiver<Bytes>),
}

impl hyper::body::Body for Body {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        match self.get_mut() {
            Body::Full(f) => Pin::new(f).poll_frame(cx),
            Body::Stream(rx) => rx.poll_recv(cx).map(|b| b.map(|b| Ok(Frame::data(b)))),
        }
    }

    fn is_end_stream(&self) -> bool {
        match self {
            Body::Full(f) => f.is_end_stream(),
            Body::Stream(_) => false,
        }
    }

    fn size_hint(&self) -> SizeHint {
        match self {
            Body::Full(f) => f.size_hint(),
            Body::Stream(_) => SizeHint::default(),
        }
    }
}

pub fn full(resp: Resp) -> Response<Body> {
    resp.map(Body::Full)
}

fn plain(status: StatusCode, content_type: &'static str, body: &'static str) -> Response<Body> {
    let mut r = Response::new(Body::Full(Full::new(Bytes::from_static(body.as_bytes()))));
    *r.status_mut() = status;
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    r
}

/// Compte un flux ouvert, et le rend à sa fermeture.
struct Slot(Arc<App>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.live_streams.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Les deux routes du direct, servies seulement si un gabarit de
/// l'application porte `lingot-live`. `None` : la requête suit son cours.
pub fn route(app: &Arc<App>, req: &Request<Incoming>) -> Option<Response<Body>> {
    let path = req.uri().path();
    if !(path == "/_lingot/live" || path == "/_lingot/live.js") || !app.live().program.live {
        return None;
    }
    if req.method() != Method::GET {
        return None;
    }
    if path == "/_lingot/live.js" {
        let mut r = plain(StatusCode::OK, "text/javascript; charset=utf-8", SCRIPT);
        r.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=3600"));
        return Some(r);
    }
    if app.live_streams.fetch_add(1, Ordering::Relaxed) >= MAX_STREAMS {
        app.live_streams.fetch_sub(1, Ordering::Relaxed);
        return Some(plain(
            StatusCode::SERVICE_UNAVAILABLE,
            "text/plain; charset=utf-8",
            "busy\n",
        ));
    }
    let slot = Slot(app.clone());
    let mut changes = app.changes.subscribe();
    let (tx, rx) = mpsc::channel::<Bytes>(4);
    tokio::spawn(async move {
        let _slot = slot;
        if tx.send(Bytes::from_static(b"retry: 2000\n\n")).await.is_err() {
            return;
        }
        loop {
            let line: &'static [u8] = tokio::select! {
                changed = changes.changed() => match changed {
                    Ok(()) => b"data: 1\n\n",
                    Err(_) => return,
                },
                () = tokio::time::sleep(KEEP_ALIVE) => b": keep\n\n",
                () = tx.closed() => return,
            };
            if tx.send(Bytes::from_static(line)).await.is_err() {
                return;
            }
            // Les écritures de la seconde qui suit ne font qu'un événement.
            tokio::select! {
                () = tokio::time::sleep(QUIET) => {}
                () = tx.closed() => return,
            }
        }
    });
    let mut r = Response::new(Body::Stream(rx));
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert("x-accel-buffering", HeaderValue::from_static("no"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Some(r)
}

/// Ajoute le script à une page rendue qui porte une zone `lingot-live`.
pub fn with_script(mut body: String) -> String {
    if !body.contains(" lingot-live") {
        return body;
    }
    match body.rfind("</body>") {
        Some(at) => body.insert_str(at, SCRIPT_TAG),
        None => body.push_str(SCRIPT_TAG),
    }
    body
}

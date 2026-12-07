//! Mise à jour en direct : une zone `lingot-live` d'une page se relit quand
//! une écriture validée a touché une table que la page lit.
//!
//! Le serveur n'envoie aucune donnée par ce canal : `GET /_lingot/live` est
//! un flux d'événements qui dit seulement « quelque chose a changé ». Le
//! script servi par Lingot relit alors la page courante, sous ses règles
//! d'accès ordinaires, et remplace le contenu des zones.
//!
//! Un flux est ouvert pour une page (`?page=<chemin>`). Chaque page a son
//! signal (`Topics`) et l'ensemble des tables que son rendu lit
//! (`lingot_check::report::page_reads`). À chaque validation, le fil
//! d'écriture donne les tables réellement écrites (`Commit::tables`) : seuls
//! les signaux des pages qui en lisent une sont levés, et les flux des autres
//! pages ne sont pas même réveillés. Un flux sans page reconnue reçoit toute
//! écriture, comme avant.

use crate::app::{App, Resp};
use crate::router::{Found, Router, Target};
use crate::writer::Commit;
use http_body_util::Full;
use hyper::body::{Bytes, Frame, Incoming, SizeHint};
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};
use lingot_check::ir::{Method as Verb, Program};
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::RwLock;
use std::sync::atomic::Ordering;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::sync::watch;

/// Le script, le même pour toutes les applications.
pub const SCRIPT: &str = include_str!("live.js");
/// Ce que Lingot ajoute à une page qui porte une zone `lingot-live`.
pub const SCRIPT_TAG: &str = "<script src=\"/_lingot/live.js\" defer></script>";
/// Flux ouverts en même temps ; au-delà, 503.
pub const MAX_STREAMS: usize = 10_000;
/// Délai minimal entre deux événements d'un flux : les écritures
/// rapprochées n'en font qu'un. Le premier part sans attendre ; celles qui
/// arrivent pendant le délai en font un second à son terme, jamais perdu :
/// après une rafale, le dernier événement suit la dernière écriture.
pub const QUIET: Duration = Duration::from_secs(1);
/// Ligne de maintien, pour que les mandataires gardent le flux ouvert.
const KEEP_ALIVE: Duration = Duration::from_secs(25);

/// Les signaux du direct pour un programme : un par page. Refaits à chaque
/// rechargement de la source, avec les tables du nouveau programme.
pub struct Topics {
    /// Par page, dans l'ordre de `Program::pages` : les tables que son rendu
    /// lit, triées, et son signal.
    pages: Vec<(Vec<usize>, watch::Sender<u64>)>,
    /// Signal des flux ouverts sans page reconnue : toute écriture.
    any: watch::Sender<u64>,
}

impl Topics {
    pub fn new(program: &Program) -> Topics {
        // Sans zone `lingot-live`, aucun flux n'est servi : rien à tenir.
        let pages = program.pages.iter().filter(|_| program.live);
        Topics {
            pages: pages
                .map(|page| {
                    let reads = lingot_check::report::page_reads(program, page);
                    (reads.into_iter().collect(), watch::channel(0).0)
                })
                .collect(),
            any: watch::channel(0).0,
        }
    }

    /// Lève le signal des pages qui lisent l'une des tables `written`
    /// (triées), et celui des flux sans page.
    fn written(&self, written: &[usize]) {
        self.any.send_modify(|n| *n += 1);
        for (reads, signal) in &self.pages {
            if reads.iter().any(|t| written.binary_search(t).is_ok()) {
                signal.send_modify(|n| *n += 1);
            }
        }
    }

    /// S'abonne au signal de la page servie à `path`. Sans chemin, ou si le
    /// chemin n'est pas celui d'une page : au signal de toute écriture.
    fn subscribe(&self, router: &Router, path: Option<&str>) -> watch::Receiver<u64> {
        let page = path.and_then(|p| match router.find(p, Some(Verb::Get)) {
            Found::Hit(Target::Page(i), _) => self.pages.get(i),
            _ => None,
        });
        page.map_or(&self.any, |p| &p.1).subscribe()
    }
}

/// Ce que le fil d'écriture et le rechargement disent aux flux ouverts.
pub struct Hub {
    /// Les signaux du programme dont le schéma est celui de la base.
    topics: RwLock<Arc<Topics>>,
    /// Ce qui concerne toutes les pages : la source rechargée, l'heure de
    /// la source changée. Un flux qui le reçoit se réabonne aussi : sa page
    /// est cherchée dans le programme du moment.
    everyone: watch::Sender<u64>,
}

impl Hub {
    pub fn new(topics: Arc<Topics>) -> Hub {
        Hub {
            topics: RwLock::new(topics),
            everyone: watch::channel(0).0,
        }
    }

    /// Les signaux du programme rechargé remplacent les précédents.
    pub fn set(&self, topics: Arc<Topics>) {
        match self.topics.write() {
            Ok(mut t) => *t = topics,
            Err(p) => *p.into_inner() = topics,
        }
    }

    /// Une validation : prévient les pages qui lisent une table écrite, ou
    /// toutes. Appelé par le fil d'écriture, sous le verrou du schéma : les
    /// indices de `commit.tables` sont ceux des signaux en place.
    pub fn committed(&self, commit: &Commit) {
        if commit.everything {
            self.everyone();
        } else if !commit.tables.is_empty() {
            let topics = match self.topics.read() {
                Ok(t) => t.clone(),
                Err(p) => p.into_inner().clone(),
            };
            topics.written(&commit.tables);
        }
    }

    /// Prévient tous les flux, quelle que soit leur page.
    pub fn everyone(&self) {
        self.everyone.send_modify(|n| *n += 1);
    }
}

/// Le chemin de page d'une requête `GET /_lingot/live?page=<chemin>`.
fn page_param(query: Option<&str>) -> Option<String> {
    crate::text::parse_pairs(query?)?
        .into_iter()
        .find(|(k, _)| k == "page")
        .map(|(_, v)| v)
}

/// Abonne un flux au signal de sa page dans le programme servi.
fn subscribe(app: &App, page: Option<&str>) -> watch::Receiver<u64> {
    let live = app.live();
    live.topics.subscribe(&live.router, page)
}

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

/// Flux ouverts en même temps par une adresse de client.
pub const MAX_STREAMS_PER_CLIENT: u32 = 64;

/// Compte un flux ouvert, et le rend à sa fermeture.
struct Slot(Arc<App>, IpAddr);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.live_streams.fetch_sub(1, Ordering::Relaxed);
        if let Ok(mut clients) = self.0.live_clients.lock() {
            match clients.get_mut(&self.1) {
                Some(n) if *n > 1 => *n -= 1,
                _ => {
                    clients.remove(&self.1);
                }
            }
        }
    }
}

fn busy() -> Response<Body> {
    let mut r = plain(StatusCode::SERVICE_UNAVAILABLE, "text/plain; charset=utf-8", "busy\n");
    r.headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("10"));
    r
}

/// Les deux routes du direct, servies seulement si un gabarit de
/// l'application porte `lingot-live`. `None` : la requête suit son cours.
pub fn route(app: &Arc<App>, req: &Request<Incoming>, peer: IpAddr) -> Option<Response<Body>> {
    let path = req.uri().path();
    if !(path == "/_lingot/live" || path == "/_lingot/live.js") || !app.live().program.live {
        return None;
    }
    let script = path == "/_lingot/live.js";
    if !(req.method() == Method::GET || script && req.method() == Method::HEAD) {
        return None;
    }
    if script {
        let mut r = plain(StatusCode::OK, "text/javascript; charset=utf-8", SCRIPT);
        r.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=3600"));
        return Some(r);
    }
    // Un client ne prend pas toutes les places.
    let client = crate::app::client_addr(app.live().program.config.proxies, req.headers(), peer);
    {
        let Ok(mut clients) = app.live_clients.lock() else {
            return Some(busy());
        };
        let n = clients.entry(client).or_insert(0);
        if *n >= MAX_STREAMS_PER_CLIENT {
            return Some(busy());
        }
        *n += 1;
    }
    app.live_streams.fetch_add(1, Ordering::Relaxed);
    // À partir d'ici, la place est rendue quand `slot` est lâché.
    let slot = Slot(app.clone(), client);
    if app.live_streams.load(Ordering::Relaxed) > MAX_STREAMS {
        return Some(busy());
    }
    let page = page_param(req.uri().query());
    // Dans cet ordre : un rechargement survenu après la lecture du
    // programme est vu par `everyone`, et le flux se réabonne.
    let mut everyone = app.hub.everyone.subscribe();
    let mut topic = subscribe(app, page.as_deref());
    let mut stopping = app.stopping.subscribe();
    let (tx, rx) = mpsc::channel::<Bytes>(4);
    tokio::spawn(async move {
        let app = slot.0.clone();
        let _slot = slot;
        // À l'arrêt du serveur le flux se termine sans attendre : le script
        // se reconnecte de lui-même (`retry`) au serveur suivant.
        let stopped = async move {
            let _ = stopping.wait_for(|s| *s).await;
        };
        tokio::pin!(stopped);
        if tx.send(Bytes::from_static(b"retry: 2000\n\n")).await.is_err() {
            return;
        }
        loop {
            let line: &'static [u8] = tokio::select! {
                changed = topic.changed() => {
                    // Signaux remplacés par un rechargement : le flux suit
                    // sa page dans le nouveau programme, et prévient.
                    if changed.is_err() {
                        topic = subscribe(&app, page.as_deref());
                    }
                    b"data: 1\n\n"
                }
                changed = everyone.changed() => match changed {
                    Ok(()) => {
                        // Abonné avant d'émettre : une écriture d'ici à la
                        // relecture de la page a son événement.
                        topic = subscribe(&app, page.as_deref());
                        b"data: 1\n\n"
                    }
                    Err(_) => return,
                },
                () = tokio::time::sleep(KEEP_ALIVE) => b": keep\n\n",
                () = tx.closed() => return,
                () = &mut stopped => return,
            };
            if tx.send(Bytes::from_static(line)).await.is_err() {
                return;
            }
            // Les écritures de la seconde qui suit ne font qu'un événement,
            // émis à son terme : les signaux gardent ce qui arrive entre-temps.
            tokio::select! {
                () = tokio::time::sleep(QUIET) => {}
                () = tx.closed() => return,
                () = &mut stopped => return,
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

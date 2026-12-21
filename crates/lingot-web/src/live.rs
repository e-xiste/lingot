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
//! pages ne sont pas même réveillés.
//!
//! Qui peut ouvrir un flux (rapport n° 24 et son contre-essai) : celui à qui
//! la page serait rendue. À l'ouverture, le serveur juge ce que le rendu de
//! la page jugerait pour cet appelant, à ce chemin et avec cette chaîne de
//! requête (`App::page_refusal`) : 401 là où la page renvoie à la connexion,
//! sinon le refus de la page lui-même (403 d'une règle, 404 d'un
//! `returns one` sans ligne, 400 d'un paramètre). Un chemin qui n'est pas une
//! page n'a pas de flux (404 en `serve`). Un flux ouvert avec une session
//! connaît son compte : il est prévenu quand une session de ce compte est
//! fermée (`auth_logout`, `auth_set_password`), et lui seul.

use crate::app::{App, Live, Resp};
use crate::router::{Found, Target};
use crate::writer::Commit;
use http_body_util::Full;
use hyper::body::{Bytes, Frame, Incoming, SizeHint};
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};
use lingot_check::ir::{Method as Verb, Program};
use std::collections::HashMap;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::sync::watch;

/// Le script, le même pour toutes les applications.
pub const SCRIPT: &str = lingot_ui::scripts::LIVE;

/// Le script servi sous un nom à empreinte, gardé pour toujours et
/// compressé une fois, comme les modules des composants (rapport n° 47,
/// B14) : `/_lingot/live.<empreinte>.js`. `/_lingot/live.js` reste servi
/// (revalidé par son `ETag`) pour une page déjà en cache.
pub struct Script {
    pub path: String,
    pub tag: String,
    pub etag: String,
    pub raw: Bytes,
    pub gzip: Bytes,
}

pub fn script() -> &'static Script {
    static S: std::sync::OnceLock<Script> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let hash = format!("{:016x}", lingot_ui::sheet::fnv1a(SCRIPT.as_bytes()));
        let path = format!("/_lingot/live.{hash}.js");
        Script {
            tag: format!("<script src=\"{path}\" defer></script>"),
            path,
            etag: format!("\"{hash}\""),
            raw: Bytes::from_static(SCRIPT.as_bytes()),
            gzip: Bytes::from(lingot_ui::gzip::gzip(SCRIPT.as_bytes())),
        }
    })
}
/// Flux ouverts en même temps ; au-delà, 503.
pub const MAX_STREAMS: usize = 10_000;
/// Longueur maximale, en octets, de ce que donne `?page=` (le chemin de la
/// page et sa chaîne de requête) ; au-delà, 400.
pub const MAX_PAGE_PATH: usize = 2048;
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
        }
    }

    /// Lève le signal des pages qui lisent l'une des tables `written`
    /// (triées).
    fn written(&self, written: &[usize]) {
        for (reads, signal) in &self.pages {
            if reads.iter().any(|t| written.binary_search(t).is_ok()) {
                signal.send_modify(|n| *n += 1);
            }
        }
    }

    /// S'abonne au signal de la page de rang `page`.
    fn subscribe(&self, page: usize) -> Option<watch::Receiver<u64>> {
        self.pages.get(page).map(|p| p.1.subscribe())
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
    /// Un signal par compte qui a au moins un flux ouvert, levé quand une
    /// session du compte est fermée. L'entrée naît avec le premier flux du
    /// compte et part avec le dernier.
    accounts: Mutex<HashMap<u64, watch::Sender<u64>>>,
}

impl Hub {
    pub fn new(topics: Arc<Topics>) -> Hub {
        Hub {
            topics: RwLock::new(topics),
            everyone: watch::channel(0).0,
            accounts: Mutex::new(HashMap::new()),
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
    /// toutes ; et les flux des comptes dont une session a été fermée, eux
    /// seuls. Appelé par le fil d'écriture, sous le verrou du schéma : les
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
        if !commit.signed_out.is_empty() {
            let accounts = self.accounts();
            for user in &commit.signed_out {
                if let Some(signal) = accounts.get(user) {
                    signal.send_modify(|n| *n += 1);
                }
            }
        }
    }

    /// Prévient tous les flux, quelle que soit leur page.
    pub fn everyone(&self) {
        self.everyone.send_modify(|n| *n += 1);
    }

    fn accounts(&self) -> MutexGuard<'_, HashMap<u64, watch::Sender<u64>>> {
        match self.accounts.lock() {
            Ok(a) => a,
            Err(p) => p.into_inner(),
        }
    }

    /// Nombre de comptes qui ont un flux ouvert.
    pub fn accounts_listening(&self) -> usize {
        self.accounts().len()
    }
}

/// L'abonnement d'un flux au signal de son compte. Lâché, il retire l'entrée
/// du compte si ce flux était le dernier.
struct Account {
    hub: Arc<Hub>,
    user: u64,
    signal: watch::Receiver<u64>,
}

impl Account {
    fn new(hub: &Arc<Hub>, user: u64) -> Account {
        let signal = hub
            .accounts()
            .entry(user)
            .or_insert_with(|| watch::channel(0).0)
            .subscribe();
        Account {
            hub: hub.clone(),
            user,
            signal,
        }
    }
}

impl Drop for Account {
    fn drop(&mut self) {
        // Sous le verrou, aucun flux ne s'abonne ni ne part. Notre récepteur
        // est lâché sous ce verrou, avant de compter (issue #30) : lâché
        // après, deux derniers flux du compte fermés en même temps voyaient
        // chacun le récepteur de l'autre, et l'entrée restait sans flux.
        let mine = std::mem::replace(&mut self.signal, watch::channel(0).1);
        let mut accounts = self.hub.accounts();
        drop(mine);
        if accounts.get(&self.user).is_some_and(|s| s.receiver_count() == 0) {
            accounts.remove(&self.user);
        }
    }
}

/// L'adresse de page d'une requête `GET /_lingot/live?page=<adresse>` : le
/// chemin, suivi de `?` et de la chaîne de requête si la page en a une.
/// `Err` : plus longue que `MAX_PAGE_PATH`.
/// La page dont un flux est demandé (`?page=`), sans la juger.
pub(crate) fn asked_page(query: Option<&str>) -> Option<String> {
    page_param(query).ok().flatten()
}

fn page_param(query: Option<&str>) -> Result<Option<String>, ()> {
    let page = query
        .and_then(crate::text::parse_pairs)
        .and_then(|pairs| pairs.into_iter().find(|(k, _)| k == "page"))
        .map(|(_, v)| v);
    match page {
        Some(p) if p.len() > MAX_PAGE_PATH => Err(()),
        page => Ok(page),
    }
}

/// Le rang de la page servie à `path` et ses segments paramètres, trouvés
/// comme le routeur trouve la page d'une requête `GET`.
fn resolve<'p>(live: &Live, path: &'p str) -> Option<(usize, Vec<&'p str>)> {
    // Comme le routeur (rapport n° 51, M1) : `//` ou `\` ne mène à rien.
    if path.contains("//") || path.contains('\\') {
        return None;
    }
    // Langue dans le chemin : la page sous son préfixe.
    let path = match crate::app::lang_path(&live.program, path) {
        crate::app::LangPath::At(_, bare) => bare,
        crate::app::LangPath::Moved(_) => return None,
    };
    match live.router.find(path, Some(Verb::Get)) {
        Found::Hit(Target::Page(i), segs) => Some((i, segs.to_vec())),
        _ => None,
    }
}

/// La page de rang `page` renvoie-t-elle un anonyme à la connexion ?
fn needs_session(live: &Live, page: usize) -> bool {
    live.page_session.get(page).copied().unwrap_or(true)
}

/// Ce qu'un flux suit. Il ne garde pas le chemin demandé s'il n'en a pas
/// besoin : en `serve` le programme ne change pas, le rang de la page suffit.
struct Follow {
    /// La page, dans le programme servi. `None` (mode `dev` seulement) : le
    /// chemin n'est pas une page pour l'instant.
    page: Option<usize>,
    /// Mode `dev` : le chemin demandé (`MAX_PAGE_PATH` octets au plus), pour
    /// chercher la page dans le programme rechargé.
    path: Option<String>,
    /// Le cookie de la session du flux, valide à l'ouverture.
    session: Option<String>,
}

impl Follow {
    /// Abonne le flux au signal de sa page dans le programme servi. `None` :
    /// pas de page à ce chemin, ou une page qui exige une session quand le
    /// flux n'en a pas. Il ne reçoit alors que ce qui concerne tout le monde
    /// (rechargement, horloge).
    fn subscribe(&mut self, app: &App) -> Option<watch::Receiver<u64>> {
        let live = app.live();
        if let Some(path) = &self.path {
            self.page = resolve(&live, path).map(|(i, _)| i);
        }
        let page = self.page?;
        if self.session.is_none() && needs_session(&live, page) {
            return None;
        }
        live.topics.subscribe(page)
    }
}

/// Attend le prochain signal. Faux : l'émetteur n'est plus. Sans abonnement,
/// n'aboutit jamais.
async fn changed(signal: Option<&mut watch::Receiver<u64>>) -> bool {
    match signal {
        Some(s) => s.changed().await.is_ok(),
        None => std::future::pending().await,
    }
}

/// Corps d'une réponse : entier, flux d'événements, ou export CSV
/// (`download ... as csv`) lu par paquets.
pub enum Body {
    Full(Full<Bytes>),
    Stream(mpsc::Receiver<Bytes>),
    /// Un `Err` interrompt la réponse : hyper ferme la connexion sans le
    /// dernier morceau, et le navigateur voit un téléchargement échoué.
    Export(mpsc::Receiver<Result<Bytes, Cut>>),
}

/// Un export interrompu (borne de lignes, règle, budget, arrêt, client
/// muet).
#[derive(Debug)]
pub struct Cut;

impl std::fmt::Display for Cut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("export interrupted")
    }
}

impl std::error::Error for Cut {}

impl hyper::body::Body for Body {
    type Data = Bytes;
    type Error = Cut;

    fn poll_frame(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        match self.get_mut() {
            Body::Full(f) => Pin::new(f).poll_frame(cx).map(|o| o.map(|r| r.map_err(|e| match e {}))),
            Body::Stream(rx) => rx.poll_recv(cx).map(|b| b.map(|b| Ok(Frame::data(b)))),
            Body::Export(rx) => rx.poll_recv(cx).map(|b| b.map(|b| b.map(Frame::data))),
        }
    }

    fn is_end_stream(&self) -> bool {
        match self {
            Body::Full(f) => f.is_end_stream(),
            Body::Stream(_) | Body::Export(_) => false,
        }
    }

    fn size_hint(&self) -> SizeHint {
        match self {
            Body::Full(f) => f.size_hint(),
            Body::Stream(_) | Body::Export(_) => SizeHint::default(),
        }
    }
}

/// Le corps d'une réponse de `App::handle` : entier, sauf pour un export
/// CSV, qui porte son flux dans une extension (`csv::Streamed`).
pub fn full(mut resp: Resp) -> Response<Body> {
    if let Some(rx) = resp
        .extensions_mut()
        .remove::<crate::csv::Streamed>()
        .and_then(|s| s.take())
    {
        return resp.map(|_| Body::Export(rx));
    }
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
    // Repris par la supervision : un refus de charge, pas une panne.
    r.headers_mut()
        .insert(crate::app::ERROR_HEADER, HeaderValue::from_static("busy"));
    r
}

/// Note une réponse du direct dans la supervision (rapport n° 44, B10 :
/// les flux ouverts et refusés échappaient aux mesures et au journal).
/// Route fixe `GET /_lingot/live` ; un flux ouvert compte au moment où il
/// répond, sa durée est celle de l'ouverture. Le 404 reste sans
/// identifiant, comme partout.
pub fn note(app: &App, resp: &mut Response<Body>, method: &Method, start: std::time::Instant) {
    let status = resp.status().as_u16();
    let code = resp
        .headers()
        .get(crate::app::ERROR_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let method = if *method == Method::HEAD { "HEAD" } else { "GET" };
    let id = app.note_side(crate::monitor::LIVE, method, status, code.as_deref(), start);
    if status != 404
        && let Ok(v) = HeaderValue::from_bytes(&crate::monitor::journal::id_bytes(id))
    {
        resp.headers_mut()
            .insert(header::HeaderName::from_static("x-request-id"), v);
    }
}

/// Un refus d'ouvrir le flux : la page d'erreur ordinaire, jamais gardée en
/// cache.
fn refused(status: StatusCode, reason: &str, hint: &str) -> Response<Body> {
    let mut r = full(crate::app::error_why(status, reason, hint));
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

/// Les deux routes du direct, servies seulement si un gabarit de
/// l'application porte `lingot-live`. `None` : la requête suit son cours.
pub fn route(app: &Arc<App>, req: &Request<Incoming>, peer: IpAddr) -> Option<Response<Body>> {
    let path = req.uri().path();
    let live = app.live();
    let s = script();
    let hashed = path == s.path;
    if !(path == "/_lingot/live" || path == "/_lingot/live.js" || hashed) || !live.program.live {
        return None;
    }
    let is_script = path != "/_lingot/live";
    if !(req.method() == Method::GET || is_script && req.method() == Method::HEAD) {
        return None;
    }
    if is_script {
        let ctype = "text/javascript; charset=utf-8";
        let mut r = crate::app::immutable(req.headers(), &s.etag, ctype, &s.raw, &s.gzip);
        if !hashed {
            r.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        }
        return Some(full(r));
    }
    // Qui peut ouvrir ce flux : décidé avant de prendre une place.
    let Ok(asked) = page_param(req.uri().query()) else {
        return Some(refused(
            StatusCode::BAD_REQUEST,
            "invalid_param",
            "`page` is longer than 2048 bytes: give the path of the page, as the script served by Lingot does",
        ));
    };
    // Ce que le navigateur a demandé pour afficher la page : son chemin, et
    // sa chaîne de requête après le premier `?` (un `?` du chemin lui-même
    // arrive encodé).
    let (asked_path, asked_query) = match &asked {
        Some(a) => a.split_once('?').unwrap_or((a, "")),
        None => ("", ""),
    };
    let found = asked.as_ref().and_then(|_| resolve(&live, asked_path));
    let page = found.as_ref().map(|(i, _)| *i);
    // En `serve`, pas de flux hors d'une page : le script envoie toujours le
    // chemin de la sienne. En `dev`, le flux s'ouvre quand même : il reçoit
    // les rechargements, et suit la page si elle naît à ce chemin.
    if page.is_none() && !app.dev {
        return Some(refused(StatusCode::NOT_FOUND, "no_route", ""));
    }
    // La session, lue comme pour toute requête.
    let (user, session) = match crate::app::session_cookie(req.headers()) {
        Some(token) => match app.session_user(&live.program, token) {
            Ok(Some(user)) => (Some(user), Some(token.to_string())),
            Ok(None) => (None, None),
            Err(_) => return Some(busy()),
        },
        None => (None, None),
    };
    // Une page qui renvoie un anonyme à la connexion ne lui ouvre pas de
    // flux : il n'observe pas le rythme des écritures de ses tables.
    if session.is_none() && page.is_some_and(|i| needs_session(&live, i)) {
        return Some(refused(StatusCode::UNAUTHORIZED, "unauthenticated", ""));
    }
    // Un client ne prend pas toutes les places. La place est prise avant les
    // lectures du jugement qui suit : un flux refusé par le plafond ne coûte
    // rien (rapport n° 25, 1.3), et un flux refusé par la page rend la sienne
    // en sortant.
    let client = crate::app::client_addr(live.program.config.proxies, req.headers(), peer);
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
    // Le flux d'une page ne s'ouvre qu'à celui à qui elle serait rendue :
    // mêmes paramètres, mêmes règles des vues de ses `load`. Sinon un compte
    // sans droit observerait le rythme des écritures de ses tables. Cela
    // coûte les lectures d'un rendu de la page, sans bâtir le HTML.
    if let Some((i, segs)) = &found
        && let Some(refusal) = app.page_refusal(&live, *i, segs, asked_query, req.headers(), client)
    {
        // La page renverrait à la connexion : pas de redirection pour un
        // flux, le refus d'une session absente.
        if refusal.status() == StatusCode::SEE_OTHER {
            return Some(refused(StatusCode::UNAUTHORIZED, "unauthenticated", ""));
        }
        let mut r = full(refusal);
        r.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        return Some(r);
    }
    let mut follow = Follow {
        page,
        path: (app.dev && asked.is_some()).then_some(asked_path.to_string()),
        session,
    };
    drop(live);
    // Dans cet ordre : un rechargement survenu après la lecture du
    // programme est vu par `everyone`, et le flux se réabonne.
    let mut everyone = app.hub.everyone.subscribe();
    // Abonné avant de répondre : une session fermée ensuite est vue.
    let mut account = user.map(|u| Account::new(&app.hub, u));
    let mut topic = follow.subscribe(app);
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
            let mut signed_out = false;
            let line: &'static [u8] = tokio::select! {
                alive = changed(topic.as_mut()) => {
                    // Signaux remplacés par un rechargement : le flux suit
                    // sa page dans le nouveau programme, et prévient.
                    if !alive {
                        topic = follow.subscribe(&app);
                    }
                    b"data: 1\n\n"
                }
                alive = changed(account.as_mut().map(|a| &mut a.signal)) => {
                    // Une session du compte a été fermée : la page relit, et
                    // elle est renvoyée à la connexion si c'était la sienne.
                    if !alive {
                        account = None;
                    }
                    signed_out = true;
                    b"data: 1\n\n"
                }
                changed = everyone.changed() => match changed {
                    Ok(()) => {
                        // Abonné avant d'émettre : une écriture d'ici à la
                        // relecture de la page a son événement.
                        topic = follow.subscribe(&app);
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
            // La session de ce flux est-elle celle qu'on vient de fermer ?
            // Alors il n'a plus de compte, et le flux d'une page qui exige
            // une session se termine après avoir prévenu : il n'observe plus
            // rien. Une lecture ratée le termine aussi, le script rouvrira.
            if signed_out && let Some(token) = &follow.session {
                let live = app.live();
                match app.session_user(&live.program, token) {
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        follow.session = None;
                        account = None;
                        if follow.page.is_some_and(|i| needs_session(&live, i)) {
                            return;
                        }
                    }
                    Err(_) => return,
                }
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
        Some(at) => body.insert_str(at, &script().tag),
        None => body.push_str(&script().tag),
    }
    body
}

#[cfg(test)]
mod account_tests {
    use super::{Account, Hub, Topics};
    use std::sync::{Arc, Barrier};

    /// Issue #30 : les derniers flux d'un compte, fermés en même temps,
    /// retirent son entrée ; aucun ne la laisse derrière lui.
    #[test]
    fn the_last_streams_of_an_account_closed_together_remove_its_entry() {
        let hub = Arc::new(Hub::new(Arc::new(Topics { pages: Vec::new() })));
        for _ in 0..5_000 {
            let streams: Vec<Account> = (0..8).map(|_| Account::new(&hub, 7)).collect();
            assert_eq!(hub.accounts_listening(), 1);
            let together = Arc::new(Barrier::new(streams.len()));
            let closing: Vec<_> = streams
                .into_iter()
                .map(|stream| {
                    let together = together.clone();
                    std::thread::spawn(move || {
                        together.wait();
                        drop(stream);
                    })
                })
                .collect();
            for c in closing {
                c.join().unwrap();
            }
            assert_eq!(hub.accounts_listening(), 0);
        }
    }
}

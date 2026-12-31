//! L'application servie : état partagé et traitement des requêtes (pages,
//! formulaires d'action, API JSON).

use crate::clock::Clock;
use crate::limiter::{
    HASH_PLACES_PER_CLIENT, HASH_PLACES_PER_GROUP, HASH_QUEUE_WAIT, HashQueue, HashTicket, LimitKey, LoginLimiter,
    MAX_LOGIN_EMAIL, REFERENCE_PER_CLIENT, REFERENCE_PER_USER, ReferenceLimiter, hash_queue_bound, limit_key,
};
#[cfg(test)]
use crate::limiter::{LOGIN_WINDOW, over_limit};
use crate::multipart;
use crate::render::{LoadData, Render};
use crate::router::{Found, Router, Target, allow};
use crate::text::{cookie, esc_attr, esc_text, parse_pairs, pct_decode, pct_encode, safe_local};
use crate::writer::{Write, Writer, Written};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::header::{self, HeaderMap, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};
use lingot_check::compile::policy_params;
use lingot_check::ir::Method as Verb;
use lingot_check::ir::*;
use lingot_exec::bind::{BadParam, json_object, json_rows, param_from_api_text, param_from_json, param_from_text};
use lingot_exec::{
    AuthInput, Caller, Exec, ExecError, Slots, ViewCall, auth, check_policy, run_view, run_view_first,
    run_view_sharing, run_view_sized,
};
use lingot_store::value::{now_micros, write_text};
use lingot_store::{Reader, Store};
use lingot_syntax::diag::json_str;
use lingot_syntax::json::{self, Json};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock, mpsc};
use std::time::{Duration, Instant};

pub type Resp = Response<Full<Bytes>>;

/// `lingot test` (issue #15).
pub mod testing;

const SESSION_COOKIE: &str = "lingot_session";
const ANON_COOKIE: &str = "lingot_anon";
const FLASH_COOKIE: &str = "lingot_flash";
/// Taille maximale d'un corps de requête.
const MAX_BODY: usize = 64 * 1024;
/// Mémoire que les corps de formulaires à fichier en cours de lecture peuvent
/// occuper ensemble, en Kio. Au-delà, un envoi de plus reçoit 503 : la mémoire
/// du processus ne dépend pas du nombre de clients. Ramené au quart de la
/// mémoire accordée au processus par son groupe de contrôle, s'il en a une
/// (`upload_budget_kib`).
const UPLOAD_BUDGET_KIB: usize = 256 * 1024;

/// Mémoire accordée au processus par son groupe de contrôle (cgroup v2) :
/// la plus petite `memory.max` de son groupe et de ses parents ; `None` sans
/// limite lisible. Dans un conteneur, c'est la limite du conteneur.
pub fn memory_limit() -> Option<u64> {
    let groups = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    let path = groups.lines().find_map(|l| l.strip_prefix("0::"))?.trim().to_string();
    let mut dir = std::path::PathBuf::from("/sys/fs/cgroup");
    dir.push(path.trim_start_matches('/'));
    let mut limit: Option<u64> = None;
    loop {
        if let Ok(v) = std::fs::read_to_string(dir.join("memory.max"))
            && let Ok(n) = v.trim().parse::<u64>()
        {
            limit = Some(limit.map_or(n, |l| l.min(n)));
        }
        if dir == std::path::Path::new("/sys/fs/cgroup") || !dir.pop() {
            return limit;
        }
    }
}

/// Budget des envois en cours, en Kio : `UPLOAD_BUDGET_KIB`, ou le quart de
/// la mémoire du groupe de contrôle s'il est plus petit (8 Mio au moins). Le
/// reste va au serveur, à la base et à la réduction des images.
fn upload_budget_kib() -> usize {
    memory_limit()
        .map_or(UPLOAD_BUDGET_KIB, |b| (b / 4 / 1024) as usize)
        .clamp(8 * 1024, UPLOAD_BUDGET_KIB)
}

/// Un corps qui n'avance plus pendant ce délai est abandonné (408).
const BODY_IDLE: Duration = Duration::from_secs(20);
/// Durée totale admise pour un corps : ce délai, plus le temps de l'envoyer à
/// `BODY_MIN_RATE` octets par seconde. Un envoi au compte-gouttes ne tient
/// pas une connexion indéfiniment. Un corps de formulaire à fichier doit en
/// plus garder un débit moyen minimal (`uploads::MIN_RATE`).
const BODY_GRACE: Duration = Duration::from_secs(30);
const BODY_MIN_RATE: u64 = 64 * 1024;

/// Un fichier reçu à ranger dans le magasin d'objets.
/// Pourquoi la réception d'un formulaire à fichier s'arrête.
enum Spooling {
    /// 408, 413, 503 : bornes et délais du corps.
    Status(StatusCode),
    /// Le découpeur refuse le corps (disque, forme, jeton).
    Refused(multipart::Refusal),
}

use crate::placing::{Placed, Placing, Refused};

/// Pourquoi une route `download ... through` s'arrête avant l'appel.
enum ThroughStop {
    /// La vue refuse ou échoue.
    View(ExecError),
    /// Le document dépasse `[extensions] file_bytes` ou `max_export_rows`.
    TooLarge,
    /// La mémoire des exports en cours est prise (503).
    Busy,
}

/// Le fichier rendu par une route `through`, corps de la réponse, avec sa
/// part de la mémoire des exports en cours.
struct ThroughBody {
    content: Arc<[u8]>,
    _held: crate::extgate::Held,
}

impl AsRef<[u8]> for ThroughBody {
    fn as_ref(&self) -> &[u8] {
        &self.content
    }
}

tokio::task_local! {
    /// Budget de calcul de la requête en cours (issue #1).
    static DEADLINE: Option<lingot_exec::CpuBudget>;
}

tokio::task_local! {
    /// `session.visitor` de la requête en cours (issue #5), tiré de son
    /// cookie de navigateur.
    static VISITOR: Option<Arc<str>>;
}

/// La source de `session.visitor` donnée à `lingot_exec` : celle de la
/// tâche, aucune hors d'une requête.
pub(crate) fn current_visitor() -> Option<Arc<str>> {
    VISITOR.try_with(|v| v.clone()).ok().flatten()
}

/// Temps de processeur du fil courant, en microsecondes (0 hors Linux :
/// aucune route n'y passe alors par la voie lente).
fn thread_cpu_us() -> u64 {
    #[cfg(target_os = "linux")]
    {
        let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
        (t.tv_sec as u64).saturating_mul(1_000_000) + (t.tv_nsec as u64) / 1_000
    }
    #[cfg(not(target_os = "linux"))]
    {
        0
    }
}

/// Exécute `fut` en comptant le temps de processeur de ses reprises : la
/// somme, sur chaque fil où elle a été reprise, de ce qu'elles ont pris
/// (issue #1). Deux lectures d'horloge par reprise.
async fn metered<F: std::future::Future>(fut: F) -> (F::Output, u64) {
    let mut fut = std::pin::pin!(fut);
    let mut spent = 0u64;
    std::future::poll_fn(|cx| {
        let t0 = thread_cpu_us();
        let r = fut.as_mut().poll(cx);
        spent += thread_cpu_us().saturating_sub(t0);
        r.map(|out| (out, spent))
    })
    .await
}

/// Places de la voie des requêtes lentes (rapports n° 71 et 72) : assez
/// pour qu'une requête rapide d'une route marquée ne fasse pas la queue
/// derrière les lentes. Chaque place est servie par un fil de priorité
/// basse (`LANE_NICE`) : le système sert d'abord les fils du serveur.
const LANE_PLACES: usize = 64;
/// Places d'un même client (une adresse IPv4, un /64 IPv6) : un client ne
/// prend pas toute la voie (rapport n° 72, N1) ; un quart, pour qu'un NAT
/// partagé ne prive pas ses voisins (rapport n° 73, A2).
const LANE_PER_CLIENT: usize = 16;
/// Attente au plus d'une place ; au-delà, 503 `busy`.
const LANE_WAIT: Duration = Duration::from_secs(2);
/// Priorité des fils de la voie (`nice`) : poids 110 contre 1 024 pour un
/// fil ordinaire, environ un dixième du processeur sous contention.
const LANE_NICE: i32 = 10;

fn lane_places() -> usize {
    LANE_PLACES
}

/// Abaisse la priorité du fil courant (Linux ; sans effet ailleurs). Les
/// fils de la voie ne servent qu'elle.
fn lower_this_thread() {
    #[cfg(target_os = "linux")]
    {
        let _ = rustix::process::setpriority_process(Some(rustix::thread::gettid()), LANE_NICE);
    }
}

/// Le client d'une part de la voie : l'adresse IPv4, ou le /64 d'une
/// adresse IPv6 (un abonné en a au moins un).
fn lane_client(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => {
                let mut o = v6.octets();
                o[8..].fill(0);
                IpAddr::V6(std::net::Ipv6Addr::from(o))
            }
        },
        v4 => v4,
    }
}

/// Réponse 503 `busy` de la voie lente.
fn lane_busy(why: &str) -> Resp {
    let mut r = error_why(StatusCode::SERVICE_UNAVAILABLE, "busy", why);
    r.headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
    r
}

/// Les parts de la voie d'un client : un sémaphore par client présent,
/// retiré quand il rend sa dernière part.
type LaneClients = Arc<Mutex<HashMap<IpAddr, Arc<tokio::sync::Semaphore>>>>;

/// Une part de la voie tenue par un client, rendue à la fin du travail.
/// Un client qui a toutes ses parts attend la suivante (rapport n° 73,
/// A2), dans la même attente bornée que la place.
struct LaneShare {
    clients: LaneClients,
    client: IpAddr,
    permit: Option<tokio::sync::OwnedSemaphorePermit>,
}

impl LaneShare {
    async fn take(clients: &LaneClients, client: IpAddr) -> LaneShare {
        let sem = {
            let mut m = clients.lock().unwrap_or_else(|p| p.into_inner());
            m.entry(client)
                .or_insert_with(|| Arc::new(tokio::sync::Semaphore::new(LANE_PER_CLIENT)))
                .clone()
        };
        let permit = sem.acquire_owned().await.ok();
        LaneShare {
            clients: clients.clone(),
            client,
            permit,
        }
    }
}

impl Drop for LaneShare {
    fn drop(&mut self) {
        let mut m = self.clients.lock().unwrap_or_else(|p| p.into_inner());
        drop(self.permit.take());
        // Toutes les parts rendues et personne n'attend : le client sort de
        // la table (un attendant garde son propre `Arc`).
        if let Some(sem) = m.get(&self.client)
            && sem.available_permits() == LANE_PER_CLIENT
            && Arc::strong_count(sem) == 1
        {
            m.remove(&self.client);
        }
    }
}

/// Lève le drapeau d'annulation si la requête est abandonnée avant sa
/// réponse (le futur de `handle` est lâché par hyper).
struct CancelOnDrop(Option<Arc<std::sync::atomic::AtomicBool>>);

impl CancelOnDrop {
    fn done(mut self) {
        self.0 = None;
    }
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(flag) = &self.0 {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

type LaneJob = Box<dyn FnOnce() + Send>;

/// Fils de la voie lente, créés à la demande (au plus `LANE_PLACES`) et
/// gardés : une requête d'une route marquée ne paie pas la création d'un
/// fil (rapport n° 72, m5).
pub(crate) struct LanePool {
    tx: std::sync::mpsc::Sender<LaneJob>,
    rx: Arc<Mutex<std::sync::mpsc::Receiver<LaneJob>>>,
    idle: Arc<std::sync::atomic::AtomicUsize>,
    threads: std::sync::atomic::AtomicUsize,
}

impl LanePool {
    fn new() -> LanePool {
        let (tx, rx) = std::sync::mpsc::channel();
        LanePool {
            tx,
            rx: Arc::new(Mutex::new(rx)),
            idle: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            threads: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// Confie `job` à un fil libre qu'il réserve, ou à un fil neuf : chaque
    /// travail en cours a son fil, aucun ne s'empile derrière un autre
    /// (rapport n° 73, A3). Les places de la voie bornent les travaux, donc
    /// les fils, à `LANE_PLACES`.
    fn run(&self, job: LaneJob) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        let mut n = self.idle.load(SeqCst);
        let reserved = loop {
            if n == 0 {
                break false;
            }
            match self.idle.compare_exchange(n, n - 1, SeqCst, SeqCst) {
                Ok(_) => break true,
                Err(now) => n = now,
            }
        };
        if !reserved {
            let (rx, idle) = (self.rx.clone(), self.idle.clone());
            let spawned = std::thread::Builder::new().name("lingot-lane".into()).spawn(move || {
                lower_this_thread();
                loop {
                    let job = rx.lock().unwrap_or_else(|p| p.into_inner()).recv();
                    match job {
                        // Un travail qui panique ne tue pas le fil.
                        Ok(job) => {
                            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                        }
                        Err(_) => break,
                    }
                    idle.fetch_add(1, SeqCst);
                }
            });
            match spawned {
                Ok(_) => {
                    self.threads.fetch_add(1, SeqCst);
                }
                Err(_) if self.threads.load(SeqCst) == 0 => return false,
                Err(_) => {}
            }
        }
        self.tx.send(job).is_ok()
    }
}

/// Le rang, dans la supervision, de la route qu'exécute une requête quand
/// elle peut passer par la voie lente : une lecture (page, téléchargement,
/// route `expose` d'une vue, recherche d'un champ `ui="reference"`) ;
/// `None` pour le reste. Une action s'exécute dans le fil d'écriture, et
/// le corps d'un envoi ne doit pas tenir une place (rapport n° 71, G3).
/// Approché : le routage complet reste celui de `handle_at`.
fn lane_slot(live: &Live, req: &Request<Incoming>) -> Option<usize> {
    let verb = match *req.method() {
        Method::GET | Method::HEAD => Verb::Get,
        Method::POST => Verb::Post,
        Method::PUT => Verb::Put,
        Method::DELETE => Verb::Delete,
        Method::PATCH => Verb::Patch,
        _ => return None,
    };
    lane_slot_at(live, verb, req.uri().path())
}

/// Le rang de la route lisible servie par `verb` sur `path`, s'il y en a une.
fn lane_slot_at(live: &Live, verb: Verb, path: &str) -> Option<usize> {
    let route_path = match lang_path(&live.program, path) {
        LangPath::At(_, p) => p,
        LangPath::Moved(_) => return None,
    };
    let target = match live.router.find(route_path, Some(verb)) {
        Found::Hit(t @ (Target::Page(_) | Target::Download(_) | Target::Reference(_)), _) => t,
        Found::Hit(t @ Target::Api(i), _) if live.program.apis[i].is_view => t,
        _ => return None,
    };
    Some(live.routes.slot(Some(target))).filter(|&s| s != crate::monitor::UNMATCHED)
}

/// Exécute `f`, travail synchrone d'une requête servie hors de
/// `App::handle` (ouverture du direct, rapport n° 71, G2), sous
/// l'échéance de cette requête.
pub(crate) fn with_request_deadline<T>(app: &App, f: impl FnOnce() -> T) -> T {
    DEADLINE.sync_scope(Some(app.request_budget()), f)
}

/// La source des échéances donnée à `lingot_exec` : celle de la tâche,
/// aucune hors d'une requête.
pub(crate) fn current_deadline() -> Option<lingot_exec::CpuBudget> {
    DEADLINE.try_with(|d| d.clone()).ok().flatten()
}

/// Réponse 503 `busy` d'un envoi qui n'a pas sa place.
/// Ce que dit un corps refusé pour sa taille ou sa lenteur : la borne, et
/// la déclaration qui la relève.
fn body_limit_hint(limit: usize) -> String {
    format!(
        "the body of this request is limited to {limit} bytes, sent without stalling; a `text` parameter written to a column declared `max_bytes <n>` (as is, or inside the value: `trim(:body)`) widens it (65536 bytes, and three times the limit of the column); a `text` column without `max_bytes` receives 65536 bytes by request"
    )
}

fn uploads_busy() -> Resp {
    let mut resp = error_why(
        StatusCode::SERVICE_UNAVAILABLE,
        "busy",
        "too many files are being uploaded at once: retry in a few seconds",
    );
    resp.headers_mut()
        .insert(header::RETRY_AFTER, header::HeaderValue::from_static("5"));
    resp
}

/// Code d'erreur d'un corps refusé.
fn body_code(s: StatusCode) -> &'static str {
    if s == StatusCode::REQUEST_TIMEOUT {
        "timeout"
    } else {
        "body_too_large"
    }
}
/// Le programme servi et ce qui en dérive. Remplacé d'un bloc en mode `dev`.
pub struct Live {
    pub program: Arc<Program>,
    pub router: Router,
    /// Signaux du direct de ce programme, un par page.
    pub topics: Arc<crate::live::Topics>,
    pub enums: Vec<Vec<String>>,
    /// Positions des segments paramètres de chaque page : indice du paramètre.
    page_path_params: Vec<Vec<usize>>,
    download_path_params: Vec<Vec<usize>>,
    api_path_params: Vec<Vec<usize>>,
    /// Nombre de paramètres `file` de chaque action : non nul, son formulaire
    /// est du `multipart/form-data`.
    action_files: Vec<usize>,
    /// Octets admis pour le corps de chaque action, hors fichiers : 64 Kio,
    /// ou plus quand elle remplit une colonne `text` relevée par `max_bytes`
    /// (`Action::body_bytes`, 13 décembre 2026).
    action_body: Vec<usize>,
    page_has_form: Vec<bool>,
    /// Chargements que lisent les modules client de chaque page (10
    /// décembre 2026) : eux seuls se relisent par `X-Lingot-Data`.
    page_data: Vec<Vec<ModuleData>>,
    /// Actions qu'un hôte de module nomme (`lingot-actions`) : elles seules
    /// répondent à `lingot.act` (rapport n° 60, m1).
    module_actions: Vec<bool>,
    /// La page exige une session : elle est `authenticated`, ou l'un de ses
    /// `load` n'a aucune vue `public`. Un anonyme y est renvoyé à la
    /// connexion avant toute validation de ses paramètres.
    pub(crate) page_session: Vec<bool>,
    /// Corps des fichiers statiques, partagés sans copie entre les réponses,
    /// et leur forme gzip quand le type est du texte (issue #26).
    statics: Vec<(Bytes, Option<Bytes>)>,
    /// Corps des fichiers de `public/` et du sitemap (9 décembre 2026),
    /// avec leur forme gzip comme ceux de `static/`.
    publics: Vec<(Bytes, Option<Bytes>)>,
    /// Feuille de style `[ui]`, brute et compressée (vides sans `[ui]`).
    stylesheet: Bytes,
    stylesheet_gzip: Bytes,
    /// Modules des composants (tranche 2), bruts et compressés, dans
    /// l'ordre de `Stylesheet::scripts`.
    scripts: Vec<(Bytes, Bytes)>,
    /// Feuilles des autres thèmes offerts (tranche 4), brutes et
    /// compressées, dans l'ordre de `Stylesheet::themes`.
    theme_sheets: Vec<(Bytes, Bytes)>,
    /// Accès de l'opérateur, si `lingot.toml` a une section `[operator]`.
    gate: Option<Gate>,
    /// Valeurs des `secret('NOM')` des effets, par nom. Jamais écrites,
    /// jamais rendues : elles ne servent qu'à bâtir un en-tête sortant.
    secrets: HashMap<String, String>,
    /// Compteurs de la supervision, une entrée par route déclarée.
    pub routes: Arc<crate::monitor::Routes>,
    /// Réponses gardées des pages `cache` (rapport n° 52, B3).
    page_cache: crate::pagecache::PageCache,
}

/// Curseur donné au moteur quand celui de la requête n'est pas signé pour
/// la lecture : illisible en base64, il est refusé (`invalid_cursor`) après
/// la règle d'accès de la vue.
const BAD_CURSOR: &str = "!";

/// L'en-tête où l'opérateur présente son secret, et le secret attendu.
struct Gate {
    header: header::HeaderName,
    /// Valeur de la variable d'environnement ; `None` si elle est absente ou
    /// vide : personne ne passe.
    token: Option<String>,
}

fn has_form(ops: &[Op]) -> bool {
    ops.iter().any(|op| match op {
        Op::Form { .. } => true,
        // Un module client qui appelle des actions porte le jeton CSRF.
        Op::Module { actions, .. } => !actions.is_empty(),
        Op::If { then, els, .. } => has_form(then) || has_form(els),
        Op::Each { body, els, .. } => has_form(body) || has_form(els),
        _ => false,
    })
}

impl Live {
    pub fn new(program: Program) -> Live {
        Live::with_operator(program, None)
    }

    /// `token` : la valeur de la variable d'environnement que nomme
    /// `[operator] token_env`, lue par l'appelant. C'est le point d'injection
    /// des tests : rien ici ne lit l'environnement.
    pub fn with_operator(program: Program, token: Option<String>) -> Live {
        Live::with_secrets(program, token, Vec::new())
    }

    /// Comme `with_operator`, avec les secrets des effets : (nom, valeur),
    /// lus par l'appelant dans les variables `LINGOT_SECRET_<NOM>`.
    pub fn with_secrets(program: Program, token: Option<String>, secrets: Vec<(String, String)>) -> Live {
        let gate = program.config.operator.as_ref().and_then(|op| {
            Some(Gate {
                header: header::HeaderName::from_bytes(op.header.as_bytes()).ok()?,
                token: token.filter(|t| !t.is_empty()),
            })
        });
        let router = Router::new(&program);
        let enums = program.schema.enum_values();
        let path_params = |segs: &[Seg]| -> Vec<usize> {
            segs.iter()
                .filter_map(|s| match s {
                    Seg::Param(i) => Some(*i),
                    Seg::Lit(_) => None,
                })
                .collect()
        };
        let page_path_params = program.pages.iter().map(|p| path_params(&p.segs)).collect();
        let download_path_params = program.downloads.iter().map(|d| path_params(&d.segs)).collect();
        let action_files = program.actions.iter().map(|a| a.file_params()).collect();
        let action_body = program.actions.iter().map(|a| a.body_bytes(&program.schema)).collect();
        let api_path_params = program
            .apis
            .iter()
            .map(|a| {
                a.segs
                    .iter()
                    .filter_map(|s| match s {
                        ApiSeg::Param(i) => Some(*i),
                        ApiSeg::Lit(_) => None,
                    })
                    .collect()
            })
            .collect();
        let page_has_form = program.pages.iter().map(|p| has_form(&p.template)).collect();
        let page_data = program
            .pages
            .iter()
            .map(|p| {
                let mut found = Vec::new();
                module_data(&p.template, &mut found);
                found
            })
            .collect();
        let mut module_actions = vec![false; program.actions.len()];
        for ops in program
            .pages
            .iter()
            .map(|p| &p.template)
            .chain(program.error_layouts.iter().map(|l| &l.template))
        {
            module_calls(ops, &mut module_actions);
        }
        let page_session = program.pages.iter().map(|p| program.page_session(p)).collect();
        let statics = program
            .statics
            .iter()
            .map(|f| file_bodies(f.content_type, &f.body))
            .collect();
        let publics = program
            .publics
            .iter()
            .map(|f| file_bodies(f.content_type, &f.body))
            .collect();
        let (stylesheet, stylesheet_gzip) = match &program.stylesheet {
            Some(s) => (Bytes::copy_from_slice(&s.css), Bytes::copy_from_slice(&s.gzip)),
            None => (Bytes::new(), Bytes::new()),
        };
        let scripts = program
            .scripts()
            .map(|m| (Bytes::copy_from_slice(&m.js), Bytes::copy_from_slice(&m.gzip)))
            .collect();
        let theme_sheets = program
            .stylesheet
            .iter()
            .flat_map(|s| s.themes.iter())
            .map(|t| (Bytes::copy_from_slice(&t.css), Bytes::copy_from_slice(&t.gzip)))
            .collect();
        Live {
            stylesheet,
            stylesheet_gzip,
            scripts,
            theme_sheets,
            routes: Arc::new(crate::monitor::Routes::new(&program)),
            topics: Arc::new(crate::live::Topics::new(&program)),
            program: Arc::new(program),
            router,
            enums,
            page_path_params,
            download_path_params,
            api_path_params,
            action_files,
            action_body,
            page_has_form,
            page_data,
            module_actions,
            page_session,
            statics,
            publics,
            gate,
            secrets: secrets.into_iter().collect(),
            page_cache: Default::default(),
        }
    }

    /// La valeur d'un secret, pour l'en-tête d'un appel sortant.
    pub(crate) fn secret(&self, name: &str) -> Option<String> {
        self.secrets.get(name).cloned()
    }

    /// Les secrets connus, pour les reporter d'un rechargement à l'autre.
    pub(crate) fn secrets(&self) -> &HashMap<String, String> {
        &self.secrets
    }

    /// Le secret de l'opérateur, pour le reporter d'un rechargement à l'autre.
    pub(crate) fn operator_token(&self) -> Option<String> {
        self.gate.as_ref().and_then(|g| g.token.clone())
    }
}

/// Une requête servie, telle que la voit un essai qui écoute
/// (`App::with_secrets(.., Some(tx), ..)`).
pub struct LogLine {
    pub method: &'static str,
    pub path: String,
    pub status: u16,
    /// Code d'erreur ou raison du refus (`X-Lingot-Error`), vide si tout va bien.
    pub error: String,
    pub total_us: u64,
    pub exec_us: u64,
}

pub struct App {
    pub store: Arc<Store>,
    /// Résultats des vues coûteuses, repris tant qu'aucune écriture n'a
    /// touché ce qu'ils ont lu (#27).
    pub results: crate::results::Results,
    /// Signaux des flux `lingot-live` : quelles pages prévenir d'une
    /// écriture validée.
    pub hub: Arc<crate::live::Hub>,
    /// Flux `lingot-live` ouverts.
    pub live_streams: std::sync::atomic::AtomicUsize,
    /// Flux `lingot-live` ouverts par adresse de client.
    pub live_clients: Mutex<HashMap<IpAddr, u32>>,
    pub live: RwLock<Arc<Live>>,
    /// Le programme dont le schéma est celui de la base. Un rechargement le
    /// tient en écriture tant qu'il migre : aucune lecture ne s'ouvre et
    /// aucun lot d'écritures ne commence pendant ce temps, et une requête
    /// partie avec l'ancien schéma est refusée ensuite.
    pub base: Arc<RwLock<Arc<Program>>>,
    pub writer: Writer,
    secret: [u8; 32],
    /// Clé des curseurs signés, tirée de `secret` (rapport n° 48).
    cursor_key: crate::cursor::CursorKey,
    /// Limite de connexion : échecs et tentatives en cours par couple
    /// (empreinte de l'adresse, client) ; inscriptions tentées par client.
    limiter: Mutex<LoginLimiter>,
    /// Recherches d'une référence par compte et par client (rapport n° 58,
    /// m9).
    ref_limiter: Mutex<ReferenceLimiter>,
    /// Budget de mémoire des envois de fichiers en cours
    /// (`upload_budget_kib`), par envoyeur (compte, sinon client).
    uploads: crate::uploads::Uploads,
    /// Téléchargements de fichiers en cours (rapport n° 59, G3).
    downloads: Arc<crate::serve::Downloads>,
    /// Envois directs au seau admis et pas encore confirmés.
    pub(crate) pending: crate::direct::Pending,
    /// `LINGOT_READS=blocking` : lectures en section bloquante (mesure).
    block_reads: bool,
    /// Voie des requêtes lentes (issue #1) : places des fils à part où
    /// passent les routes dont une exécution a été longue. Une requête qui
    /// attend sa place n'occupe aucun fil du serveur.
    lane: Arc<tokio::sync::Semaphore>,
    /// Parts de la voie tenues par client.
    lane_clients: LaneClients,
    /// Fils de la voie.
    lane_pool: LanePool,
    /// Nombre de rechargements appliqués (mode `dev`).
    reloads: std::sync::atomic::AtomicU64,
    /// Mode `dev`.
    pub dev: bool,
    /// Mode `dev` : erreurs du dernier rechargement refusé (la version
    /// précédente reste servie).
    pub dev_error: RwLock<Option<String>>,
    /// Mode `dev` : le dossier surveillé et l'état de ses sources (date la
    /// plus récente, nombre de fichiers) au dernier chargement, réussi ou
    /// refusé. `/_lingot/dev/status` le compare au disque (`pending`).
    pub dev_seen: std::sync::Mutex<Option<(std::path::PathBuf, crate::Stamp)>>,
    /// Hachages Argon2 simultanés : un par cœur, pour borner la mémoire.
    /// Une place est tenue jusqu'à la fin du hachage, même si la requête est
    /// abandonnée entre-temps.
    hash_slots: Arc<tokio::sync::Semaphore>,
    /// Appels d'extension faits avant la transaction : un par cœur.
    ext_gate: Arc<crate::extgate::ExtGate>,
    /// Compteurs des débits déclarés dans les règles (`limit ...`, banc
    /// n° 4).
    declared: Arc<crate::declared::Declared>,
    /// Mémoire des routes `download ... through` en cours (rapport n° 63,
    /// M2) : la même somme que le budget des envois.
    ext_memory: Arc<crate::extgate::Memory>,
    /// Hachages admis (en attente ou en cours), bornés en tout et par
    /// client : un client au-delà de ses places est refusé tout de suite
    /// (`rate_limited`) ; une file pleine fait attendre au plus
    /// `HASH_QUEUE_WAIT`, puis refuse.
    hash_queue: HashQueue,
    /// Incrémenté à chaque validation d'écriture.
    pub generation: Arc<AtomicU64>,
    /// Supervision : compteurs, séries, journal, accès au tableau de bord.
    pub monitor: Arc<crate::monitor::Monitor>,
    /// Copie brute des lignes de requête, pour les essais (`App::new(..,
    /// Some(tx), ..)`) ; `None` en service : le journal de la supervision
    /// est la seule trace.
    tap: Option<mpsc::Sender<LogLine>>,
    /// Horloge de la source : la seule lecture d'heure de `now()`, `today()`
    /// et des défauts de colonne.
    pub clock: Arc<Clock>,
    /// Réveille le planificateur quand le programme servi change.
    pub(crate) live_changed: tokio::sync::Notify,
    /// Exécutions automatiques réussies et échouées des travaux planifiés.
    pub schedule_runs: AtomicU64,
    pub schedule_failures: AtomicU64,
    /// Réveille le livreur des appels sortants après une validation qui
    /// touche sa file.
    pub(crate) effects_wake: Arc<tokio::sync::Notify>,
    /// Réveille l'exécution des travaux par lots (`in batches`) après une
    /// validation qui en inscrit.
    pub(crate) batches_wake: Arc<tokio::sync::Notify>,
    /// Vrai dès que le serveur s'arrête : les connexions finissent leur
    /// requête puis se ferment, les flux `lingot-live` se terminent.
    pub(crate) stopping: tokio::sync::watch::Sender<bool>,
    /// Messages `lingot_flash` déjà lus : un cookie rejoué n'affiche rien.
    flash_seen: Mutex<crate::flash::Seen>,
    /// Connexion par un fournisseur d'identité : flux en attente, découverte
    /// et clés en cache.
    oidc: crate::oidc::Oidc,
    /// Réduction des images reçues (`file as image(n)`) : places et binaire
    /// du processus de réduction.
    pub images: crate::images::Reducer,
    /// Places des exports CSV en cours (`download ... as csv`).
    pub(crate) exports: crate::csv::Exports,
}

/// Ce qu'une requête apprend en route, pour la supervision : durée
/// d'exécution (vues lues, ou action écrite) et compte de l'appelant.
#[derive(Default)]
pub(crate) struct Trace {
    pub exec_us: u64,
    pub user: Option<u64>,
    /// L'adresse du client : sans compte, c'est elle qui porte le débit des
    /// appels d'extension faits par les vues (13 décembre 2026).
    pub peer: Option<IpAddr>,
    /// Carburant que les lectures de vues de la requête ont dépensé en
    /// appels d'extension (rapport n° 68, m8) : au journal, `ext_fuel`.
    pub ext_fuel: std::cell::Cell<u64>,
    /// Débit déclaré atteint (`limit ...`) : secondes avant la prochaine
    /// place, pour `Retry-After`.
    pub retry_after: Option<u64>,
}

impl Trace {
    fn spent(&self, fuel: u64) {
        self.ext_fuel.set(self.ext_fuel.get().saturating_add(fuel));
    }
}

/// Attache le message interne d'une erreur 5xx à la réponse (jamais envoyé
/// au client) : la supervision le relève, nettoyé.
fn internal(mut r: Resp, e: &dyn std::fmt::Display) -> Resp {
    r.extensions_mut().insert(crate::monitor::Internal(e.to_string()));
    r
}

/// Ce qui identifie le navigateur pour le jeton CSRF et les messages flash.
struct Client<'a> {
    user: Option<u64>,
    session: Option<&'a str>,
    /// Cookie auquel le jeton CSRF est lié : la session, sinon le cookie anonyme.
    binding: Option<&'a str>,
    secure: bool,
}

/// Paramètres lus de l'adresse : valeurs, code du premier paramètre écarté
/// par son `else 'code'`, rangs des paramètres écartés.
type UrlParams<'p> = (Vec<Value>, Option<&'p str>, Vec<usize>);

/// Ce que le rendu d'une page a lu avant de bâtir le HTML.
struct Loaded<'h, 'p> {
    client: Client<'h>,
    params: Vec<Value>,
    /// Le code du premier paramètre mal formé qui porte `else 'code'`.
    soft: Option<&'p str>,
    /// Rangs des paramètres écartés ainsi : les liens de tri et de
    /// pagination ne les recopient pas (rapport n° 48, B4).
    dropped: Vec<usize>,
    loads: Vec<LoadData>,
    /// Cookie de navigateur tiré pour cette page (issue #5) : la page le
    /// pose, et les vues l'ont déjà lu comme `session.visitor`.
    minted: Option<String>,
}

fn header_str(h: &HeaderMap, name: header::HeaderName) -> &str {
    h.get(name).and_then(|v| v.to_str().ok()).unwrap_or("")
}

fn cookie_header(h: &HeaderMap) -> &[u8] {
    h.get(header::COOKIE).map_or(&[], |v| v.as_bytes())
}

/// Le cookie de navigateur d'une requête, s'il est de ce serveur
/// (rapport n° 82, M3) : un aléa et son HMAC sous la clé du serveur. Un
/// cookie choisi par le client ne vaut rien ; la page en pose un neuf.
fn anon_cookie<'a>(secret: &[u8], h: &'a HeaderMap) -> Option<&'a str> {
    cookie(cookie_header(h), ANON_COOKIE).filter(|c| anon_valid(secret, c))
}

const ANON_LEN: usize = 44;

/// Un cookie de navigateur neuf : 128 bits d'aléa, puis 128 bits de leur
/// HMAC, en base64url (44 caractères).
fn mint_anon(secret: &[u8]) -> String {
    let r = auth::b64_encode(&auth::random_bytes::<16>());
    let tag = anon_tag(secret, &r);
    format!("{r}{tag}")
}

fn anon_tag(secret: &[u8], r: &str) -> String {
    let mut m = b"lingot\0anon\0".to_vec();
    m.extend_from_slice(r.as_bytes());
    auth::b64_encode(&auth::hmac_sha256(secret, &m)[..16])
}

fn anon_valid(secret: &[u8], c: &str) -> bool {
    c.len() == ANON_LEN
        && c.is_char_boundary(22)
        && auth::ct_eq(anon_tag(secret, &c[..22]).as_bytes(), &c.as_bytes()[22..])
}

/// `session.visitor` d'une requête (rapport n° 82, M1) : jamais sur
/// `/api/`, où les cookies sont ignorés (appels par jeton et de
/// l'opérateur). Ailleurs, un en-tête `Authorization` n'y change rien :
/// un proxy en authentification Basic l'envoie à chaque page (rapport
/// n° 83, M2).
fn request_visitor(secret: &[u8], req: &Request<Incoming>) -> Option<Arc<str>> {
    if req.uri().path().starts_with("/api/") {
        return None;
    }
    anon_cookie(secret, req.headers()).map(|a| visitor_of(secret, a))
}

/// `session.visitor` pour le cookie de navigateur `anon` (issue #5) :
/// 128 bits de HMAC sous la clé du serveur, en base64url. Il ne révèle pas
/// le cookie : une page peut l'afficher sans livrer la session du
/// navigateur, et personne ne le choisit sans tenir ce cookie.
fn visitor_of(secret: &[u8], anon: &str) -> Arc<str> {
    let mut m = b"lingot\0visitor\0".to_vec();
    m.extend_from_slice(anon.as_bytes());
    Arc::from(auth::b64_encode(&auth::hmac_sha256(secret, &m)[..16]))
}

/// La valeur du cookie de session d'une requête, sans la juger.
pub(crate) fn session_cookie(h: &HeaderMap) -> Option<&str> {
    cookie(cookie_header(h), SESSION_COOKIE)
}

pub(crate) const ERROR_HEADER: header::HeaderName = header::HeaderName::from_static("x-lingot-error");

/// Marque une réponse de son code d'erreur ou de la raison du refus : lisible
/// par l'appelant (`curl -i`) et repris par le journal.
/// En-tête d'un envoi et d'une relecture du module `form` (interface riche,
/// tranche 1) : `<action> <rang>`.
pub(crate) const FORM_HEADER: header::HeaderName = header::HeaderName::from_static("x-lingot-form");

/// Réponse d'un formulaire envoyé par le module `form` : au lieu de la
/// redirection 303, le même message (cookie signé) et l'adresse où aller
/// dans `X-Lingot-Location`, avec le statut du code d'échec (`check ...
/// status 409` : un conflit) ou 200. Une autre réponse (refus du protocole,
/// page 403) reste telle quelle : le module se replie sur l'envoi ordinaire.
/// En-tête d'une relecture par un module client (`lingot.read`) : le nom du
/// chargement de la page à rendre en JSON.
const DATA_HEADER: &str = "x-lingot-data";
/// En-tête d'un appel d'action par un module client (`lingot.act`) : la
/// réponse est du JSON, jamais une redirection.
const CLIENT_HEADER: &str = "x-lingot-module";
/// En-tête exigé par `/_lingot/dev/try/` : une page d'un autre site ne peut
/// pas le poser sans une demande préalable (CORS), que rien n'accorde.
pub const TRY_HEADER: &str = "x-lingot-try";
/// Le dossier (chemin absolu, encodé pour-cent) de l'application que
/// `lingot try` croit essayer : le serveur refuse s'il en sert une autre.
pub const TRY_APP_HEADER: &str = "x-lingot-app";

/// Encodage pour-cent d'un chemin de dossier, pour un en-tête : le même des
/// deux côtés (`lingot try` et la route d'essai).
pub fn pct_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `host` (valeur de `Host`, ou autorité de l'URI) nomme-t-il la boucle
/// locale : `localhost`, `127.0.0.1` ou `[::1]`, avec ou sans port ?
pub(crate) fn loopback_name(host: &str) -> bool {
    host_name(host).is_some_and(|(name, ip)| match ip {
        Some(ip) => ip.is_loopback(),
        None => name.eq_ignore_ascii_case("localhost"),
    })
}

/// `host` est-il une adresse écrite en chiffres, ou `localhost` ? Un nom de
/// domaine peut être résolu vers la machine par qui le possède (DNS
/// rebinding) ; une adresse littérale, non.
pub(crate) fn literal_host(host: &str) -> bool {
    host_name(host).is_some_and(|(name, ip)| ip.is_some() || name.eq_ignore_ascii_case("localhost"))
}

/// Le nom d'un `Host` sans son port, et son adresse s'il en est une. `None`
/// pour une valeur mal formée (port non numérique, crochet non fermé).
fn host_name(host: &str) -> Option<(&str, Option<IpAddr>)> {
    let port_ok = |p: &str| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit());
    if let Some(rest) = host.strip_prefix('[') {
        let (v6, after) = rest.split_once(']')?;
        if !(after.is_empty() || after.strip_prefix(':').is_some_and(port_ok)) {
            return None;
        }
        let ip = v6.parse::<std::net::Ipv6Addr>().ok()?;
        return Some((v6, Some(IpAddr::V6(ip))));
    }
    let name = match host.rsplit_once(':') {
        Some((n, p)) if port_ok(p) => n,
        Some(_) => return None,
        None => host,
    };
    if name.is_empty() {
        return None;
    }
    Some((name, name.parse::<std::net::Ipv4Addr>().ok().map(IpAddr::V4)))
}

/// Les valeurs de `Host` d'une requête : l'en-tête (un seul), et l'autorité
/// de l'URI quand elle en porte une. `None` sans aucune, ou avec deux
/// en-têtes `Host`.
fn request_hosts<B>(req: &Request<B>) -> Option<Vec<&str>> {
    let mut hosts = Vec::new();
    let mut all = req.headers().get_all(header::HOST).iter();
    if let Some(h) = all.next() {
        if all.next().is_some() {
            return None;
        }
        hosts.push(h.to_str().ok()?);
    }
    if let Some(a) = req.uri().authority() {
        hosts.push(a.as_str());
    }
    (!hosts.is_empty()).then_some(hosts)
}

/// La requête s'adresse-t-elle à la boucle locale par son nom ?
pub(crate) fn loopback_host<B>(req: &Request<B>) -> bool {
    request_hosts(req).is_some_and(|hs| hs.iter().all(|h| loopback_name(h)))
}

/// La requête s'adresse-t-elle à une adresse littérale ou à `localhost` ?
pub(crate) fn literal_request_host<B>(req: &Request<B>) -> bool {
    request_hosts(req).is_some_and(|hs| hs.iter().all(|h| literal_host(h)))
}

/// La requête porte-t-elle la marque d'un relais (mandataire, tunnel) ?
pub(crate) fn relayed(headers: &HeaderMap) -> bool {
    headers.keys().any(|k| {
        let k = k.as_str();
        k.starts_with("x-forwarded-") || matches!(k, "forwarded" | "via" | "x-real-ip")
    })
}

/// Actions nommées par les hôtes `lingot-module` d'un gabarit compilé.
fn module_calls(ops: &[Op], called: &mut [bool]) {
    for op in ops {
        match op {
            Op::Module { actions, .. } => {
                for a in actions {
                    if let Some(c) = called.get_mut(*a) {
                        *c = true;
                    }
                }
            }
            Op::If { then, els, .. } => {
                module_calls(then, called);
                module_calls(els, called);
            }
            Op::Each { body, els, .. } => {
                module_calls(body, called);
                module_calls(els, called);
            }
            _ => {}
        }
    }
}

/// Rapport n° 60, M3 : une page dont un hôte porte `lingot-data` répond du
/// HTML ou du JSON à la même adresse selon `X-Lingot-Data` ; un cache qui
/// suit `Vary` ne sert pas l'un pour l'autre. (Le chargeur relit en plus
/// sous une adresse à part, `?_data=1`, pour un cache qui ne
/// suit pas `Vary`.)
fn vary_data(resp: &mut Resp) {
    // Un seul en-tête, `Vary: Accept-Encoding, X-Lingot-Data` : un client
    // qui ne lit que le premier les voit tous.
    let mut all: Vec<String> = resp
        .headers()
        .get_all(header::VARY)
        .iter()
        .filter_map(|v| v.to_str().ok().map(str::to_string))
        .collect();
    all.push("X-Lingot-Data".to_string());
    if let Ok(v) = HeaderValue::from_str(&all.join(", ")) {
        resp.headers_mut().insert(header::VARY, v);
    }
}

/// Chargements nommés par les hôtes `lingot-module` d'un gabarit compilé.
fn module_data(ops: &[Op], found: &mut Vec<ModuleData>) {
    for op in ops {
        match op {
            Op::Module { data: Some(d), .. } if !found.iter().any(|f| f.load == d.load) => found.push(d.clone()),
            Op::If { then, els, .. } => {
                module_data(then, found);
                module_data(els, found);
            }
            Op::Each { body, els, .. } => {
                module_data(body, found);
                module_data(els, found);
            }
            _ => {}
        }
    }
}

/// Réponse à un module client (10 décembre 2026) : ce qui n'est pas déjà du
/// JSON (renvoi à la connexion, page de refus) devient
/// `{"error": {"code": ...}}` avec son statut ; un `fetch` ne suit pas de
/// redirection vers une page.
fn for_client(r: Resp) -> Resp {
    let is_json = r
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| t.starts_with("application/json"));
    if is_json {
        return r;
    }
    let mut out = if r.extensions().get::<LoginNeeded>().is_some() || r.status().is_redirection() {
        json_error(StatusCode::UNAUTHORIZED, "unauthenticated")
    } else {
        let code = r
            .headers()
            .get(ERROR_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(|e| e.split(';').next().unwrap_or(e).trim().to_string())
            .filter(|c| {
                !c.is_empty()
                    && c.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            })
            .unwrap_or_else(|| match r.status() {
                StatusCode::NOT_FOUND => "not_found".to_string(),
                StatusCode::FORBIDDEN => "forbidden".to_string(),
                StatusCode::TOO_MANY_REQUESTS => "rate_limited".to_string(),
                s if s.is_server_error() => "internal".to_string(),
                _ => "bad_request".to_string(),
            });
        let status = if r.status().is_success() {
            StatusCode::BAD_REQUEST
        } else {
            r.status()
        };
        let mut out = json_error(status, &code);
        // La raison complète reste dans l'en-tête, pour le journal.
        if let Some(why) = r.headers().get(ERROR_HEADER) {
            out.headers_mut().insert(ERROR_HEADER, why.clone());
        }
        out
    };
    // Les cookies posés (jeton anonyme, session) suivent la réponse.
    for c in r.headers().get_all(header::SET_COOKIE) {
        out.headers_mut().append(header::SET_COOKIE, c.clone());
    }
    out.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    out
}

fn for_module(live: &Live, action: &Action, mut r: Resp) -> Resp {
    if r.status() != StatusCode::SEE_OTHER {
        return r;
    }
    let Some(mut to) = r.headers_mut().remove(header::LOCATION) else {
        return r;
    };
    // Rapport n° 55, m9 : le module va où dit cet en-tête ; une adresse qui
    // n'est ni une page ni un téléchargement (un `_back` écrit à la main :
    // le flux du direct, une route d'API) devient `/`.
    if !to.to_str().is_ok_and(|t| leads_to_a_page(live, t)) {
        to = HeaderValue::from_static("/");
    }
    // Rapport n° 54, m8 : sans session, la même adresse (la connexion) que
    // le 303 de l'envoi ordinaire, mais un refus, que le module distingue.
    let status = if r.extensions().get::<LoginNeeded>().is_some() {
        r.headers_mut()
            .insert(ERROR_HEADER, HeaderValue::from_static("unauthenticated"));
        StatusCode::UNAUTHORIZED
    } else {
        match r.headers().get(ERROR_HEADER).and_then(|v| v.to_str().ok()) {
            Some(e) => {
                let code = e.split(';').next().unwrap_or(e).trim();
                StatusCode::from_u16(action.status_of(code)).unwrap_or(StatusCode::BAD_REQUEST)
            }
            None => StatusCode::OK,
        }
    };
    *r.status_mut() = status;
    let h = r.headers_mut();
    h.insert(header::HeaderName::from_static("x-lingot-location"), to);
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

/// Vrai si `to` (un chemin local, chaîne de requête comprise) mène à une
/// page ou à un téléchargement de l'application, préfixe de langue compris.
fn leads_to_a_page(live: &Live, to: &str) -> bool {
    let path = to.split(['?', '#']).next().unwrap_or("/");
    let bare = match lang_path(&live.program, path) {
        LangPath::At(_, bare) => bare.to_string(),
        // `/en` va à `/en/`, `/<première langue>/x` à `/x` : une page.
        LangPath::Moved(_) => return true,
    };
    // Rapport n° 56, m10 : les paramètres typés du chemin doivent aussi se
    // lire (`/x/abc` pour `/x/{id}` mène à un 400, pas à une page).
    let typed = |defs: &[ParamDef], path_params: &[usize], segs: &[&str]| {
        path_params.iter().enumerate().all(|(si, pi)| {
            let (Some(def), Some(seg)) = (defs.get(*pi), segs.get(si)) else {
                return false;
            };
            pct_decode(seg, false)
                .is_some_and(|raw| param_from_text(def, Some(raw.as_str()), &live.enums, false).is_ok())
        })
    };
    match live.router.find(&bare, Some(Verb::Get)) {
        Found::Hit(Target::Page(i), segs) => typed(&live.program.pages[i].params, &live.page_path_params[i], &segs),
        Found::Hit(Target::Download(i), segs) => {
            typed(&live.program.downloads[i].params, &live.download_path_params[i], &segs)
        }
        _ => false,
    }
}

/// Marque d'un renvoi à la connexion par un envoi de formulaire (rapport
/// n° 54, m8) : pour le module, `for_module` en fait un 401.
#[derive(Clone, Copy)]
struct LoginNeeded;

fn login_needed(mut r: Resp) -> Resp {
    r.extensions_mut().insert(LoginNeeded);
    r
}

/// Une page rendue pour la réponse même d'un envoi du module `form`
/// (rapport n° 54, M1, M3) : la lecture qui suit la validation de l'action
/// (`None` pour un refus : rien n'a été écrit), le message de l'action, sans
/// cookie, et les champs envoyés, qui désignent le formulaire.
pub(crate) struct Pin<'a> {
    read: Option<&'a lingot_store::db::ReadTx>,
    flash: Vec<(String, String)>,
    sent: &'a [(String, String)],
    /// Rendue une seconde fois, marquée au rang retrouvé.
    again: bool,
}

fn mark(mut r: Resp, why: &str) -> Resp {
    if let Ok(v) = HeaderValue::from_str(why) {
        r.headers_mut().insert(ERROR_HEADER, v);
    }
    // La part d'appels d'extension de l'appelant est comptée par minute :
    // toute réponse qui la dit épuisée (action, vue, page) dit quand revenir.
    // `handle` y met le délai réel (rapport n° 68, m6) ; hors de lui, la
    // minute entière.
    if (why == "extension_rate_limited" || why == "extension_busy" || why == "extension_queue_full")
        && !r.headers().contains_key(header::RETRY_AFTER)
    {
        // Une file pleine se libère vite (rapport n° 78, m1).
        let wait = if why == "extension_queue_full" { "1" } else { "60" };
        r.headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static(wait));
    }
    r
}

/// Adresse du client. Avec `proxies = n`, c'est la n-ième entrée de
/// `X-Forwarded-For` en partant de la fin : celle qu'a écrite le mandataire
/// de confiance le plus éloigné. Les entrées plus à gauche viennent du client
/// et ne sont pas crues. Une entrée `ip:port` ou `[v6]:port` (certains
/// mandataires ajoutent le port) vaut son adresse. Sans entrée lisible
/// (absente, `unknown`...), l'adresse de la connexion : celle du mandataire,
/// partagée par tous ses visiteurs.
pub(crate) fn client_addr(proxies: usize, headers: &HeaderMap, peer: IpAddr) -> IpAddr {
    if proxies == 0 {
        return peer;
    }
    let entries: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .collect();
    entries
        .len()
        .checked_sub(proxies)
        .and_then(|i| forwarded_ip(entries[i]))
        .unwrap_or(peer)
}

/// Rapport n° 69 (B-m3). Avec `proxies` déclaré, une requête venue d'une
/// autre machine sans `X-Forwarded-For` n'est pas passée par le mandataire
/// (il l'écrit toujours) : le port est joignable sans lui, et qui s'y
/// connecte choisit son adresse, donc un compte de débit par requête. Dit
/// une fois, sur la sortie d'erreur. La boucle locale (sonde de santé) ne
/// dit rien.
fn direct_behind_proxy(proxies: usize, headers: &HeaderMap, conn: IpAddr) {
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if proxies == 0 || conn.is_loopback() || headers.contains_key("x-forwarded-for") {
        return;
    }
    if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
        eprintln!("{}", direct_warning(proxies, conn));
    }
}

fn direct_warning(proxies: usize, conn: IpAddr) -> String {
    format!(
        "lingot: warning: `[server] proxies = {proxies}`, but a request came from {conn} without `X-Forwarded-For`: this port is reachable without the proxy. Whoever connects to it directly writes the header and chooses its own address: a new rate-limit account at each request. Let only the proxy reach the port (a firewall rule, or a private network)."
    )
}

/// Une entrée de `X-Forwarded-For` : `ip`, `ip:port`, `[v6]` ou `[v6]:port`.
fn forwarded_ip(entry: &str) -> Option<IpAddr> {
    entry
        .parse::<IpAddr>()
        .ok()
        .or_else(|| entry.parse::<std::net::SocketAddr>().ok().map(|a| a.ip()))
        .or_else(|| {
            entry
                .strip_prefix('[')?
                .strip_suffix(']')?
                .parse::<std::net::Ipv6Addr>()
                .ok()
                .map(IpAddr::V6)
        })
}

fn is_api(path: &str) -> bool {
    path == "/api" || path.starts_with("/api/")
}

fn base(status: StatusCode, ctype: &'static str, body: impl Into<Bytes>) -> Resp {
    let mut r = Response::new(Full::new(body.into()));
    *r.status_mut() = status;
    // Place pour les en-têtes d'une page (sécurité, cookies, `X-Request-Id`)
    // dès la création : agrandir la table en cours de route coûtait autant
    // que de la remplir (mesuré : 280 ns pour 6 en-têtes, 550 ns pour 7).
    *r.headers_mut() = HeaderMap::with_capacity(12);
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(ctype));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

/// Plus long texte cherché par un champ `ui="reference"` (tranche 3).
const REFERENCE_QUERY_MAX: usize = 200;

/// Plus long texte qu'un aperçu Markdown rend (64 Kio).
const MARKDOWN_PREVIEW_MAX: usize = 64 * 1024;

/// L'aperçu d'un champ Markdown : le HTML de `{{markdown x}}`, sans page
/// autour, jamais gardé, sans droit d'exécuter quoi que ce soit s'il était
/// ouvert comme une page.
fn markdown_preview(text: &str) -> Resp {
    let mut r = base(
        StatusCode::OK,
        "text/html; charset=utf-8",
        lingot_ui::markdown::to_html(text),
    );
    r.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox; frame-ancestors 'none'"),
    );
    r
}

fn html(status: StatusCode, body: String) -> Resp {
    let mut r = base(status, "text/html; charset=utf-8", body);
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'self'; frame-ancestors 'none'"),
    );
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    r
}

/// Une page rendue, compressée par gzip pour le client qui l'accepte
/// (rapport n° 47, M10) : les icônes et les classes qui se répètent ne
/// coûtent presque plus rien sur le réseau. Au niveau 6, une fois par
/// réponse ; une page de moins de 1 Kio part telle quelle. Le jeton CSRF y
/// est masqué à chaque réponse (`App::csrf_masked`), contre BREACH.
pub(crate) const HTML_GZIP_MIN: usize = 1024;

fn html_negotiated(headers: &HeaderMap, status: StatusCode, body: String) -> Resp {
    let gzip = body.len() >= HTML_GZIP_MIN && accepts_gzip(headers);
    let mut r = if gzip {
        let gz = lingot_ui::gzip::gzip_level(body.as_bytes(), 6);
        let mut r = html(status, String::new());
        *r.body_mut() = Full::new(Bytes::from(gz));
        r.headers_mut()
            .insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
        r
    } else {
        html(status, body)
    };
    r.headers_mut()
        .insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    r
}

/// Fichier de `static/` : revalidé par `ETag`, jamais exécutable (pas de
/// script, et une politique de contenu fermée pour un SVG ouvert seul).
fn static_file(live: &Live, i: usize, headers: &HeaderMap) -> Resp {
    let file = &live.program.statics[i];
    let (raw, gz) = &live.statics[i];
    revalidated(headers, file.content_type, &file.etag, raw, gz.as_ref(), "no-cache")
}

/// Un fichier de `static/` ou de `public/` est-il du texte, que gzip
/// réduit ? Les images matricielles, les polices `woff2` et les icônes
/// sont déjà compressées.
fn compressible(ctype: &str) -> bool {
    ctype.starts_with("text/") || ctype.starts_with("image/svg") || ctype.starts_with("application/xml")
}

/// Taille en deçà de laquelle un fichier part tel quel : l'en-tête gzip
/// (une vingtaine d'octets) et le travail du client ne valent pas le gain.
const FILE_GZIP_MIN: usize = 256;

/// Le corps d'un fichier servi et, s'il est du texte assez long, sa forme
/// gzip, calculée une fois au chargement du programme (issue #26) et
/// gardée seulement si elle est plus courte.
fn file_bodies(ctype: &str, body: &[u8]) -> (Bytes, Option<Bytes>) {
    let gz = (compressible(ctype) && body.len() >= FILE_GZIP_MIN)
        .then(|| lingot_ui::gzip::gzip(body))
        .filter(|gz| gz.len() < body.len())
        .map(Bytes::from);
    (Bytes::copy_from_slice(body), gz)
}

/// Réponse d'un fichier revalidé par `ETag` (`static/`, `public/`) : la
/// forme gzip pour le client qui l'accepte, avec son propre validateur
/// (`-gz`, comme `immutable`), jamais exécutable (pas de script, et une
/// politique de contenu fermée pour un SVG ouvert seul).
fn revalidated(
    headers: &HeaderMap,
    ctype: &'static str,
    etag: &str,
    raw: &Bytes,
    gz: Option<&Bytes>,
    cache: &'static str,
) -> Resp {
    let gz = gz.filter(|_| accepts_gzip(headers));
    let etag = match gz {
        Some(_) => format!("{}-gz\"", etag.trim_end_matches('"')),
        None => etag.to_string(),
    };
    let fresh = etag_matches(headers, &etag);
    let mut r = if fresh {
        base(StatusCode::NOT_MODIFIED, ctype, Bytes::new())
    } else {
        base(StatusCode::OK, ctype, gz.unwrap_or(raw).clone())
    };
    let h = r.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    if let Ok(v) = HeaderValue::from_str(&etag) {
        h.insert(header::ETAG, v);
    }
    if gz.is_some() && !fresh {
        h.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    }
    if gz.is_some() || compressible(ctype) {
        h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    }
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; sandbox"),
    );
    r
}

/// Fichier de `public/` servi à la racine (9 décembre 2026) : comme un
/// fichier de `static/`, revalidé par `ETag` ; un cache partagé peut le
/// garder (`public, no-cache`).
/// `GET /favicon.ico` sans `public/favicon.ico` (rapport n° 51) : 204, sans
/// corps, qu'un cache garde un jour. Un navigateur demande ce fichier à
/// chaque site qui n'en nomme pas d'autre (`<link rel="icon">`) : une page
/// 404 dans la mise en page coûterait ses lectures à chaque onglet ouvert.
fn no_favicon() -> Resp {
    let mut r = base(StatusCode::NO_CONTENT, "image/x-icon", Bytes::new());
    // Sans corps, pas de type (rapport n° 52, m4).
    r.headers_mut().remove(header::CONTENT_TYPE);
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=86400"));
    r
}

fn public_file(live: &Live, i: usize, headers: &HeaderMap) -> Resp {
    let file = &live.program.publics[i];
    let (raw, gz) = &live.publics[i];
    revalidated(
        headers,
        file.content_type,
        &file.etag,
        raw,
        gz.as_ref(),
        "public, no-cache",
    )
}

/// Une page `cache` (9 décembre 2026), servie depuis sa réponse gardée
/// (rapport n° 52, B3) : un `ETag` fort sur le corps envoyé (`-gz` pour la
/// forme compressée, qui est un autre corps), 304 si le client l'a déjà.
/// Le corps ne varie pas d'un visiteur à l'autre : ni jeton CSRF, ni
/// session, ni message d'action (vérifié à la compilation, E0523).
///
/// Rapport n° 52, B2 : un cache partagé (CDN) la garde la durée déclarée
/// (`s-maxage`) ; le navigateur la revalide à chaque usage (`max-age=0,
/// must-revalidate`), 304 tant qu'elle n'a pas changé : un redéploiement
/// se voit tout de suite, sauf à travers un CDN qui la garde encore.
/// `Content-Language` est posé par l'appelant, qui connaît le programme.
fn cached_page(headers: &HeaderMap, secs: u32, page: &crate::pagecache::Entry) -> Resp {
    let gzip = page.gzip.as_ref().filter(|_| accepts_gzip(headers));
    let etag = if gzip.is_some() {
        format!("\"{}{}\"", page.hex, page.gz_tag)
    } else {
        format!("\"{}\"", page.hex)
    };
    let mut r = html(
        if etag_matches(headers, &etag) {
            StatusCode::NOT_MODIFIED
        } else {
            StatusCode::OK
        },
        String::new(),
    );
    if r.status() == StatusCode::OK {
        match gzip {
            Some(gz) => {
                *r.body_mut() = Full::new(gz.clone());
                r.headers_mut()
                    .insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
            }
            None => *r.body_mut() = Full::new(page.body.clone()),
        }
    }
    let h = r.headers_mut();
    h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    if let Ok(v) = HeaderValue::from_str(&format!("public, max-age=0, must-revalidate, s-maxage={secs}")) {
        h.insert(header::CACHE_CONTROL, v);
    }
    if let Ok(v) = HeaderValue::from_str(&etag) {
        h.insert(header::ETAG, v);
    }
    r
}

/// Rend gardable le corps d'une page `cache` : son empreinte (SHA-256,
/// 10 octets) et, si `gzip`, sa forme compressée. Rapport n° 53, m7 : au
/// niveau le plus haut pour une réponse gardée (`kept`) ; au niveau 6,
/// comme une page ordinaire, pour une réponse servie une seule fois (clé
/// trop longue, réserve pleine), avec son propre `ETag` (`-gz6`) : un
/// `ETag` fort nomme un seul corps.
fn keep_page(body: String, lang: usize, gzip: bool, kept: bool) -> crate::pagecache::Entry {
    let digest = lingot_exec::auth::sha256(body.as_bytes());
    let mut hex = String::with_capacity(20);
    for b in &digest[..10] {
        hex.push_str(&format!("{b:02x}"));
    }
    let gz = gzip.then(|| {
        Bytes::from(if kept {
            lingot_ui::gzip::gzip(body.as_bytes())
        } else {
            lingot_ui::gzip::gzip_level(body.as_bytes(), 6)
        })
    });
    let mut entry = crate::pagecache::Entry::new(hex, Bytes::from(body), gz, lang);
    if !kept {
        entry.gz_tag = "-gz6";
    }
    entry
}

/// Garde de dernière main (9 décembre 2026) : une réponse qui pose un
/// cookie ne sort jamais en `public`. Un cache partagé la servirait, cookie
/// compris, à d'autres visiteurs.
pub(crate) fn never_public_with_cookie(resp: &mut Resp) {
    let public = resp
        .headers()
        .get(header::CACHE_CONTROL)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("public"));
    if public && resp.headers().contains_key(header::SET_COOKIE) {
        resp.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        resp.headers_mut().remove(header::ETAG);
    }
}

/// Le client accepte-t-il gzip ? `Accept-Encoding` lu comme le veut la
/// RFC 9110 (§ 12.5.3) : `gzip` nommé l'emporte sur `*` ; un poids `q` nul,
/// illisible ou NaN refuse ; le nom du paramètre `q` ignore la casse
/// (rapport n° 46, B1).
fn accepts_gzip(headers: &HeaderMap) -> bool {
    let (mut named, mut any): (Option<bool>, Option<bool>) = (None, None);
    for v in headers.get_all(header::ACCEPT_ENCODING) {
        let Ok(v) = v.to_str() else { continue };
        for item in v.split(',') {
            let mut parts = item.split(';');
            let name = parts.next().unwrap_or("").trim();
            let mut weight = 1.0f32;
            for p in parts {
                if let Some((k, q)) = p.split_once('=')
                    && k.trim().eq_ignore_ascii_case("q")
                {
                    weight = q.trim().parse::<f32>().ok().filter(|q| q.is_finite()).unwrap_or(0.0);
                }
            }
            let ok = weight > 0.0;
            if name.eq_ignore_ascii_case("gzip") {
                // Deux mentions : un refus l'emporte.
                named = Some(named.unwrap_or(true) && ok);
            } else if name == "*" {
                any = Some(any.unwrap_or(true) && ok);
            }
        }
    }
    named.or(any).unwrap_or(false)
}

/// Feuille de style d'une application `[ui]` : son nom porte l'empreinte
/// de son contenu, elle se garde donc pour toujours. Compressée une fois,
/// à la vérification ; servie compressée au client qui l'accepte.
fn stylesheet(live: &Live, headers: &HeaderMap) -> Resp {
    let Some(sheet) = &live.program.stylesheet else {
        return error_why(StatusCode::NOT_FOUND, "no_route", "");
    };
    immutable(
        headers,
        &sheet.etag,
        "text/css; charset=utf-8",
        &live.stylesheet,
        &live.stylesheet_gzip,
    )
}

/// Feuille d'un autre thème offert (tranche 4) : servie comme la feuille
/// par défaut.
fn theme_sheet(live: &Live, i: usize, headers: &HeaderMap) -> Resp {
    let (Some(t), Some((raw, gz))) = (
        live.program.stylesheet.as_ref().and_then(|s| s.themes.get(i)),
        live.theme_sheets.get(i),
    ) else {
        return error_why(StatusCode::NOT_FOUND, "no_route", "");
    };
    immutable(headers, &t.etag, "text/css; charset=utf-8", raw, gz)
}

/// Cookie du thème choisi (tranche 4) : le nom d'un thème offert.
pub const THEME_COOKIE: &str = "lingot_theme";

/// Le thème d'une requête : rang dans `Stylesheet::offered`. Le cookie
/// `lingot_theme` s'il nomme un thème offert, sinon `[ui] theme` (0).
fn request_theme(program: &Program, headers: &HeaderMap) -> usize {
    let Some(sheet) = program.stylesheet.as_ref().filter(|s| !s.themes.is_empty()) else {
        return 0;
    };
    cookie(cookie_header(headers), THEME_COOKIE)
        .and_then(|c| sheet.offered().position(|t| t == c))
        .unwrap_or(0)
}

/// Une page rendue lie la feuille du thème de la requête (tranche 4) : le
/// lien écrit à la vérification nomme celle du thème par défaut ; il est
/// remplacé, une fois, par celle du thème choisi. Avec des thèmes offerts,
/// la page dépend du cookie : `Vary: Cookie`.
fn with_theme(program: &Program, theme: usize, body: String) -> String {
    let Some(sheet) = program.stylesheet.as_ref() else {
        return body;
    };
    let Some(t) = theme.checked_sub(1).and_then(|i| sheet.themes.get(i)) else {
        return body;
    };
    body.replacen(
        &format!("<link rel=\"stylesheet\" href=\"{}\">", sheet.path),
        &format!("<link rel=\"stylesheet\" href=\"{}\">", t.path),
        1,
    )
}

fn vary_theme(program: &Program, resp: &mut Resp) {
    if program.stylesheet.as_ref().is_some_and(|s| !s.themes.is_empty()) {
        resp.headers_mut()
            .append(header::VARY, HeaderValue::from_static("Cookie"));
    }
}

/// `GET /_lingot/theme/<nom>?then=/chemin` (tranche 4) : retient le thème
/// choisi (cookie `lingot_theme`, un an) et renvoie vers `then`, comme le
/// choix de la langue. Une préférence d'affichage : ni écriture en base, ni
/// jeton CSRF.
fn choose_theme(live: &Live, idx: usize, query: &str, headers: &HeaderMap) -> Resp {
    let Some(name) = live
        .program
        .stylesheet
        .as_ref()
        .and_then(|s| s.offered().nth(idx))
        .map(str::to_string)
    else {
        return error_page(StatusCode::NOT_FOUND);
    };
    let Some(pairs) = parse_pairs(query) else {
        return error_why(
            StatusCode::BAD_REQUEST,
            "bad_query",
            "the query string is not valid percent-encoded UTF-8",
        );
    };
    if let Some((k, _)) = pairs.iter().find(|(k, _)| k != "then") {
        let k: String = k
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .take(40)
            .collect();
        return error_why(
            StatusCode::BAD_REQUEST,
            "bad_query",
            &format!("unknown parameter `{k}`: the only parameter is `then`, a local path such as `?then=/account`"),
        );
    }
    let then = last(&pairs, "then")
        .and_then(crate::text::local_location)
        .unwrap_or_else(|| "/".into());
    let secure = header_str(headers, header::HeaderName::from_static("x-forwarded-proto")) == "https";
    let mut r = redirect(&then);
    set_cookie(&mut r, THEME_COOKIE, &name, crate::lang::LANG_COOKIE_SECONDS, secure);
    r
}

/// Module d'un composant (tranche 2) : servi comme la feuille, nom à
/// empreinte, gardé pour toujours, compressé une fois à la vérification.
fn ui_script(live: &Live, i: usize, headers: &HeaderMap) -> Resp {
    let (Some(s), Some((raw, gz))) = (live.program.scripts().nth(i), live.scripts.get(i)) else {
        return error_why(StatusCode::NOT_FOUND, "no_route", "");
    };
    immutable(headers, &s.etag, "text/javascript; charset=utf-8", raw, gz)
}

/// Réponse d'un fichier de Lingot à nom d'empreinte : `immutable`, gzip
/// pour le client qui l'accepte.
pub(crate) fn immutable(headers: &HeaderMap, etag: &str, ctype: &'static str, raw: &Bytes, gz: &Bytes) -> Resp {
    // Deux suites d'octets, deux validateurs : l'ETag de la version
    // compressée finit par `-gz` (rapport n° 46, B1).
    let gzip = accepts_gzip(headers);
    let etag = if gzip {
        format!("{}-gz\"", etag.trim_end_matches('"'))
    } else {
        etag.to_string()
    };
    let fresh = etag_matches(headers, &etag);
    let mut r = if fresh {
        base(StatusCode::NOT_MODIFIED, ctype, Bytes::new())
    } else if gzip {
        base(StatusCode::OK, ctype, gz.clone())
    } else {
        base(StatusCode::OK, ctype, raw.clone())
    };
    let h = r.headers_mut();
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
    );
    if gzip && !fresh {
        h.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    }
    h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    if let Ok(v) = HeaderValue::from_str(&etag) {
        h.insert(header::ETAG, v);
    }
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    r
}

/// Ajoute à une page rendue les modules des composants qu'elle emploie
/// (tranche 2) : `<script type="module">` avant `</body>`, seulement si la
/// page porte la classe qui appelle le module. Rien pour une autre page.
fn with_ui_scripts(program: &Program, body: String) -> String {
    with_upload_module(
        program,
        with_client_modules(program, with_component_scripts(program, body)),
    )
}

/// La balise du module `upload`, telle que Lingot l'écrit.
fn upload_tag() -> String {
    format!(
        "<script type=\"module\" src=\"{}\"></script>",
        crate::direct::script().path
    )
}

/// Envoi direct au seau (refonte du stockage, 10 décembre 2026) : une page
/// qui porte un formulaire à fichier reçoit le module `upload` quand un
/// seau est déclaré. Sans lui (JavaScript coupé), le formulaire part comme
/// avant et le serveur relaie.
fn with_upload_module(program: &Program, mut body: String) -> String {
    if program.config.storage.s3.is_none() || !has_attr(&body, " enctype=\"multipart/form-data\"") {
        return body;
    }
    let tag = upload_tag();
    match body.rfind("</body>") {
        Some(at) => body.insert_str(at, &tag),
        None => body.push_str(&tag),
    }
    body
}

/// Une valeur d'attribut `name="value"` dans une balise de la page : le
/// texte d'une page est échappé, mais pas ses guillemets ; seule une vraie
/// balise précède l'attribut d'un `<` sans `>` entre les deux.
fn has_attr(body: &str, attr: &str) -> bool {
    body.match_indices(attr)
        .any(|(i, _)| body[..i].rfind('<').is_some_and(|lt| !body[lt..i].contains('>')))
}

/// Modules client d'une application (10 décembre 2026) : pour chaque module
/// dont la page porte l'hôte, un `<link rel="modulepreload">` qui donne son
/// adresse à empreinte au chargeur, puis le chargeur. Rien pour une page
/// sans hôte.
fn with_client_modules(program: &Program, mut body: String) -> String {
    let Some(client) = &program.client else {
        return body;
    };
    let mut tags = String::new();
    for m in &client.modules {
        if has_attr(&body, &format!(" lingot-module=\"{}\"", m.name)) {
            tags.push_str(&format!(
                "<link rel=\"modulepreload\" href=\"{}\" data-lingot-module=\"{}\">",
                m.path, m.name
            ));
        }
    }
    if tags.is_empty() {
        return body;
    }
    tags.push_str(&format!(
        "<script type=\"module\" src=\"{}\"></script>",
        client.loader.path
    ));
    match body.rfind("</body>") {
        Some(at) => body.insert_str(at, &tags),
        None => body.push_str(&tags),
    }
    body
}

/// La politique de contenu d'une page rendue (10 décembre 2026). Stricte
/// par défaut (`default-src 'self'`) ; une page qui charge un module client
/// reçoit en plus les hôtes déclarés par `[client] hosts` (`connect-src`,
/// `img-src`), une page qui a une carte l'hôte de ses tuiles (`img-src`).
/// Jamais `script-src` ni `style-src` : ni script tiers, ni `eval`, ni
/// style en ligne.
///
/// Avec un seau (refonte du stockage) : son origine dans `img-src` et
/// `media-src` de toute page, puisqu'une image ou un média servi par une
/// route `download` est une redirection vers le seau ; et dans
/// `connect-src` des seules pages qui portent le module d'envoi direct.
fn widens_policy(program: &Program) -> bool {
    program.config.map.is_some() || program.client.is_some() || program.config.storage.s3.is_some()
}

fn apply_policy(program: &Program, body: &str, resp: &mut Resp) {
    if let Some(p) = page_policy(program, body) {
        resp.headers_mut().insert(header::CONTENT_SECURITY_POLICY, p);
    }
}

fn page_policy(program: &Program, body: &str) -> Option<HeaderValue> {
    if !widens_policy(program) {
        return None;
    }
    let mut hosts: Vec<&str> = Vec::new();
    // La page charge du code de l'application : la balise du chargeur.
    let assets = program
        .client
        .as_ref()
        .filter(|a| body.contains(&format!("<script type=\"module\" src=\"{}\"", a.loader.path)));
    if let (Some(c), Some(_)) = (&program.config.client, assets) {
        hosts.extend(c.hosts.iter().map(String::as_str));
    }
    let mut connect: Vec<&str> = hosts.clone();
    let bucket = program.config.storage.s3.as_ref().map(|s| s.origin());
    if let Some(m) = &program.config.map
        // La balise que Lingot a écrite, jamais un texte de la page (un
        // `<` de texte est échappé).
        && program
            .stylesheet
            .iter()
            .flat_map(|s| s.scripts.iter())
            .any(|s| s.name == "map" && body.contains(&format!("<script type=\"module\" src=\"{}\" data-map-tiles=", s.path)))
        && !hosts.contains(&m.origin.as_str())
    {
        hosts.push(&m.origin);
    }
    if let Some(b) = &bucket {
        if !hosts.contains(&b.as_str()) {
            hosts.push(b);
        }
        if body.contains(&upload_tag()) && !connect.contains(&b.as_str()) {
            connect.push(b);
        }
    }
    if hosts.is_empty() && assets.is_none() {
        return None;
    }
    let mut policy = String::from("default-src 'self'");
    if !hosts.is_empty() {
        policy.push_str(&format!("; img-src 'self' {}", hosts.join(" ")));
    }
    if let Some(b) = &bucket {
        policy.push_str(&format!("; media-src 'self' {b}"));
    }
    if !connect.is_empty() {
        policy.push_str(&format!("; connect-src 'self' {}", connect.join(" ")));
    }
    // Rapport n° 60, m2 : le code d'un module peut écrire du HTML que le
    // compilateur n'a pas lu. Un formulaire qu'il y poserait ne part que
    // vers l'application (et les cibles que ses gabarits nomment), et une
    // balise `<base>` ne déplace pas ses liens.
    if let Some(a) = assets {
        policy.push_str("; form-action 'self'");
        for t in &a.form_targets {
            policy.push(' ');
            policy.push_str(t);
        }
        if !a.base_tag {
            policy.push_str("; base-uri 'none'");
        }
    }
    policy.push_str("; frame-ancestors 'none'");
    HeaderValue::from_str(&policy).ok()
}

fn with_component_scripts(program: &Program, mut body: String) -> String {
    let Some(sheet) = &program.stylesheet else {
        return body;
    };
    for s in &sheet.scripts {
        // La classe du composant, entière, dans un attribut `class` : en tête
        // (`class="ui-form"`, interface riche) ou après une autre.
        let used = [" ", "\""].iter().any(|before| {
            let pat = format!("{before}{}", s.class);
            body.match_indices(&pat)
                .any(|(i, m)| matches!(body.as_bytes().get(i + m.len()), Some(b' ' | b'"')))
        });
        if !used {
            continue;
        }
        // Carte : le module lit la source de tuiles et son attribution
        // (`[map]`) sur sa propre balise.
        let conf = match (&program.config.map, s.name.as_str()) {
            (Some(m), "map") => {
                let mut c = String::from(" data-map-tiles=\"");
                crate::text::esc_attr(&m.tiles, &mut c);
                c.push_str("\" data-map-attribution=\"");
                crate::text::esc_attr(&m.attribution, &mut c);
                c.push('"');
                c
            }
            _ => String::new(),
        };
        let tag = format!("<script type=\"module\" src=\"{}\"{conf}></script>", s.path);
        match body.rfind("</body>") {
            Some(at) => body.insert_str(at, &tag),
            None => body.push_str(&tag),
        }
    }
    body
}

/// Nom de fichier pour `Content-Disposition` : la forme ASCII (lettres,
/// chiffres, `.`, `-`, `_` ; tout le reste devient `_`), puis le nom complet
/// encodé en pourcent (RFC 6266). Rien d'autre que ces deux formes n'entre
/// dans l'en-tête.
fn disposition(name: &str) -> String {
    disposition_as("attachment", name)
}

/// `disposition` sous la forme `kind` (`attachment` ou `inline`).
fn disposition_as(kind: &str, name: &str) -> String {
    let mut ascii: String = name
        .chars()
        .take(100)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    // Un nom vide ou qui commence par un point (`.`, `..`, fichier caché)
    // n'est proposé que sous sa forme préfixée : le navigateur préférerait
    // la forme complète si elle était donnée.
    if ascii.is_empty() || ascii.starts_with('.') {
        ascii.insert_str(0, "file");
        return format!("{kind}; filename=\"{ascii}\"");
    }
    let mut out = format!("{kind}; filename=\"{ascii}\"; filename*=UTF-8''");
    pct_encode(name, &mut out);
    out
}

/// Le fichier est une image qu'un navigateur affiche sans rien exécuter :
/// png, jpeg, gif ou webp, reconnue au début du contenu. Ni SVG (un
/// document qui peut porter du script), ni PDF, ni type inconnu.
fn is_image(kind: FileKind) -> bool {
    matches!(kind, FileKind::Png | FileKind::Jpeg | FileKind::Gif | FileKind::Webp)
}

/// `If-None-Match` désigne `etag` : comparaison faible (RFC 9110), `*`
/// compris.
fn etag_matches(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .any(|t| t == "*" || t.strip_prefix("W/").unwrap_or(t) == etag)
}

/// Un fichier téléversé d'une route `download` (magasin d'objets, 10
/// décembre 2026). `ETag` : l'empreinte SHA-256 du contenu (un ETag fort,
/// le même sur toute base qui a ce contenu) ; 304 si le navigateur l'a
/// déjà ; une plage (`Range`) rend 206, une plage hors du fichier 416.
/// Une image est revalidée à chaque usage (`no-cache`) : la règle de la vue
/// est jugée à chaque requête, et l'adresse nomme la ligne, pas le contenu
/// (d'où ni `immutable` ni `max-age`).
///
/// Sans `as image` : toujours en téléchargement (`attachment`), jamais
/// affiché, jamais du HTML, jamais deviné (`nosniff`), `private`. Avec :
/// une image png, jpeg, gif ou webp affichée dans la page (`inline`),
/// jamais exécutée (politique fermée et `sandbox` si on l'ouvre seule),
/// jamais lue par un autre site (`Cross-Origin-Resource-Policy`) ; `shared`
/// : un cache partagé peut la garder (`public`).
#[allow(clippy::too_many_arguments)]
fn object_response(
    file: &FileValue,
    source: crate::serve::Source,
    sha: lingot_store::objects::Sha,
    size: u64,
    headers: &HeaderMap,
    image: bool,
    shared: bool,
    head: bool,
    direct: Option<&dyn lingot_store::objects::Direct>,
    slot: impl FnOnce() -> Option<crate::serve::Slot>,
) -> Resp {
    let etag = format!("\"{}\"", lingot_store::objects::hex(&sha));
    let fresh = etag_matches(headers, &etag);
    let part = if fresh {
        crate::serve::Range::Whole
    } else {
        crate::serve::range(headers, size, &etag)
    };
    let (status, start, len) = match part {
        _ if fresh => (StatusCode::NOT_MODIFIED, 0, 0),
        crate::serve::Range::Whole => (StatusCode::OK, 0, size),
        crate::serve::Range::Part(a, n) => (StatusCode::PARTIAL_CONTENT, a, n),
        crate::serve::Range::Unsatisfiable => (StatusCode::RANGE_NOT_SATISFIABLE, 0, 0),
    };
    // Avec un seau, les octets ne passent pas par le serveur : la règle
    // vient d'être jugée, le navigateur est renvoyé vers une adresse signée
    // de courte durée. `HEAD`, 304 et 416 se répondent ici, sans le seau.
    if let Some(direct) = direct
        && !head
        && len > 0
        && matches!(status, StatusCode::OK | StatusCode::PARTIAL_CONTENT)
    {
        return bucket_redirect(file, &sha, image, direct);
    }
    let mut r = base(status, file.kind.content_type(), Bytes::new());
    let h = r.headers_mut();
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(match (image, shared) {
            (true, true) => "public, no-cache",
            (true, false) => "private, no-cache",
            // Un document téléchargé ne reste dans aucun cache (comme
            // avant le magasin) ; `ETag` et `Range` servent la reprise.
            (false, _) => "private, no-store",
        }),
    );
    if let Ok(v) = HeaderValue::from_str(&etag) {
        h.insert(header::ETAG, v);
    }
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    if image {
        h.insert(
            header::HeaderName::from_static("cross-origin-resource-policy"),
            HeaderValue::from_static("same-origin"),
        );
        let disp = HeaderValue::from_str(&disposition_as("inline", &file.name))
            .unwrap_or(HeaderValue::from_static("inline; filename=\"file\""));
        h.insert(header::CONTENT_DISPOSITION, disp);
    } else {
        let disp = HeaderValue::from_str(&disposition(&file.name))
            .unwrap_or(HeaderValue::from_static("attachment; filename=\"file\""));
        h.insert(header::CONTENT_DISPOSITION, disp);
    }
    match status {
        StatusCode::NOT_MODIFIED => return r,
        StatusCode::RANGE_NOT_SATISFIABLE => {
            if let Ok(v) = HeaderValue::from_str(&format!("bytes */{size}")) {
                h.insert(header::CONTENT_RANGE, v);
            }
            h.insert(header::CONTENT_LENGTH, HeaderValue::from(0u64));
            return r;
        }
        StatusCode::PARTIAL_CONTENT => {
            if let Ok(v) = HeaderValue::from_str(&format!("bytes {start}-{}/{size}", start + len - 1)) {
                h.insert(header::CONTENT_RANGE, v);
            }
        }
        _ => {}
    }
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    // `HEAD` : les en-têtes seuls ; rien n'est lu.
    if head || len == 0 {
        return r;
    }
    // Un corps va partir : une place parmi les téléchargements en cours de
    // ce client et de ce compte (rapport n° 59, G3), tenue jusqu'à sa fin.
    let slot = match &source {
        crate::serve::Source::Store(_) => match slot() {
            Some(s) => Some(s),
            None => return downloads_busy(),
        },
        crate::serve::Source::Memory(_) => None,
    };
    let rx = crate::serve::stream(source, sha, size, start, len, slot);
    r.extensions_mut().insert(crate::csv::Streamed::new(rx));
    r
}

/// La redirection d'un téléchargement vers le seau (refonte du stockage, 10
/// décembre 2026). L'adresse est signée pour `[storage] signed_url_seconds`
/// au plus, et la signature fixe ce que le seau répondra : le type reconnu
/// au contenu (jamais un type exécutable), la disposition (`attachment`,
/// ou `inline` pour une image d'une route `as image`), le nom nettoyé, et
/// la règle de cache. La redirection elle-même n'est gardée par aucun
/// cache : la règle de la vue est jugée à chaque demande. `Referrer-Policy`
/// : l'adresse de la page ne part pas vers le seau.
fn bucket_redirect(
    file: &FileValue,
    sha: &lingot_store::objects::Sha,
    image: bool,
    direct: &dyn lingot_store::objects::Direct,
) -> Resp {
    let (disp, cache) = if image {
        // La même adresse est rendue pendant la moitié de la durée : le
        // navigateur garde l'image ce temps-là, pas plus.
        (
            disposition_as("inline", &file.name),
            format!("private, max-age={}", (direct.ttl() / 2).max(1)),
        )
    } else {
        (disposition(&file.name), "private, no-store".to_string())
    };
    let now = now_micros().div_euclid(1_000_000);
    let url = direct.get_url(sha, file.kind.content_type(), &disp, &cache, now);
    let Ok(location) = HeaderValue::from_str(&url) else {
        return internal(
            error_page(StatusCode::INTERNAL_SERVER_ERROR),
            &"a signed address is not a valid header value",
        );
    };
    let mut r = base(StatusCode::FOUND, "text/plain; charset=utf-8", Bytes::new());
    let h = r.headers_mut();
    h.insert(header::LOCATION, location);
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    r
}

/// Le magasin d'objets n'a pas pris le fichier (seau injoignable, délai
/// dépassé, refus) : 503 `storage`. La cause, qui nomme l'opération et le
/// seau, va au journal du serveur et à la supervision (rapport n° 59, m8).
fn storage_down(e: &dyn std::fmt::Display) -> Resp {
    eprintln!(
        "lingot: error[storage_unreachable]: {e}\n  fix: check that the object store answers and that its keys are valid (`lingot storage <app>` names the store), then retry; nothing was written"
    );
    let mut resp = error_why(
        StatusCode::SERVICE_UNAVAILABLE,
        "storage",
        "the server cannot store the file right now: retry later",
    );
    resp.headers_mut()
        .insert(header::RETRY_AFTER, header::HeaderValue::from_static("5"));
    internal(resp, e)
}

/// Le fichier d'une ligne ne peut pas être servi (rapport n° 60, m11) :
/// 500 `storage`, sans corps (pas un octet ne part, pas même une page), et
/// la cause au journal avec ce qu'il faut pour retrouver la ligne.
fn object_fault(sha: &lingot_store::objects::Sha, reference: u64, what: &str) -> Resp {
    let mut r = base(
        StatusCode::INTERNAL_SERVER_ERROR,
        "text/plain; charset=utf-8",
        Bytes::new(),
    );
    r.headers_mut()
        .insert("x-lingot-error", HeaderValue::from_static("storage"));
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    internal(
        r,
        &format!(
            "error[object_unreadable]: object {} (file reference {reference}) {what}; nothing was served\n  fix: stop the server, run `lingot storage <app> verify --deep` to find the row, then `lingot restore <app> <backup>` puts the object back",
            lingot_store::objects::hex(sha)
        ),
    )
}

/// Les objets d'attente des envois directs que cette requête a retirés de
/// la table : ceux qu'elle n'a pas confirmés à sa sortie (champ refusé,
/// règle, client parti) sont retirés du seau, sans l'attendre.
struct Staged {
    store: Arc<Store>,
    ids: Vec<lingot_store::objects::PendingId>,
}

impl Drop for Staged {
    fn drop(&mut self) {
        let ids = std::mem::take(&mut self.ids);
        if ids.is_empty() {
            return;
        }
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            let store = self.store.clone();
            rt.spawn_blocking(move || {
                let objects = store.objects();
                if let Some(direct) = objects.direct() {
                    for id in ids {
                        let _ = direct.drop_pending(&id);
                    }
                }
            });
        }
    }
}

/// Trop de téléchargements en cours pour ce client, ce compte ou ce
/// serveur : 503 `busy`.
fn downloads_busy() -> Resp {
    let mut resp = error_why(
        StatusCode::SERVICE_UNAVAILABLE,
        "busy",
        "too many files are being downloaded at once by this client or this account: retry in a few seconds",
    );
    resp.headers_mut()
        .insert(header::RETRY_AFTER, header::HeaderValue::from_static("5"));
    resp
}

/// Paramètres d'une route `GET` : segments du chemin, puis chaîne de requête.
/// `else_codes` (une page ; vide ailleurs) : un paramètre de la chaîne de
/// requête qui porte `else 'code'` et arrive mal formé prend son défaut, et
/// le premier de ces codes est rendu avec les valeurs.
fn url_params<'p>(
    defs: &[ParamDef],
    path_params: &[usize],
    segs: &[&str],
    pairs: &[(String, String)],
    enums: &[Vec<String>],
    else_codes: &'p [Option<String>],
) -> Result<UrlParams<'p>, Resp> {
    let mut params = Vec::with_capacity(defs.len());
    let mut soft = None;
    let mut dropped = Vec::new();
    for (pi, def) in defs.iter().enumerate() {
        let from_path = path_params.iter().position(|p| *p == pi);
        let decoded;
        let raw = match from_path {
            Some(si) => match pct_decode(segs[si], false) {
                Some(d) => {
                    decoded = d;
                    Some(decoded.as_str())
                }
                None => {
                    return Err(error_why(
                        StatusCode::BAD_REQUEST,
                        "bad_path",
                        "the path is not valid percent-encoded UTF-8",
                    ));
                }
            },
            None => last(pairs, &def.name),
        };
        match param_from_text(def, raw, enums, false) {
            Ok(v) => params.push(v),
            Err(b) => match (from_path, else_codes.get(pi).and_then(|c| c.as_deref())) {
                (None, Some(code)) => {
                    params.push(def.default.clone());
                    soft = soft.or(Some(code));
                    dropped.push(pi);
                }
                // Un segment du chemin qui ne se lit pas (`/cities/0`,
                // `/cities/abc` pour `{id}`) : l'adresse ne désigne rien,
                // 404 ; la raison et la phrase restent celles du paramètre
                // (26 décembre 2026, suite de #3).
                (Some(_), _) => {
                    let mut r = bad_param_page(&b);
                    *r.status_mut() = StatusCode::NOT_FOUND;
                    return Err(r);
                }
                _ => return Err(bad_param_page(&b)),
            },
        }
    }
    Ok((params, soft, dropped))
}

fn error_page(status: StatusCode) -> Resp {
    error_why(status, "", "")
}

/// Page d'erreur avec sa raison (`data-lingot-reason`) et une phrase qui dit
/// quoi corriger.
pub(crate) fn error_why(status: StatusCode, reason: &str, hint: &str) -> Resp {
    let title = status.canonical_reason().unwrap_or("Error");
    let mut main = String::new();
    main.push_str("<h1 data-lingot-status=\"");
    main.push_str(status.as_str());
    main.push_str("\" data-lingot-reason=\"");
    esc_attr(reason, &mut main);
    main.push_str("\">");
    main.push_str(status.as_str());
    main.push(' ');
    esc_text(title, &mut main);
    main.push_str("</h1>");
    if !hint.is_empty() {
        main.push_str("<p>");
        esc_text(hint, &mut main);
        main.push_str("</p>");
    }
    let mut body = String::from("<!doctype html><html><head><meta charset=\"utf-8\"><title>");
    esc_text(title, &mut body);
    body.push_str("</title></head><body>");
    body.push_str(&main);
    body.push_str("</body></html>");
    let fallback = status.as_str().to_string();
    let mut r = mark(html(status, body), if reason.is_empty() { &fallback } else { reason });
    if !hint.is_empty() {
        r.extensions_mut().insert(ErrorWhy(hint.to_string()));
    }
    // Rapport n° 52, B1 : une page d'erreur n'est jamais indexée.
    r.headers_mut()
        .insert("x-robots-tag", HeaderValue::from_static("noindex"));
    r.extensions_mut().insert(ErrorMain(main));
    r
}

/// Le titre et la phrase d'une page d'erreur, sans le document autour :
/// ce que [`App::in_layout`] place dans la mise en page de l'application.
#[derive(Clone)]
struct ErrorMain(String);

fn bad_param_page(b: &BadParam) -> Resp {
    let mut r = error_why(
        StatusCode::BAD_REQUEST,
        "invalid_param",
        &format!("parameter `{}`: expected {}", b.param, b.expected),
    );
    // Issue #7 : de quoi rendre la forme de l'API à un programme.
    r.extensions_mut().insert(b.clone());
    r
}

/// Le code d'une erreur vient d'un `check` de l'application : il ne se
/// renomme pas (rapport n° 81, M1).
#[derive(Clone, Copy)]
struct AuthorCode;

/// L'explication d'une page d'erreur (issue #7), gardée pour la forme JSON
/// d'un téléchargement demandé par un programme.
#[derive(Clone)]
struct ErrorWhy(String);

/// Taille au plus du message d'un échec (code, champ, valeurs saisies),
/// avant encodage : le cookie signé reste sous les 4 Kio qu'un navigateur
/// garde.
const FLASH_INPUT_BYTES: usize = 2800;

/// Rang d'un formulaire (`_form`) : un entier de 1 à 999 999, écrit sans
/// zéro de tête.
fn form_rank(k: &str) -> Option<u32> {
    let ok = (1..=6).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_digit()) && !k.starts_with('0');
    ok.then(|| k.parse().ok()).flatten()
}

const CSRF_HINT: &str = "missing or invalid CSRF token: GET the page that contains the form, keep the cookies it sets, and post the form's hidden `_csrf` field with them";

/// Langue de la requête : rang dans `program.i18n.langs` (0 sans
/// traductions).
fn request_lang(program: &Program, headers: &HeaderMap) -> usize {
    match &program.i18n {
        Some(i18n) => crate::lang::choose(
            i18n,
            cookie(cookie_header(headers), crate::lang::LANG_COOKIE),
            header_str(headers, header::ACCEPT_LANGUAGE),
        ),
        None => 0,
    }
}

/// Langue dans le chemin (`[i18n] path = true`, 9 décembre 2026) : la
/// langue et le chemin sans son préfixe, ou la redirection vers l'adresse
/// stable. Jamais selon `Accept-Language` ni un cookie : un robot
/// d'indexation reçoit toujours la même réponse à la même adresse.
pub(crate) enum LangPath<'a> {
    /// Rang de la langue, et chemin de la page sans préfixe.
    At(usize, &'a str),
    /// `/en` sans barre finale va à `/en/` ; `/<langue par défaut>/x` va à
    /// `/x`.
    Moved(String),
}

pub(crate) fn lang_path<'a>(program: &Program, path: &'a str) -> LangPath<'a> {
    if !program.config.lang_path {
        return LangPath::At(0, path);
    }
    let rest = &path[1.min(path.len())..];
    let (first, tail) = match rest.find('/') {
        Some(i) => (&rest[..i], Some(&rest[i..])),
        None => (rest, None),
    };
    let Some(i) = program.config.languages.iter().position(|c| c == first) else {
        return LangPath::At(0, path);
    };
    match (i, tail) {
        (0, t) => LangPath::Moved(t.unwrap_or("/").to_string()),
        (_, None) => LangPath::Moved(format!("{path}/")),
        (i, Some(t)) => LangPath::At(i, t),
    }
}

/// Langue d'une page : celle du chemin quand la langue y est, sinon celle
/// de la requête (cookie, `Accept-Language`).
fn lang_of(program: &Program, path: &str, headers: &HeaderMap) -> usize {
    if program.config.lang_path {
        match lang_path(program, path) {
            LangPath::At(i, _) => i,
            LangPath::Moved(_) => 0,
        }
    } else {
        request_lang(program, headers)
    }
}

/// `Content-Language` d'une page d'une application traduite ; et, à deux
/// langues ou plus, `Vary: Cookie, Accept-Language` : la page dépend de ces
/// deux en-têtes, un cache ne doit pas servir l'une pour l'autre (après le
/// rapport n° 43 ; les pages restent `no-store`).
fn content_language(program: &Program, lang: usize, resp: &mut Resp) {
    let Some(i18n) = program.i18n.as_ref() else { return };
    if let Some(l) = i18n.langs.get(lang)
        && let Ok(v) = HeaderValue::from_str(&l.code)
    {
        resp.headers_mut().insert(header::CONTENT_LANGUAGE, v);
    }
    // La langue dans le chemin : la page ne dépend ni du cookie ni de
    // `Accept-Language`.
    if i18n.langs.len() > 1 && !program.config.lang_path {
        resp.headers_mut()
            .append(header::VARY, HeaderValue::from_static("Cookie, Accept-Language"));
    }
}

/// `GET /_lingot/lang/<code>?then=/chemin` : retient la langue choisie
/// (cookie `lingot_lang`, un an) et renvoie vers `then`, un chemin du même
/// site (sinon `/`). Aucune écriture en base : la préférence vit dans le
/// navigateur.
fn choose_lang(live: &Live, idx: usize, query: &str, headers: &HeaderMap) -> Resp {
    let Some(code) = live.program.config.languages.get(idx) else {
        return error_page(StatusCode::NOT_FOUND);
    };
    let Some(pairs) = parse_pairs(query) else {
        return error_why(
            StatusCode::BAD_REQUEST,
            "bad_query",
            "the query string is not valid percent-encoded UTF-8",
        );
    };
    if let Some((k, _)) = pairs.iter().find(|(k, _)| k != "then") {
        let name: String = k
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .take(40)
            .collect();
        return error_why(
            StatusCode::BAD_REQUEST,
            "bad_query",
            &format!("unknown parameter `{name}`: the only parameter is `then`, a local path such as `?then=/account`"),
        );
    }
    let then = last(&pairs, "then")
        .and_then(crate::text::local_location)
        .unwrap_or_else(|| "/".into());
    // Langue dans le chemin : la même page dans cette langue, sans cookie.
    if live.program.config.lang_path {
        let (path, query) = then.split_once('?').unwrap_or((&then, ""));
        // Rapport n° 51, m2 : `/en` se lit `/en/`, `/fr/x` (la première
        // langue sous son préfixe) se lit `/x` : la forme stable d'abord,
        // puis le chemin sans préfixe.
        let bare = match lang_path(&live.program, path) {
            LangPath::At(_, bare) => bare.to_string(),
            LangPath::Moved(to) => match lang_path(&live.program, &to) {
                LangPath::At(_, bare) => bare.to_string(),
                LangPath::Moved(again) => again,
            },
        };
        let root = if idx == 0 { "/".to_string() } else { format!("/{code}/") };
        let mut to = if idx == 0 { bare } else { format!("/{code}{bare}") };
        if !query.is_empty() {
            to.push('?');
            to.push_str(query);
        }
        // Rapport n° 51, M1 : validé après la réécriture ; sinon la racine
        // de la langue.
        return redirect(if crate::text::location_ok(&to) { &to } else { &root });
    }
    let secure = header_str(headers, header::HeaderName::from_static("x-forwarded-proto")) == "https";
    let mut r = redirect(&then);
    set_cookie(
        &mut r,
        crate::lang::LANG_COOKIE,
        code,
        crate::lang::LANG_COOKIE_SECONDS,
        secure,
    );
    r
}

/// Les en-têtes d'où se lisent le visiteur (session, liaison anonyme), sa
/// langue et son thème : aucun pour une page `cache`, rendue comme pour un
/// visiteur anonyme (rapport n° 51, C1).
fn visitor_headers<'h>(page: &Page, headers: &'h HeaderMap) -> &'h HeaderMap {
    static NONE: std::sync::LazyLock<HeaderMap> = std::sync::LazyLock::new(HeaderMap::new);
    if page.cache.is_some() { &NONE } else { headers }
}

/// Paramètres déclarés de la chaîne de requête d'une page `cache`, réencodés
/// (rapport n° 51, m7) : les autres (`utm_source`, `fbclid`...) sont
/// ignorés, si bien que le corps ne dépend que d'eux. Une chaîne mal
/// encodée reste telle quelle : la page répond 400 comme ailleurs.
fn declared_query(params: &[ParamDef], query: &str) -> Option<String> {
    let pairs = parse_pairs(query)?;
    let mut out = String::new();
    for (k, v) in pairs {
        if params.iter().any(|p| p.name == k) {
            if !out.is_empty() {
                out.push('&');
            }
            crate::text::pct_encode(&k, &mut out);
            out.push('=');
            crate::text::pct_encode(&v, &mut out);
        }
    }
    Some(out)
}

/// Une redirection 303. Toute adresse passe par
/// [`crate::text::location_ok`] (rapport n° 51, M1) : sinon `/`.
fn redirect(to: &str) -> Resp {
    redirect_with(StatusCode::SEE_OTHER, to)
}

fn redirect_with(status: StatusCode, to: &str) -> Resp {
    let mut r = html(status, String::new());
    let to = if crate::text::location_ok(to) { to } else { "/" };
    let loc = HeaderValue::from_str(to).unwrap_or(HeaderValue::from_static("/"));
    r.headers_mut().insert(header::LOCATION, loc);
    r
}

fn json(status: StatusCode, body: String) -> Resp {
    base(status, "application/json", body)
}

fn json_error(status: StatusCode, code: &str) -> Resp {
    mark(
        json(status, format!("{{\"error\":{{\"code\":{}}}}}", json_str(code))),
        code,
    )
}

/// Nom, dans les réponses JSON des routes `expose`, d'un code d'erreur que le
/// serveur produit lui-même : celui de `[api.errors]`, sinon le code tel
/// quel. Sans la section, un test de longueur ; avec, une recherche sur
/// vingt entrées au plus, sur le seul chemin d'erreur. Un code de `check` de
/// la source ne passe jamais par ici.
fn api_code<'a>(live: &'a Live, code: &'a str) -> &'a str {
    let renamed = &live.program.config.api_errors;
    if renamed.is_empty() {
        return code;
    }
    renamed.iter().find(|(k, _)| k == code).map_or(code, |(_, v)| v)
}

/// Erreur JSON d'un code du serveur : le corps porte le nom du contrat
/// (`[api.errors]`), l'en-tête `X-Lingot-Error` et le journal le code
/// d'origine.
/// Issue #7 : l'erreur d'un `download` demandé par un programme (un
/// `Accept` sans `text/html` : `fetch`, `curl`, un client d'API) prend la
/// forme des erreurs de l'API, `{"error":{"code":...}}` avec les noms de
/// `[api.errors]`, et l'explication de la page dans `why` ; `invalid_param`
/// garde `param` et `expected`, comme par l'API. Un navigateur qui suit un
/// lien garde la page d'erreur.
/// Le statut, `Retry-After` et `X-Lingot-Error` ne changent pas ; un renvoi
/// à la connexion (303) non plus.
fn download_error_form(live: &Live, headers: &HeaderMap, resp: Resp) -> Resp {
    // Sans `Accept`, la page d'erreur, comme avant : seul un `Accept` qui
    // ne nomme pas `text/html` désigne un programme.
    let accept: Vec<&str> = headers
        .get_all(header::ACCEPT)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect();
    let wants_html = accept.is_empty() || accept.iter().any(|v| v.to_ascii_lowercase().contains("text/html"));
    if resp.status().as_u16() < 400 || !resp.headers().contains_key(ERROR_HEADER) {
        return resp;
    }
    let mut resp = resp;
    resp.headers_mut()
        .append(header::VARY, HeaderValue::from_static("Accept"));
    if wants_html {
        return resp;
    }
    let Some(code) = resp
        .headers()
        .get(ERROR_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or(v).trim().to_string())
    else {
        return resp;
    };
    // Les noms de l'API : `forbidden` pour une règle, `internal` pour une
    // panne (rapport n° 81, m1).
    let code = if code == "policy" {
        "forbidden".to_string()
    } else if resp.status() == StatusCode::INTERNAL_SERVER_ERROR {
        "internal".to_string()
    } else {
        code
    };
    // Rapport n° 81, M1 : le code d'un `check` de l'application ne se
    // renomme pas, comme par l'API.
    let authored = resp.extensions().get::<AuthorCode>().is_some();
    let shown = if authored { code.as_str() } else { api_code(live, &code) };
    // Rapport n° 81, m2 : l'API ne nomme pas les vues ; un refus, une ligne
    // absente ou une panne ne portent pas d'explication.
    let explains = !matches!(code.as_str(), "forbidden" | "not_found" | "internal");
    let mut out = if let Some(b) = resp.extensions().get::<BadParam>() {
        json_bad_param(live, b)
    } else if let Some(ErrorWhy(why)) = resp.extensions().get::<ErrorWhy>().filter(|_| explains) {
        mark(
            json(
                resp.status(),
                format!(
                    "{{\"error\":{{\"code\":{},\"why\":{}}}}}",
                    json_str(shown),
                    json_str(why)
                ),
            ),
            &code,
        )
    } else {
        mark(
            json(resp.status(), format!("{{\"error\":{{\"code\":{}}}}}", json_str(shown))),
            &code,
        )
    };
    for name in [header::RETRY_AFTER, ERROR_HEADER, header::VARY] {
        if let Some(v) = resp.headers().get(&name) {
            out.headers_mut().insert(name, v.clone());
        }
    }
    out
}

fn api_error(live: &Live, status: StatusCode, code: &str) -> Resp {
    mark(
        json(
            status,
            format!("{{\"error\":{{\"code\":{}}}}}", json_str(api_code(live, code))),
        ),
        code,
    )
}

/// Le refus d'une règle jugée avec les seuls paramètres valides (`Some`) :
/// `Forbidden`, ou l'erreur de son calcul. `None` si elle admet l'appelant,
/// ou si elle lit un paramètre absent ou mal formé et ne se juge donc pas.
#[allow(clippy::too_many_arguments)]
fn refuses<R: Reader>(
    schema: &Schema,
    r: &R,
    policy: &Policy,
    nvals: usize,
    nslots: usize,
    params: &[Option<Value>],
    user: Option<u64>,
    now: i64,
    spent: &std::cell::Cell<u64>,
    not_found: bool,
    unless: Option<&CExpr>,
) -> Option<ExecError> {
    if user.is_none() || !matches!(policy, Policy::Expr(_)) {
        return None;
    }
    if policy_params(policy)
        .iter()
        .any(|i| !params.get(*i).is_some_and(Option::is_some))
    {
        return None;
    }
    let mut vals: Vec<Value> = params.iter().map(|v| v.clone().unwrap_or(Value::Null)).collect();
    vals.resize(nvals.max(vals.len()), Value::Null);
    // `spent` : le budget de la requête, partagé par les règles d'un `or` de
    // vues (rapport n° 33, B1).
    let ex = Exec::new(schema, r, &vals, user, now).sharing(spent);
    // Issue #11 : `else not_found` refuse comme une ligne absente.
    let mut s = Slots::new(nslots);
    match check_policy(&ex, policy, &mut s).err() {
        Some(ExecError::Forbidden) if not_found => {
            Some(lingot_exec::eval::refusal(&ex, unless, &mut s).unwrap_or_else(|e| e))
        }
        e => e,
    }
}

fn json_bad_param(live: &Live, b: &BadParam) -> Resp {
    let body = format!(
        "{{\"error\":{{\"code\":{},\"param\":{},\"expected\":{}}}}}",
        json_str(api_code(live, "invalid_param")),
        json_str(&b.param),
        json_str(&b.expected)
    );
    mark(json(StatusCode::BAD_REQUEST, body), "invalid_param")
}

/// Le code vient d'un `check` de l'action : l'auteur l'a écrit, il ne se
/// renomme pas.
fn action_check_code(action: &Action, code: &str) -> bool {
    action
        .stmts
        .iter()
        .any(|s| matches!(s, CStmt::Check { code: c, .. } if c == code))
}

/// Erreur JSON d'une vue lue par une route `expose`. Un `check` de la vue
/// rend son code tel quel, au statut de ce `check` ; tout autre code vient
/// du serveur.
fn api_view_error(live: &Live, view: &View, e: &ExecError) -> Resp {
    match e {
        ExecError::Failed(code) if view.checks.iter().any(|k| k.code == *code) => json_error(
            StatusCode::from_u16(view.status_of(code)).unwrap_or(StatusCode::BAD_REQUEST),
            code,
        ),
        _ => with_internal(api_error(live, exec_status(e), exec_code(e)), e),
    }
}

/// Le message interne d'une erreur d'exécution : celui de la base, sinon
/// le code.
fn exec_message(e: &ExecError) -> String {
    match e {
        ExecError::Store(s) => s.to_string(),
        other => exec_code(other).to_string(),
    }
}

/// Attache le message interne si l'erreur est celle de la base (5xx).
fn with_internal(r: Resp, e: &ExecError) -> Resp {
    match e {
        ExecError::Store(s) => internal(r, s),
        _ => r,
    }
}

/// Un paramètre `file` nommé par un appel de l'API : jamais admis.
fn file_by_api(def: &ParamDef) -> BadParam {
    BadParam {
        param: def.name.clone(),
        expected: "no value: a `file` is sent by a form of a page (`multipart/form-data`), never through the JSON API"
            .to_string(),
    }
}

fn unknown_param(name: &str) -> BadParam {
    BadParam {
        param: name.to_string(),
        expected: "a declared parameter, given once".to_string(),
    }
}

fn set_cookie(r: &mut Resp, name: &str, value: &str, max_age: i64, secure: bool) {
    let c = format!(
        "{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{}",
        if secure { "; Secure" } else { "" }
    );
    if let Ok(v) = HeaderValue::from_str(&c) {
        r.headers_mut().append(header::SET_COOKIE, v);
    }
}

fn exec_status(e: &ExecError) -> StatusCode {
    match e {
        ExecError::Unauthenticated => StatusCode::UNAUTHORIZED,
        ExecError::Forbidden => StatusCode::FORBIDDEN,
        ExecError::NotFound => StatusCode::NOT_FOUND,
        // Un module d'extension qui piège : une faute du serveur, pas de
        // l'appelant. Compté comme tel par la supervision.
        ExecError::Failed(code) if code == "extension_failed" => StatusCode::INTERNAL_SERVER_ERROR,
        // Rapport n° 61, M1 : la part d'appels d'extension de cet appelant
        // est dépensée pour la minute.
        ExecError::Failed(code)
            if code == "extension_rate_limited" || code == "extension_busy" || code == "extension_queue_full" =>
        {
            StatusCode::TOO_MANY_REQUESTS
        }
        ExecError::BadCursor | ExecError::Failed(_) | ExecError::Bound(..) => StatusCode::BAD_REQUEST,
        ExecError::Store(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// Code et raison d'un refus de place pour un appel d'extension (issue
/// #25). Chacun nomme le réglage qui le lève : l'agent d'Atlas, devant un
/// seul message pour les deux, avait relevé `budgets_per_minute` alors que
/// c'était la file qui refusait.
pub(crate) fn refusal_why(
    r: crate::extgate::Refused,
    ext: &lingot_check::ir::ExtBounds,
    budgets: u32,
) -> (&'static str, String) {
    match r {
        crate::extgate::Refused::Spent => (
            "extension_rate_limited",
            format!(
                "this caller has spent its fuel of extension calls for the minute ({budgets} full budgets, before or in the transaction): wait for the next minute (`Retry-After`), or raise `[extensions] budgets_per_minute` in lingot.toml (`lingot access` shows the accounts)"
            ),
        ),
        crate::extgate::Refused::Queue => (
            "extension_queue_full",
            format!(
                "this caller already has {} requests with an extension call running or waiting; visitors without an account from one address are one caller: retry (`Retry-After`), or raise `[extensions] caller_waiting` (up to 1024), and `caller_share_percent` ({} %) to run more of them at once",
                ext.caller_waiting, ext.caller_share_percent
            ),
        ),
    }
}

/// Empreinte des arbres (tables et index) d'un programme : elle change
/// quand une migration ajoute, retire ou change un index.
fn index_fingerprint(program: &Program) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    program.schema.trees.hash(&mut h);
    h.finish()
}

pub(crate) fn exec_code(e: &ExecError) -> &str {
    match e {
        ExecError::Unauthenticated => "unauthenticated",
        ExecError::Forbidden => "forbidden",
        ExecError::NotFound => "not_found",
        ExecError::BadCursor => "invalid_cursor",
        ExecError::Failed(c) => c,
        ExecError::Bound(c, _) => c,
        ExecError::Store(_) => "internal",
    }
}

/// Rapport n° 67 (m3, m4) : la phrase d'une borne qui a cédé (la colonne, la
/// clé `max_bytes` à relever, la sortie), pour l'en-tête `X-Lingot-Error` du
/// mode `dev`. Servie, l'application ne rend que le code : son appelant n'a
/// pas à lire le schéma ; la phrase est au journal du serveur.
fn bound_why(dev: bool, e: &ExecError) -> Option<String> {
    match e {
        ExecError::Bound(code, why) if dev => {
            let why = why.strip_prefix("lingot: ").unwrap_or(why);
            let why = why.strip_prefix(code).map_or(why, |w| w.trim_start_matches([':', ' ']));
            Some(format!("{code}; {why}"))
        }
        _ => None,
    }
}

/// Page d'erreur d'une vue ou d'une action refusée.
fn exec_page(e: &ExecError, name: &str) -> Resp {
    let hint = match e {
        ExecError::Forbidden => format!("the policy of `{name}` refused this user"),
        // Rapport n° 84, m5 : le même texte pour une ligne absente et pour un
        // refus `else not_found`, et juste pour une action.
        ExecError::NotFound => format!("`{name}`: not found"),
        ExecError::BadCursor => "the cursor does not belong to this view and these filters".to_string(),
        _ => String::new(),
    };
    let reason = match e {
        ExecError::Forbidden => "policy",
        other => exec_code(other),
    };
    with_internal(error_why(exec_status(e), reason, &hint), e)
}

/// Valeur d'un argument de vue d'une page ou d'un `download`. Un paramètre
/// `int` promu vers un décimal est mis à l'échelle exactement ; s'il ne tient
/// pas sur 64 bits, l'appel s'arrête avec `overflow`, comme tout `int` promu
/// dans une vue.
fn arg_value(a: &ArgSrc, def: &ParamDef, params: &[Value], user: Option<u64>) -> Result<Value, ExecError> {
    Ok(match a {
        ArgSrc::Param(i) => params[*i].clone(),
        ArgSrc::Scaled(i, s) => match &params[*i] {
            Value::Int(n) => Value::Int(
                n.checked_mul(lingot_store::value::pow10(*s))
                    .ok_or_else(|| ExecError::Failed("overflow".into()))?,
            ),
            v => v.clone(),
        },
        ArgSrc::Const(v) => v.clone(),
        ArgSrc::SessionUser => user.map_or(Value::Null, Value::Id),
        ArgSrc::Default => def.default.clone(),
    })
}

/// Page d'erreur d'une vue chargée par une page ou un `download`. Un `check`
/// échoué rend la page du statut de ce `check`, son code pour raison.
fn view_page(e: &ExecError, view: &View) -> Resp {
    match e {
        ExecError::Failed(code) if view.checks.iter().any(|k| k.code == *code) => {
            let mut r = error_why(
                StatusCode::from_u16(view.status_of(code)).unwrap_or(StatusCode::BAD_REQUEST),
                code,
                &format!("a `check` of view `{}` refused these parameters", view.name),
            );
            // Rapport n° 81, M1 : le code d'un `check` est écrit par
            // l'auteur ; `[api.errors]` ne le renomme pas.
            r.extensions_mut().insert(AuthorCode);
            r
        }
        _ => exec_page(e, &view.name),
    }
}

/// Ce qu'un paramètre `limit` doit être pour une vue `page n max m`.
fn bad_limit(max: u64) -> BadParam {
    BadParam {
        param: "limit".to_string(),
        expected: format!("an integer from 1 to {max}"),
    }
}

/// Taille de page demandée à l'API par le texte `raw`. Vide : 400, comme
/// toute valeur mal formée (agent neuf de Notes, 26 décembre 2026) ; aucun
/// formulaire n'envoie `limit` à l'API, et l'absence donne déjà la taille
/// déclarée. Une page, elle, reçoit `limit` comme un de ses paramètres.
fn limit_from_text(raw: &str, max: u64) -> Result<Option<u64>, BadParam> {
    let digits = raw.len() <= 4 && raw.bytes().all(|b| b.is_ascii_digit());
    match raw.parse::<u64>() {
        Ok(n) if digits && (1..=max).contains(&n) => Ok(Some(n)),
        _ => Err(bad_limit(max)),
    }
}

/// Valeurs distinctes d'un choix multiple au plus (rapport n° 58, M1). Un
/// `<select multiple>` n'envoie jamais deux fois une option ; mille choix
/// dépassent ce qu'une page propose à cocher.
pub(crate) const MULTI_MAX_VALUES: usize = 1000;

/// Interface riche, tranche 3 (10 décembre 2026) : les paramètres de
/// l'action `action` qu'un `<select multiple>` nomme (`multi`) reçoivent
/// la liste de leurs valeurs, dans l'ordre, en un document `json` :
/// `tags=3&tags=8` donne `[3,8]`. Chaque valeur est un identifiant (un
/// entier de 1 à 2^53 − 1, la borne d'un `id`, sans zéro en tête ni signe) ;
/// sinon le texte `[`, que la lecture du paramètre refuse (`invalid_param`
/// sur ce champ). Rapport n° 58 (M1, m6) : un doublon, forcément forgé, est
/// retiré (le premier reste, l'ordre est gardé) ; plus de
/// `MULTI_MAX_VALUES` valeurs distinctes : `invalid_param`.
/// Aucune valeur : le paramètre est absent et prend son défaut.
fn gather_lists(
    pairs: Vec<(String, String)>,
    multi: &[(usize, usize)],
    action: usize,
    params: &[ParamDef],
) -> Vec<(String, String)> {
    let names: Vec<&str> = multi
        .iter()
        .filter(|m| m.0 == action)
        .filter_map(|m| params.get(m.1).map(|p| p.name.as_str()))
        .collect();
    if names.is_empty() {
        return pairs;
    }
    let id = |v: &str| -> Option<u64> {
        if v.is_empty() || v.len() > 16 || v.starts_with('0') || !v.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        v.parse::<u64>().ok().filter(|n| *n <= lingot_store::rows::MAX_ID)
    };
    struct List {
        name: String,
        ids: Vec<u64>,
        seen: std::collections::HashSet<u64>,
        good: bool,
    }
    let mut out: Vec<(String, String)> = Vec::with_capacity(pairs.len());
    let mut lists: Vec<List> = Vec::new();
    for (k, v) in pairs {
        if !names.contains(&k.as_str()) {
            out.push((k, v));
            continue;
        }
        let i = match lists.iter().position(|l| l.name == k) {
            Some(i) => i,
            None => {
                lists.push(List {
                    name: k,
                    ids: Vec::new(),
                    seen: std::collections::HashSet::new(),
                    good: true,
                });
                lists.len() - 1
            }
        };
        let l = &mut lists[i];
        if !l.good {
            continue;
        }
        match id(&v) {
            Some(n) if l.seen.contains(&n) => {}
            Some(n) if l.ids.len() < MULTI_MAX_VALUES => {
                l.seen.insert(n);
                l.ids.push(n);
            }
            _ => l.good = false,
        }
    }
    for l in lists {
        let v = if l.good {
            let items: Vec<String> = l.ids.iter().map(|n| n.to_string()).collect();
            format!("[{}]", items.join(","))
        } else {
            "[".to_string()
        };
        out.push((l.name, v));
    }
    out
}

fn last<'a>(pairs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    pairs.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

#[cfg(test)]
mod login_window {
    use super::{LOGIN_WINDOW, over_limit};
    use std::collections::VecDeque;

    const S: i64 = 1_000_000;

    #[test]
    fn ten_failures_across_a_minute_boundary_are_blocked() {
        // L'ancien compte par minute d'horloge remettait tout à zéro à 60 s :
        // dix échecs à 59 s puis dix à 61 s passaient.
        let mut f = VecDeque::new();
        for _ in 0..9 {
            assert!(!over_limit(&mut f, 59 * S, 10, true));
        }
        assert!(over_limit(&mut f, 59 * S, 10, true));
        assert!(over_limit(&mut f, 61 * S, 10, false));
        // Toujours bloqué juste avant la minute écoulée depuis ces échecs…
        assert!(over_limit(&mut f, 59 * S + LOGIN_WINDOW - 1, 10, false));
        // … et libre à la minute pile.
        assert!(!over_limit(&mut f, 59 * S + LOGIN_WINDOW, 10, false));
    }

    #[test]
    fn spread_failures_slide_out_one_by_one() {
        let mut f = VecDeque::new();
        for i in 0..10 {
            over_limit(&mut f, i * 6 * S, 10, true);
        }
        assert_eq!(f.len(), 10);
        // À 60 s le premier échec (0 s) sort : neuf dans la minute.
        assert!(!over_limit(&mut f, 60 * S, 10, false));
        // Un échec de plus et c'est de nouveau bloqué, pas avant.
        assert!(over_limit(&mut f, 60 * S, 10, true));
        assert!(f.len() <= 10);
    }
}

impl App {
    /// La porte des appels d'extension (parts, files, débits), pour les
    /// essais et la supervision.
    pub fn ext_gate(&self) -> &Arc<crate::extgate::ExtGate> {
        &self.ext_gate
    }

    pub fn new(
        store: Arc<Store>,
        program: Program,
        log: Option<mpsc::Sender<LogLine>>,
        dev: bool,
    ) -> Result<Arc<App>, String> {
        App::with_operator(store, program, log, dev, None)
    }

    /// Comme `new`, avec le secret de l'opérateur : la valeur de la variable
    /// d'environnement que nomme `[operator] token_env`, lue une fois par
    /// l'appelant (`prepare`) au démarrage. `None` ou vide : aucune requête
    /// n'atteint les unités `operator`.
    pub fn with_operator(
        store: Arc<Store>,
        program: Program,
        log: Option<mpsc::Sender<LogLine>>,
        dev: bool,
        operator_token: Option<String>,
    ) -> Result<Arc<App>, String> {
        App::with_secrets(store, program, log, dev, operator_token, Vec::new())
    }

    /// Comme `with_operator`, avec les secrets des effets : (nom, valeur),
    /// lus une fois par l'appelant (`prepare`) dans l'environnement.
    pub fn with_secrets(
        store: Arc<Store>,
        program: Program,
        log: Option<mpsc::Sender<LogLine>>,
        dev: bool,
        operator_token: Option<String>,
        secrets: Vec<(String, String)>,
    ) -> Result<Arc<App>, String> {
        let secret = store
            .write(true, |w| -> Result<[u8; 32], lingot_store::StoreError> {
                let mut buf = Vec::new();
                if w.get(lingot_store::schema::TREE_META, b"secret", &mut buf)?
                    && let Ok(s) = <[u8; 32]>::try_from(buf.as_slice())
                {
                    return Ok(s);
                }
                let s: [u8; 32] = auth::random_bytes();
                w.put(lingot_store::schema::TREE_META, b"secret", &s)?;
                Ok(s)
            })
            .map_err(|e| e.to_string())?;
        let upload_budget = upload_budget_kib();
        // Réductions d'images simultanées : selon les cœurs et la mémoire.
        let reduce_places = crate::images::places(
            std::thread::available_parallelism().map_or(1, |n| n.get()),
            memory_limit(),
            program.config.max_image_input_bytes,
        );
        let generation = Arc::new(AtomicU64::new(0));
        let g = generation.clone();
        let clock = Arc::new(Clock::new());
        lingot_exec::auth::set_session_days(program.config.session_days);
        let live = Arc::new(Live::with_secrets(program, operator_token, secrets));
        let hub = Arc::new(crate::live::Hub::new(live.topics.clone()));
        let notify = hub.clone();
        let base = Arc::new(RwLock::new(live.program.clone()));
        let effects_wake = Arc::new(tokio::sync::Notify::new());
        let wake = effects_wake.clone();
        let batches_wake = Arc::new(tokio::sync::Notify::new());
        let wake_batches = batches_wake.clone();
        let writer = Writer::start(store.clone(), clock.clone(), base.clone(), move |commit| {
            // Rapport n° 53, m7 : les réponses gardées tombent quand une
            // table a changé, ou l'heure de la source ; pas pour une
            // action en échec (défaite), qui n'écrit rien, ou qui n'ouvre
            // qu'une session (rendue pour un anonyme, une page `cache` ne
            // la lit pas).
            if commit.everything || !commit.tables.is_empty() {
                g.fetch_add(1, Ordering::Release);
            }
            notify.committed(commit);
            if commit.wake {
                wake.notify_one();
            }
            if commit.batches {
                wake_batches.notify_one();
            }
        });
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        let mut monitor = crate::monitor::Monitor::new(writer.stats.clone());
        // Les identifiants de requête passent par une permutation tirée de
        // la clé du serveur.
        monitor.journal.set_key(&secret);
        let monitor = Arc::new(monitor);
        Ok(Arc::new(App {
            store,
            results: crate::results::Results::new(crate::results_budget()),
            hub,
            live_streams: std::sync::atomic::AtomicUsize::new(0),
            live_clients: Mutex::new(HashMap::new()),
            live: RwLock::new(live),
            base,
            writer,
            cursor_key: crate::cursor::CursorKey::new(&secret),
            secret,
            limiter: Mutex::new(LoginLimiter::default()),
            ref_limiter: Mutex::new(ReferenceLimiter::default()),
            uploads: crate::uploads::Uploads::new(upload_budget),
            downloads: crate::serve::Downloads::new(),
            pending: crate::direct::Pending::new(),
            block_reads: std::env::var("LINGOT_READS").as_deref() == Ok("blocking"),
            lane: Arc::new(tokio::sync::Semaphore::new(lane_places())),
            lane_clients: Arc::new(Mutex::new(HashMap::new())),
            lane_pool: LanePool::new(),
            reloads: std::sync::atomic::AtomicU64::new(0),
            dev,
            dev_error: RwLock::new(None),
            dev_seen: std::sync::Mutex::new(None),
            hash_slots: Arc::new(tokio::sync::Semaphore::new(cores)),
            ext_gate: crate::extgate::ExtGate::new(cores),
            declared: Arc::new(crate::declared::Declared::default()),
            ext_memory: crate::extgate::Memory::new(upload_budget as u64 * 1024),
            hash_queue: HashQueue::new(
                hash_queue_bound(cores),
                HASH_PLACES_PER_CLIENT,
                HASH_PLACES_PER_GROUP,
                HASH_QUEUE_WAIT,
            ),
            generation,
            monitor,
            tap: log,
            clock,
            live_changed: tokio::sync::Notify::new(),
            schedule_runs: AtomicU64::new(0),
            schedule_failures: AtomicU64::new(0),
            effects_wake,
            batches_wake,
            stopping: tokio::sync::watch::channel(false).0,
            flash_seen: Mutex::new(crate::flash::Seen::default()),
            oidc: crate::oidc::Oidc::new(),
            images: crate::images::Reducer::with_places(reduce_places),
            exports: crate::csv::Exports::default(),
        }))
    }

    /// Le serveur s'arrête-t-il ?
    pub fn stopping(&self) -> bool {
        *self.stopping.borrow()
    }

    /// Fait écrire au fil du journal toutes les entrées déjà remises, et
    /// l'attend (une seconde au plus).
    pub(crate) fn flush_log(&self) {
        self.monitor.journal.flush();
    }

    /// Les lectures de vues de `f` (synchrones), sous le compte de
    /// l'appelant (13 décembre 2026). Une vue peut appeler une fonction
    /// d'extension pour chaque ligne rendue : ces appels dépensent le même
    /// débit par minute que ceux des actions (`[extensions]
    /// budgets_per_minute`), par compte, sinon par adresse. Une lecture ne
    /// dépense pas plus que ce qu'il reste ; à zéro, elle rend
    /// `extension_rate_limited` sans appeler. L'opérateur n'a pas de débit.
    /// `request` : toute la requête partage ce carburant (export en
    /// plusieurs paquets), à la place de `view_fuel` par lecture. Sans
    /// adresse connue, un appelant sans compte partage le compte de
    /// l'adresse nulle. Rend aussi le carburant dépensé.
    pub(crate) fn metered<T>(
        &self,
        program: &Program,
        user: Option<u64>,
        operator: bool,
        peer: Option<IpAddr>,
        request: Option<(u64, u64)>,
        f: impl FnOnce() -> T,
    ) -> (T, u64) {
        // Une application sans module : rien à compter.
        if program.externs.is_empty() {
            return (f(), 0);
        }
        let unknown = IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED);
        let who = crate::extgate::Caller::of(user, operator, peer.unwrap_or(unknown));
        let ext = &program.config.ext;
        let budgets = program.config.ext_budgets_per_minute;
        let per_minute = u64::from(budgets).saturating_mul(ext.fuel);
        // Rapport n° 68 (M2) : le carburant d'un compte se compte aussi à
        // l'adresse de son client. Des comptes neufs ouverts depuis une
        // même adresse partagent `address_budgets_per_minute`.
        let address = match (who, peer) {
            (crate::extgate::Caller::Account(_), Some(p)) => {
                Some(crate::extgate::Caller::Address(crate::limiter::client_block(p)))
            }
            _ => None,
        };
        let address_per_minute = u64::from(ext.address_budgets_per_minute.max(budgets)).saturating_mul(ext.fuel);
        let left = match who {
            crate::extgate::Caller::Operator => u64::MAX,
            _ => per_minute
                .saturating_sub(self.ext_gate.spent(who))
                .min(address.map_or(u64::MAX, |a| address_per_minute.saturating_sub(self.ext_gate.spent(a)))),
        };
        // La part des fils du serveur, prise au premier appel de la lecture.
        // Un export tourne sur un fil de calcul, sous ses propres bornes.
        let admit: Option<lingot_exec::ext::Admit> = (who != crate::extgate::Caller::Operator && request.is_none())
            .then(|| {
                let (gate, percent) = (self.ext_gate.clone(), ext.view_share_percent);
                std::sync::Arc::new(move || match gate.view_enter(percent) {
                    Ok(pass) => Ok(Box::new(pass) as Box<dyn std::any::Any>),
                    Err(_) => Err("extension_busy"),
                }) as lingot_exec::ext::Admit
            });
        let (out, cost) = lingot_exec::ext::metered_behind(left, request, admit, f);
        let share = crate::extgate::Share::of(ext, budgets);
        self.ext_gate.spend(who, cost.fuel, share);
        if let Some(a) = address {
            self.ext_gate.spend(a, cost.fuel, share);
        }
        if who != crate::extgate::Caller::Operator {
            self.ext_gate
                .view_fuel
                .fetch_add(cost.fuel, std::sync::atomic::Ordering::Relaxed);
        }
        (out, cost.fuel)
    }

    /// Supervision des lectures à appels (rapport n° 68) : carburant
    /// dépensé depuis le démarrage, refus faute de place, (en cours, en
    /// attente), places.
    pub fn ext_view_fuel(&self) -> u64 {
        self.ext_gate.view_fuel.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn ext_view_busy(&self) -> u64 {
        self.ext_gate.view_busy.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn ext_views_now(&self) -> (usize, usize) {
        self.ext_gate.views_now()
    }

    pub fn ext_view_places(&self, percent: u32) -> usize {
        self.ext_gate.view_places(percent)
    }

    /// Ouvre une lecture pour une requête qui a pris `program`. Refusée si
    /// la base a changé de schéma depuis (rechargement en mode `dev`) : ses
    /// lignes ne se décodent plus avec ce programme.
    pub(crate) fn read(&self, program: &Program) -> Result<lingot_store::db::ReadTx, lingot_store::StoreError> {
        let base = match self.base.read() {
            Ok(b) => b,
            Err(p) => p.into_inner(),
        };
        if !crate::writer::same_schema(&base, program) {
            return Err(lingot_store::StoreError(crate::writer::RELOADED.into()));
        }
        // Ouverte sous le verrou : jamais au milieu d'un rechargement.
        self.store.read()
    }

    pub fn live(&self) -> Arc<Live> {
        match self.live.read() {
            Ok(l) => l.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }

    pub fn set_live(&self, live: Live) {
        // Rapport n° 79, m1 : la durée des sessions suit le programme servi,
        // pas un rechargement que la base a refusé.
        lingot_exec::auth::set_session_days(live.program.config.session_days);
        self.reloads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let live = Arc::new(live);
        // `lingot dev` (rapport n° 70, A-m3) : un rechargement vide les
        // comptes, pour qu'un essai refusé ne reste pas fermé toute la
        // fenêtre. `lingot serve` les garde : recharger ne rouvre rien.
        if self.dev {
            self.declared.clear();
        }
        // Les débits déclarés sont ceux du nouveau programme.
        self.declared.keep(|action, name| {
            let p = &live.program;
            if action {
                p.actions.iter().any(|a| a.name == name && a.limit.is_some())
            } else {
                p.views.iter().any(|v| v.name == name && v.limit.is_some())
            }
        });
        // Les signaux du direct sont ceux du nouveau programme : ses pages,
        // ses tables.
        self.hub.set(live.topics.clone());
        match self.live.write() {
            Ok(mut l) => *l = live,
            Err(p) => *p.into_inner() = live,
        }
        // Les travaux planifiés sont ceux du nouveau programme, les effets
        // aussi.
        self.live_changed.notify_one();
        self.effects_wake.notify_one();
        self.batches_wake.notify_one();
    }

    /// La requête porte-t-elle le secret de l'opérateur ? Vrai si et
    /// seulement si la variable d'environnement était définie et non vide, et
    /// que l'en-tête, donné une seule fois, lui est égal. La comparaison porte
    /// sur deux empreintes : son temps ne dépend ni du contenu ni de la
    /// longueur de ce qui est présenté.
    fn operator(&self, live: &Live, headers: &HeaderMap) -> bool {
        let Some(gate) = &live.gate else { return false };
        let Some(token) = &gate.token else { return false };
        let mut given = headers.get_all(&gate.header).iter();
        let (Some(value), None) = (given.next(), given.next()) else {
            return false;
        };
        let mac = |bytes: &[u8]| auth::hmac_sha256(&self.secret, bytes);
        auth::ct_eq(&mac(value.as_bytes()), &mac(token.as_bytes()))
    }

    /// L'en-tête de l'opérateur est-il présent et juste ?
    pub(crate) fn is_operator(&self, live: &Live, headers: &HeaderMap) -> bool {
        self.operator(live, headers)
    }

    /// Un ticket du tableau de bord (`/_lingot/monitor?ticket=...`), à usage
    /// unique, valable une minute. Délivré par la socket Unix du serveur à
    /// `lingot monitor <app>` ; jamais par une route HTTP.
    pub fn monitor_ticket(&self) -> String {
        self.monitor.access.ticket(&self.secret)
    }

    /// Clé du serveur, pour les empreintes des tickets du tableau de bord.
    pub(crate) fn monitor_key(&self) -> &[u8; 32] {
        &self.secret
    }

    fn csrf_raw(&self, binding: &str) -> [u8; 32] {
        auth::hmac_sha256(&self.secret, format!("csrf\0{binding}").as_bytes())
    }

    /// Le jeton écrit dans une page : masqué par un aléa neuf à chaque
    /// réponse (`aléa ‖ jeton ⊕ aléa`), pour qu'une page compressée par gzip
    /// ne le livre pas octet par octet à qui mesure sa taille (BREACH ;
    /// rapport n° 47, M10).
    fn csrf_masked(&self, binding: &str) -> String {
        let raw = self.csrf_raw(binding);
        let mask = auth::random_bytes::<32>();
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&mask);
        for i in 0..32 {
            out[32 + i] = raw[i] ^ mask[i];
        }
        auth::b64_encode(&out)
    }

    /// Le jeton reçu, masqué ou non, est-il celui de ce navigateur ? En
    /// temps constant.
    fn csrf_ok(&self, binding: &str, given: &[u8]) -> bool {
        let raw = self.csrf_raw(binding);
        if auth::ct_eq(auth::b64_encode(&raw).as_bytes(), given) {
            return true;
        }
        let Some(m) = std::str::from_utf8(given)
            .ok()
            .and_then(|g| auth::b64_decode_max(g, 128))
        else {
            return false;
        };
        if m.len() != 64 {
            return false;
        }
        let mut x = [0u8; 32];
        for i in 0..32 {
            x[i] = m[32 + i] ^ m[i];
        }
        auth::ct_eq(&x, &raw)
    }

    fn flash_mac(&self, binding: &str, payload: &str) -> String {
        auth::b64_encode(&auth::hmac_sha256(
            &self.secret,
            format!("flash\0{binding}\0{payload}").as_bytes(),
        ))
    }

    /// Cookie flash : code, champ et valeurs saisies, ou valeurs du résultat
    /// (enregistrements de `crate::flash`), avec l'instant d'émission et un
    /// aléa ; signé et lié au navigateur.
    fn flash(&self, r: &mut Resp, binding: &str, body: &str, secure: bool) {
        let nonce = auth::b64_encode(&auth::random_bytes::<12>());
        let payload = crate::flash::seal(body, lingot_store::value::now_micros() / 1_000_000, &nonce);
        let value = format!(
            "{}.{}",
            auth::b64_encode(payload.as_bytes()),
            self.flash_mac(binding, &payload)
        );
        set_cookie(r, FLASH_COOKIE, &value, crate::flash::TTL_SECS, secure);
    }

    /// Le message d'un cookie flash : signé pour ce navigateur, émis il y a
    /// moins de 60 s, jamais lu. Le lire le consomme.
    /// L'usage unique est tenu par navigateur (`flash::Seen`) : l'empreinte
    /// du cookie de liaison, dans la réserve des sessions (`user`) ou dans
    /// celle des visiteurs anonymes.
    fn read_flash(&self, value: &str, binding: &str, user: bool) -> Option<Vec<(String, String)>> {
        let (p, mac) = value.split_once('.')?;
        let payload = String::from_utf8(auth::b64_decode(p)?).ok()?;
        if !auth::ct_eq(self.flash_mac(binding, &payload).as_bytes(), mac.as_bytes()) {
            return None;
        }
        let key = auth::hmac_sha256(&self.secret, format!("flash-seen\0{binding}").as_bytes());
        let mut seen = self.flash_seen.lock().unwrap_or_else(|p| p.into_inner());
        seen.open(key, user, &payload, lingot_store::value::now_micros() / 1_000_000)
    }

    /// Rapport n° 83, M1 : la connexion change de navigateur, comme elle
    /// change de session. Un cookie posé d'avance chez la victime (fixation)
    /// ne la suit pas dans son compte. L'action de connexion lit encore
    /// l'ancien `session.visitor` : c'est là qu'elle rattache au compte les
    /// lignes du navigateur. Le cookie neuf court aussi longtemps que la
    /// session (rapport n° 82, m2).
    fn renew_anon(&self, program: &Program, resp: &mut Resp, secure: bool) {
        if program.uses_visitor {
            let fresh = mint_anon(&self.secret);
            set_cookie(resp, ANON_COOKIE, &fresh, auth::session_micros() / 1_000_000, secure);
        }
    }

    fn client<'a>(&self, r: &impl Reader, headers: &'a HeaderMap, now: i64) -> Result<Client<'a>, ExecError> {
        let cookies = cookie_header(headers);
        let session = cookie(cookies, SESSION_COOKIE);
        let user = match session {
            Some(t) => auth::session_user(r, t, now)?,
            None => None,
        };
        let session = session.filter(|_| user.is_some());
        let binding = session.or_else(|| cookie(cookies, ANON_COOKIE).filter(|c| anon_valid(&self.secret, c)));
        let secure = header_str(headers, header::HeaderName::from_static("x-forwarded-proto")) == "https";
        Ok(Client {
            user,
            session,
            binding,
            secure,
        })
    }

    /// `GET /sitemap.xml` à la demande (30 décembre 2026) : les pages fixes,
    /// écrites à la vérification, puis une adresse par ligne de chaque vue
    /// `sitemap`, lue comme un visiteur sans compte. L'adresse vient de la
    /// route de la page : elle existe, et seul ce que la vue rend y figure.
    fn sitemap(&self, live: &Live, headers: &HeaderMap) -> Resp {
        let program = &live.program;
        let Some(plan) = &program.sitemap else {
            return base(StatusCode::NOT_FOUND, "text/plain; charset=utf-8", Bytes::new());
        };
        let r = match self.read(program) {
            Ok(r) => r,
            Err(e) => {
                return internal(
                    error_why(StatusCode::INTERNAL_SERVER_ERROR, "internal", ""),
                    &e.to_string(),
                );
            }
        };
        let now = now_micros();
        let mut xml = plan.head.clone();
        let at = |lang: usize, path: &str| {
            if lang == 0 {
                format!("{}{path}", plan.origin)
            } else {
                format!("{}/{}{path}", plan.origin, plan.langs[lang])
            }
        };
        for page in &program.pages {
            let Some(src) = &page.sitemap else { continue };
            let view = &program.views[src.view];
            let res = match lingot_exec::run_view(&program.schema, &r, view, &[], None, None, now) {
                Ok(res) => res,
                Err(e) => {
                    return internal(
                        error_why(StatusCode::INTERNAL_SERVER_ERROR, "internal", ""),
                        &exec_message(&e),
                    );
                }
            };
            'rows: for row in &res.rows {
                // Le chemin déclaré de la page, chaque `{nom}` remplacé par
                // la colonne du même nom, encodée.
                let mut path = String::new();
                let mut rest = page.path.as_str();
                while let Some(open) = rest.find('{') {
                    path.push_str(&rest[..open]);
                    let Some(close) = rest[open..].find('}') else { break };
                    let name = &rest[open + 1..open + close];
                    rest = &rest[open + close + 1..];
                    let Some(&(pi, fi)) = src.cols.iter().find(|(p, _)| page.params[*p].name == name) else {
                        continue 'rows;
                    };
                    let text = lingot_exec::effects::text_of(&row[fi], page.params[pi].ty, &live.enums);
                    // Une ligne sans valeur ne fait pas d'adresse.
                    if text.is_empty() || matches!(row[fi], Value::Null) {
                        continue 'rows;
                    }
                    lingot_exec::effects::pct_encode(&text, &mut path);
                }
                path.push_str(rest);
                let lastmod = src.lastmod.and_then(|fi| {
                    let mut s = String::new();
                    match row[fi] {
                        Value::Date(d) => lingot_store::value::format_date(d, &mut s),
                        Value::Ts(t) => lingot_store::value::format_timestamp(t, &mut s),
                        _ => return None,
                    }
                    Some(s)
                });
                for lang in 0..plan.langs.len().max(1) {
                    xml.push_str("<url><loc>");
                    xml.push_str(&at(lang, &path));
                    xml.push_str("</loc>");
                    if let Some(m) = &lastmod {
                        xml.push_str("<lastmod>");
                        xml.push_str(m);
                        xml.push_str("</lastmod>");
                    }
                    if !plan.langs.is_empty() {
                        for (i, code) in plan.langs.iter().enumerate() {
                            xml.push_str(&format!(
                                "<xhtml:link rel=\"alternate\" hreflang=\"{code}\" href=\"{}\"/>",
                                at(i, &path)
                            ));
                        }
                        xml.push_str(&format!(
                            "<xhtml:link rel=\"alternate\" hreflang=\"x-default\" href=\"{}\"/>",
                            at(0, &path)
                        ));
                    }
                    xml.push_str("</url>\n");
                }
            }
        }
        xml.push_str("</urlset>\n");
        let ctype = "application/xml; charset=utf-8";
        let etag = format!("\"{:016x}\"", lingot_check::fnv1a(xml.as_bytes()));
        let (raw, gz) = file_bodies(ctype, xml.as_bytes());
        revalidated(headers, ctype, &etag, &raw, gz.as_ref(), "public, no-cache")
    }

    /// Le compte de la session `token` (valeur du cookie), jugée à l'heure
    /// réelle comme pour toute requête. `None` : inconnue, fermée ou expirée.
    pub(crate) fn session_user(&self, program: &Program, token: &str) -> Result<Option<u64>, ExecError> {
        let r = self.read(program).map_err(ExecError::Store)?;
        auth::session_user(&r, token, now_micros())
    }

    fn login_redirect(&self, live: &Live) -> Resp {
        redirect(&live.program.config.login_page)
    }

    /// Une page d'erreur 4xx rendue dans la mise en page d'erreur `layout`
    /// de l'application : ses seuls chargements (vues `public`, lues pour
    /// l'appelant), et le titre et la phrase de l'erreur à la place du
    /// contenu. Statut et en-têtes inchangés ; rien de la page refusée.
    /// Sans mise en page, ou si l'une de ses vues échoue : la page nue.
    fn in_layout(&self, live: &Live, layout: Option<usize>, headers: &HeaderMap, path: &str, resp: Resp) -> Resp {
        let program = &live.program;
        let Some(el) = layout.and_then(|i| program.error_layouts.get(i)) else {
            return resp;
        };
        if !resp.status().is_client_error() {
            return resp;
        }
        let Some(ErrorMain(main)) = resp.extensions().get::<ErrorMain>().cloned() else {
            return resp;
        };
        let real = now_micros();
        let now = self.clock.at(real);
        let Ok(r) = self.read(program) else {
            return resp;
        };
        let Ok(client) = self.client(&r, headers, real) else {
            return resp;
        };
        let spent = std::cell::Cell::new(0u64);
        let mut loads = Vec::with_capacity(el.loads.len());
        for load in &el.loads {
            let mut prepared = Vec::with_capacity(1 + load.alts.len());
            for (vi, srcs, _, _, _) in load.calls() {
                let view = &program.views[vi];
                let args = srcs
                    .iter()
                    .zip(&view.params)
                    .map(|(a, def)| arg_value(a, def, &[], client.user))
                    .collect::<Result<Vec<Value>, ExecError>>();
                let Ok(args) = args else { return resp };
                prepared.push((view, args));
            }
            let calls: Vec<ViewCall> = prepared
                .iter()
                .map(|(view, args)| ViewCall {
                    view,
                    params: args,
                    cursor: None,
                    limit: None,
                })
                .collect();
            let ((i, res), _) = self.metered(program, client.user, false, None, None, || {
                run_view_first(&program.schema, &r, &calls, Caller::User(client.user), now, &spent)
            });
            loads.push(match res {
                Ok(mut res) if prepared[i].0.returns_one && !res.rows.is_empty() => {
                    LoadData::One(res.rows.swap_remove(0))
                }
                Ok(res) if !prepared[i].0.returns_one => {
                    let next = res.next_cursor.and_then(|c| {
                        self.cursor_key_for(program, prepared[i].0, client.user).seal(
                            &prepared[i].0.name,
                            "",
                            &prepared[i].1,
                            &c,
                        )
                    });
                    LoadData::Rows(res.rows, next, None)
                }
                Ok(_) | Err(ExecError::NotFound) => LoadData::Rows(Vec::new(), None, None),
                Err(ExecError::Failed(code)) if code == "too_costly" => LoadData::Rows(Vec::new(), None, None),
                Err(_) => return resp,
            });
        }
        // Un formulaire de la mise en page (déconnexion...) porte son jeton.
        let mut new_anon = None;
        let csrf = if has_form(&el.template) {
            match client.binding {
                Some(b) => self.csrf_masked(b),
                None => {
                    let a = mint_anon(&self.secret);
                    let token = self.csrf_masked(&a);
                    new_anon = Some(a);
                    token
                }
            }
        } else {
            String::new()
        };
        let lang = lang_of(program, path, headers);
        let theme = request_theme(program, headers);
        let body = Render {
            program,
            enums: &live.enums,
            loads: &loads,
            params: &[],
            user: client.user,
            path,
            back: if safe_local(path) { path } else { "/" },
            query: "",
            page_params: None,
            segs: &[],
            canonical_page: None,
            error: None,
            result: &[],
            error_field: None,
            retry_after: None,
            error_form: None,
            input: &[],
            slot: &main,
            csrf: &csrf,
            lang,
            theme,
        }
        .template(
            // Rapport n° 52, B1 : la page « introuvable » de l'application.
            match &el.not_found {
                Some((ops, _)) if resp.status() == StatusCode::NOT_FOUND => ops,
                _ => &el.template,
            },
            match &el.not_found {
                Some((_, nvars)) if resp.status() == StatusCode::NOT_FOUND => *nvars,
                _ => el.nvars,
            },
        );
        let body = with_theme(program, theme, body);
        // Les modules de la mise en page (menu, thème, dialogue...) servent
        // aussi sur une page d'erreur (#46). Pas le direct : le flux de cette
        // adresse répondrait la même erreur.
        let body = with_ui_scripts(program, body);
        let policy = page_policy(program, &body);
        let (parts, _) = resp.into_parts();
        let mut out = Response::from_parts(parts, Full::new(Bytes::from(body)));
        if let Some(p) = policy {
            out.headers_mut().insert(header::CONTENT_SECURITY_POLICY, p);
        }
        content_language(program, lang, &mut out);
        vary_theme(program, &mut out);
        if let Some(a) = new_anon {
            set_cookie(
                &mut out,
                ANON_COOKIE,
                &a,
                auth::session_micros() / 1_000_000,
                client.secure,
            );
        }
        out
    }

    /// Traite une requête. Ne rend jamais d'erreur : tout échec devient une
    /// réponse HTTP.
    /// Un budget de calcul neuf pour une requête : `[server] max_exec_ms`
    /// de processeur.
    pub(crate) fn request_budget(&self) -> lingot_exec::CpuBudget {
        lingot_exec::CpuBudget::new(self.live().program.config.max_exec_ms.saturating_mul(1000))
    }

    /// Sert une requête sous son échéance de lecture (issue #1, `[server]
    /// max_exec_ms`) : les vues et les actions qu'elle exécute la lisent
    /// dans la variable de la tâche, où qu'elle soit reprise.
    ///
    /// Une route dont une exécution récente a été longue (issue #1,
    /// `LANE_EXEC_US`) est servie dans un fil à part, une place de la voie
    /// lente prise : les fils du serveur restent aux autres requêtes.
    pub async fn handle(self: &Arc<App>, req: Request<Incoming>, peer: IpAddr) -> Resp {
        let start = Instant::now();
        let live = self.live();
        let budget = lingot_exec::CpuBudget::new(live.program.config.max_exec_ms.saturating_mul(1000));
        let slot = lane_slot(&live, &req);
        let client = lane_client(client_addr(live.program.config.proxies, req.headers(), peer));
        let routes = live.routes.clone();
        drop(live);
        let slow = slot.is_some_and(|slot| routes.list[slot].slow(self.monitor.wall(start)))
            && tokio::runtime::Handle::current().runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread;
        let (resp, cpu_us) = if slow {
            self.in_lane(start, req, peer, client, budget).await
        } else {
            let visitor = request_visitor(&self.secret, &req);
            metered(DEADLINE.scope(Some(budget), VISITOR.scope(visitor, self.handle_at(start, req, peer)))).await
        };
        if let Some(slot) = slot {
            routes.list[slot].note_cpu(cpu_us, self.monitor.wall(Instant::now()));
        }
        resp
    }

    /// Exécute `job` dans la voie lente (issue #1, rapports n° 71 à 73) :
    /// une part du client (`LANE_PER_CLIENT`) puis une place, attendues
    /// ensemble au plus `LANE_WAIT`, puis un fil de la voie, de priorité
    /// basse. Un client qui part lève le drapeau d'annulation du budget :
    /// la lecture s'arrête au contrôle suivant et rend sa place. `Err` : la
    /// raison d'un 503 `busy`.
    async fn lane_run<T: Send + 'static>(
        &self,
        client: IpAddr,
        budget: lingot_exec::CpuBudget,
        job: impl FnOnce(lingot_exec::CpuBudget) -> T + Send + 'static,
    ) -> Result<T, &'static str> {
        let waited = tokio::time::timeout(LANE_WAIT, async {
            let share = LaneShare::take(&self.lane_clients, client).await;
            let place = self.lane.clone().acquire_owned().await.ok()?;
            Some((share, place))
        })
        .await;
        let Ok(Some(held)) = waited else {
            return Err("too many slow requests are in progress for this client or the server: retry");
        };
        let cancel = CancelOnDrop(Some(budget.cancelled.clone()));
        let (tx, rx) = tokio::sync::oneshot::channel();
        let sent = self.lane_pool.run(Box::new(move || {
            let _held = held;
            // Parti avant d'être servi : rien à faire.
            if budget.cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            let _ = tx.send(job(budget));
        }));
        let out = if sent {
            rx.await.map_err(|_| "the server is busy or stopping: retry")
        } else {
            Err("the server is busy or stopping: retry")
        };
        cancel.done();
        out
    }

    /// Sert une requête d'une route marquée dans la voie lente.
    async fn in_lane(
        self: &Arc<App>,
        start: Instant,
        req: Request<Incoming>,
        peer: IpAddr,
        client: IpAddr,
        budget: lingot_exec::CpuBudget,
    ) -> (Resp, u64) {
        let app = self.clone();
        let rt = tokio::runtime::Handle::current();
        let done = self
            .lane_run(client, budget, move |budget| {
                let visitor = request_visitor(&app.secret, &req);
                rt.block_on(metered(
                    DEADLINE.scope(Some(budget), VISITOR.scope(visitor, app.handle_at(start, req, peer))),
                ))
            })
            .await;
        done.unwrap_or_else(|why| (lane_busy(why), 0))
    }

    /// Ouvre un flux direct (`GET /_lingot/live`). Son ouverture juge la
    /// page demandée, donc exécute ses vues : elle passe par la voie lente
    /// quand la route de cette page est marquée (rapports n° 72, N2 ; 73,
    /// A1), et marque la route quand elle coûte. Une page rapide ouvre
    /// son flux sans attendre la voie, même pleine (rapport n° 74, B1).
    /// `Err(req)` : ce n'est pas un flux de ce programme, `handle` sert la
    /// requête.
    pub(crate) async fn open_live(
        self: &Arc<App>,
        req: Request<Incoming>,
        peer: IpAddr,
    ) -> Result<hyper::Response<crate::live::Body>, Box<Request<Incoming>>> {
        let start = Instant::now();
        let live = self.live();
        let budget = lingot_exec::CpuBudget::new(live.program.config.max_exec_ms.saturating_mul(1000));
        let client = lane_client(client_addr(live.program.config.proxies, req.headers(), peer));
        let slot = crate::live::asked_page(req.uri().query())
            .and_then(|page| lane_slot_at(&live, Verb::Get, page.split('?').next().unwrap_or("")));
        let routes = live.routes.clone();
        drop(live);
        let slow = slot.is_some_and(|slot| routes.list[slot].slow(self.monitor.wall(start)));
        let open = {
            let app = self.clone();
            move |budget: lingot_exec::CpuBudget| {
                let t0 = thread_cpu_us();
                let r = match lingot_exec::with_cpu_budget(Some(budget), || crate::live::route(&app, &req, peer)) {
                    Some(resp) => Ok(resp),
                    None => Err(Box::new(req)),
                };
                (r, thread_cpu_us().saturating_sub(t0))
            }
        };
        let (out, cpu_us) = if slow {
            let rt = tokio::runtime::Handle::current();
            match self
                .lane_run(client, budget, move |budget| {
                    let _rt = rt.enter();
                    open(budget)
                })
                .await
            {
                Ok(done) => done,
                Err(why) => (Ok(crate::live::full(lane_busy(why))), 0),
            }
        } else {
            open(budget)
        };
        if let Some(slot) = slot {
            routes.list[slot].note_cpu(cpu_us, self.monitor.wall(Instant::now()));
        }
        out
    }

    async fn handle_at(self: &Arc<App>, start: Instant, req: Request<Incoming>, peer: IpAddr) -> Resp {
        let live = self.live();
        // L'adresse de la connexion elle-même (mandataire, tunnel ou client
        // direct), avant `X-Forwarded-For`.
        let conn = peer;
        direct_behind_proxy(live.program.config.proxies, req.headers(), conn);
        let peer = client_addr(live.program.config.proxies, req.headers(), peer);
        let path = req.uri().path().to_string();
        let api_path = is_api(&path);
        // Le module de l'envoi direct au seau : servi seulement quand un
        // seau est déclaré.
        if live.program.config.storage.s3.is_some()
            && matches!(*req.method(), Method::GET | Method::HEAD)
            && path == crate::direct::script().path
        {
            let s = crate::direct::script();
            return immutable(
                req.headers(),
                &s.etag,
                "text/javascript; charset=utf-8",
                &s.raw,
                &s.gzip,
            );
        }
        let (method, verb) = match *req.method() {
            Method::GET => ("GET", Some(Verb::Get)),
            // `HEAD` suit le chemin de `GET` ; hyper n'envoie pas le corps.
            Method::HEAD => ("HEAD", Some(Verb::Get)),
            Method::POST => ("POST", Some(Verb::Post)),
            Method::PUT => ("PUT", Some(Verb::Put)),
            Method::DELETE => ("DELETE", Some(Verb::Delete)),
            Method::PATCH => ("PATCH", Some(Verb::Patch)),
            _ => ("OTHER", None),
        };
        // `Allow` dit ce que ce chemin accepte.
        let wrong_method = |mask: u8| {
            let mut r = if api_path {
                api_error(&live, StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")
            } else {
                error_why(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", "")
            };
            if let Ok(v) = HeaderValue::from_str(&allow(mask)) {
                r.headers_mut().insert(header::ALLOW, v);
            }
            r
        };
        // La réponse d'une route inconnue : c'est aussi, à l'octet près, celle
        // d'une route `operator` sans le secret.
        // Hors API, dans la mise en page de la page de connexion.
        let no_route = |h: &HeaderMap| {
            if api_path {
                api_error(&live, StatusCode::NOT_FOUND, "not_found")
            } else if path.starts_with("/static/") || path.starts_with("/_lingot/ui/") {
                // Un fichier `static/` absent : 404 nue, sans lecture de
                // la base pour la mise en page.
                error_why(StatusCode::NOT_FOUND, "no_route", "")
            } else {
                let r = error_why(StatusCode::NOT_FOUND, "no_route", "");
                self.in_layout(&live, live.program.fallback_layout, h, &path, r)
            }
        };
        let mut trace = Trace {
            peer: Some(peer),
            ..Trace::default()
        };
        let request_id = self.monitor.journal.request_id();
        // Langue dans le chemin : `/en/docs` est la page `/docs` en anglais ;
        // seules les pages ont une adresse par langue.
        // Rapport n° 51, M1 : un chemin qui porte `//` ou `\` ne mène à rien,
        // avant tout traitement (préfixe de langue compris). Aucune route n'a
        // de segment vide, et un navigateur lit `//hôte` et `/\hôte` comme
        // une autre origine : jamais de redirection vers lui.
        // Rapport n° 52, m3 : un segment `.` ou `..`, même écrit `%2E%2E`,
        // que le navigateur résout (norme URL de WHATWG) : aucune page n'en
        // a, et un lien de langue ou un `canonical` qui le recopierait
        // mènerait ailleurs.
        let malformed = path.contains("//") || path.contains('\\') || path.split('/').any(crate::text::dot_segment);
        let (lang, route_path, moved) = match lang_path(&live.program, &path) {
            _ if malformed => (0, path.clone(), None),
            LangPath::At(i, p) => (i, p.to_string(), None),
            LangPath::Moved(to) => (0, path.clone(), Some(to)),
        };
        let found = match live.router.find(&route_path, verb) {
            _ if malformed => Found::None,
            Found::Hit(Target::Page(i), segs) => Found::Hit(Target::Page(i), segs),
            _ if lang > 0 => Found::None,
            other => other,
        };
        let found = match moved {
            Some(_) if matches!(verb, Some(Verb::Get)) => Found::None,
            _ => found,
        };
        // Rapport n° 52, m4 : `/favicon.ico` passe avant une page à
        // paramètre (`/{slug}`), qui chargerait ses vues à chaque onglet ;
        // une page littérale `/favicon.ico` ou `public/favicon.ico` reste
        // prioritaire.
        let favicon = path == "/favicon.ico"
            && !match live.router.find(&path, Some(Verb::Get)) {
                Found::Hit(Target::Public(_) | Target::Sitemap | Target::Download(_), _) => true,
                Found::Hit(Target::Page(i), _) => live.program.pages[i].segs.iter().all(|s| matches!(s, Seg::Lit(_))),
                _ => false,
            };
        let found = if favicon { Found::None } else { found };
        // Barre finale (9 décembre 2026) : `/docs` mène à la page `/docs/`
        // quand seule celle-ci existe, par 308, comme un hébergeur statique.
        let slash = match &found {
            Found::None
                if !malformed
                    && moved.is_none()
                    && matches!(verb, Some(Verb::Get))
                    && !route_path.ends_with('/')
                    && matches!(
                        live.router.find(&format!("{route_path}/"), verb),
                        Found::Hit(Target::Page(_), _)
                    ) =>
            {
                let mut to = format!("{path}/");
                if let Some(q) = req.uri().query() {
                    to.push('?');
                    to.push_str(q);
                }
                Some(to)
            }
            _ => None,
        };
        let slot = live.routes.slot(match &found {
            Found::Hit(t, _) => Some(*t),
            _ => None,
        });
        // Rapport n° 60, m5 : un module client (`lingot.read`, `lingot.act`)
        // reçoit ses refus en JSON, `{"error": {"code": ...}}`, y compris
        // celui d'une route qui n'existe pas.
        let from_module = req.headers().contains_key(CLIENT_HEADER) || req.headers().contains_key(DATA_HEADER);
        let mut resp = match found {
            Found::None if moved.is_some() && matches!(verb, Some(Verb::Get)) => {
                let mut to = moved.clone().unwrap_or_default();
                if let Some(q) = req.uri().query() {
                    to.push('?');
                    to.push_str(q);
                }
                // Une adresse que le validateur refuse : 404, jamais `/`.
                if crate::text::location_ok(&to) {
                    redirect_with(StatusCode::PERMANENT_REDIRECT, &to)
                } else {
                    no_route(req.headers())
                }
            }
            Found::None if slash.as_deref().is_some_and(crate::text::location_ok) => {
                redirect_with(StatusCode::PERMANENT_REDIRECT, slash.as_deref().unwrap_or("/"))
            }
            Found::None if favicon && matches!(verb, Some(Verb::Get)) => no_favicon(),
            // Comme un fichier de `public/` : `GET` et `HEAD` seulement.
            Found::None if favicon => wrong_method(1),
            Found::None => no_route(req.headers()),
            // Le tableau de bord : jamais public. Sans le secret de
            // l'opérateur ni le cookie du tableau de bord, la réponse d'une
            // route inconnue.
            Found::Hit(target @ (Target::Monitor | Target::MonitorJson | Target::MonitorLogs), _) => {
                match crate::monitor::page::serve(self, &live, target, &req, conn).await {
                    Some(r) => r,
                    None => no_route(req.headers()),
                }
            }
            // L'échange d'un ticket : un petit formulaire (1 Kio au plus).
            Found::Hit(Target::MonitorRedeem, _) => {
                let headers = req.headers().clone();
                let body = Self::body_within(req, 1024).await.unwrap_or_default();
                let proxied = live.program.config.proxies > 0;
                match crate::monitor::page::redeem(self, &headers, &body, proxied, conn, peer) {
                    Some(r) => r,
                    None => no_route(&headers),
                }
            }
            // Sans le secret, les méthodes de l'opérateur n'existent pas.
            Found::WrongMethod { open, all } => {
                let mask = if open != all && self.operator(&live, req.headers()) {
                    all
                } else {
                    open
                };
                if mask == 0 {
                    no_route(req.headers())
                } else {
                    wrong_method(mask)
                }
            }
            Found::Hit(Target::Api(i), _) if live.program.apis[i].operator && !self.operator(&live, req.headers()) => {
                no_route(req.headers())
            }
            // #17 : 503 et la raison quand le stockage ne peut plus servir,
            // pour qu'un orchestrateur relance le service.
            Found::Hit(Target::Health, _) => match self.store.health() {
                Ok(()) => base(StatusCode::OK, "text/plain; charset=utf-8", "ok"),
                Err(why) => base(StatusCode::SERVICE_UNAVAILABLE, "text/plain; charset=utf-8", why),
            },
            // Sans le secret de l'opérateur : la réponse d'une route inconnue.
            Found::Hit(Target::Jobs, _) => {
                if !self.operator(&live, req.headers()) {
                    no_route(req.headers())
                } else {
                    // Les appels sortants, puis sous `batches` les travaux
                    // par lots (`in batches`).
                    // `?state=` et `?user=` choisissent les travaux par lots
                    // listés.
                    match crate::batches::filter(req.uri().query().unwrap_or("")) {
                        None => json_error(StatusCode::BAD_REQUEST, "invalid_param"),
                        Some(filter) => {
                            let report = crate::effects::report(self).and_then(|mut body| {
                                let batches = crate::batches::report(self, filter)?;
                                body.pop();
                                body.push_str(",\"batches\":");
                                body.push_str(&batches);
                                body.push('}');
                                Ok(body)
                            });
                            match report {
                                Ok(body) => json(StatusCode::OK, body),
                                Err(e) => internal(error_why(StatusCode::INTERNAL_SERVER_ERROR, "internal", ""), &e),
                            }
                        }
                    }
                }
            }
            // L'opérateur clôt des travaux par lots : un travail et les
            // suivants de son exécution, ou tous ceux d'un compte.
            Found::Hit(target @ (Target::BatchCancel | Target::BatchesCancel), params) => {
                if !self.operator(&live, req.headers()) {
                    no_route(req.headers())
                } else {
                    let which = match target {
                        Target::BatchCancel => params
                            .first()
                            .and_then(|p| p.parse().ok())
                            .map(crate::writer::Cancel::Job),
                        _ => match crate::batches::filter(req.uri().query().unwrap_or("")) {
                            Some(lingot_exec::batches::Filter {
                                state: None,
                                user: Some(user),
                            }) => Some(crate::writer::Cancel::User(user)),
                            _ => None,
                        },
                    };
                    match which {
                        None => json_error(StatusCode::BAD_REQUEST, "invalid_param"),
                        Some(which) => {
                            let sent = self
                                .writer
                                .send(live.program.clone(), crate::writer::Write::CancelBatches(which))
                                .await;
                            match sent {
                                Ok(w) => match w.cancelled {
                                    Some(n) => json(StatusCode::OK, format!("{{\"cancelled\":{n}}}")),
                                    None => json_error(StatusCode::NOT_FOUND, "not_found"),
                                },
                                Err(e) => internal(
                                    error_why(StatusCode::INTERNAL_SERVER_ERROR, "internal", ""),
                                    &exec_message(&e),
                                ),
                            }
                        }
                    }
                }
            }
            Found::Hit(Target::Static(i), _) => static_file(&live, i, req.headers()),
            Found::Hit(Target::Public(i), _) => public_file(&live, i, req.headers()),
            Found::Hit(Target::Sitemap, _) => self.sitemap(&live, req.headers()),
            Found::Hit(Target::Stylesheet, _) => stylesheet(&live, req.headers()),
            Found::Hit(Target::UiScript(i), _) => ui_script(&live, i, req.headers()),
            Found::Hit(Target::MarkdownPreview, _) => {
                // Un formulaire d'un autre site ne pose pas d'en-tête : seul
                // le module, par `fetch`, obtient l'aperçu.
                if req
                    .headers()
                    .get("x-lingot-markdown")
                    .is_none_or(|v| v.as_bytes() != b"1")
                {
                    error_why(StatusCode::BAD_REQUEST, "invalid_request", "")
                } else {
                    match Self::body_within(req, MARKDOWN_PREVIEW_MAX).await {
                        Ok(body) => match std::str::from_utf8(&body) {
                            Ok(text) => markdown_preview(text),
                            Err(_) => error_why(StatusCode::BAD_REQUEST, "invalid_request", ""),
                        },
                        Err(code) => error_why(code, "too_large", ""),
                    }
                }
            }
            Found::Hit(Target::Reference(v), _) => {
                let query = req.uri().query().unwrap_or("");
                self.reference(&live, v, query, req.headers(), peer, &mut trace)
            }
            Found::Hit(Target::ThemeSheet(i), _) => theme_sheet(&live, i, req.headers()),
            Found::Hit(Target::Theme(i), _) => {
                let query = req.uri().query().unwrap_or("");
                choose_theme(&live, i, query, req.headers())
            }
            Found::Hit(Target::DevStatus, _) => {
                // Rapport n° 62, m2 : le texte des erreurs ne se lit que par
                // une adresse littérale ou `localhost`, pas par un nom de
                // domaine qu'une page d'un autre site ferait résoudre ici.
                if self.dev && literal_request_host(&req) {
                    // Banc n° 2 : `pending` est vrai tant qu'une modification
                    // sur le disque n'a pas été relue (300 ms au plus, puis
                    // la vérification). Lu avant `errors` : une source
                    // relue entre les deux ne passe pas pour à jour.
                    let pending = self
                        .dev_seen
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .is_some_and(|(dir, seen)| crate::stamp(dir) != *seen);
                    let err = self.dev_error();
                    json(
                        StatusCode::OK,
                        format!(
                            "{{\"stale\":{},\"pending\":{pending},\"reloads\":{},\"errors\":{}}}",
                            err.is_some(),
                            self.reloads.load(std::sync::atomic::Ordering::Relaxed),
                            err.map_or("null".to_string(), |e| json_str(&e))
                        ),
                    )
                } else {
                    no_route(req.headers())
                }
            }
            Found::Hit(Target::DevTry, segs) => {
                let name = segs.first().cloned().unwrap_or_default();
                // L'adresse de la connexion, pas celle de `X-Forwarded-For`.
                self.dev_try(&live, name, req, conn).await
            }
            Found::Hit(Target::Page(i), segs) => {
                let query = req.uri().query().unwrap_or("");
                if self.block_reads {
                    // Mesure : la lecture signale au runtime qu'elle bloque.
                    tokio::task::block_in_place(|| {
                        self.page(&live, i, &path, &segs, query, req.headers(), &mut trace, None)
                    })
                } else {
                    self.page(&live, i, &path, &segs, query, req.headers(), &mut trace, None)
                }
            }
            Found::Hit(Target::Download(i), segs) => {
                let query = req.uri().query().unwrap_or("");
                let head = req.method() == Method::HEAD;
                let resp = self
                    .download(&live, i, &segs, query, req.headers(), peer, head, &mut trace)
                    .await;
                download_error_form(&live, req.headers(), resp)
            }
            Found::Hit(Target::Form(i), _) => {
                // Interface riche : un envoi du module `form` reçoit où aller
                // au lieu d'une redirection, qu'un `fetch` suivrait seul.
                let module = req.headers().contains_key(FORM_HEADER);
                let client = req.headers().contains_key(CLIENT_HEADER);
                let resp = self.form(&live, i, req, peer, &mut trace).await;
                if client {
                    for_client(resp)
                } else if module {
                    for_module(&live, &live.program.actions[i], resp)
                } else {
                    resp
                }
            }
            Found::Hit(Target::Lang(i), _) => {
                let query = req.uri().query().unwrap_or("");
                choose_lang(&live, i, query, req.headers())
            }
            Found::Hit(Target::OidcStart(i), _) => {
                let query = req.uri().query().unwrap_or("").to_string();
                self.oidc_start(&live, i, &query, req.headers(), peer).await
            }
            Found::Hit(Target::OidcCallback(i), _) => {
                let query = req.uri().query().unwrap_or("").to_string();
                let started = Instant::now();
                let r = self.oidc_callback(&live, i, &query, req.headers(), peer).await;
                trace.exec_us = started.elapsed().as_micros() as u64;
                r
            }
            Found::Hit(Target::Api(i), segs) => {
                let segs: Vec<String> = segs.iter().map(|s| s.to_string()).collect();
                self.api(&live, i, &segs, req, peer, &mut trace).await
            }
        };
        if from_module && (resp.status().is_client_error() || resp.status().is_server_error()) {
            resp = for_client(resp);
        }
        // Mode `dev` : la source courante est fautive, l'ancienne version répond.
        if self.dev && self.dev_error().is_some() {
            resp.headers_mut().insert(
                "x-lingot-dev",
                HeaderValue::from_static("stale; see /_lingot/dev/status"),
            );
        }
        never_public_with_cookie(&mut resp);
        // Arrêt du serveur : une requête qui échoue parce que la base se
        // ferme sous elle n'est pas une faute de l'application (rapport
        // n° 72, m3, n7) : 503 `busy`, pas 500 au journal.
        if resp.status() == StatusCode::INTERNAL_SERVER_ERROR && self.stopping() {
            resp = error_why(StatusCode::SERVICE_UNAVAILABLE, "busy", "the server is stopping: retry");
            resp.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
        }
        let status = resp.status().as_u16();
        // Rapport n° 68 (m6) : `Retry-After` dit le délai réel. Le compte
        // d'un appelant repart à la bascule de la minute ; une lecture
        // refusée faute de place revient quand la file est servie.
        if status == 429 {
            let wait = match resp.headers().get(ERROR_HEADER).and_then(|v| v.to_str().ok()) {
                // Débit déclaré : la place suivante de cet appelant.
                _ if trace.retry_after.is_some() => trace.retry_after,
                Some("extension_rate_limited") => Some(self.ext_gate.minute_left()),
                Some("extension_queue_full") => Some(1),
                Some("extension_busy") => {
                    let ext = &live.program.config.ext;
                    Some(self.ext_gate.view_retry(ext.view_share_percent, ext.view_fuel))
                }
                _ => None,
            };
            if let Some(v) = wait.and_then(|s| HeaderValue::from_str(&s.to_string()).ok()) {
                resp.headers_mut().insert(header::RETRY_AFTER, v);
            }
        }
        let end = Instant::now();
        let total_us = end.saturating_duration_since(start).as_micros() as u64;
        let now = self.monitor.wall(end);
        {
            let code = resp.headers().get(ERROR_HEADER).and_then(|v| v.to_str().ok());
            let internal = resp
                .extensions()
                .get::<crate::monitor::Internal>()
                .map(|i| i.0.as_str());
            self.monitor.record(
                &live.routes,
                slot,
                status,
                total_us,
                trace.exec_us,
                code,
                internal,
                request_id,
                now,
            );
            if let Some(tap) = &self.tap {
                let _ = tap.send(LogLine {
                    method,
                    path: path.clone(),
                    status,
                    error: code.unwrap_or("").to_string(),
                    total_us,
                    exec_us: trace.exec_us,
                });
            }
            use crate::monitor::journal::{Entry, EntryKind, request_level};
            let level = request_level(status, code);
            let entry = || Entry {
                at: now,
                level,
                kind: EntryKind::Request,
                id: request_id,
                route: live.routes.list[slot].name.clone(),
                method,
                status,
                total_us,
                exec_us: trace.exec_us,
                ext_fuel: trace.ext_fuel.get(),
                user: trace.user,
                code: code.unwrap_or("").to_string(),
                msg: String::new(),
            };
            // Un export en flux écrit sa ligne à la fin (rapport n° 68, m7).
            if let Some(later) = resp.extensions().get::<crate::csv::Later>() {
                later.hold(self, entry());
            } else if self.monitor.journal.admit(level, now) {
                self.monitor.journal.send_admitted(entry());
            }
        }
        // Un 404 ne dit rien, pas même un identifiant : il reste identique,
        // octet pour octet, à la réponse d'une route inconnue, que la route
        // soit cachée (opérateur, supervision) ou que la ligne manque. Le
        // journal garde l'identifiant.
        let unknown = status == 404;
        // Rapport n° 56, m11 : une réponse qu'un cache partagé peut garder
        // (`public`) serait servie avec le même identifiant à tous ; elle
        // n'en porte pas. Le journal le garde.
        let shared = resp
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|c| c.split(',').any(|d| d.trim().eq_ignore_ascii_case("public")));
        if !unknown
            && !shared
            && let Ok(v) = HeaderValue::from_bytes(&crate::monitor::journal::id_bytes(request_id))
        {
            resp.headers_mut()
                .insert(header::HeaderName::from_static("x-request-id"), v);
        }
        resp
    }

    /// Note une requête servie hors de `handle` (le direct, rapport n° 44,
    /// B10) : mesures sous la route fixe `/_lingot/live`, ligne de journal
    /// sous les plafonds, identifiant rendu. Sans compte (la session du
    /// flux n'est pas relue ici) ni temps d'exécution.
    pub fn note_side(&self, slot: usize, method: &'static str, status: u16, code: Option<&str>, start: Instant) -> u64 {
        let live = self.live();
        let request_id = self.monitor.journal.request_id();
        let end = Instant::now();
        let total_us = end.saturating_duration_since(start).as_micros() as u64;
        let now = self.monitor.wall(end);
        self.monitor
            .record(&live.routes, slot, status, total_us, 0, code, None, request_id, now);
        use crate::monitor::journal::{Entry, EntryKind, request_level};
        let level = request_level(status, code);
        if self.monitor.journal.admit(level, now) {
            self.monitor.journal.send_admitted(Entry {
                at: now,
                level,
                kind: EntryKind::Request,
                id: request_id,
                route: live.routes.list[slot].name.clone(),
                method,
                status,
                total_us,
                exec_us: 0,
                ext_fuel: 0,
                user: None,
                code: code.unwrap_or("").to_string(),
                msg: String::new(),
            });
        }
        request_id
    }

    pub fn dev_error(&self) -> Option<String> {
        match self.dev_error.read() {
            Ok(e) => e.clone(),
            Err(p) => p.into_inner().clone(),
        }
    }

    pub fn set_dev_error(&self, e: Option<String>) {
        match self.dev_error.write() {
            Ok(mut cur) => *cur = e,
            Err(p) => *p.into_inner() = e,
        }
    }

    /// Ce que la page de rang `idx` répondrait à cet appelant s'il la
    /// demandait à ce chemin et avec cette chaîne de requête, quand ce n'est
    /// pas son rendu : la redirection vers la connexion, ou la page d'erreur
    /// (paramètre refusé, règle d'une vue, `returns one` sans ligne, `check`).
    /// `None` : la page serait rendue.
    ///
    /// C'est le jugement du rendu lui-même (`page_loads`), paramètres et vues
    /// des `load` compris, sans bâtir le HTML : l'ouverture d'un flux du
    /// direct s'en sert, et coûte donc les lectures d'un rendu de la page.
    pub(crate) fn page_refusal(
        &self,
        live: &Live,
        idx: usize,
        segs: &[&str],
        query: &str,
        headers: &HeaderMap,
        peer: IpAddr,
    ) -> Option<Resp> {
        let judge = || {
            let mut trace = Trace {
                peer: Some(peer),
                ..Trace::default()
            };
            self.page_loads(live, idx, segs, query, headers, &mut trace, None).err()
        };
        if self.block_reads {
            tokio::task::block_in_place(judge)
        } else {
            judge()
        }
    }

    /// La première moitié du rendu d'une page : la session, les paramètres,
    /// puis les vues des `load` sous leurs règles. `Err` : la réponse qui
    /// remplace le rendu.
    #[allow(clippy::too_many_arguments)]
    fn page_loads<'h, 'p>(
        &self,
        live: &'p Live,
        idx: usize,
        segs: &[&str],
        query: &str,
        headers: &'h HeaderMap,
        trace: &mut Trace,
        pinned: Option<&lingot_store::db::ReadTx>,
    ) -> Result<Loaded<'h, 'p>, Resp> {
        let program = &live.program;
        let page = &program.pages[idx];
        // La session se juge à l'heure réelle ; les vues lisent l'horloge de
        // la source.
        let real = now_micros();
        let now = self.clock.at(real);
        // Rapport n° 54, M1 : la lecture qui suit une validation, si elle
        // est donnée ; sinon une lecture neuve.
        let opened;
        let r = match pinned {
            Some(r) => r,
            None => match self.read(program) {
                Ok(r) => {
                    opened = r;
                    &opened
                }
                Err(e) => return Err(internal(error_page(StatusCode::INTERNAL_SERVER_ERROR), &e)),
            },
        };
        // Rapport n° 51, C1 : une page `cache` est rendue pour un visiteur
        // anonyme, quoi que porte la requête. Aucun cookie lu (ni session,
        // ni liaison anonyme) : `session.user_id` vaut `null` dans ses vues
        // et ses prédicats. Défense en profondeur derrière E0523 : même si
        // l'analyse laissait passer une lecture de la session, aucune
        // donnée propre à un visiteur ne sortirait en cache public.
        let client = match self.client(r, visitor_headers(page, headers), real) {
            Ok(c) => c,
            Err(e) => {
                return Err(internal(
                    error_page(StatusCode::INTERNAL_SERVER_ERROR),
                    &exec_message(&e),
                ));
            }
        };
        trace.user = client.user;
        // Issue #5 : une page `cache` n'a pas de navigateur ; une autre page
        // d'une application qui lit `session.visitor` tire le cookie du
        // navigateur qui n'en a pas, et ses vues le lisent déjà.
        let mut minted = None;
        let _visitor = if page.cache.is_some() {
            Some(lingot_exec::enter_visitor(None))
        } else if program.uses_visitor && anon_cookie(&self.secret, headers).is_none() {
            let a = mint_anon(&self.secret);
            let v = visitor_of(&self.secret, &a);
            minted = Some(a);
            Some(lingot_exec::enter_visitor(Some(v)))
        } else {
            None
        };
        // Un anonyme sur une page qui exige une session n'apprend rien de la
        // forme attendue : la connexion avant tout 400.
        let anon = client.user.is_none() && live.page_session[idx];
        // Paramètres : segments du chemin, puis chaîne de requête.
        let Some(pairs) = parse_pairs(query) else {
            if anon {
                return Err(self.login_redirect(live));
            }
            return Err(error_why(
                StatusCode::BAD_REQUEST,
                "bad_query",
                "the query string is not valid percent-encoded UTF-8",
            ));
        };
        let (mut params, mut soft, mut dropped) = match url_params(
            &page.params,
            &live.page_path_params[idx],
            segs,
            &pairs,
            &live.enums,
            &page.else_codes,
        ) {
            Ok(p) => p,
            Err(_) if anon => return Err(self.login_redirect(live)),
            Err(resp) => return Err(resp),
        };
        if page.authenticated && client.user.is_none() {
            return Err(self.login_redirect(live));
        }
        // 26 décembre 2026 (Atlas, agent neuf) : un tri inconnu ou un numéro
        // de page inférieur à 1, bien formés mais refusés par la vue, suivent
        // le paramètre qui porte `else '<code>'` comme une valeur mal
        // formée : son défaut, la page rendue et `request.error`. Sans
        // `else`, toujours 400.
        for load in &page.loads {
            for (vi, srcs, _, _, sort) in load.calls() {
                let view = &program.views[vi];
                if let Some(pi) = sort
                    && let Value::Text(k) = &params[pi]
                    && view.sorted(Some(k)).is_err()
                    && let Some(code) = page.else_codes[pi].as_deref()
                {
                    params[pi] = page.params[pi].default.clone();
                    soft = soft.or(Some(code));
                    dropped.push(pi);
                }
                if let Some(nb) = view.query.numbered
                    && let Some(ArgSrc::Param(pi)) = srcs.get(nb.param)
                    && matches!(params[*pi], Value::Int(n) if n < 1)
                    && let Some(code) = page.else_codes[*pi].as_deref()
                {
                    params[*pi] = page.params[*pi].default.clone();
                    soft = soft.or(Some(code));
                    dropped.push(*pi);
                }
            }
        }
        // Débit déclaré des vues de la page (banc n° 4) : une lecture de
        // chacune. Une page refusée garde les places d'une règle `failures`.
        let limited = page.loads.iter().flat_map(|l| l.calls().map(|c| &program.views[c.0]));
        let passes = match self.limit_views_now(limited, client.user, trace.peer) {
            Ok(p) => p,
            Err(wait) => {
                trace.retry_after = Some(wait);
                return Err(error_why(
                    StatusCode::TOO_MANY_REQUESTS,
                    "rate_limited",
                    "the declared limit of a view of this route is reached: retry after the delay in `Retry-After`",
                ));
            }
        };
        let started = Instant::now();
        // Les vues d'une page partagent un seul budget de lecture.
        let spent = std::cell::Cell::new(0u64);
        let mut loads = Vec::with_capacity(page.loads.len());
        for load in &page.loads {
            // Arguments, curseur et taille de page d'une vue du chargement.
            let mut prepare =
                |vi: usize, srcs: &[ArgSrc], cursor: Option<usize>, limit: Option<usize>, sort: Option<usize>| {
                    let declared = &program.views[vi];
                    // `sort => :sort` (tranche 3) : la variante de la vue qui sert
                    // ce tri, choisie parmi celles qu'elle déclare ; jamais un tri
                    // construit à partir de la valeur.
                    let key = sort.and_then(|pi| match &params[pi] {
                        Value::Text(t) => Some(&**t),
                        _ => None,
                    });
                    let Ok(view) = declared.sorted(key) else {
                        return Err(bad_param_page(&BadParam {
                            param: page.params[sort.unwrap_or_default()].name.clone(),
                            expected: declared.sort_expected(),
                        }));
                    };
                    let args = match srcs
                        .iter()
                        .zip(&view.params)
                        .map(|(a, def)| arg_value(a, def, &params, client.user))
                        .collect::<Result<Vec<Value>, ExecError>>()
                    {
                        Ok(args) => args,
                        Err(e) => return Err(view_page(&e, view)),
                    };
                    // Rapport n° 48 : le curseur n'est admis que signé par ce
                    // serveur pour cette vue, ce tri et ces arguments. Sinon le
                    // moteur reçoit un curseur illisible : il le refuse
                    // (`invalid_cursor`) après la règle d'accès, comme avant.
                    let sort_key = key.filter(|k| !k.is_empty()).unwrap_or("");
                    // Rapport n° 49 : la clé du lecteur, si la vue dépend de
                    // la session.
                    let key = self.cursor_key_for(program, declared, client.user);
                    let cursor = cursor
                        .and_then(|pi| match &params[pi] {
                            Value::Text(t) => Some(&**t),
                            _ => None,
                        })
                        .map(|t| {
                            // Tranche 4 : ou un curseur de page précédente,
                            // signé pour une lecture à rebours.
                            key.open_either(&declared.name, sort_key, &cursor_args(view, &args), t)
                                .unwrap_or_else(|| BAD_CURSOR.to_string())
                        });
                    // `limit => :limit` d'une vue `page n max m` ; `null` : la
                    // taille déclarée.
                    let limit = match (limit, view.page_max()) {
                        (Some(pi), Some(max)) => match &params[pi] {
                            Value::Int(n) if (1..=max as i64).contains(n) => Some(*n as u64),
                            Value::Null => None,
                            // Hors bornes : la taille déclarée et le code du
                            // paramètre s'il porte `else`, sinon 400.
                            _ => match page.else_codes[pi].as_deref() {
                                Some(code) => {
                                    soft = soft.or(Some(code));
                                    dropped.push(pi);
                                    None
                                }
                                None => return Err(bad_param_page(&bad_limit(max))),
                            },
                        },
                        _ => None,
                    };
                    Ok(((view, args, cursor, limit), (declared.name.as_str(), sort_key, key)))
                };
            let caller = Caller::User(client.user);
            // `when (...)` : les vues dont la condition ne tient pas sont
            // sautées (la dernière n'en a jamais).
            let opened: Vec<_> = load
                .calls()
                .enumerate()
                .filter(|(i, _)| load.open(*i, &params))
                .map(|(_, c)| c)
                .collect();
            let (view, res) = if let [(vi, srcs, cur, lim, srt)] = opened[..] {
                match prepare(vi, srcs, cur, lim, srt) {
                    Ok(((view, args, cursor, limit), (name, sort_key, key))) => {
                        let call = crate::results::Call {
                            program,
                            view,
                            params: &args,
                            cursor: cursor.as_deref(),
                            limit,
                            caller,
                        };
                        let (res, fuel) = self.metered(program, client.user, false, trace.peer, None, || {
                            self.results.serve(&self.store, r.seq(), r, &call, Some(&spent), |r| {
                                run_view_sharing(
                                    &program.schema,
                                    r,
                                    view,
                                    &args,
                                    caller,
                                    cursor.as_deref(),
                                    limit,
                                    now,
                                    &spent,
                                )
                            })
                        });
                        trace.spent(fuel);
                        (view, seal_next(res, &key, name, sort_key, &cursor_args(view, &args)))
                    }
                    Err(_) if anon => return Err(self.login_redirect(live)),
                    Err(resp) => return Err(resp),
                }
            } else {
                // `or` : la première vue dont la règle admet l'appelant.
                let mut prepared = Vec::with_capacity(opened.len());
                for (vi, srcs, cursor, limit, sort) in opened {
                    match prepare(vi, srcs, cursor, limit, sort) {
                        Ok(p) => prepared.push(p),
                        Err(_) if anon => return Err(self.login_redirect(live)),
                        Err(resp) => return Err(resp),
                    }
                }
                let calls: Vec<ViewCall> = prepared
                    .iter()
                    .map(|((view, args, cursor, limit), _)| ViewCall {
                        view,
                        params: args,
                        cursor: cursor.as_deref(),
                        limit: *limit,
                    })
                    .collect();
                let ((i, res), fuel) = self.metered(program, client.user, false, trace.peer, None, || {
                    self.results
                        .serve_first(&self.store, r.seq(), r, program, &calls, caller, now, &spent)
                });
                trace.spent(fuel);
                let ((view, args, _, _), (name, sort_key, key)) = &prepared[i];
                (*view, seal_next(res, key, name, sort_key, &cursor_args(view, args)))
            };
            match res {
                Ok(mut res) => loads.push(if view.returns_one {
                    LoadData::One(res.rows.swap_remove(0))
                } else {
                    LoadData::Rows(res.rows, res.next_cursor, res.prev_cursor)
                }),
                // Chargement d'un `layout` sans ligne : champs à `null`.
                Err(ExecError::NotFound) if load.optional => loads.push(LoadData::Rows(Vec::new(), None, None)),
                // Budget de lecture épuisé : le gabarit commun reste vide,
                // la page n'est pas refusée à tous pour autant.
                Err(ExecError::Failed(code)) if load.optional && code == "too_costly" => {
                    loads.push(LoadData::Rows(Vec::new(), None, None))
                }
                Err(ExecError::Unauthenticated) => return Err(self.login_redirect(live)),
                Err(e) => return Err(view_page(&e, view)),
            }
        }
        trace.exec_us = started.elapsed().as_micros() as u64;
        for p in passes {
            p.settle(true);
        }
        Ok(Loaded {
            client,
            params,
            soft,
            dropped,
            loads,
            minted,
        })
    }

    /// La clé des curseurs d'une vue pour cet appelant : celle du lecteur
    /// si la vue dépend de la session (rapport n° 49, M1), sinon la clé
    /// commune.
    fn cursor_key_for(&self, program: &Program, view: &View, user: Option<u64>) -> crate::cursor::CursorKey {
        // Rapport n° 79, m2 : la clé suit les index du programme servi.
        let key = self.cursor_key.for_indexes(index_fingerprint(program));
        if view.reads_session() {
            // Issue #5 : le navigateur aussi.
            key.for_reader(user)
                .for_visitor(lingot_exec::current_visitor().as_deref())
        } else {
            key
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn page(
        &self,
        live: &Live,
        idx: usize,
        path: &str,
        segs: &[&str],
        query: &str,
        headers: &HeaderMap,
        trace: &mut Trace,
        pin: Option<&Pin<'_>>,
    ) -> Resp {
        let program = &live.program;
        let page = &program.pages[idx];
        // Rapport n° 61, M3 : `?_data=...` est l'adresse propre au chargeur
        // des modules. Sans l'en-tête qui nomme le chargement, elle rendait
        // la page, cachable une heure sur une page `cache` : un cache qui
        // ne suit pas `Vary` rangeait du HTML là où le chargeur attend du
        // JSON. Elle rend désormais un refus, jamais gardé.
        if !live.page_data[idx].is_empty()
            && !headers.contains_key(DATA_HEADER)
            && query.split('&').any(|p| p == "_data" || p.starts_with("_data="))
        {
            let mut resp = json_error(StatusCode::BAD_REQUEST, "data_header_missing");
            resp.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            vary_data(&mut resp);
            return resp;
        }
        // Rapport n° 51, m7 : une page `cache` ignore les paramètres qu'elle
        // ne déclare pas ; son corps (liens de langue, `request.target`,
        // retour) n'en dépend jamais.
        let kept;
        let query = match page.cache.and_then(|_| declared_query(&page.params, query)) {
            Some(q) => {
                kept = q;
                kept.as_str()
            }
            None => query,
        };
        // Rapport n° 52, B3 : la réponse gardée, tant qu'aucune écriture
        // n'est venue et que sa durée court. Lue avant le rendu, la
        // génération rend l'entrée échue si une écriture arrive pendant.
        let generation = self.generation.load(Ordering::Acquire);
        // Relecture d'un module client (`lingot.read`) : le chargement nommé,
        // en JSON, par le même chemin que la page (paramètres, session,
        // règle d'accès de la vue). Seul un chargement qu'un hôte de la
        // page nomme se lit ainsi ; jamais par le cache de la page.
        let has_data = !live.page_data[idx].is_empty();
        if let Some(name) = headers.get(DATA_HEADER) {
            let wanted = name
                .to_str()
                .ok()
                .and_then(|n| live.page_data[idx].iter().find(|d| page.loads[d.load].name == n));
            let Some(d) = wanted else {
                return json_error(StatusCode::NOT_FOUND, "not_found");
            };
            let mut resp = match self.page_loads(live, idx, segs, query, headers, trace, None) {
                Ok(loaded) => json(
                    StatusCode::OK,
                    crate::render::load_json(&loaded.loads[d.load], &d.fields, d.one, &live.enums),
                ),
                Err(resp) => for_client(resp),
            };
            // Rapport n° 60, M3 : jamais gardée (un module relit pour voir
            // ce qui vient de changer), et distincte de la page pour un
            // cache qui suit `Vary`.
            resp.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            vary_data(&mut resp);
            return resp;
        }
        let cache_key = page.cache.map(|_| format!("{idx}\u{0}{path}?{query}"));
        if let (Some(secs), Some(key), None) = (page.cache, &cache_key, pin)
            && let Some(mut kept) = live.page_cache.get(key, generation)
        {
            // Rapport n° 53, m7 : la forme compressée, faite à la première
            // demande d'un client qui l'accepte, puis gardée.
            if kept.gzip.is_none() && kept.body.len() >= HTML_GZIP_MIN && accepts_gzip(headers) {
                let gz = Bytes::from(lingot_ui::gzip::gzip(&kept.body));
                live.page_cache.add_gzip(key, generation, gz.clone());
                kept.gzip = Some(gz);
            }
            let mut resp = cached_page(headers, secs, &kept);
            if has_data {
                vary_data(&mut resp);
            }
            content_language(program, kept.lang, &mut resp);
            if widens_policy(program)
                && let Ok(body) = std::str::from_utf8(&kept.body)
            {
                apply_policy(program, body, &mut resp);
            }
            return resp;
        }
        let Loaded {
            client,
            params,
            soft,
            dropped,
            loads,
            minted,
        } = match self.page_loads(live, idx, segs, query, headers, trace, pin.and_then(|p| p.read)) {
            Ok(loaded) => loaded,
            Err(resp) => return self.in_layout(live, page.error_layout, headers, path, resp),
        };

        // Message de la dernière action, lu une fois.
        // Une relecture en direct ne consomme pas le message d'une action ;
        // une page `cache` ne le lit jamais (elle ne pose aucun cookie).
        // Rapport n° 54 : rendue pour la réponse d'un envoi du module, la
        // page reçoit le message de l'action tel quel, sans cookie.
        let flash_cookie = if headers.contains_key("x-lingot-live") || page.cache.is_some() || pin.is_some() {
            None
        } else {
            cookie(cookie_header(headers), FLASH_COOKIE)
        };
        let flash = match (flash_cookie, client.binding) {
            _ if pin.is_some() => pin.map(|p| p.flash.clone()),
            (Some(f), Some(b)) => self.read_flash(f, b, client.session.is_some()),
            _ => None,
        };
        let (mut error, mut result) = (None, Vec::new());
        let (mut error_field, mut input) = (None, Vec::new());
        let (mut error_action, mut error_form) = (None, 1u32);
        let mut retry_after = None;
        if let Some(pairs) = flash {
            for (k, v) in pairs {
                if k == "w" {
                    retry_after = v.parse::<i64>().ok();
                } else if k == "e" {
                    error = Some(v);
                } else if k == "f" {
                    error_field = Some(v);
                } else if k == "a" {
                    error_action = Some(v);
                } else if k == "k" {
                    error_form = v.parse().unwrap_or(0);
                } else if let Some(name) = k.strip_prefix("r.") {
                    result.push((name.to_string(), v));
                } else if let Some(name) = k.strip_prefix("i.") {
                    input.push((name.to_string(), v));
                }
            }
        }
        // Paramètre mal formé qui porte `else 'code'` : son code, sauf si le
        // message d'un formulaire est là.
        if error.is_none() {
            error = soft.map(String::from);
        }
        // Jeton CSRF : lié à la session, sinon à un cookie anonyme posé ici
        // (celui que la page a déjà tiré pour `session.visitor`, issue #5).
        let mut new_anon = minted;
        let csrf = if live.page_has_form[idx] {
            let binding = match (client.binding, &new_anon) {
                (Some(b), _) => b.to_string(),
                (None, Some(a)) => a.clone(),
                (None, None) => {
                    let a = mint_anon(&self.secret);
                    new_anon = Some(a.clone());
                    a
                }
            };
            self.csrf_masked(&binding)
        } else {
            String::new()
        };
        let back = if query.is_empty() {
            path.to_string()
        } else {
            format!("{path}?{query}")
        };
        let seen = visitor_headers(page, headers);
        let lang = lang_of(program, path, seen);
        let theme = request_theme(program, seen);
        let body = Render {
            program,
            enums: &live.enums,
            loads: &loads,
            params: &params,
            user: client.user,
            path,
            back: if safe_local(&back) { &back } else { "/" },
            query,
            page_params: Some((&page.params, &dropped)),
            segs: &page.segs,
            canonical_page: page.canonical_page,
            error: error.as_deref(),
            result: &result,
            error_field: error_field.as_deref(),
            retry_after,
            error_form: error_action.as_deref().map(|a| (a, error_form)),
            input: &input,
            slot: "",
            csrf: &csrf,
            lang,
            theme,
        }
        .page(page);
        // Interface riche : la relecture du module `form` ne reçoit que le
        // formulaire envoyé, les zones `lingot-live` et les notifications.
        let fragment = headers
            .get(FORM_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(crate::fragment::parse_header)
            .filter(|_| page.cache.is_none() && program.stylesheet.is_some());
        if let Some((action, rank)) = fragment {
            let cut = match pin {
                // Rapport n° 54, M3 : le formulaire envoyé, reconnu à ses
                // champs cachés, même si la page n'en a plus autant.
                Some(p) => {
                    // Rapport n° 57, G2 : les autres champs cachés désignent
                    // la ligne et doivent tous être égaux.
                    let versions: Vec<&str> = program
                        .actions
                        .iter()
                        .find(|a| a.name == action)
                        .map(|a| {
                            lingot_check::pages::version_params(a)
                                .into_iter()
                                .filter_map(|i| a.params.get(i).map(|p| p.name.as_str()))
                                .collect()
                        })
                        .unwrap_or_default();
                    let (cut, chosen) = crate::fragment::cut_matching(&body, action, rank, p.sent, &versions);
                    // Refusé : les marques vont au formulaire de rang `k`
                    // (`_form`). Si la page a changé, ce n'est plus lui :
                    // rendue une seconde fois, marquée au bon rang. Aucun
                    // formulaire retenu (0) : rien à marquer.
                    if !p.again
                        && chosen != 0
                        && error.is_some()
                        && error_action.as_deref() == Some(action)
                        && chosen != error_form
                    {
                        let mut flash = p.flash.clone();
                        flash.retain(|(k, _)| k != "k");
                        flash.push(("k".to_string(), chosen.to_string()));
                        let again = Pin {
                            read: p.read,
                            flash,
                            sent: p.sent,
                            again: true,
                        };
                        return self.page(live, idx, path, segs, query, headers, trace, Some(&again));
                    }
                    // Un refus : rien n'est écrit, les champs cachés tels
                    // qu'envoyés (rapport n° 55, m8).
                    if p.read.is_none() {
                        crate::fragment::keep_sent_hidden(&cut, p.sent)
                    } else {
                        cut
                    }
                }
                None => crate::fragment::cut(&body, action, rank),
            };
            let mut resp = html_negotiated(headers, StatusCode::OK, cut);
            let h = resp.headers_mut();
            h.insert(
                header::HeaderName::from_static("x-lingot-fragment"),
                HeaderValue::from_static("1"),
            );
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            content_language(program, lang, &mut resp);
            if let Some(a) = new_anon {
                set_cookie(
                    &mut resp,
                    ANON_COOKIE,
                    &a,
                    auth::session_micros() / 1_000_000,
                    client.secure,
                );
            }
            if flash_cookie.is_some() {
                set_cookie(&mut resp, FLASH_COOKIE, "", 0, client.secure);
            }
            return resp;
        }
        let body = with_theme(program, theme, body);
        let body = if program.live {
            crate::live::with_script(body)
        } else {
            body
        };
        let body = with_ui_scripts(program, body);
        let policy = page_policy(program, &body);
        if let (Some(secs), Some(key)) = (page.cache, cache_key) {
            // Ni jeton CSRF ni message : aucun cookie à poser (E0523).
            // Rapport n° 53, m7 : compressée pour un client qui accepte
            // gzip seulement.
            let keep = live.page_cache.would_keep(&key, generation, body.len());
            let gzip = body.len() >= HTML_GZIP_MIN && accepts_gzip(headers);
            let kept = keep_page(body, lang, gzip, keep);
            let mut resp = cached_page(headers, secs, &kept);
            if has_data {
                vary_data(&mut resp);
            }
            content_language(program, kept.lang, &mut resp);
            if let Some(p) = policy {
                resp.headers_mut().insert(header::CONTENT_SECURITY_POLICY, p);
            }
            if keep {
                live.page_cache.put(key, generation, secs, kept);
            }
            return resp;
        }
        let mut resp = html_negotiated(headers, StatusCode::OK, body);
        if has_data {
            vary_data(&mut resp);
        }
        if let Some(p) = policy {
            resp.headers_mut().insert(header::CONTENT_SECURITY_POLICY, p);
        }
        content_language(program, lang, &mut resp);
        vary_theme(program, &mut resp);
        if let Some(a) = new_anon {
            set_cookie(
                &mut resp,
                ANON_COOKIE,
                &a,
                auth::session_micros() / 1_000_000,
                client.secure,
            );
        }
        if flash_cookie.is_some() {
            set_cookie(&mut resp, FLASH_COOKIE, "", 0, client.secure);
        }
        resp
    }

    /// `GET` d'une route `download` : le fichier que rend la vue, sous sa
    /// règle, avec les réponses d'une page (connexion, 403, 404). Une route
    /// `as csv` sert les lignes de la vue (`csv_export`).
    #[allow(clippy::too_many_arguments)]
    async fn download(
        self: &Arc<App>,
        live: &Arc<Live>,
        idx: usize,
        segs: &[&str],
        query: &str,
        headers: &HeaderMap,
        peer: IpAddr,
        head: bool,
        trace: &mut Trace,
    ) -> Resp {
        let program = &live.program;
        let dl = &program.downloads[idx];
        let view = &program.views[dl.view];
        let real = now_micros();
        let now = self.clock.at(real);
        let r = match self.read(program) {
            Ok(r) => r,
            Err(e) => return internal(error_page(StatusCode::INTERNAL_SERVER_ERROR), &e),
        };
        let client = match self.client(&r, headers, real) {
            Ok(c) => c,
            Err(e) => return internal(error_page(StatusCode::INTERNAL_SERVER_ERROR), &exec_message(&e)),
        };
        trace.user = client.user;
        // Comme une page : la connexion avant tout 400 pour un anonyme.
        let anon = client.user.is_none() && !view.policy.admits_anonymous();
        let Some(pairs) = parse_pairs(query) else {
            if anon {
                return self.login_redirect(live);
            }
            return error_why(
                StatusCode::BAD_REQUEST,
                "bad_query",
                "the query string is not valid percent-encoded UTF-8",
            );
        };
        let params = match url_params(
            &dl.params,
            &live.download_path_params[idx],
            segs,
            &pairs,
            &live.enums,
            &[],
        ) {
            Ok((p, _, _)) => p,
            Err(_) if anon => return self.login_redirect(live),
            Err(resp) => return resp,
        };
        // `from a(...) or b(...)` : le premier téléchargement dont la règle
        // de la vue admet l'appelant ; si aucune ne l'admet, le dernier
        // répond son refus.
        let mut chosen = None;
        for j in std::iter::once(idx).chain(dl.alts.iter().copied()) {
            let (d, v) = (&program.downloads[j], &program.views[program.downloads[j].view]);
            let args = match d
                .args
                .iter()
                .zip(&v.params)
                .map(|(a, def)| arg_value(a, def, &params, client.user))
                .collect::<Result<Vec<Value>, ExecError>>()
            {
                Ok(args) => args,
                Err(e) => return view_page(&e, v),
            };
            let last = dl.alts.last().is_none_or(|l| *l == j);
            if !last {
                match lingot_exec::eval::view_admits(&program.schema, &r, v, &args, client.user, now) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(e) => return view_page(&e, v),
                }
            }
            chosen = Some((j, d, v, args));
            break;
        }
        let Some((idx, dl, view, args)) = chosen else {
            return internal(
                error_page(StatusCode::INTERNAL_SERVER_ERROR),
                &"a download without a view",
            );
        };
        // Débit déclaré de la vue (banc n° 4). Un export compte chaque appel.
        let passes = match self
            .limit_views(std::iter::once(view), client.user, false, Some(peer))
            .await
        {
            Ok(p) => p,
            Err(wait) => {
                trace.retry_after = Some(wait);
                return error_why(
                    StatusCode::TOO_MANY_REQUESTS,
                    "rate_limited",
                    "the declared limit of a view of this route is reached: retry after the delay in `Retry-After`",
                );
            }
        };
        if dl.csv.is_some() {
            drop(r);
            // `sort => :sort` (issue #38) : une clé que la vue déclare.
            let sort = dl.sort.and_then(|pi| match &params[pi] {
                Value::Text(t) if !t.is_empty() => Some(t.to_string()),
                _ => None,
            });
            if view.sorted(sort.as_deref()).is_err() {
                return bad_param_page(&BadParam {
                    param: dl.params[dl.sort.unwrap_or_default()].name.clone(),
                    expected: view.sort_expected(),
                });
            }
            return self.csv_export(live, idx, args, sort, client.user, headers, peer, head, trace);
        }
        if let Some(func) = &dl.through {
            drop(r);
            return self
                .through_export(live, idx, func.clone(), args, client.user, headers, peer, head, trace)
                .await;
        }
        let started = Instant::now();
        let found = run_view(&program.schema, &r, view, &args, client.user, None, now);
        trace.exec_us = started.elapsed().as_micros() as u64;
        let served =
            matches!(&found, Ok(res) if matches!(res.rows.first().and_then(|row| row.first()), Some(Value::File(_))));
        for p in passes {
            p.settle(served);
        }
        let file = match found {
            Ok(res) => match res.rows.into_iter().next().and_then(|row| row.into_iter().next()) {
                Some(Value::File(f)) => f,
                // Pas de ligne, ou une ligne sans fichier.
                _ => return exec_page(&ExecError::NotFound, &view.name),
            },
            Err(ExecError::Unauthenticated) => return self.login_redirect(live),
            Err(e) => return view_page(&e, view),
        };
        // Une route d'image ne sert qu'une image : tout autre fichier (PDF,
        // type inconnu, SVG, HTML) est absent pour elle.
        if dl.image && !is_image(file.kind) {
            return error_why(
                StatusCode::NOT_FOUND,
                "not_an_image",
                "this file is not a png, jpeg, gif or webp image; it cannot be shown in a page",
            );
        }
        // La référence se lit dans la transaction qui a lu la ligne ; le
        // contenu, dans le magasin d'objets, en flux.
        let located = lingot_store::objects::locate(&r, file.blob);
        drop(r);
        let objects = self.store.objects();
        let (source, sha, size, direct) = match located {
            Ok(lingot_store::objects::Located::Object(f)) => (
                crate::serve::Source::Store(objects.clone()),
                f.sha,
                f.size,
                objects.direct(),
            ),
            Ok(lingot_store::objects::Located::Legacy(v)) => {
                let sha = lingot_store::objects::sha256(&v);
                let n = v.len() as u64;
                (crate::serve::Source::Memory(Bytes::from(v)), sha, n, None)
            }
            Ok(lingot_store::objects::Located::Missing) => {
                return internal(
                    error_page(StatusCode::INTERNAL_SERVER_ERROR),
                    &"a file reference has no content",
                );
            }
            Err(e) => return internal(error_page(StatusCode::INTERNAL_SERVER_ERROR), &e),
        };
        // Rapport n° 60, m11 : un objet que le magasin n'a plus, ou qui ne
        // correspond plus à son empreinte, reçoit une erreur avant le
        // premier en-tête, pas un 200 au corps vide. Avec un seau, le
        // serveur ne lit rien : le seau répondra lui-même.
        if direct.is_none() && matches!(source, crate::serve::Source::Store(_)) {
            let verify = !head && (headers.contains_key(header::RANGE) || size <= crate::serve::VERIFY_FIRST);
            match crate::serve::precheck(objects.clone(), sha, size, verify).await {
                Ok(crate::serve::Ready::Good) => {}
                Ok(crate::serve::Ready::Missing) => {
                    return object_fault(&sha, file.blob, "is missing from the object store");
                }
                Ok(crate::serve::Ready::Damaged) => {
                    return object_fault(&sha, file.blob, "does not match its SHA-256 fingerprint");
                }
                Err(e) => return object_fault(&sha, file.blob, &format!("cannot be read: {e}")),
            }
        }
        let downloads = &self.downloads;
        let slot = || downloads.start(client.user, peer);
        object_response(
            &file, source, sha, size, headers, dl.image, dl.shared, head, direct, slot,
        )
    }

    /// Le document d'une route `download ... through f` : la réponse de la
    /// vue, écrite en JSON comme le ferait une route `expose` (un objet
    /// pour une vue `returns one` ; sinon `{"rows": [...]}`, toutes les
    /// pages lues par paquets comme un export CSV, chacun dans sa propre
    /// transaction de lecture, règle et `check` jugés à chaque paquet).
    /// S'arrête dès que le document dépasse `max_bytes` ou `max_rows`.
    ///
    /// Rapport n° 63, M2 : chaque octet du document est d'abord pris dans
    /// la mémoire des exports en cours (`held`), et le document grandit par
    /// pas d'un quart au lieu de doubler : il ne tient jamais deux fois sa
    /// taille.
    #[allow(clippy::too_many_arguments)]
    fn through_doc(
        &self,
        live: &Live,
        view: &View,
        args: &[Value],
        user: Option<u64>,
        max_bytes: usize,
        max_rows: u64,
        held: &mut crate::extgate::Held,
    ) -> Result<String, ThroughStop> {
        use ThroughStop::{Busy, TooLarge, View as Refused};
        let program = &live.program;
        let mut doc = String::new();
        // Ajoute `piece` au document, sa place prise d'abord.
        let mut push = |doc: &mut String, piece: &str| -> Result<(), ThroughStop> {
            if doc.len() + piece.len() > max_bytes {
                return Err(TooLarge);
            }
            if doc.capacity() - doc.len() < piece.len() {
                let want = piece.len().max(doc.len() / 4).max(64 << 10).min(max_bytes - doc.len());
                if !held.grow(want as u64) {
                    return Err(Busy);
                }
                doc.reserve_exact(want);
            }
            doc.push_str(piece);
            Ok(())
        };
        let read = || self.read(program).map_err(|e| Refused(ExecError::Store(e)));
        let mut row_text = String::new();
        if view.returns_one {
            let now = self.clock.at(now_micros());
            let res = run_view(&program.schema, &read()?, view, args, user, None, now).map_err(Refused)?;
            match res.rows.first() {
                Some(row) => json_object(row, &view.out, &live.enums, &mut row_text),
                None => return Err(Refused(ExecError::NotFound)),
            }
            push(&mut doc, &row_text)?;
            return Ok(doc);
        }
        push(&mut doc, "{\"rows\":[")?;
        let (mut cursor, mut sent, mut first) = (None::<String>, 0u64, true);
        loop {
            let r = read()?;
            let now = self.clock.at(now_micros());
            let size = crate::csv::CHUNK_ROWS.min(max_rows.saturating_sub(sent) + 1);
            let res = lingot_exec::run_view_export(&program.schema, &r, view, args, user, cursor.as_deref(), size, now)
                .map_err(Refused)?;
            drop(r);
            sent += res.rows.len() as u64;
            if sent > max_rows {
                return Err(TooLarge);
            }
            for row in &res.rows {
                row_text.clear();
                if !first {
                    row_text.push(',');
                }
                first = false;
                json_object(row, &view.out, &live.enums, &mut row_text);
                push(&mut doc, &row_text)?;
            }
            cursor = res.next_cursor;
            if cursor.is_none() {
                break;
            }
        }
        push(&mut doc, "]}")?;
        Ok(doc)
    }

    /// Une route `download ... through f` (11 décembre 2026) : la vue
    /// répond sous sa règle (un appelant qu'elle écarte ne fait rien
    /// tourner) ; son résultat, écrit en JSON, passe par la fonction
    /// d'extension, hors du fil d'écriture et hors de toute transaction,
    /// sous le carburant d'une action et le partage entre appelants. Le
    /// fichier rendu est une entrée non fiable : servi en pièce jointe,
    /// type reconnu au contenu, `nosniff`, politique de contenu fermée,
    /// comme tout `download`.
    ///
    /// Rapport n° 63, M2 : la porte des appels (part de l'appelant,
    /// requêtes en attente, débit de la minute) se juge **avant** la
    /// lecture de la vue. Un compte déjà limité reçoit son 429 sans rien
    /// faire lire ; ses requêtes au-delà de sa part attendent sans rien
    /// tenir. La mémoire des exports en cours est une somme bornée
    /// (`extgate::Memory`) : au-delà, `503 busy`.
    #[allow(clippy::too_many_arguments)]
    async fn through_export(
        self: &Arc<App>,
        live: &Arc<Live>,
        idx: usize,
        func: Arc<lingot_check::ir::ExtFn>,
        args: Vec<Value>,
        user: Option<u64>,
        headers: &HeaderMap,
        peer: IpAddr,
        head: bool,
        trace: &mut Trace,
    ) -> Resp {
        let program = &live.program;
        let view = &program.views[program.downloads[idx].view];
        let too_costly = |why: &str| error_why(StatusCode::BAD_REQUEST, "too_costly", why);
        // Sans compte, une vue qui en demande un renvoie à la connexion :
        // ni place dans la porte, ni lecture.
        if user.is_none() && !view.policy.admits_anonymous() {
            return self.login_redirect(live);
        }
        let caller = crate::extgate::Caller::of(user, false, peer);
        let per_minute = u64::from(program.config.ext_budgets_per_minute).saturating_mul(program.config.ext.fuel);
        let share = crate::extgate::Share::of(&program.config.ext, program.config.ext_budgets_per_minute);
        let pass = match self.ext_gate.enter_with(caller, false, per_minute, share).await {
            Ok(pass) => pass,
            Err(refused) => {
                let (code, why) = refusal_why(refused, &program.config.ext, program.config.ext_budgets_per_minute);
                let mut r = error_why(StatusCode::TOO_MANY_REQUESTS, code, &why);
                let wait = match refused {
                    crate::extgate::Refused::Spent => self.ext_gate.minute_left(),
                    crate::extgate::Refused::Queue => 1,
                };
                if let Ok(v) = HeaderValue::from_str(&wait.to_string()) {
                    r.headers_mut().insert(header::RETRY_AFTER, v);
                }
                return r;
            }
        };
        let started = Instant::now();
        // La lecture, l'appel et la place tenue vont ensemble sur un fil
        // bloquant : une requête abandonnée ne rend sa place qu'à la fin
        // du travail déjà commencé.
        let done = {
            let (app, live, f) = (self.clone(), live.clone(), func.clone());
            let mut held = self.ext_memory.hold(func.file_bytes);
            // L'échéance de la requête suit le travail sur le fil bloquant (rapport n° 71, m2).
            let deadline = current_deadline();
            // Le navigateur aussi (rapport n° 82, M2).
            let visitor = lingot_exec::current_visitor();
            tokio::task::spawn_blocking(move || {
                let _visitor = lingot_exec::enter_visitor(visitor);
                lingot_exec::with_cpu_budget(deadline, move || {
                    let program = &live.program;
                    let view = &program.views[program.downloads[idx].view];
                    let rows = program.config.max_export_rows;
                    let doc = app.through_doc(&live, view, &args, user, f.file_bytes, rows, &mut held)?;
                    let budget = f.limits.fuel;
                    let out = lingot_exec::ext::call_json(&f, &doc, budget);
                    pass.charge(out.as_ref().map_or(budget, |(_, used)| *used));
                    drop(doc);
                    // Le document est lâché ; le fichier rendu reste tenu
                    // jusqu'à ce que la réponse soit partie.
                    let size = match &out {
                        Ok((Value::File(file), _)) => file.content.as_ref().map_or(0, |c| c.len() as u64),
                        _ => 0,
                    };
                    if !held.resize(size) {
                        return Err(ThroughStop::Busy);
                    }
                    Ok((out, held))
                })
            })
            .await
        };
        trace.exec_us = started.elapsed().as_micros() as u64;
        let (out, held) = match done {
            Ok(Ok(done)) => done,
            Ok(Err(ThroughStop::View(ExecError::Unauthenticated))) => return self.login_redirect(live),
            Ok(Err(ThroughStop::View(ExecError::NotFound))) => return exec_page(&ExecError::NotFound, &view.name),
            Ok(Err(ThroughStop::View(e))) => return view_page(&e, view),
            Ok(Err(ThroughStop::TooLarge)) => {
                return too_costly(&format!(
                    "the rows of the view, written as JSON, weigh more than `[extensions] file_bytes` ({} bytes) or count more than `[server] max_export_rows` ({}): narrow the route with its parameters, or raise the key in lingot.toml",
                    func.file_bytes, program.config.max_export_rows
                ));
            }
            Ok(Err(ThroughStop::Busy)) => {
                let mut r = error_why(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "busy",
                    "too many exports are being built at once: retry in a few seconds",
                );
                r.headers_mut()
                    .insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
                return r;
            }
            Err(e) => return internal(error_page(StatusCode::INTERNAL_SERVER_ERROR), &e),
        };
        let file = match out {
            Ok((Value::File(f), _)) => f,
            // La fonction a rendu `null` : pas de fichier pour ces lignes.
            Ok(_) => return exec_page(&ExecError::NotFound, &view.name),
            Err(lingot_exec::ext::Failure::TooCostly(bound)) => {
                let why = bound.why(&func, false);
                eprintln!(
                    "lingot: download through extension function {} (ext/{}): too_costly: {why}",
                    func.name, func.module_name
                );
                return too_costly(&why);
            }
            Err(lingot_exec::ext::Failure::Failed(why)) => {
                eprintln!(
                    "lingot: download through extension function {} (ext/{}) failed: {why}",
                    func.name, func.module_name
                );
                return error_why(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "extension_failed",
                    "the extension function failed; the cause is in the server log",
                );
            }
        };
        let Some(content) = file.content.clone() else {
            return error_page(StatusCode::INTERNAL_SERVER_ERROR);
        };
        let sha = lingot_store::objects::sha256(&content);
        let size = content.len() as u64;
        // Le corps de la réponse est le contenu rendu, sans copie ; sa part
        // de la mémoire des exports est rendue quand il est parti.
        let body = Bytes::from_owner(ThroughBody { content, _held: held });
        let mut resp = object_response(
            &file,
            crate::serve::Source::Memory(body),
            sha,
            size,
            headers,
            false,
            false,
            head,
            None,
            || None,
        );
        // Issue #7 : `through f type "..."` sert le type déclaré, pas celui
        // reconnu au contenu (un CSV serait `application/octet-stream`).
        if let Some(v) = program.downloads[idx]
            .through_type
            .as_deref()
            .and_then(|t| HeaderValue::from_str(t).ok())
        {
            resp.headers_mut().insert(header::CONTENT_TYPE, v);
        }
        resp
    }

    /// Interface riche, tranche 3 (10 décembre 2026) : les lignes que la
    /// vue d'un champ `ui="reference <vue>"` trouve pour le texte tapé, en
    /// JSON (`[{"id":3,"label":"Ada"}]`), sous la règle de la vue et la
    /// session du visiteur, comme une page qui la chargerait. Seul le module
    /// pose `X-Lingot-Reference` (un lien ou un formulaire d'un autre site
    /// ne le peut pas) ; un seul paramètre, `q`.
    ///
    /// Rapport n° 58, m9 : au plus `REFERENCE_PER_CLIENT` recherches par
    /// minute glissante et par client (et par /48 en IPv6), puis
    /// `REFERENCE_PER_USER` par compte ; au-delà, `429 rate_limited`.
    fn reference(
        &self,
        live: &Live,
        v: usize,
        query: &str,
        headers: &HeaderMap,
        peer: IpAddr,
        trace: &mut Trace,
    ) -> Resp {
        if headers.get("x-lingot-reference").is_none_or(|h| h.as_bytes() != b"1") {
            return json_error(StatusCode::BAD_REQUEST, "invalid_request");
        }
        let limited = || {
            let mut r = json_error(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
            r.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
            r
        };
        let allowed = |user: Option<u64>| {
            let mut l = match self.ref_limiter.lock() {
                Ok(l) => l,
                Err(p) => p.into_inner(),
            };
            match user {
                Some(u) => l.user(u, now_micros(), REFERENCE_PER_USER),
                None => l.client(peer, now_micros(), REFERENCE_PER_CLIENT),
            }
        };
        if !allowed(None) {
            return limited();
        }
        let program = &live.program;
        let view = &program.views[v];
        let Some(pairs) = parse_pairs(query) else {
            return json_error(StatusCode::BAD_REQUEST, "bad_query");
        };
        let mut q: Option<&str> = None;
        for (k, val) in &pairs {
            if k != "q" || q.is_some() || val.len() > REFERENCE_QUERY_MAX {
                return json_error(StatusCode::BAD_REQUEST, "invalid_param");
            }
            q = Some(val.as_str());
        }
        let real = now_micros();
        let now = self.clock.at(real);
        let r = match self.read(program) {
            Ok(r) => r,
            Err(e) => {
                return internal(
                    json_error(StatusCode::INTERNAL_SERVER_ERROR, "internal"),
                    &e.to_string(),
                );
            }
        };
        let client = match self.client(&r, headers, real) {
            Ok(c) => c,
            Err(e) => {
                return internal(
                    json_error(StatusCode::INTERNAL_SERVER_ERROR, "internal"),
                    &exec_message(&e),
                );
            }
        };
        trace.user = client.user;
        if client.user.is_some() && !allowed(client.user) {
            return limited();
        }
        let started = Instant::now();
        let arg = Value::Text(q.unwrap_or("").into());
        let passes = match self.limit_views_now(std::iter::once(view), client.user, Some(peer)) {
            Ok(p) => p,
            Err(wait) => {
                trace.retry_after = Some(wait);
                return json_error(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
            }
        };
        let (found, fuel) = self.metered(program, client.user, false, Some(peer), None, || {
            run_view(&program.schema, &r, view, &[arg], client.user, None, now)
        });
        for p in passes {
            p.settle(found.is_ok());
        }
        trace.spent(fuel);
        trace.exec_us = started.elapsed().as_micros() as u64;
        match found {
            Ok(res) => {
                let mut out = String::from("[");
                for row in &res.rows {
                    let (Some(Value::Id(id)), Some(Value::Text(label))) = (row.first(), row.get(1)) else {
                        continue;
                    };
                    if out.len() > 1 {
                        out.push(',');
                    }
                    out.push_str(&format!("{{\"id\":{id},\"label\":{}}}", json_str(label)));
                }
                out.push(']');
                json(StatusCode::OK, out)
            }
            // La session est un cookie : le défi n'est pas celui de l'API.
            Err(ExecError::Unauthenticated) => {
                let mut r = json_error(StatusCode::UNAUTHORIZED, "unauthenticated");
                r.headers_mut()
                    .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Lingot-Session"));
                r
            }
            Err(ExecError::Forbidden) => json_error(StatusCode::FORBIDDEN, "forbidden"),
            // Rapport n° 68 (M3) : la vue d'une référence peut appeler un
            // module ; ses refus gardent leur statut (429, 500).
            Err(e @ ExecError::Failed(_)) => json_error(exec_status(&e), exec_code(&e)),
            Err(ExecError::Bound(code, _)) => json_error(StatusCode::BAD_REQUEST, code),
            Err(e) => internal(
                json_error(StatusCode::INTERNAL_SERVER_ERROR, "internal"),
                &exec_message(&e),
            ),
        }
    }

    /// Une route `download ... as csv` : le premier paquet est lu avant la
    /// réponse (un refus garde son statut) ; s'il ne finit pas la vue, les
    /// suivants partent en flux (`csv::spawn`). Une place d'export est
    /// tenue jusqu'à la fin ; sans place, 503 `busy`.
    #[allow(clippy::too_many_arguments)]
    fn csv_export(
        self: &Arc<App>,
        live: &Arc<Live>,
        idx: usize,
        args: Vec<Value>,
        sort: Option<String>,
        user: Option<u64>,
        headers: &HeaderMap,
        peer: IpAddr,
        head: bool,
        trace: &mut Trace,
    ) -> Resp {
        use crate::csv::{Exports, Format, Job, Stop, Who};
        let program = &live.program;
        let dl = &program.downloads[idx];
        let view = &program.views[dl.view];
        let Some(csv) = dl.csv.as_ref() else {
            return error_page(StatusCode::INTERNAL_SERVER_ERROR);
        };
        let Some(slot) = Exports::take(self, user.map_or(Who::Addr(peer), Who::User)) else {
            let mut r = error_why(
                StatusCode::SERVICE_UNAVAILABLE,
                "busy",
                "too many CSV exports are in progress: retry in a few seconds",
            );
            r.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
            return r;
        };
        let lang = request_lang(program, headers);
        // Issue #8 : RFC 4180 par défaut ; la forme de la langue sur `as csv local`.
        let local = program.downloads[idx].csv.as_ref().is_some_and(|c| c.local);
        let format = match &program.i18n {
            Some(i18n) if local => {
                let l = &i18n.langs[lang.min(i18n.langs.len() - 1)];
                Format::for_decimal(lingot_check::i18n::LOCALES[l.locale].decimal)
            }
            _ => Format::RFC,
        };
        let mut job = Job {
            live: live.clone(),
            route: idx,
            args,
            user,
            lang,
            format,
            cursor: None,
            first: true,
            sent: 0,
            peer,
            ext_left: program.config.ext.fuel,
            sort,
        };
        let max = program.config.max_export_rows;
        let started = Instant::now();
        let first = job.next(self, max);
        trace.exec_us = started.elapsed().as_micros() as u64;
        let chunk = match first {
            Ok(Some(c)) => c,
            Ok(None) => return error_page(StatusCode::INTERNAL_SERVER_ERROR),
            Err(Stop::View(ExecError::Unauthenticated)) => return self.login_redirect(live),
            Err(Stop::View(e)) => return view_page(&e, view),
            Err(Stop::TooLarge) => {
                return error_why(
                    StatusCode::BAD_REQUEST,
                    "export_too_large",
                    "the export has more rows than `[server] max_export_rows`: narrow it with the parameters of the route",
                );
            }
        };
        let done = job.cursor.is_none();
        let (body, rest) = if done {
            (Bytes::from(chunk), None)
        } else {
            (Bytes::new(), Some(Bytes::from(chunk)))
        };
        let kind = if csv.json {
            "application/json"
        } else {
            "text/csv; charset=utf-8; header=present"
        };
        let mut r = base(StatusCode::OK, kind, body);
        let h = r.headers_mut();
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; sandbox"),
        );
        let disp = HeaderValue::from_str(&disposition(&csv.file_name))
            .unwrap_or(HeaderValue::from_static("attachment; filename=\"export.csv\""));
        h.insert(header::CONTENT_DISPOSITION, disp);
        content_language(program, lang, &mut r);
        let Some(rest) = rest else { return r };
        let (tx, rx) = tokio::sync::mpsc::channel(crate::csv::CHANNEL_CHUNKS);
        // `HEAD` : les en-têtes seuls ; rien n'est lu de plus.
        if !head {
            let _ = tx.try_send(Ok(rest));
            // Une seule ligne de journal, à la fin du flux (rapport n° 68).
            let later = crate::csv::Later::default();
            r.extensions_mut().insert(later.clone());
            crate::csv::spawn(self.clone(), job, max, tx, slot, later);
        }
        r.extensions_mut().insert(crate::csv::Streamed::new(rx));
        r
    }

    /// Corps d'une action (13 décembre 2026). `limit` vaut 64 Kio, et le
    /// corps est lu comme toujours ; ou plus, quand l'action remplit une
    /// colonne `text` relevée par `max_bytes` : le corps est alors compté
    /// dans le budget des envois (`uploads`), réservé au fil des octets
    /// reçus, deux à la fois par compte ou par client, et tenu jusqu'à la
    /// réponse par la garde rendue. 503 : le budget ou la part de
    /// l'envoyeur sont pleins.
    async fn action_body(
        &self,
        req: Request<Incoming>,
        limit: usize,
        user: Option<u64>,
        peer: IpAddr,
    ) -> Result<(Bytes, Option<crate::uploads::Upload<'_>>), StatusCode> {
        if limit <= MAX_BODY {
            return Ok((Self::body_within(req, MAX_BODY).await?, None));
        }
        let announced = req
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        if announced.is_some_and(|n| n > limit as u64) {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        // Issue #11 (24 décembre 2026) : le budget des envois ne compte que
        // le corps qui dépasse `MAX_BODY`. Avant, toute requête vers une
        // action relevée prenait une des deux places d'envoi du compte :
        // vingt créations simultanées de quelques octets donnaient dix-huit
        // `busy`. Jusqu'à `MAX_BODY`, le corps est lu comme celui de toute
        // requête ; au-delà (ou annoncé au-delà), il prend sa place.
        let mut upload: Option<crate::uploads::Upload<'_>> = None;
        if announced.is_some_and(|n| n > MAX_BODY as u64) {
            match self.uploads.start(user, peer, limit) {
                Some(u) => upload = Some(u),
                None => return Err(StatusCode::SERVICE_UNAVAILABLE),
            }
        }
        let started = tokio::time::Instant::now();
        let phase = req.extensions().get::<Arc<crate::Phase>>().cloned();
        let mut body = Limited::new(req.into_body(), limit);
        // Ce qui est reçu, pas ce qui est annoncé : rien n'est alloué
        // d'avance pour une longueur annoncée.
        let mut out = Vec::new();
        loop {
            // Même débit minimal qu'un envoi de fichier.
            let deadline = crate::uploads::too_slow_after(started, out.len());
            let wait = BODY_IDLE.min(deadline.saturating_duration_since(tokio::time::Instant::now()));
            match tokio::time::timeout(wait, body.frame()).await {
                Err(_) => return Err(StatusCode::REQUEST_TIMEOUT),
                Ok(None) => {
                    if let Some(phase) = phase {
                        phase.received();
                    }
                    return Ok((Bytes::from(out), upload));
                }
                Ok(Some(Err(_))) => return Err(StatusCode::PAYLOAD_TOO_LARGE),
                Ok(Some(Ok(frame))) => {
                    if let Ok(data) = frame.into_data() {
                        let total = out.len() + data.len();
                        if upload.is_none() && total > MAX_BODY {
                            match self.uploads.start(user, peer, limit) {
                                Some(u) => upload = Some(u),
                                None => return Err(StatusCode::SERVICE_UNAVAILABLE),
                            }
                        }
                        if let Some(u) = upload.as_mut()
                            && u.grow(total).await.is_err()
                        {
                            return Err(StatusCode::SERVICE_UNAVAILABLE);
                        }
                        out.extend_from_slice(&data);
                    }
                }
            }
        }
    }

    /// Lit un corps de `limit` octets au plus : au-delà, la lecture s'arrête.
    /// Une longueur annoncée trop grande est refusée sans rien lire.
    async fn body_within(req: Request<Incoming>, limit: usize) -> Result<Bytes, StatusCode> {
        let announced = req
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        if announced.is_some_and(|n| n > limit as u64) {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        // Délais : un corps qui s'arrête, ou qui arrive au compte-gouttes, ne
        // retient ni la connexion ni la mémoire déjà reçue.
        // La durée admise suit la taille annoncée, pas la plus grande possible.
        let expected = announced.unwrap_or(limit as u64);
        let total = BODY_GRACE + Duration::from_secs(expected / BODY_MIN_RATE);
        let deadline = tokio::time::Instant::now() + total;
        // Posée par le serveur : l'arrêt sait si la requête est arrivée.
        let phase = req.extensions().get::<Arc<crate::Phase>>().cloned();
        let mut body = Limited::new(req.into_body(), limit);
        let mut out = Vec::with_capacity(announced.unwrap_or(0) as usize);
        loop {
            let wait = BODY_IDLE.min(deadline.saturating_duration_since(tokio::time::Instant::now()));
            match tokio::time::timeout(wait, body.frame()).await {
                Err(_) => return Err(StatusCode::REQUEST_TIMEOUT),
                Ok(None) => {
                    if let Some(phase) = phase {
                        phase.received();
                    }
                    return Ok(Bytes::from(out));
                }
                Ok(Some(Err(_))) => return Err(StatusCode::PAYLOAD_TOO_LARGE),
                Ok(Some(Ok(frame))) => {
                    if let Ok(data) = frame.into_data() {
                        out.extend_from_slice(&data);
                    }
                }
            }
        }
    }

    /// Corps d'un formulaire à fichier, reçu en flux (10 décembre 2026) :
    /// mêmes bornes et délais que `body_within`, mais le contenu des
    /// champs fichier va sur le disque (`splitter`) au lieu de la mémoire.
    /// Seul le squelette du corps (frontières, en-têtes, champs texte) est
    /// gardé et réservé dans le budget des envois. Rend vrai si le corps a
    /// été coupé à `keep`. 507 : le disque refuse le fichier.
    async fn body_spooled<F: Fn(&str) -> Option<u64>>(
        req: Request<Incoming>,
        keep: usize,
        hard: usize,
        admit: impl FnOnce(&[u8]) -> bool,
        upload: &mut crate::uploads::Upload<'_>,
        splitter: &mut multipart::Splitter<'_, F>,
    ) -> Result<bool, Spooling> {
        let keep = keep.min(hard);
        let announced = req
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        if announced.is_some_and(|n| n > hard as u64) {
            return Err(Spooling::Status(StatusCode::PAYLOAD_TOO_LARGE));
        }
        let started = tokio::time::Instant::now();
        let allowed = |n: u64| BODY_GRACE + Duration::from_secs(n / BODY_MIN_RATE);
        let mut deadline = started + allowed(announced.unwrap_or(keep as u64).min(keep as u64));
        let phase = req.extensions().get::<Arc<crate::Phase>>().cloned();
        let mut body = Limited::new(req.into_body(), hard);
        let mut total = 0usize;
        let mut admit = Some(admit);
        if upload.grow(0).await.is_err() {
            return Err(Spooling::Status(StatusCode::SERVICE_UNAVAILABLE));
        }
        loop {
            let now = tokio::time::Instant::now();
            let until = deadline.min(crate::uploads::too_slow_after(started, total));
            let wait = BODY_IDLE.min(until.saturating_duration_since(now));
            match tokio::time::timeout(wait, body.frame()).await {
                Err(_) => return Err(Spooling::Status(StatusCode::REQUEST_TIMEOUT)),
                Ok(None) => {
                    if let Some(phase) = phase {
                        phase.received();
                    }
                    return Ok(total > keep);
                }
                Ok(Some(Err(_))) => return Err(Spooling::Status(StatusCode::PAYLOAD_TOO_LARGE)),
                Ok(Some(Ok(frame))) => {
                    let Ok(data) = frame.into_data() else { continue };
                    let before = total;
                    total += data.len();
                    if before < keep {
                        let kept = (keep - before).min(data.len());
                        // Un refus arrête la lecture : rien de plus n'est
                        // reçu ni écrit (rapport n° 59, G1).
                        splitter.feed(&data[..kept]).map_err(Spooling::Refused)?;
                        // Octets en attente de l'envoyeur, tous envois
                        // confondus (rapport n° 59, G2).
                        if !upload.spooled(splitter.file_bytes()) {
                            return Err(Spooling::Status(StatusCode::SERVICE_UNAVAILABLE));
                        }
                        if upload.grow(splitter.skeleton.len()).await.is_err() {
                            return Err(Spooling::Status(StatusCode::SERVICE_UNAVAILABLE));
                        }
                    }
                    if total > keep
                        && let Some(admit) = admit.take()
                    {
                        if !admit(&splitter.skeleton) {
                            return Err(Spooling::Status(StatusCode::PAYLOAD_TOO_LARGE));
                        }
                        deadline = started + allowed(announced.unwrap_or(hard as u64));
                    }
                }
            }
        }
    }

    /// Réserve la place d'une tentative de connexion dans la fenêtre
    /// glissante (voir `LoginLimiter::reserve`). Faux : limite atteinte.
    fn login_reserve(&self, key: LimitKey, at: i64, limit: u32) -> bool {
        let mut l = match self.limiter.lock() {
            Ok(l) => l,
            Err(p) => p.into_inner(),
        };
        l.reserve(key, at, limit as usize)
    }

    /// Rend la place d'une tentative réussie.
    fn login_release(&self, key: &LimitKey, at: i64) {
        let mut l = match self.limiter.lock() {
            Ok(l) => l,
            Err(p) => p.into_inner(),
        };
        l.release(key, at);
    }

    /// Une place dans la file des hachages pour le client `peer`, sinon
    /// `rate_limited` : tout de suite si ce client, ou son /48 en IPv6,
    /// tient déjà toutes ses places, après `HASH_QUEUE_WAIT` si la file
    /// reste pleine.
    async fn hash_ticket(&self, peer: IpAddr) -> Result<HashTicket, ExecError> {
        self.hash_queue
            .ticket(peer)
            .await
            .ok_or_else(|| ExecError::Failed("rate_limited".into()))
    }

    /// Compte une inscription tentée par `peer` ; `rate_limited` au-delà de
    /// `[auth] signups_per_minute` dans la dernière minute.
    fn signup_allowed(&self, program: &Program, peer: IpAddr) -> Result<(), ExecError> {
        let mut l = match self.limiter.lock() {
            Ok(l) => l,
            Err(p) => p.into_inner(),
        };
        if l.signup(peer, now_micros(), program.config.signups_per_minute as usize) {
            Ok(())
        } else {
            Err(ExecError::Failed("rate_limited".into()))
        }
    }

    /// Hache hors du fil des requêtes. La place de hachage et celle de la
    /// file partent avec le travail : une requête abandonnée ne les rend
    /// qu'à la fin du hachage déjà commencé.
    async fn hash<T: Send + 'static>(
        &self,
        ticket: HashTicket,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, ExecError> {
        let internal = || ExecError::Store(lingot_store::StoreError("hashing failed".into()));
        let slot = self.hash_slots.clone().acquire_owned().await.map_err(|_| internal())?;
        tokio::task::spawn_blocking(move || {
            let _held = (slot, ticket);
            f()
        })
        .await
        .map_err(|_| internal())
    }

    /// Vérifie un mot de passe hors du fil d'écriture, limite de tentatives
    /// comprise. Rend le compte et le hachage contrôlé. Une adresse inconnue
    /// coûte le même hachage qu'une adresse connue.
    ///
    /// Ordre (rapport n° 28) : une place dans la file des hachages (une des
    /// places du client, puis une place globale, attendue au plus
    /// `HASH_QUEUE_WAIT`), puis une place dans la fenêtre, prise dans la même section critique que le
    /// contrôle, puis le hachage. Une réussite rend sa place ; un échec la
    /// garde, et une requête abandonnée en route aussi (le plus strict).
    async fn verify_login(
        &self,
        program: &Program,
        email: &str,
        password: String,
        peer: IpAddr,
    ) -> Result<(u64, String, Option<String>), ExecError> {
        let email = email.trim().to_lowercase();
        // Aucun compte ne porte une adresse plus longue : ni hachage ni
        // entrée dans le limiteur. La réponse est plus rapide, mais elle ne
        // dit que la longueur de l'adresse envoyée, qui n'est pas un secret.
        if email.len() > MAX_LOGIN_EMAIL {
            return Err(ExecError::Failed("invalid_credentials".into()));
        }
        let ticket = self.hash_ticket(peer).await?;
        let key = limit_key(&email, peer);
        let at = now_micros();
        if !self.login_reserve(key, at, program.config.login_attempts_per_minute) {
            return Err(ExecError::Failed("rate_limited".into()));
        }
        let (found, stored) = {
            let r = self.read(program)?;
            match auth::find_user(&r, &program.schema, &email)? {
                Some(u) => (Some(u), auth::password_hash(&r, u)?),
                None => (None, None),
            }
        };
        let checked = stored.clone();
        // Un hachage d'un coût moindre que le nominal (import à coût réduit,
        // 15 décembre 2026) : le mot de passe est aussi haché au coût
        // nominal, que la vérification réussisse ou non. La réponse prend
        // ainsi le temps de toute autre, et une réussite range ce hachage.
        let (ok, fresh) = self
            .hash(ticket, move || match stored {
                Some(h) => {
                    let ok = auth::verify_password(&password, &h);
                    let fresh = auth::needs_rehash(&h).then(|| auth::hash_password(&password));
                    (ok, fresh)
                }
                None => {
                    auth::hash_password(&password);
                    (false, None)
                }
            })
            .await?;
        match (found, checked, ok) {
            (Some(user), Some(hash), true) => {
                self.login_release(&key, at);
                Ok((user, hash, fresh))
            }
            _ => Err(ExecError::Failed("invalid_credentials".into())),
        }
    }

    /// Contrôle une inscription et hache son mot de passe hors du fil
    /// d'écriture. Rend l'adresse en minuscules et le hachage.
    ///
    /// La tentative prend d'abord sa place dans la file des hachages (place
    /// du client et de son /48, puis place globale) : un refus pour place
    /// ou file pleine ne compte pas dans la limite d'inscription (second
    /// contre-essai du rapport n° 28, B7). Une fois la place obtenue, toute
    /// tentative compte, avant tout contrôle : une adresse prise ou un mot
    /// de passe trop court comptent aussi (le plus strict ; cela borne aussi
    /// la recherche d'adresses inscrites par `email_taken`).
    async fn prepare_signup(
        &self,
        program: &Program,
        email: &str,
        password: String,
        peer: IpAddr,
    ) -> Result<(String, String), ExecError> {
        let ticket = self.hash_ticket(peer).await?;
        self.signup_allowed(program, peer)?;
        let email = auth::check_signup(email, &password, program.config.password_min_length)?;
        let known = auth::find_user(&self.read(program)?, &program.schema, &email)?;
        if known.is_some() {
            return Err(ExecError::Failed("email_taken".into()));
        }
        let hash = self.hash(ticket, move || auth::hash_password(&password)).await?;
        Ok((email, hash))
    }

    /// Exécute une action déclarée. Si elle appelle `auth_*`, les mots de
    /// passe sont vérifiés et hachés ici, avant le fil d'écriture ; un échec
    /// (`rate_limited`, `invalid_credentials`, `email_taken`...) arrête tout
    /// avant la transaction.
    ///
    /// `placed` : les objets que la requête a déjà rangés pour l'action.
    /// Ils la suivent jusqu'au bout : référencés par sa transaction, ou
    /// retirés avant la réponse.
    #[allow(clippy::too_many_arguments)]
    async fn run_declared(
        &self,
        live: &Live,
        idx: usize,
        params: Vec<Value>,
        user: Option<u64>,
        operator: bool,
        peer: IpAddr,
        pin: bool,
        mut placed: Placed,
        then: Option<crate::writer::Then>,
    ) -> Result<Written, ExecError> {
        let done = self
            .run_placed(live, idx, params, user, operator, peer, pin, &mut placed, then)
            .await;
        // Sortie avant l'écriture (refus, débit) : rien ne les référence.
        placed.settle().await;
        done
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_placed(
        &self,
        live: &Live,
        idx: usize,
        params: Vec<Value>,
        user: Option<u64>,
        operator: bool,
        peer: IpAddr,
        pin: bool,
        placed: &mut Placed,
        then: Option<crate::writer::Then>,
    ) -> Result<Written, ExecError> {
        let program = &live.program;
        let action = &program.actions[idx];
        // Issue #5 : le navigateur de l'appelant suit l'action jusqu'au fil
        // d'écriture ; l'opérateur n'en a pas.
        let mut input = AuthInput {
            visitor: if operator { None } else { lingot_exec::current_visitor() },
            ..AuthInput::default()
        };
        if !action.auth.is_empty() {
            let text = |i: usize| match params.get(i) {
                Some(Value::Text(t)) => t.to_string(),
                _ => String::new(),
            };
            if let Some((email, password)) = action.auth.login {
                let (user, checked, fresh) = self.verify_login(program, &text(email), text(password), peer).await?;
                input.login = Some((user, checked));
                input.rehash = fresh;
            }
            if let Some((email, password)) = action.auth.signup {
                input.signup = Some(self.prepare_signup(program, &text(email), text(password), peer).await?);
            }
            if let Some(password) = action.auth.set_password {
                let password = text(password);
                if password.chars().count() < program.config.password_min_length {
                    return Err(ExecError::Failed("password_too_short".into()));
                }
                let ticket = self.hash_ticket(peer).await?;
                input.new_hash = Some(self.hash(ticket, move || auth::hash_password(&password)).await?);
            }
        }
        // Appels d'extension (rapport n° 61, M1 et M2). Rien ne se prépare
        // ni n'attend pour un appelant que la règle écarte : elle est jugée
        // ici sur une lecture, puis de nouveau dans la transaction, qui
        // seule fait foi.
        let (early, late) = (lingot_exec::ext::has_early(action), lingot_exec::ext::has_late(action));
        let admitted = (early || late) && self.rule_admits_now(program, action, &params, user, operator);
        // Rapport n° 78, m2 : la réponse d'une action ne porte que le code ;
        // `lingot dev` écrit le réglage qui lève le refus.
        let limited = |r: crate::extgate::Refused| {
            if self.dev {
                let (code, why) = refusal_why(r, &program.config.ext, program.config.ext_budgets_per_minute);
                eprintln!("lingot: action {}: {code}: {why}", action.name);
            }
            ExecError::Failed(
                match r {
                    crate::extgate::Refused::Spent => "extension_rate_limited",
                    crate::extgate::Refused::Queue => "extension_queue_full",
                }
                .into(),
            )
        };
        let caller = crate::extgate::Caller::of(user, operator, peer);
        let per_minute = u64::from(program.config.ext_budgets_per_minute).saturating_mul(program.config.ext.fuel);
        let share = crate::extgate::Share::of(&program.config.ext, program.config.ext_budgets_per_minute);
        // Les fichiers que produisent les appels faits ici rejoignent ceux
        // que la requête a reçus (`placed`) : rangés avant la transaction,
        // tenus jusqu'à sa fin, retirés si rien ne les référence (action
        // refusée ou défaite).
        // Ceux dont les arguments ne dépendent que de l'entrée : faits ici,
        // hors du fil d'écriture, un par cœur au plus et une part par
        // appelant. La place part avec le travail : une requête abandonnée
        // ne la rend qu'à la fin de l'appel, borné par son carburant.
        if early && admitted {
            let internal = || ExecError::Store(lingot_store::StoreError("extension call failed".into()));
            let pass = self
                .ext_gate
                .enter_with(caller, false, per_minute, share)
                .await
                .map_err(limited)?;
            let (program, params) = (program.clone(), params.clone());
            let objects = self.store.objects();
            // L'échéance de la requête suit le travail sur le fil bloquant (rapport n° 71, m2).
            let deadline = current_deadline();
            let visitor = lingot_exec::current_visitor();
            input.ext = tokio::task::spawn_blocking(move || {
                let _visitor = lingot_exec::enter_visitor(visitor);
                lingot_exec::with_cpu_budget(deadline, move || {
                    let done = lingot_exec::ext::prepare_with(
                        &program.schema,
                        &program.actions[idx],
                        &params,
                        user,
                        operator,
                        Some(&*objects),
                    );
                    pass.charge(done.spent());
                    done
                })
            })
            .await
            .map_err(|_| internal())?;
            // Un fichier produit va au magasin d'objets maintenant, hors du
            // fil d'écriture (disque local comme seau) : la transaction ne
            // fera que le référencer.
            for f in input.ext.files_mut() {
                let Some(content) = f.content.take() else { continue };
                let sha = lingot_store::objects::sha256(&content);
                let owner = if operator { None } else { user };
                match crate::placing::place(&self.store, Placing::Bytes(sha, content.to_vec()), owner).await {
                    Ok(h) => placed.push(h),
                    // Rapport n° 63, G1 : les objets en cours comptent dans
                    // les quotas, avant d'être écrits.
                    Err(Refused::Quota) => return Err(ExecError::Failed("quota_exceeded".into())),
                    Err(Refused::Store(e)) => {
                        eprintln!("lingot: {e}");
                        return Err(ExecError::Store(lingot_store::StoreError(
                            "cannot store a file produced by an extension function".into(),
                        )));
                    }
                }
                f.object = Some(sha);
            }
        }
        // Ceux qui se font dans la transaction : peu à la fois dans la file
        // du fil d'écriture, un par appelant. La place et le compte suivent
        // l'écriture, même si la requête est abandonnée.
        let late_pass = if late && admitted {
            let pass = self
                .ext_gate
                .enter_with(caller, true, per_minute, share)
                .await
                .map_err(limited)?;
            let spent = Arc::new(std::sync::atomic::AtomicU64::new(0));
            input.ext_spent = Some(spent.clone());
            Some((pass, spent))
        } else {
            None
        };
        let write = Write::Action {
            action: idx,
            params,
            user,
            operator,
            auth: input,
            then,
        };
        let (writer, program) = (self.writer.clone(), program.clone());
        let job = async move {
            let done = if pin {
                writer.send_pinned(program, write).await
            } else {
                writer.send(program, write).await
            };
            if let Some((pass, spent)) = late_pass {
                pass.charge(spent.load(std::sync::atomic::Ordering::Relaxed));
            }
            done
        };
        if placed.is_empty() && !late {
            return job.await;
        }
        // Rapport n° 63, G1 : l'écriture et la sortie des objets vont au
        // bout dans une tâche détachée. Une requête abandonnée ici ne rend
        // ni la place d'un appel avant la fin de sa transaction, ni un
        // objet que cette transaction va référencer.
        let mut placed = std::mem::replace(placed, Placed::new());
        placed.suspend();
        tokio::spawn(async move {
            let done = job.await;
            placed.resume();
            placed.settle().await;
            done
        })
        .await
        .unwrap_or_else(|_| {
            Err(ExecError::Store(lingot_store::StoreError(
                "the action was interrupted".into(),
            )))
        })
    }

    /// `lingot try` (banc n° 2, 11 décembre 2026) : exécute une action
    /// déclarée au nom d'un compte, sans navigateur ni jeton, et rend en
    /// JSON ce qu'elle rend ou le code de son refus. Mode `dev` seulement,
    /// depuis la machine elle-même, jamais depuis une page (`Origin` refusé,
    /// en-tête `X-Lingot-Try` exigé). L'action passe par le même chemin
    /// qu'un formulaire ou une route `expose` : sa règle d'accès, ses
    /// `check` et ses contraintes sont jugés pour ce compte. Ce que l'essai
    /// écarte est le contrôle de session (mot de passe, CSRF), pas la règle.
    ///
    /// Qui est admis (rapport n° 62, G1 et M2) : `conn` est l'adresse de la
    /// **connexion**, jamais une adresse tirée d'un en-tête (`proxies`
    /// n'entre pas dans ce jugement) ; `Host` nomme la boucle locale ; la
    /// requête ne porte aucune marque de relais (`X-Forwarded-*`,
    /// `Forwarded`, `Via`, `X-Real-IP`) : derrière un tunnel ou un
    /// mandataire, toute requête distante arriverait de la boucle locale.
    /// Qui n'est pas admis reçoit le 404 d'une route absente, sans liste
    /// d'actions ni réponse sur un compte.
    async fn dev_try(&self, live: &Live, name: &str, req: Request<Incoming>, conn: IpAddr) -> Resp {
        let headers = req.headers();
        if !self.dev
            || !conn.is_loopback()
            || !loopback_host(&req)
            || relayed(headers)
            || headers.contains_key(header::ORIGIN)
            || !headers.contains_key(TRY_HEADER)
        {
            return error_why(StatusCode::NOT_FOUND, "no_route", "");
        }
        let program = &live.program;
        let refuse = |status: StatusCode, code: &str, why: &str| {
            json(
                status,
                format!(
                    "{{\"ok\":false,\"status\":{},\"code\":{},\"why\":{}}}",
                    status.as_u16(),
                    json_str(code),
                    json_str(why)
                ),
            )
        };
        // `lingot try` dit quelle application il croit essayer (rapport
        // n° 62, m3) : un autre serveur `lingot dev` sur le même port refuse
        // au lieu d'exécuter son action de même nom.
        if let Some(asked) = headers.get(TRY_APP_HEADER) {
            let served = self
                .dev_seen
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|(dir, _)| std::fs::canonicalize(dir).ok());
            let same = served
                .as_ref()
                .is_some_and(|d| asked.as_bytes() == pct_path(&d.to_string_lossy()).as_bytes());
            if !same {
                return refuse(
                    StatusCode::CONFLICT,
                    "other_app",
                    &format!(
                        "this port is held by the `lingot dev` of another application ({}): stop it, or give each application its own `[server] port`",
                        served.map_or("unknown folder".to_string(), |d| d.display().to_string())
                    ),
                );
            }
        }
        let declared = |a: &&Action| a.builtin.is_none();
        let Some(idx) = program
            .actions
            .iter()
            .position(|a| a.name == name && a.builtin.is_none())
        else {
            let names: Vec<&str> = program
                .actions
                .iter()
                .filter(declared)
                .map(|a| a.name.as_str())
                .collect();
            return refuse(
                StatusCode::NOT_FOUND,
                "unknown_action",
                &format!("no declared action `{name}`; actions: {}", names.join(", ")),
            );
        };
        let action = &program.actions[idx];
        // Rapport n° 62, m1 : l'essai joue un compte, jamais l'opérateur.
        // Il le dit au lieu du `404 not_found` que reçoit un visiteur.
        if action.policy == Policy::Operator {
            return refuse(
                StatusCode::FORBIDDEN,
                "operator_rule",
                &format!(
                    "the rule of `{name}` is `operator`: `lingot try` plays an account, never the operator; call its route (`expose`, `schedule`) with the header and the token that `[operator]` declares in lingot.toml"
                ),
            );
        }
        // Un `file` facultatif vaut `null` ; exigé, l'action ne s'essaie
        // que par son formulaire.
        if let Some(d) = action.params.iter().find(|d| d.ty == ColType::File && !d.nullable) {
            return refuse(
                StatusCode::BAD_REQUEST,
                "file_param",
                &format!(
                    "`{name}` requires the file `{}`: try it from its form in a browser",
                    d.name
                ),
            );
        }
        let asked = req
            .uri()
            .query()
            .and_then(parse_pairs)
            .and_then(|q| last(&q, "as").map(str::to_string));
        // L'essai reçoit ce que le formulaire de l'action recevrait.
        let body = match Self::body_within(req, live.action_body[idx]).await {
            Ok(b) => b,
            Err(s) => return refuse(s, body_code(s), "the body is `k=v&k=v`, URL-encoded"),
        };
        let Some(pairs) = std::str::from_utf8(&body).ok().and_then(parse_pairs) else {
            return refuse(
                StatusCode::BAD_REQUEST,
                "bad_body",
                "the body is `k=v&k=v`, URL-encoded",
            );
        };
        let user = match &asked {
            None => None,
            Some(email) => {
                let found = self
                    .read(program)
                    .map_err(ExecError::from)
                    .and_then(|r| auth::find_user(&r, &program.schema, email));
                match found {
                    Ok(Some(u)) => Some(u),
                    Ok(None) => {
                        return refuse(
                            StatusCode::NOT_FOUND,
                            "unknown_account",
                            &format!(
                                "no account has the email `{email}`: create it first (sign up, or import `auth_user.csv`)"
                            ),
                        );
                    }
                    Err(e) => return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal", &exec_message(&e)),
                }
            }
        };
        self.try_pairs(live, idx, &pairs, user, false, conn).await
    }

    /// Le cœur de `dev_try`, partagé avec `lingot test` : l'action `idx`
    /// reçoit `pairs` comme le corps d'un formulaire, au nom de `user`, et
    /// la réponse est le JSON de l'essai (`{"ok":...}`).
    pub(crate) async fn try_pairs(
        &self,
        live: &Live,
        idx: usize,
        pairs: &[(String, String)],
        user: Option<u64>,
        operator: bool,
        conn: IpAddr,
    ) -> Resp {
        let program = &live.program;
        let action = &program.actions[idx];
        let name = action.name.as_str();
        let refuse = |status: StatusCode, code: &str, why: &str| {
            json(
                status,
                format!(
                    "{{\"ok\":false,\"status\":{},\"code\":{},\"why\":{}}}",
                    status.as_u16(),
                    json_str(code),
                    json_str(why)
                ),
            )
        };
        let signature = || {
            let ps: Vec<String> = action
                .params
                .iter()
                .map(|d| format!("{} ({})", d.name, lingot_exec::bind::expected(d, &live.enums)))
                .collect();
            if ps.is_empty() {
                "it takes no parameter".to_string()
            } else {
                format!("parameters: {}", ps.join(", "))
            }
        };
        if let Some((k, _)) = pairs.iter().find(|(k, _)| !action.params.iter().any(|d| d.name == *k)) {
            return refuse(
                StatusCode::BAD_REQUEST,
                "unknown_param",
                &format!("`{name}` has no parameter `{k}`; {}", signature()),
            );
        }
        let mut params = Vec::with_capacity(action.params.len());
        for def in &action.params {
            // Lu comme un champ de formulaire : absent ou vide vaut `null`
            // (ou la valeur par défaut), `on` vaut vrai pour un `bool`.
            if def.ty == ColType::File {
                if last(pairs, &def.name).is_some_and(|v| !v.is_empty()) {
                    return refuse(
                        StatusCode::BAD_REQUEST,
                        "file_param",
                        &format!(
                            "`{}` is a `file`: leave it out here (it is `null`), or try the action from its form in a browser",
                            def.name
                        ),
                    );
                }
                params.push(Value::Null);
                continue;
            }
            match param_from_text(def, last(pairs, &def.name), &live.enums, true) {
                Ok(v) => params.push(v),
                Err(b) => {
                    return refuse(
                        StatusCode::BAD_REQUEST,
                        "invalid_param",
                        &format!("`{}`: expected {}; {}", b.param, b.expected, signature()),
                    );
                }
            }
        }
        // Issue #11 : comme un formulaire, un paramètre `= absent` non
        // nommé est absent.
        for &i in &action.absent {
            let name = &action.params[i].name;
            params.push(Value::Bool(!pairs.iter().any(|(k, _)| k == name)));
        }
        // Le débit déclaré se juge comme pour un formulaire.
        let done = match self.limit_action(action, user, false, conn).await {
            Err(_) => Err(ExecError::Failed("rate_limited".into())),
            Ok(pass) => {
                let done = self
                    .run_declared(live, idx, params, user, operator, conn, false, Placed::new(), None)
                    .await;
                if let Some(p) = pass {
                    p.settle(done.is_ok());
                }
                done
            }
        };
        match done {
            Ok(written) => {
                let fields: Vec<Field> = action
                    .returns
                    .iter()
                    .map(|(n, t)| Field {
                        name: n.clone(),
                        ty: Ty::Scalar(*t),
                        object: None,
                    })
                    .collect();
                let mut out = String::from("{\"ok\":true,\"status\":200,\"returns\":");
                json_object(&written.values, &fields, &live.enums, &mut out);
                out.push('}');
                json(StatusCode::OK, out)
            }
            Err(ExecError::Failed(code)) if action_check_code(action, &code) => refuse(
                StatusCode::from_u16(action.status_of(&code)).unwrap_or(StatusCode::BAD_REQUEST),
                &code,
                "a `check` of the action refused; a form answers 303 back to its page with this code (`X-Lingot-Error`), a route `expose` answers this status",
            ),
            Err(e) => {
                let why = match &e {
                    ExecError::Unauthenticated => {
                        "the rule of the action wants an account: pass `--as <email>`".to_string()
                    }
                    ExecError::Forbidden => {
                        "the rule of the action refuses this account for these parameters (`lingot access` shows the rule)"
                            .to_string()
                    }
                    // Rapport n° 84, m6 : l'essai est un outil de
                    // développement ; il dit la cause du 404.
                    ExecError::NotFound if action.not_found => {
                        "the rule of the action refuses this account for these parameters, or the row is absent (`else not_found` answers 404 to both; `lingot access` shows the rule)"
                            .to_string()
                    }
                    // Rapport n° 63, m5 : la borne passée est écrite au
                    // journal du serveur, pas dans la réponse (l'appelant
                    // d'une application n'a pas à la lire) ; l'essai dit
                    // où la trouver.
                    // Rapport n° 67 (m3, m4) : la borne d'une colonne ou
                    // d'un texte calculé se dit ici, l'essai est un outil
                    // de développement.
                    ExecError::Bound(_, why) => why.strip_prefix("lingot: ").unwrap_or(why).to_string(),
                    ExecError::Failed(code) if code == "too_costly" => {
                        "a bound gave way: the output of `lingot dev` names it on a line `too_costly:` (the `[extensions]` key to raise in lingot.toml and its cap, or the column that is too small)".to_string()
                    }
                    ExecError::Failed(code) if code == "extension_failed" => {
                        "the extension function failed: the output of `lingot dev` gives the cause on a line `extension function ... failed:` (a panic, or a result that is not what the declaration says)".to_string()
                    }
                    ExecError::Failed(code) if code == "extension_rate_limited" => {
                        refusal_why(crate::extgate::Refused::Spent, &program.config.ext, program.config.ext_budgets_per_minute).1
                    }
                    ExecError::Failed(code) if code == "extension_queue_full" => {
                        refusal_why(crate::extgate::Refused::Queue, &program.config.ext, program.config.ext_budgets_per_minute).1
                    }
                    ExecError::Failed(code) if code == "extension_busy" => {
                        "the reads of views that call a module hold their share of the server threads and this one waited over a second: retry after `Retry-After`, or raise `[extensions] view_share_percent` in lingot.toml".to_string()
                    }
                    other => exec_message(other),
                };
                refuse(exec_status(&e), exec_code(&e), &why)
            }
        }
    }

    /// Débit déclaré d'une action (`limit ...`, banc n° 4) : compte l'appel,
    /// ou rend les secondes à attendre. L'opérateur n'a pas de débit.
    async fn limit_action(
        &self,
        action: &lingot_check::ir::Action,
        user: Option<u64>,
        operator: bool,
        peer: IpAddr,
    ) -> Result<Option<crate::declared::Pass>, u64> {
        match &action.limit {
            Some(limit) if !operator => self
                .declared
                .admit(true, &action.name, limit, crate::declared::Who { user, peer }, || {
                    self.clock.now()
                })
                .await
                .map(Some),
            _ => Ok(None),
        }
    }

    /// Débit déclaré des vues d'une requête : compte une lecture de chacune,
    /// ou rend les secondes à attendre. Sans adresse connue (rendu interne),
    /// rien n'est compté.
    async fn limit_views<'v>(
        &self,
        views: impl Iterator<Item = &'v View>,
        user: Option<u64>,
        operator: bool,
        peer: Option<IpAddr>,
    ) -> Result<Vec<crate::declared::Pass>, u64> {
        let mut passes = Vec::new();
        let (Some(peer), false) = (peer, operator) else {
            return Ok(passes);
        };
        let limited: Vec<(&str, &lingot_check::ir::Limit)> = views
            .filter_map(|v| v.limit.as_ref().map(|l| (v.name.as_str(), l)))
            .collect();
        for (name, limit) in limited {
            passes.push(
                self.declared
                    .admit(false, name, limit, crate::declared::Who { user, peer }, || {
                        self.clock.now()
                    })
                    .await?,
            );
        }
        Ok(passes)
    }

    /// `limit_views` pour le rendu d'une page et la recherche d'une
    /// référence, qui ne sont pas asynchrones.
    fn limit_views_now<'v>(
        &self,
        views: impl Iterator<Item = &'v View>,
        user: Option<u64>,
        peer: Option<IpAddr>,
    ) -> Result<Vec<crate::declared::Pass>, u64> {
        let mut passes = Vec::new();
        let Some(peer) = peer else {
            return Ok(passes);
        };
        for v in views {
            if let Some(limit) = &v.limit {
                passes.push(self.declared.admit_now(
                    false,
                    &v.name,
                    limit,
                    crate::declared::Who { user, peer },
                    || self.clock.now(),
                )?);
            }
        }
        Ok(passes)
    }

    /// Faux si la règle de l'action écarte cet appelant sur l'état validé
    /// le plus récent (ou s'il lui manque un compte). Sert à ne rien
    /// dépenser pour lui ; la transaction rejuge et répond.
    fn rule_admits_now(
        &self,
        program: &Program,
        action: &lingot_check::ir::Action,
        params: &[Value],
        user: Option<u64>,
        operator: bool,
    ) -> bool {
        match &action.policy {
            Policy::Public => true,
            Policy::Operator => operator,
            Policy::Authenticated => user.is_some() || operator,
            Policy::Expr(_) if operator => true,
            Policy::Expr(_) => {
                let vals: Vec<Option<Value>> = params.iter().cloned().map(Some).collect();
                (user.is_some() || action.policy.admits_anonymous())
                    && self.read(program).is_ok_and(|r| {
                        refuses(
                            &program.schema,
                            &r,
                            &action.policy,
                            action.params.len() + action.nlets,
                            action.nslots,
                            &vals,
                            user,
                            self.clock.now(),
                            &std::cell::Cell::new(0),
                            action.not_found,
                            action.not_found_unless.as_ref(),
                        )
                        .is_none()
                    })
            }
        }
    }

    /// Exécute une action intégrée ou déclarée. `pin` : la réponse emporte
    /// la lecture qui suit la validation (`Written::snapshot`).
    #[allow(clippy::too_many_arguments)]
    async fn run(
        &self,
        live: &Live,
        idx: usize,
        params: Vec<Value>,
        user: Option<u64>,
        session: Option<String>,
        peer: IpAddr,
        pin: bool,
        placed: Placed,
    ) -> Result<Written, ExecError> {
        let program = &live.program;
        let action = &program.actions[idx];
        let text = |i: usize| match params.get(i) {
            Some(Value::Text(t)) => t.to_string(),
            _ => String::new(),
        };
        match action.builtin {
            None => {
                self.run_declared(live, idx, params, user, false, peer, pin, placed, None)
                    .await
            }
            // L'horloge n'a ni formulaire ni route `/_action/` : seule une
            // route `expose` y mène, après le contrôle du secret.
            Some(Builtin::ClockSet | Builtin::ClockRead) => Err(ExecError::NotFound),
            Some(Builtin::Signup) => {
                let (email, hash) = self.prepare_signup(program, &text(0), text(1), peer).await?;
                self.writer.send(program.clone(), Write::Signup { email, hash }).await
            }
            Some(Builtin::Login) => {
                let (user, checked, fresh) = self.verify_login(program, &text(0), text(1), peer).await?;
                let write = match fresh {
                    Some(new) => Write::OpenSessionRehashed { user, checked, new },
                    None => Write::OpenSession { user },
                };
                self.writer.send(program.clone(), write).await
            }
            Some(Builtin::Logout) => match session {
                Some(token) => {
                    self.writer
                        .send(program.clone(), Write::CloseSession { token, user })
                        .await
                }
                None => Ok(Written::default()),
            },
            Some(Builtin::CreateToken) => {
                let user = user.ok_or(ExecError::Unauthenticated)?;
                self.writer
                    .send(program.clone(), Write::CreateToken { user, label: text(0) })
                    .await
            }
            Some(Builtin::RevokeTokens) => {
                let user = user.ok_or(ExecError::Unauthenticated)?;
                // Sans libellé (`null`) : tous les jetons du compte.
                let label = match params.first() {
                    Some(Value::Text(t)) => Some(t.to_string()),
                    _ => None,
                };
                self.writer
                    .send(program.clone(), Write::RevokeTokens { user, label })
                    .await
            }
        }
    }

    /// Le cookie qui lie un flux OIDC au navigateur : limité aux routes
    /// `/_lingot/oidc/`, dix minutes. `value` vide : effacé.
    fn oidc_cookie(r: &mut Resp, value: &str, secure: bool) {
        let max_age = if value.is_empty() {
            0
        } else {
            crate::oidc::FLOW_MICROS / 1_000_000
        };
        let c = format!(
            "{}={value}; Path=/_lingot/oidc/; HttpOnly; SameSite=Lax; Max-Age={max_age}{}",
            crate::oidc::FLOW_COOKIE,
            if secure { "; Secure" } else { "" }
        );
        if let Ok(v) = HeaderValue::from_str(&c) {
            r.headers_mut().append(header::SET_COOKIE, v);
        }
    }

    /// Une connexion par un fournisseur d'identité qui échoue : retour à la
    /// page de connexion, le code dans `request.error` (cookie flash lié au
    /// navigateur, posé ici s'il n'a pas encore de cookie anonyme), le
    /// détail dans `X-Lingot-Error`. Le cookie du flux est effacé.
    fn oidc_failed(&self, live: &Live, headers: &HeaderMap, code: &str, detail: &str) -> Resp {
        let mut resp = self.login_redirect(live);
        let (binding, secure) = match self.read(&live.program) {
            Ok(r) => match self.client(&r, headers, now_micros()) {
                Ok(c) => (c.binding.map(String::from), c.secure),
                Err(_) => (None, false),
            },
            Err(_) => (None, false),
        };
        let binding = match binding {
            Some(b) => b,
            None => {
                let a = mint_anon(&self.secret);
                set_cookie(&mut resp, ANON_COOKIE, &a, auth::session_micros() / 1_000_000, secure);
                a
            }
        };
        let mut payload = String::new();
        crate::flash::push(&mut payload, "e", code);
        self.flash(&mut resp, &binding, &payload, secure);
        Self::oidc_cookie(&mut resp, "", secure);
        resp.headers_mut()
            .insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
        mark(resp, &format!("{code}; {detail}"))
    }

    /// `GET /_lingot/oidc/<nom>/start[?then=/chemin]` : commence la
    /// connexion par le fournisseur `idx` et renvoie le navigateur chez lui.
    async fn oidc_start(&self, live: &Live, idx: usize, query: &str, headers: &HeaderMap, peer: IpAddr) -> Resp {
        let program = &live.program;
        let Some(provider) = program.config.oidc.get(idx) else {
            return error_page(StatusCode::NOT_FOUND);
        };
        let Some(pairs) = parse_pairs(query) else {
            return error_why(
                StatusCode::BAD_REQUEST,
                "bad_query",
                "the query string is not valid percent-encoded UTF-8",
            );
        };
        if let Some((k, _)) = pairs.iter().find(|(k, _)| k != "then") {
            let name: String = k
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .take(40)
                .collect();
            return error_why(
                StatusCode::BAD_REQUEST,
                "bad_query",
                &format!(
                    "unknown parameter `{name}`: the only parameter is `then`, a local path such as `?then=/account`"
                ),
            );
        }
        // Après la connexion : un chemin du même site, sinon `/`.
        let then = last(&pairs, "then").filter(|p| safe_local(p)).unwrap_or("/");
        let secure = header_str(headers, header::HeaderName::from_static("x-forwarded-proto")) == "https";
        let given = crate::oidc::flow_cookie(cookie(cookie_header(headers), crate::oidc::FLOW_COOKIE));
        let binding = match given {
            Some(b) => b.to_string(),
            None => auth::b64_encode(&auth::random_bytes::<32>()),
        };
        match self.oidc.begin(provider, &binding, then, peer, now_micros()).await {
            Ok(url) => {
                let mut r = html(StatusCode::SEE_OTHER, String::new());
                match HeaderValue::from_str(&url) {
                    Ok(v) => {
                        r.headers_mut().insert(header::LOCATION, v);
                    }
                    Err(_) => {
                        return self.oidc_failed(
                            live,
                            headers,
                            "oidc_unavailable",
                            "the authorization URL is not a header value",
                        );
                    }
                }
                r.headers_mut()
                    .insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
                Self::oidc_cookie(&mut r, &binding, secure);
                r
            }
            Err(f) if f.code == "busy" => {
                let mut r = error_why(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "busy",
                    "too many sign-ins are in progress: retry in a few seconds",
                );
                r.headers_mut()
                    .insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
                r
            }
            Err(f) => self.oidc_failed(live, headers, f.code, &f.detail),
        }
    }

    /// `GET /_lingot/oidc/<nom>/callback` : le retour du fournisseur. Le
    /// jeton d'identité vérifié, le compte lié à (émetteur, `sub`) reçoit une
    /// session neuve ; sans compte lié, l'inscription suit les règles
    /// d'`auth_signup` (limite par client, adresse unique), avec une adresse
    /// vérifiée par le fournisseur et sans mot de passe.
    async fn oidc_callback(&self, live: &Live, idx: usize, query: &str, headers: &HeaderMap, peer: IpAddr) -> Resp {
        let program = &live.program;
        let Some(provider) = program.config.oidc.get(idx) else {
            return error_page(StatusCode::NOT_FOUND);
        };
        let Some(pairs) = parse_pairs(query) else {
            return self.oidc_failed(
                live,
                headers,
                "oidc_state",
                "the query string is not valid percent-encoded UTF-8",
            );
        };
        let now = now_micros();
        let cookies = cookie_header(headers);
        let flow = crate::oidc::flow_cookie(cookie(cookies, crate::oidc::FLOW_COOKIE));
        let secret = live.secret(&provider.secret);
        let (identity, then) = match self.oidc.finish(provider, secret.as_deref(), &pairs, flow, now).await {
            Ok(done) => done,
            Err(f) => return self.oidc_failed(live, headers, f.code, &f.detail),
        };
        let (client_session, secure) = match self.read(program) {
            Ok(r) => match self.client(&r, headers, now) {
                Ok(c) => (c.session.map(String::from), c.secure),
                Err(_) => return error_page(StatusCode::INTERNAL_SERVER_ERROR),
            },
            Err(_) => return error_page(StatusCode::INTERNAL_SERVER_ERROR),
        };
        let linked = match self
            .read(program)
            .map_err(ExecError::Store)
            .and_then(|r| auth::oidc_user(&r, &provider.issuer, &identity.sub))
        {
            Ok(u) => u,
            Err(_) => return error_page(StatusCode::INTERNAL_SERVER_ERROR),
        };
        // Première connexion : une inscription, sous la même limite que
        // `auth_signup`, comptée avant tout contrôle.
        let email = if linked.is_none() {
            if let Err(e) = self.signup_allowed(program, peer) {
                return self.oidc_failed(live, headers, exec_code(&e), "too many sign-ups from this client");
            }
            let Some(email) = identity.email else {
                return self.oidc_failed(
                    live,
                    headers,
                    "email_unverified",
                    "the provider gave no verified e-mail address for this new account",
                );
            };
            if !auth::valid_email(&email) {
                return self.oidc_failed(
                    live,
                    headers,
                    "email_invalid",
                    "the provider gave a malformed e-mail address",
                );
            }
            match self
                .read(program)
                .map_err(ExecError::Store)
                .and_then(|r| auth::find_user(&r, &program.schema, &email))
            {
                Ok(None) => {}
                // L'adresse est celle d'un autre compte : jamais de liaison
                // par l'adresse.
                Ok(Some(_)) => {
                    return self.oidc_failed(
                        live,
                        headers,
                        "email_taken",
                        "another account has this e-mail address; accounts are linked by the provider's subject, never by address",
                    );
                }
                Err(_) => return error_page(StatusCode::INTERNAL_SERVER_ERROR),
            }
            Some(email)
        } else {
            None
        };
        let written = self
            .writer
            .send(
                program.clone(),
                Write::Oidc {
                    issuer: provider.issuer.clone(),
                    sub: identity.sub,
                    email,
                    old_session: client_session,
                },
            )
            .await;
        match written {
            Ok(Written {
                session: Some(session), ..
            }) => {
                let mut resp = redirect(&then);
                resp.headers_mut()
                    .insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
                set_cookie(
                    &mut resp,
                    SESSION_COOKIE,
                    &session,
                    auth::session_micros() / 1_000_000,
                    secure,
                );
                self.renew_anon(&live.program, &mut resp, secure);
                Self::oidc_cookie(&mut resp, "", secure);
                resp
            }
            Ok(_) => error_page(StatusCode::INTERNAL_SERVER_ERROR),
            Err(ExecError::Failed(code)) => self.oidc_failed(live, headers, &code, "the account was not created"),
            Err(_) => error_page(StatusCode::INTERNAL_SERVER_ERROR),
        }
    }

    /// Réponse d'un envoi du module `form` qui porte elle-même le fragment
    /// de la page `back` (rapport n° 54, M1) : rendu dans la lecture qui
    /// suit la validation (`read`), avec le message de l'action (`payload`),
    /// sans relecture ni cookie flash. Le module n'a plus à relire la page :
    /// aucune écriture d'un autre ne se glisse entre l'action et ce qu'il
    /// adopte. `None` si `back` n'est pas une page qui se découpe (le 303
    /// ordinaire sert alors, et le flash avec lui).
    #[allow(clippy::too_many_arguments)]
    fn module_reply(
        &self,
        live: &Live,
        back: &str,
        headers: &HeaderMap,
        read: Option<&lingot_store::db::ReadTx>,
        payload: &str,
        sent: &[(String, String)],
        status: StatusCode,
        error: Option<&str>,
        peer: IpAddr,
    ) -> Option<Resp> {
        if !crate::text::location_ok(back) {
            return None;
        }
        let (path, query) = back.split_once('?').unwrap_or((back, ""));
        let Found::Hit(Target::Page(i), segs) = live.router.find(path, Some(Verb::Get)) else {
            return None;
        };
        let pin = Pin {
            read,
            flash: crate::flash::pairs(payload)?,
            sent,
            again: false,
        };
        let mut trace = Trace {
            peer: Some(peer),
            ..Trace::default()
        };
        let mut resp = self.page(live, i, path, &segs, query, headers, &mut trace, Some(&pin));
        if resp.status() != StatusCode::OK || !resp.headers().contains_key("x-lingot-fragment") {
            return None;
        }
        *resp.status_mut() = status;
        let h = resp.headers_mut();
        h.insert(
            header::HeaderName::from_static("x-lingot-location"),
            HeaderValue::from_str(back).ok()?,
        );
        Some(match error {
            Some(e) => mark(resp, e),
            None => resp,
        })
    }

    /// Admission d'un envoi direct au seau (`X-Lingot-Upload: 1`, refonte du
    /// stockage). Le corps porte les champs du formulaire sans le fichier,
    /// plus `_upload` (le champ fichier), `_upload_size` (octets) et
    /// `_upload_name` (nom du fichier). Tout est jugé **avant** de signer :
    /// l'origine, la session, le jeton CSRF, la règle de l'action quand elle
    /// se juge avec ces champs, la taille contre `max_file_bytes` et les
    /// quotas, puis les octets que cet envoyeur a déjà en attente. La
    /// réponse : `{"token": ..., "url": ...}`. Un fichier trop gros ou hors
    /// quota reçoit un jeton sans adresse : rien n'est envoyé, et le
    /// formulaire dira le refus au champ. Toute autre réponse dit au module
    /// de poster le formulaire comme avant.
    async fn upload_admit(
        &self,
        live: &Live,
        idx: usize,
        req: Request<Incoming>,
        peer: IpAddr,
        trace: &mut Trace,
    ) -> Resp {
        let program = &live.program;
        let action = &program.actions[idx];
        let headers = req.headers().clone();
        let none = || {
            error_why(
                StatusCode::NOT_FOUND,
                "no_direct_upload",
                "this file goes through the server: post the form as the page does",
            )
        };
        let objects = self.store.objects();
        let Some(direct) = objects.direct() else {
            return none();
        };
        if !header_str(&headers, header::CONTENT_TYPE).starts_with("application/x-www-form-urlencoded") {
            return error_why(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "unsupported_media_type",
                "a direct upload is asked with `application/x-www-form-urlencoded`: the fields of the form, never the file",
            );
        }
        let origin = header_str(&headers, header::ORIGIN);
        if !origin.is_empty() {
            let host = header_str(&headers, header::HOST);
            if origin.split_once("://").is_none_or(|(_, h)| h != host) {
                return error_why(
                    StatusCode::FORBIDDEN,
                    "origin",
                    "the `Origin` header names another host than `Host`",
                );
            }
        }
        let client = {
            let r = match self.read(program) {
                Ok(r) => r,
                Err(e) => return internal(error_page(StatusCode::INTERNAL_SERVER_ERROR), &e),
            };
            match self.client(&r, &headers, now_micros()) {
                Ok(c) => c,
                Err(e) => return internal(error_page(StatusCode::INTERNAL_SERVER_ERROR), &exec_message(&e)),
            }
        };
        trace.user = client.user;
        let Some(binding) = client.binding else {
            return error_why(StatusCode::FORBIDDEN, "csrf", CSRF_HINT);
        };
        if client.user.is_none() && !action.policy.admits_anonymous() {
            return error_why(
                StatusCode::UNAUTHORIZED,
                "unauthenticated",
                "this action needs a session",
            );
        }
        let (body, _hold) = match self.action_body(req, live.action_body[idx], client.user, peer).await {
            Ok(b) => b,
            Err(StatusCode::SERVICE_UNAVAILABLE) => return uploads_busy(),
            Err(s) => return error_why(s, body_code(s), &body_limit_hint(live.action_body[idx])),
        };
        let Some(pairs) = std::str::from_utf8(&body).ok().and_then(parse_pairs) else {
            return error_why(
                StatusCode::BAD_REQUEST,
                "bad_body",
                "the body is not valid percent-encoded UTF-8",
            );
        };
        if !self.csrf_ok(binding, last(&pairs, "_csrf").unwrap_or("").as_bytes()) {
            return error_why(StatusCode::FORBIDDEN, "csrf", CSRF_HINT);
        }
        let field = last(&pairs, "_upload").unwrap_or("");
        let name = last(&pairs, "_upload_name").unwrap_or("");
        let Some(size) = last(&pairs, "_upload_size").and_then(|v| v.parse::<u64>().ok()) else {
            return error_why(
                StatusCode::BAD_REQUEST,
                "bad_body",
                "`_upload_size` is the size of the file in bytes",
            );
        };
        if name.len() > 1024 {
            return error_why(
                StatusCode::BAD_REQUEST,
                "bad_body",
                "the name of the file is longer than 1024 bytes",
            );
        }
        // Un champ `file` de l'action, rangé tel que reçu. Une image à
        // réduire (`as image(n)`) passe par le serveur, qui la décode.
        let Some(i) = action
            .params
            .iter()
            .position(|p| p.ty == ColType::File && p.name == field)
        else {
            return none();
        };
        if action.image_side(i).is_some() {
            return none();
        }
        // La règle de l'action, quand elle se juge avec les champs valides
        // (comme avant de dire ce qui ne va pas dans un formulaire) : un
        // compte qu'elle écarte n'obtient aucune adresse.
        if action.builtin.is_none() {
            let vals: Vec<Option<Value>> = action
                .params
                .iter()
                .map(|def| match def.ty {
                    ColType::File => None,
                    _ => param_from_text(def, last(&pairs, &def.name), &live.enums, true).ok(),
                })
                .collect();
            let refusal = self.read(program).ok().and_then(|r| {
                refuses(
                    &program.schema,
                    &r,
                    &action.policy,
                    action.params.len() + action.nlets,
                    action.nslots,
                    &vals,
                    client.user,
                    self.clock.now(),
                    &std::cell::Cell::new(0),
                    action.not_found,
                    action.not_found_unless.as_ref(),
                )
            });
            if let Some(e) = refusal {
                return error_why(
                    if matches!(e, ExecError::NotFound) {
                        StatusCode::NOT_FOUND
                    } else {
                        StatusCode::FORBIDDEN
                    },
                    "policy",
                    "the rule of this action refuses this upload",
                );
            }
        }
        // Taille et quotas : les mêmes bornes que pour un fichier reçu.
        let max_file = program.config.max_file_bytes as u64;
        let quota = self.store.quota();
        let cap = [
            quota.max_bytes,
            quota.max_account_bytes.filter(|_| client.user.is_some()),
        ]
        .into_iter()
        .flatten()
        .min();
        let limit = cap.map_or(max_file, |c| c.min(max_file));
        let refused = if size == 0 {
            Some("file_empty")
        } else if size > max_file {
            Some("file_too_large")
        } else if size > limit {
            Some("quota_exceeded")
        } else {
            None
        };
        // Octets en attente de cet envoyeur : ce qu'admet un formulaire.
        let fields = action
            .params
            .iter()
            .enumerate()
            .filter(|(k, p)| p.ty == ColType::File && action.image_side(*k).is_none())
            .count() as u64;
        let bound = limit.saturating_mul(fields.max(1));
        let id: lingot_store::objects::PendingId = auth::random_bytes::<16>();
        let sender = crate::direct::Sender::of(client.user, peer);
        let dropped = match self.pending.admit(
            id,
            sender,
            idx,
            field,
            size,
            name,
            refused,
            bound,
            Duration::from_secs(direct.put_ttl()) + crate::direct::URL_MARGIN,
        ) {
            Ok(dropped) => dropped,
            Err(crate::direct::Busy) => return uploads_busy(),
        };
        let mut out = format!("{{\"token\":{}", json_str(&crate::direct::token(&id)));
        if refused.is_none() {
            out.push_str(&format!(",\"url\":{}", json_str(&direct.put_url(&id, size))));
        }
        out.push('}');
        // L'objet d'attente d'un envoi que celui-ci remplace : retiré sans
        // attendre.
        if !dropped.is_empty() {
            let objects = objects.clone();
            tokio::task::spawn_blocking(move || {
                if let Some(direct) = objects.direct() {
                    for id in dropped {
                        let _ = direct.drop_pending(&id);
                    }
                }
            });
        }
        let mut resp = json(StatusCode::OK, out);
        resp.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        resp
    }

    /// `POST /_action/<nom>` : formulaire d'une page.
    async fn form(&self, live: &Live, idx: usize, req: Request<Incoming>, peer: IpAddr, trace: &mut Trace) -> Resp {
        let program = &live.program;
        let action = &program.actions[idx];
        let headers = req.headers().clone();
        // Envoi direct au seau : la demande d'admission du module `upload`.
        if headers.get(crate::direct::HEADER).is_some_and(|v| v.as_bytes() == b"1") {
            return self.upload_admit(live, idx, req, peer, trace).await;
        }
        // Envoi du module `form` : la réponse porte le fragment (rapport
        // n° 54, M1).
        let module = headers
            .get(FORM_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(crate::fragment::parse_header)
            .is_some();
        let client_module = headers.contains_key(CLIENT_HEADER);
        let nfiles = live.action_files[idx];
        // Une action qui reçoit un fichier se poste en `multipart/form-data`,
        // et elle seule.
        let boundary = if nfiles > 0 {
            match multipart::boundary(header_str(&headers, header::CONTENT_TYPE)) {
                Ok(Some(b)) => Some(b.to_string()),
                Ok(None) => {
                    return error_why(
                        StatusCode::UNSUPPORTED_MEDIA_TYPE,
                        "unsupported_media_type",
                        "this action takes a file: post `multipart/form-data`, as the form of the page does",
                    );
                }
                Err(why) => return error_why(StatusCode::BAD_REQUEST, "bad_body", why),
            }
        } else if !header_str(&headers, header::CONTENT_TYPE).starts_with("application/x-www-form-urlencoded") {
            return error_why(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "unsupported_media_type",
                "a form posts `application/x-www-form-urlencoded`; JSON goes to the routes declared by `expose`",
            );
        } else {
            None
        };
        // Une requête d'une autre origine est refusée avant même le jeton.
        let origin = header_str(&headers, header::ORIGIN);
        if !origin.is_empty() {
            let host = header_str(&headers, header::HOST);
            let same = origin.split_once("://").is_some_and(|(_, h)| h == host);
            if !same {
                return error_why(
                    StatusCode::FORBIDDEN,
                    "origin",
                    "the `Origin` header names another host than `Host`",
                );
            }
        }
        // Rapport n° 60, m1 : `lingot.act` n'appelle que les actions qu'un
        // hôte nomme par `lingot-actions` ; `lingot access` les liste. Ce
        // n'est pas une borne de sécurité (le code d'un module peut poster
        // comme un formulaire) : c'est ce qui rend la déclaration vraie
        // pour un module qui passe par l'interface.
        if client_module && !live.module_actions.get(idx).copied().unwrap_or(false) {
            return error_why(
                StatusCode::FORBIDDEN,
                "not_declared",
                "no host of a module names this action in `lingot-actions`",
            );
        }
        // Qui parle, avant de lire le corps : sans cookie il n'y a pas de
        // jeton CSRF valable, et un anonyme n'envoie pas de fichier à une
        // action qui demande une session. Rien n'est lu pour eux.
        let now = now_micros();
        let client = {
            let r = match self.read(program) {
                Ok(r) => r,
                Err(e) => return internal(error_page(StatusCode::INTERNAL_SERVER_ERROR), &e),
            };
            match self.client(&r, &headers, now) {
                Ok(c) => c,
                Err(e) => return internal(error_page(StatusCode::INTERNAL_SERVER_ERROR), &exec_message(&e)),
            }
        };
        trace.user = client.user;
        let Some(binding) = client.binding else {
            return error_why(StatusCode::FORBIDDEN, "csrf", CSRF_HINT);
        };
        if nfiles > 0 && client.user.is_none() && !action.policy.admits_anonymous() {
            return login_needed(self.login_redirect(live));
        }
        let max_file = program.config.max_file_bytes;
        // Taille admise du fichier reçu par le paramètre de rang `i` : une
        // image à réduire (`as image(n)`) arrive jusqu'à
        // `max_image_input_bytes` ; réduite, elle respecte `max_file_bytes`.
        let file_bound = |i: usize| {
            if action.image_side(i).is_some() {
                program.config.max_image_input_bytes
            } else {
                max_file
            }
        };
        // Rapport n° 59, G2 : un fichier plus grand que le quota de
        // l'application, ou que celui du compte, ne sera jamais admis ; il
        // n'est ni reçu ni écrit au-delà. Le compte exact (ce que le compte
        // et l'application ont déjà, ce que l'action retire) se fait dans la
        // transaction. Une image à réduire garde sa borne d'entrée : c'est
        // l'image réduite qui est rangée.
        let quota = self.store.quota();
        let quota_cap = [
            quota.max_bytes,
            quota.max_account_bytes.filter(|_| client.user.is_some()),
        ]
        .into_iter()
        .flatten()
        .min();
        let file_limit = |i: usize| match quota_cap {
            Some(cap) if action.image_side(i).is_none() => {
                file_bound(i).min(usize::try_from(cap).unwrap_or(usize::MAX))
            }
            _ => file_bound(i),
        };
        let bounds: Vec<usize> = (0..action.params.len())
            .filter(|&i| action.params[i].ty == ColType::File)
            .map(file_limit)
            .collect();
        let files_bytes: usize = bounds.iter().sum();
        let per_file = bounds.iter().copied().max().unwrap_or(max_file);
        // Budget de mémoire des envois en cours : ce qui est reçu, réservé au
        // fil de la lecture et tenu jusqu'à la réponse. Deux envois à la
        // fois par compte (ou, sans session, par client), au plus le quart
        // du budget : un compte et ses cinquante sessions ne tiennent pas le
        // budget de tous (rapport n° 45).
        // Les champs texte d'un formulaire à fichier : 64 Kio, ou la place
        // des colonnes `text` relevées que l'action remplit.
        let text_slack = MULTIPART_SLACK_BYTES.max(live.action_body[idx]);
        let mut upload = if nfiles > 0 {
            match self.uploads.start(client.user, peer, files_bytes + text_slack) {
                Some(u) => Some(u),
                None => return uploads_busy(),
            }
        } else {
            None
        };
        // Au plus une partie par paramètre et par champ caché.
        let max_parts = action.params.len() + 4;
        let mut cut = false;
        // Garde du budget des envois pour un corps sans fichier plus large
        // que 64 Kio (`action_body`), tenue jusqu'à la réponse.
        let _text_hold;
        // Les champs fichier reçus en flux sur le disque (magasin d'objets,
        // 10 décembre 2026), dans l'ordre du corps.
        let mut spooled: Vec<multipart::SpoolPart> = Vec::new();
        let body = if let (Some(b), Some(upload)) = (&boundary, upload.as_mut()) {
            // Borne du corps : chaque fichier à sa taille maximale, plus les
            // autres champs. Au-delà, jusqu'à la borne dure, le reste est lu
            // et jeté pour rendre le formulaire avec `file_too_large` : à
            // condition que le début porte le bon jeton CSRF et que la partie
            // coupée soit un fichier de l'action. Sinon, 413 à la borne.
            let admit = |start: &[u8]| {
                let Ok((parts, Some(c))) = multipart::parse_prefix(start, b, max_parts) else {
                    return false;
                };
                let file_cut = c.file && action.params.iter().any(|p| p.ty == ColType::File && p.name == c.name);
                let csrf = parts.iter().find(|p| p.name == "_csrf" && p.filename.is_none());
                file_cut && csrf.is_some_and(|p| self.csrf_ok(binding, p.data))
            };
            let keep = files_bytes + text_slack;
            // Le contenu d'un fichier va sur le disque au fil des octets,
            // borné à sa taille admise ; le reste du corps (le squelette)
            // reste en mémoire et s'analyse comme avant.
            let objects = self.store.objects();
            let limit_of = |name: &str| {
                action
                    .params
                    .iter()
                    .position(|p| p.ty == ColType::File && p.name == name)
                    .map(|i| file_limit(i) as u64)
            };
            // Le jeton CSRF, quand il précède le fichier (ce qu'envoie le
            // formulaire d'une page) : jugé avant d'écrire un octet sur le
            // disque. Placé après, il est jugé à la fin, comme avant.
            let gate: multipart::Gate = Box::new(|start: &[u8]| {
                let (parts, _) = multipart::parse_prefix(start, b, max_parts).ok()?;
                let csrf = parts.iter().find(|p| p.name == "_csrf" && p.filename.is_none())?;
                Some(self.csrf_ok(binding, csrf.data))
            });
            let mut splitter = multipart::Splitter::new(b, objects.spool_dir(), limit_of)
                .max_parts(max_parts)
                .gate(gate);
            match Self::body_spooled(
                req,
                keep,
                program.config.max_request_bytes,
                admit,
                upload,
                &mut splitter,
            )
            .await
            {
                Ok(over) => {
                    cut = over;
                    spooled = std::mem::take(&mut splitter.files);
                    Bytes::from(std::mem::take(&mut splitter.skeleton))
                }
                Err(Spooling::Status(StatusCode::SERVICE_UNAVAILABLE)) => return uploads_busy(),
                Err(Spooling::Refused(multipart::Refusal::Io(_))) => {
                    return error_why(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "storage",
                        "the server cannot write the file it receives (disk full or not writable): retry later",
                    );
                }
                Err(Spooling::Refused(multipart::Refusal::Malformed(why))) => {
                    return error_why(StatusCode::BAD_REQUEST, "bad_body", why);
                }
                Err(Spooling::Refused(multipart::Refusal::Denied)) => {
                    return error_why(StatusCode::FORBIDDEN, "csrf", CSRF_HINT);
                }
                Err(Spooling::Status(s)) => {
                    return error_why(
                        s,
                        body_code(s),
                        &format!(
                            "this form accepts {nfiles} file(s) of {per_file} bytes at most, sent at {} KiB/s at least; a body of more than {} bytes is refused",
                            crate::uploads::MIN_RATE / 1024,
                            program.config.max_request_bytes
                        ),
                    );
                }
            }
        } else {
            match self.action_body(req, live.action_body[idx], client.user, peer).await {
                Ok((b, hold)) => {
                    _text_hold = hold;
                    b
                }
                Err(StatusCode::SERVICE_UNAVAILABLE) => return uploads_busy(),
                Err(s) => return error_why(s, body_code(s), &body_limit_hint(live.action_body[idx])),
            }
        };
        // Champs texte, et parties fichier d'un corps `multipart`.
        let mut files: Vec<multipart::Part> = Vec::new();
        // Corps coupé à la borne : le paramètre `file` dont la partie dépasse.
        let mut too_large: Option<String> = None;
        let pairs = match &boundary {
            None => match std::str::from_utf8(&body).ok().and_then(parse_pairs) {
                Some(pairs) => pairs,
                None => {
                    return error_why(
                        StatusCode::BAD_REQUEST,
                        "bad_body",
                        "the body is not valid percent-encoded UTF-8",
                    );
                }
            },
            Some(b) => {
                let parsed = if cut {
                    multipart::parse_prefix(&body, b, max_parts)
                } else {
                    multipart::parse(&body, b, max_parts).map(|p| (p, None))
                };
                let parts = match parsed {
                    Ok((p, c)) => {
                        // Admis par `body_spooled` : la partie coupée est un fichier.
                        too_large = c.map(|c| c.name);
                        p
                    }
                    Err(why) => return error_why(StatusCode::BAD_REQUEST, "bad_body", why),
                };
                if cut && too_large.is_none() {
                    return error_why(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "body_too_large",
                        "the body is longer than the form accepts",
                    );
                }
                let mut pairs = Vec::with_capacity(parts.len());
                for part in parts {
                    let file_param = action
                        .params
                        .iter()
                        .any(|p| p.ty == ColType::File && p.name == part.name);
                    let known = file_param
                        || matches!(part.name.as_str(), "_csrf" | "_back" | "_then" | "_form")
                        || action.params.iter().any(|p| p.name == part.name);
                    // Issue #11 : une partie inconnue est ignorée, comme un
                    // champ inconnu (voir plus bas).
                    if !known {
                        continue;
                    }
                    match (file_param, part.filename.is_some()) {
                        (true, true) => files.push(part),
                        // Envoi direct au seau : le champ porte le jeton de
                        // l'envoi à la place du fichier.
                        (true, false)
                            if std::str::from_utf8(part.data)
                                .ok()
                                .and_then(crate::direct::parse_token)
                                .is_some() =>
                        {
                            pairs.push((part.name, String::from_utf8_lossy(part.data).into_owned()));
                        }
                        (false, false) => match std::str::from_utf8(part.data) {
                            Ok(text) => pairs.push((part.name, text.to_string())),
                            Err(_) => {
                                return error_why(
                                    StatusCode::BAD_REQUEST,
                                    "bad_body",
                                    "the value of a field is not valid UTF-8",
                                );
                            }
                        },
                        _ => {
                            return error_why(
                                StatusCode::BAD_REQUEST,
                                "bad_body",
                                "a file part needs `filename`, and only the part of a `file` parameter has one",
                            );
                        }
                    }
                }
                pairs
            }
        };
        // Interface riche, tranche 3 : les valeurs d'un `<select multiple>`
        // deviennent une seule, la liste `json` de leurs identifiants.
        let pairs = gather_lists(pairs, &program.multi_params, idx, &action.params);
        // Jeton CSRF, comparé en temps constant.
        let given = last(&pairs, "_csrf").unwrap_or("");
        if !self.csrf_ok(binding, given.as_bytes()) {
            return error_why(StatusCode::FORBIDDEN, "csrf", CSRF_HINT);
        }
        // Sans session, une action qui en exige une renvoie à la connexion
        // avant de dire quoi que ce soit des champs.
        if client.user.is_none() && action.builtin.is_none() && !action.policy.admits_anonymous() {
            return login_needed(self.login_redirect(live));
        }
        let back = last(&pairs, "_back").filter(|p| safe_local(p)).unwrap_or("/");
        let then = last(&pairs, "_then").filter(|p| safe_local(p)).unwrap_or(back);

        // `detail` : ce qui n'allait pas, dans `X-Lingot-Error` et le journal.
        // `field` : le paramètre en cause, s'il est connu. Le message porte
        // aussi les valeurs saisies, ni mot de passe ni fichier, pour que la
        // page les réécrive : dans le cookie signé, jamais dans l'URL.
        // Secondes avant la prochaine place d'un débit déclaré : dans le
        // message, pour `request.retry_after`.
        let retry_after = AtomicU64::new(0);
        let fail = |code: &str, field: Option<&str>, detail: &str| {
            let mut payload = String::new();
            crate::flash::push(&mut payload, "e", code);
            let wait = retry_after.load(std::sync::atomic::Ordering::Relaxed);
            if wait > 0 {
                crate::flash::push(&mut payload, "w", &wait.to_string());
            }
            if let Some(f) = field {
                crate::flash::push(&mut payload, "f", f);
            }
            // Le formulaire envoyé : son action et son rang sur la page
            // (`_form`, posé par Lingot), pour ne marquer que ses champs.
            crate::flash::push(&mut payload, "a", &action.name);
            if let Some(k) = last(&pairs, "_form").filter(|k| form_rank(k).is_some()) {
                crate::flash::push(&mut payload, "k", k);
            }
            for (i, def) in action.params.iter().enumerate() {
                let Some(v) = last(&pairs, &def.name).filter(|_| action.echoes(i)) else {
                    continue;
                };
                let key = format!("i.{}", def.name);
                // Le cookie reste sous la taille qu'un navigateur garde : une
                // valeur qui ne tient plus n'est pas réécrite (jamais coupée).
                // Les octets se comptent tels quels, sans échappement.
                if payload.len() + crate::flash::record_len(&key, v) <= FLASH_INPUT_BYTES {
                    crate::flash::push(&mut payload, &key, v);
                }
            }
            let why = if detail.is_empty() {
                code.to_string()
            } else {
                format!("{code}; {detail}")
            };
            // Appel d'un module client : le code, son champ et son statut.
            if client_module {
                let status = StatusCode::from_u16(action.status_of(code)).unwrap_or(StatusCode::BAD_REQUEST);
                let mut body = format!("{{\"error\":{{\"code\":{}", json_str(code));
                if let Some(f) = field {
                    body.push_str(&format!(",\"field\":{}", json_str(f)));
                }
                body.push_str("}}");
                return mark(json(status, body), &why);
            }
            // Rien n'a été écrit : une lecture neuve.
            if module {
                let status = StatusCode::from_u16(action.status_of(code)).unwrap_or(StatusCode::BAD_REQUEST);
                if let Some(r) =
                    self.module_reply(live, back, &headers, None, &payload, &pairs, status, Some(&why), peer)
                {
                    return r;
                }
            }
            let mut resp = redirect(back);
            self.flash(&mut resp, binding, &payload, client.secure);
            mark(resp, &why)
        };
        // Un refus (règle, ligne absente) : dans la mise en page de la page
        // d'où vient le formulaire.
        let refused = |resp: Resp| {
            let page = back.split('?').next().unwrap_or("/");
            let layout = match live.router.find(page, Some(Verb::Get)) {
                Found::Hit(Target::Page(i), _) => program.pages[i].error_layout,
                _ => program.fallback_layout,
            };
            self.in_layout(live, layout, &headers, page, resp)
        };
        // Avant de dire ce qui n'allait pas dans un champ : la règle, quand
        // elle se juge avec les seuls champs valides. Un compte qu'elle
        // écarte reçoit la page 403, comme si ses champs étaient justes.
        let verdict = || {
            let vals: Vec<Option<Value>> = action
                .params
                .iter()
                .map(|def| match def.ty {
                    ColType::File => None,
                    _ => param_from_text(def, last(&pairs, &def.name), &live.enums, true).ok(),
                })
                .collect();
            if action.builtin.is_some() {
                return None;
            }
            let r = self.read(program).ok()?;
            let e = refuses(
                &program.schema,
                &r,
                &action.policy,
                action.params.len() + action.nlets,
                action.nslots,
                &vals,
                client.user,
                self.clock.now(),
                &std::cell::Cell::new(0),
                action.not_found,
                action.not_found_unless.as_ref(),
            )?;
            Some(match e {
                ExecError::Failed(code) => fail(&code, None, ""),
                ExecError::Bound(code, _) => fail(code, None, ""),
                e => refused(exec_page(&e, &action.name)),
            })
        };
        // Paramètres. Issue #11 (24 décembre 2026) : un champ inconnu est
        // ignoré, comme le fait tout serveur web. `lingot check` refuse déjà
        // un champ de gabarit qui n'est pas un paramètre ; à l'exécution, un
        // champ en trop vient d'une requête faite à la main, et ne se lie à
        // rien. L'API, contrat strict, le refuse toujours.
        // Corps coupé : le fichier dépasse, quels que soient les champs qui
        // le suivaient (jetés sans être lus). Rien n'est exécuté.
        if let Some(name) = &too_large {
            if let Some(resp) = verdict() {
                return resp;
            }
            let rank = action.params.iter().position(|p| p.name == *name);
            let bound = rank.map_or(max_file, file_bound);
            if let Some(limit) = rank.map(file_limit).filter(|l| *l < bound) {
                return fail(
                    "quota_exceeded",
                    Some(name),
                    &format!("field `{name}`: more than {limit} bytes, the storage quota"),
                );
            }
            return fail(
                "file_too_large",
                Some(name),
                &format!("field `{name}`: more than {bound} bytes, the limit"),
            );
        }
        let mut params = Vec::with_capacity(action.params.len());
        // Taille d'une partie fichier : celle reçue sur le disque.
        let size_of = |p: &multipart::Part| {
            spooled
                .iter()
                .find(|s| s.name == p.name)
                .map_or(p.data.len() as u64, |s| s.size)
        };
        // Images à réduire : (rang du paramètre, partie reçue, côté), une fois
        // tous les champs jugés valides.
        let mut to_reduce: Vec<(usize, &multipart::Part, u32)> = Vec::new();
        // Fichiers à ranger tels quels : (rang du paramètre, partie reçue).
        let mut to_place: Vec<(usize, &multipart::Part)> = Vec::new();
        // Envois directs au seau à confirmer : (rang, nom d'attente, envoi).
        let mut to_adopt: Vec<(usize, lingot_store::objects::PendingId, crate::direct::Admitted)> = Vec::new();
        let mut staged = Staged {
            store: self.store.clone(),
            ids: Vec::new(),
        };
        for (i, def) in action.params.iter().enumerate() {
            if nfiles > 0 && def.ty == ColType::File {
                let max_file = file_bound(i);
                let limit = file_limit(i) as u64;
                // Envoi direct au seau : le jeton d'un envoi admis, retiré
                // de la table ici (il ne sert qu'une fois).
                if let Some(id) = last(&pairs, &def.name).and_then(crate::direct::parse_token) {
                    let sender = crate::direct::Sender::of(client.user, peer);
                    let admitted = self.pending.take(&id, sender, idx, &def.name);
                    let refusal = match &admitted {
                        None => Some((
                            "invalid_param",
                            format!(
                                "field `{}`: this direct upload is unknown, expired or already used: send the file again",
                                def.name
                            ),
                        )),
                        Some(a) => a
                            .refused
                            .map(|code| (code, format!("field `{}`: {} bytes announced", def.name, a.size))),
                    };
                    if let Some(a) = &admitted
                        && a.refused.is_none()
                    {
                        staged.ids.push(id);
                    }
                    if let Some((code, detail)) = refusal {
                        if let Some(resp) = verdict() {
                            return resp;
                        }
                        return fail(code, Some(&def.name), &detail);
                    }
                    if let Some(a) = admitted {
                        to_adopt.push((i, id, a));
                    }
                    params.push(Value::Null);
                    continue;
                }
                let part = files.iter().find(|p| p.name == def.name);
                // Champ laissé vide par le navigateur : ni nom ni octet.
                let part = part.filter(|p| !(size_of(p) == 0 && p.filename.as_deref() == Some("")));
                let faulty = match part {
                    None => def.required,
                    Some(p) => size_of(p) == 0 || size_of(p) > limit,
                };
                if faulty && let Some(resp) = verdict() {
                    return resp;
                }
                match part {
                    None if def.required => {
                        return fail(
                            "invalid_param",
                            Some(&def.name),
                            &format!("field `{}`: expected a file, required", def.name),
                        );
                    }
                    None => params.push(def.default.clone()),
                    Some(p) if size_of(p) == 0 => {
                        return fail(
                            "file_empty",
                            Some(&def.name),
                            &format!("field `{}`: the file has no content", def.name),
                        );
                    }
                    Some(p) if size_of(p) > max_file as u64 => {
                        return fail(
                            "file_too_large",
                            Some(&def.name),
                            &format!("field `{}`: {} bytes, the limit is {max_file}", def.name, size_of(p)),
                        );
                    }
                    Some(p) if size_of(p) > limit => {
                        return fail(
                            "quota_exceeded",
                            Some(&def.name),
                            &format!(
                                "field `{}`: {} bytes, the storage quota is {limit}",
                                def.name,
                                size_of(p)
                            ),
                        );
                    }
                    Some(p) => {
                        match action.image_side(i) {
                            Some(side) => to_reduce.push((i, p, side)),
                            None => to_place.push((i, p)),
                        }
                        params.push(Value::Null);
                    }
                }
                continue;
            }
            // Rapport n° 84, M4 : un champ texte vidé d'un paramètre
            // `= absent` écrit `''`, comme l'API ; son défaut `null` le
            // ferait refuser par une colonne `not null`.
            let absent_param = action.absent.iter().any(|&k| std::ptr::eq(&action.params[k], def));
            if absent_param && def.ty == ColType::Text && last(&pairs, &def.name).is_some_and(str::is_empty) {
                params.push(Value::text(""));
                continue;
            }
            match param_from_text(def, last(&pairs, &def.name), &live.enums, true) {
                Ok(v) => params.push(v),
                Err(b) => {
                    if let Some(resp) = verdict() {
                        return resp;
                    }
                    return fail(
                        "invalid_param",
                        Some(&b.param),
                        &format!("field `{}`: expected {}", b.param, b.expected),
                    );
                }
            }
        }
        // Rapport n° 84, M4 : un champ envoyé vide pour un paramètre
        // `= absent` (non texte) qu'un `set` écrit dans une colonne
        // `not null` : refusé, le champ nommé.
        for &i in &action.absent_not_null {
            let name = &action.params[i].name;
            if params[i].is_null() && pairs.iter().any(|(k, _)| k == name) {
                if let Some(resp) = verdict() {
                    return resp;
                }
                return fail(
                    "invalid_param",
                    Some(name),
                    &format!("field `{name}`: a value is required, its column is `not null`"),
                );
            }
        }
        // Issue #11 : le drapeau de chaque paramètre `= absent`, vrai quand
        // le formulaire n'envoie pas son champ (un champ vide est envoyé).
        for &i in &action.absent {
            let name = &action.params[i].name;
            // Rapport n° 84, M1 : la partie vide qu'un navigateur envoie pour
            // un champ fichier laissé vide (`filename=""`, aucun octet) n'est
            // pas un envoi.
            let sent = pairs.iter().any(|(k, _)| k == name)
                || files.iter().any(|f| {
                    f.name == *name && !(f.data.is_empty() && f.filename.as_deref().is_none_or(str::is_empty))
                });
            params.push(Value::Bool(!sent));
        }
        // Réduction des images (`file as image(n)`) : la règle d'abord, pour
        // qu'un compte qu'elle écarte ne fasse rien décoder ; puis chaque
        // image, hors des fils du serveur. L'image réduite respecte
        // `max_file_bytes` ; c'est elle que l'action reçoit.
        if !to_reduce.is_empty()
            && let Some(resp) = verdict()
        {
            return resp;
        }
        // Places des objets que l'action va référencer : le ramasse-miettes
        // ne les retire pas avant la fin de l'action.
        let mut placed = Placed::new();
        // Rapport n° 63, G1 : refusé avant d'être écrit, quand les objets en
        // cours du compte ou de l'application tiennent déjà le quota.
        let over_quota = |name: &str, size: u64| {
            fail(
                "quota_exceeded",
                Some(name),
                &format!("field `{name}`: {size} bytes do not fit in the storage quota with the files being stored"),
            )
        };
        let mut take_spooled = |name: &str| spooled.iter_mut().find(|s| s.name == name).and_then(|s| s.done.take());
        for (i, part, side) in to_reduce {
            let name = &action.params[i].name;
            let input = match take_spooled(name) {
                Some(s) => {
                    let max = file_bound(i) as u64;
                    match tokio::task::spawn_blocking(move || s.read_all(max)).await {
                        Ok(Ok(bytes)) => bytes,
                        _ => {
                            return internal(
                                error_page(StatusCode::INTERNAL_SERVER_ERROR),
                                &"cannot read a received image",
                            );
                        }
                    }
                }
                None => part.data.to_vec(),
            };
            match self.images.reduce(&input, side, max_file).await {
                crate::images::Outcome::Done(format, bytes) if bytes.len() <= max_file => {
                    let original = crate::images::reduced_name(part.filename.as_deref().unwrap_or(""), format);
                    let sha = lingot_store::objects::sha256(&bytes);
                    let size = bytes.len() as u64;
                    let kind = lingot_store::FileKind::sniff(&bytes);
                    match crate::placing::place(&self.store, Placing::Bytes(sha, bytes), client.user).await {
                        Ok(h) => placed.push(h),
                        Err(Refused::Quota) => return over_quota(name, size),
                        Err(Refused::Store(e)) => return storage_down(&e),
                    }
                    params[i] = Value::File(Box::new(FileValue::placed(&original, sha, size, kind)));
                }
                crate::images::Outcome::Done(..)
                | crate::images::Outcome::Refused(lingot_image::Refusal::Oversized) => {
                    return fail(
                        "file_too_large",
                        Some(name),
                        &format!("field `{name}`: reduced to more than {max_file} bytes, the limit"),
                    );
                }
                crate::images::Outcome::Refused(r) => {
                    return fail(r.code(), Some(name), &format!("field `{name}`: {}", r.why()));
                }
                crate::images::Outcome::Busy => {
                    let mut resp = error_why(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "busy",
                        "too many images are being reduced at once: retry in a few seconds",
                    );
                    resp.headers_mut()
                        .insert(header::RETRY_AFTER, header::HeaderValue::from_static("5"));
                    return resp;
                }
            }
        }
        // Les autres fichiers vont au magasin tels que reçus.
        for (i, part) in to_place {
            let name = &action.params[i].name;
            let Some(s) = take_spooled(name) else {
                return internal(
                    error_page(StatusCode::INTERNAL_SERVER_ERROR),
                    &"a received file is missing",
                );
            };
            let (sha, size, kind) = (s.sha, s.size, s.kind);
            match crate::placing::place(&self.store, Placing::Spooled(s), client.user).await {
                Ok(h) => placed.push(h),
                Err(Refused::Quota) => return over_quota(name, size),
                Err(Refused::Store(e)) => return storage_down(&e),
            }
            params[i] = Value::File(Box::new(FileValue::placed(
                part.filename.as_deref().unwrap_or(""),
                sha,
                size,
                kind,
            )));
        }
        // Envois directs au seau : la règle d'abord, comme pour une image ;
        // puis chaque objet d'attente est copié sous un nom que le serveur
        // tire (aucune adresse signée d'envoi ne l'a jamais nommé), et sa
        // taille et son type sont relus sur la copie.
        if !to_adopt.is_empty()
            && let Some(resp) = verdict()
        {
            return resp;
        }
        for (i, id, admitted) in to_adopt {
            let name = &action.params[i].name;
            let sha = lingot_store::objects::opaque_id(auth::random_bytes::<16>());
            let Some(hold) = self.store.inflight().try_hold(&sha) else {
                return storage_down(&"a new object name is already held");
            };
            // Retiré à la fin si rien ne le référence, quelle que soit la
            // sortie (`Placed`).
            placed.push(crate::placing::Kept::held(self.store.clone(), hold));
            let objects = self.store.objects();
            let adopted = tokio::task::spawn_blocking(move || objects.direct().map(|d| d.adopt(&id, &sha))).await;
            match adopted {
                Ok(Some(Ok(Some(found)))) => {
                    staged.ids.retain(|k| *k != id);
                    if found.size != admitted.size {
                        return fail(
                            "invalid_param",
                            Some(name),
                            &format!(
                                "field `{name}`: the uploaded file has {} bytes, {} were announced",
                                found.size, admitted.size
                            ),
                        );
                    }
                    let kind = lingot_store::FileKind::sniff(&found.head);
                    params[i] = Value::File(Box::new(FileValue::placed(&admitted.name, sha, found.size, kind)));
                }
                Ok(Some(Ok(None))) => {
                    staged.ids.retain(|k| *k != id);
                    return fail(
                        "invalid_param",
                        Some(name),
                        &format!("field `{name}`: no file was uploaded for this form: send the file again"),
                    );
                }
                Ok(Some(Err(e))) => return storage_down(&e),
                Ok(None) => return storage_down(&"the object store takes no direct upload"),
                Err(e) => return storage_down(&e),
            }
        }
        // Débit déclaré de l'action (banc n° 4) : au-delà, `rate_limited`,
        // sans rien exécuter.
        let pass = match self.limit_action(action, client.user, false, peer).await {
            Ok(p) => p,
            Err(wait) => {
                trace.retry_after = Some(wait);
                retry_after.store(wait, std::sync::atomic::Ordering::Relaxed);
                return fail("rate_limited", None, "");
            }
        };
        let started = Instant::now();
        let outcome = self
            .run(
                live,
                idx,
                params,
                client.user,
                client.session.map(String::from),
                peer,
                module,
                // L'action emporte ses objets : référencés à sa validation,
                // sinon retirés à sa fin, même si la requête est abandonnée
                // (rapport n° 63, G1).
                placed,
            )
            .await;
        trace.exec_us = started.elapsed().as_micros() as u64;
        if let Some(p) = pass {
            p.settle(outcome.is_ok());
        }
        match outcome {
            Ok(written) => {
                // L'action décide de la suite si elle rend `redirect` (non
                // nul) : la valeur a été contrôlée avant la validation.
                let target = match action.redirect().and_then(|i| written.values.get(i)) {
                    Some(Value::Text(to)) => to,
                    _ => then,
                };
                // Appel d'un module client : les valeurs de `return`, en
                // JSON, comme une route `expose`. Ni redirection ni message.
                if client_module && action.builtin.is_none() {
                    let fields: Vec<Field> = action
                        .returns
                        .iter()
                        .map(|(n, t)| Field {
                            name: n.clone(),
                            ty: Ty::Scalar(*t),
                            object: None,
                        })
                        .collect();
                    let mut out = String::new();
                    json_object(&written.values, &fields, &live.enums, &mut out);
                    let mut resp = json(StatusCode::OK, out);
                    resp.headers_mut()
                        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
                    return resp;
                }
                let mut resp = redirect(target);
                let mut payload = String::new();
                let mut add = |name: &str, value: &str| {
                    crate::flash::push(&mut payload, &format!("r.{name}"), value);
                };
                for ((name, ty), v) in action.returns.iter().zip(&written.values) {
                    let mut s = String::new();
                    write_text(v, *ty, &live.enums, &mut s);
                    add(name, &s);
                }
                if let Some(t) = &written.token {
                    add("token", t);
                }
                // Rapport n° 54, M1 : le module reçoit la page où il reste,
                // lue juste après cette validation. Pas pour une session
                // ouverte ou fermée : la page suivante porte d'autres cookies.
                if module
                    && target == back
                    && written.session.is_none()
                    && action.builtin.is_none()
                    && let Some(snap) = &written.snapshot
                    && let Some(r) = self.module_reply(
                        live,
                        back,
                        &headers,
                        Some(&snap.0),
                        &payload,
                        &pairs,
                        StatusCode::OK,
                        None,
                        peer,
                    )
                {
                    return r;
                }
                // Le message est lié au cookie que le navigateur portera à la page suivante.
                let next_binding = written.session.as_deref().unwrap_or(binding);
                if let Some(s) = &written.session {
                    set_cookie(
                        &mut resp,
                        SESSION_COOKIE,
                        s,
                        auth::session_micros() / 1_000_000,
                        client.secure,
                    );
                }
                if written.session.is_some() {
                    self.renew_anon(program, &mut resp, client.secure);
                }
                if action.builtin == Some(Builtin::Logout) {
                    set_cookie(&mut resp, SESSION_COOKIE, "", 0, client.secure);
                    // Rapport n° 82, m1 : la personne suivante au même poste
                    // n'est pas ce navigateur-là.
                    if program.uses_visitor {
                        let fresh = mint_anon(&self.secret);
                        set_cookie(
                            &mut resp,
                            ANON_COOKIE,
                            &fresh,
                            auth::session_micros() / 1_000_000,
                            client.secure,
                        );
                    }
                } else if !payload.is_empty() {
                    self.flash(&mut resp, next_binding, &payload, client.secure);
                }
                resp
            }
            Err(ExecError::Failed(code)) => fail(&code, action.field_of(&code), ""),
            // Rapport n° 67 (m3) : en mode `dev`, la phrase de la borne suit
            // le code dans `X-Lingot-Error`.
            Err(e @ ExecError::Bound(..)) => {
                let why = bound_why(self.dev, &e).unwrap_or_default();
                let code = exec_code(&e);
                fail(
                    code,
                    None,
                    why.strip_prefix(code).map_or("", |w| w.trim_start_matches([';', ' '])),
                )
            }
            Err(ExecError::Unauthenticated) => login_needed(self.login_redirect(live)),
            Err(e) => refused(exec_page(&e, &action.name)),
        }
    }

    /// Routes `expose`. Sous `/api/` : jeton en `Authorization: Bearer`,
    /// cookies ignorés. Route d'une unité `operator` : `handle` a déjà vérifié
    /// le secret ; ni jeton ni session, `session.user_id` vaut `null`.
    async fn api(
        &self,
        live: &Live,
        idx: usize,
        segs: &[String],
        req: Request<Incoming>,
        peer: IpAddr,
        trace: &mut Trace,
    ) -> Resp {
        let program = &live.program;
        let api = &program.apis[idx];
        let bad = |code: &str| api_error(live, StatusCode::BAD_REQUEST, code);
        let now = self.clock.now();
        // Jeton : absent, l'appel est anonyme ; présent et faux, il est refusé.
        let authz = header_str(req.headers(), header::AUTHORIZATION).to_string();
        let user = if api.operator || authz.is_empty() {
            None
        } else {
            let token = match authz.split_once(' ') {
                Some((scheme, t)) if scheme.eq_ignore_ascii_case("bearer") => t.trim(),
                _ => "",
            };
            let found = self
                .store
                .read()
                .map_err(ExecError::from)
                .and_then(|r| auth::token_user(&r, token));
            match found {
                Ok(Some(u)) => Some(u),
                Ok(None) => return api_error(live, StatusCode::UNAUTHORIZED, "unauthenticated"),
                Err(e) => {
                    return internal(
                        api_error(live, StatusCode::INTERNAL_SERVER_ERROR, "internal"),
                        &exec_message(&e),
                    );
                }
            }
        };
        trace.user = user;
        // L'authentification avant la validation : sans jeton, une route dont
        // la règle n'est pas `public` répond 401 quoi que porte la requête
        // (chemin, chaîne de requête, `Content-Type`, corps). Un appelant non
        // authentifié n'apprend rien de la forme attendue.
        if user.is_none() && !api.operator {
            let public = if api.is_view {
                std::iter::once(api.target)
                    .chain(api.alts.iter().copied())
                    .any(|v| program.views[v].policy.admits_anonymous())
            } else {
                program.actions[api.target].policy.admits_anonymous()
            };
            if !public {
                return api_error(live, StatusCode::UNAUTHORIZED, "unauthenticated");
            }
        }
        let defs: &[ParamDef] = if api.is_view {
            &program.views[api.target].params
        } else {
            &program.actions[api.target].params
        };
        let path_params = &live.api_path_params[idx];
        let mut params: Vec<Option<Value>> = vec![None; defs.len()];
        // Le premier paramètre fautif. Il n'est rendu qu'après la règle,
        // quand elle se juge sans lui : un compte qu'elle écarte reçoit 403
        // et n'apprend ni les noms ni les types attendus.
        let mut fault: Option<BadParam> = None;
        let mut stray: Option<BadParam> = None;
        let mut taken = vec![false; defs.len()];
        for (si, pi) in path_params.iter().enumerate() {
            taken[*pi] = true;
            let Some(raw) = pct_decode(&segs[si], false) else {
                return bad("bad_path");
            };
            match param_from_api_text(&defs[*pi], Some(&raw), &live.enums) {
                Ok(v) => params[*pi] = Some(v),
                Err(b) => fault = fault.or(Some(b)),
            }
        }
        let started = Instant::now();
        // Les autres paramètres : chaîne de requête pour `get` et `delete`
        // (ni corps ni `Content-Type`), corps JSON pour `post` et `put`.
        let in_query = matches!(api.method, Verb::Get | Verb::Delete);
        let paged = api.is_view && program.views[api.target].paged();
        // `page n max m` : la vue reçoit aussi `limit`.
        let page_max = if paged {
            program.views[api.target].page_max()
        } else {
            None
        };
        let pairs;
        // Garde du budget des envois pour un corps large (`action_body`).
        let _hold;
        let mut cursor = None;
        let mut limit = None;
        // `sort` d'une vue `sort (...)` (tranche 3) : une clé qu'elle déclare.
        let sortable = api.is_view && !program.views[api.target].sorts.is_empty();
        let mut sort: Option<&str> = None;
        if in_query {
            // Un `delete` ne lit que la chaîne de requête : un corps annoncé
            // serait ignoré, et un paramètre optionnel qu'on croit avoir
            // envoyé vaudrait son défaut (« tout » pour une révocation).
            // Refusé plutôt qu'ignoré.
            if api.method == Verb::Delete
                && (req.headers().contains_key(header::TRANSFER_ENCODING)
                    || header_str(req.headers(), header::CONTENT_LENGTH)
                        .parse::<u64>()
                        .is_ok_and(|n| n > 0))
            {
                return api_error(live, StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type");
            }
            pairs = match parse_pairs(req.uri().query().unwrap_or("")) {
                Some(p) => p,
                None => return bad("bad_query"),
            };
            let mut cursor_seen = false;
            let mut limit_seen = false;
            let mut sort_seen = false;
            for (k, v) in &pairs {
                if k == "sort" && sortable && !sort_seen {
                    sort_seen = true;
                    let view = &program.views[api.target];
                    match view.sorted(Some(v.as_str())) {
                        Ok(_) => sort = Some(v.as_str()).filter(|c| !c.is_empty()),
                        Err(_) => {
                            fault = fault.or(Some(BadParam {
                                param: "sort".into(),
                                expected: view.sort_expected(),
                            }))
                        }
                    }
                    continue;
                }
                if k == "cursor" && paged && !cursor_seen {
                    cursor_seen = true;
                    cursor = Some(v.as_str()).filter(|c| !c.is_empty());
                    continue;
                }
                if let Some(max) = page_max
                    && k == "limit"
                    && !limit_seen
                {
                    limit_seen = true;
                    match limit_from_text(v, max) {
                        Ok(l) => limit = l,
                        Err(b) => fault = fault.or(Some(b)),
                    }
                    continue;
                }
                match defs.iter().position(|d| d.name == *k) {
                    Some(pi) if defs[pi].ty == ColType::File => {
                        taken[pi] = true;
                        fault = fault.or_else(|| Some(file_by_api(&defs[pi])));
                    }
                    Some(pi) if !taken[pi] => {
                        taken[pi] = true;
                        match param_from_api_text(&defs[pi], Some(v), &live.enums) {
                            Ok(val) => params[pi] = Some(val),
                            Err(b) => fault = fault.or(Some(b)),
                        }
                    }
                    _ => stray = stray.or_else(|| Some(unknown_param(k))),
                }
            }
            for (pi, def) in defs.iter().enumerate() {
                if !taken[pi] {
                    match param_from_api_text(def, None, &live.enums) {
                        Ok(v) => params[pi] = Some(v),
                        Err(b) => fault = fault.or(Some(b)),
                    }
                }
            }
        } else {
            // Un corps vide (zéro octet) vaut `{}`, avec ou sans
            // `Content-Type`. Un corps non vide est du JSON, annoncé comme tel.
            let unsupported = || api_error(live, StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type");
            let is_json = header_str(req.headers(), header::CONTENT_TYPE).starts_with("application/json");
            // Annoncé non vide et pas du JSON : refusé sans rien lire.
            if !is_json
                && header_str(req.headers(), header::CONTENT_LENGTH)
                    .parse::<u64>()
                    .is_ok_and(|n| n > 0)
            {
                return unsupported();
            }
            // 13 décembre 2026 : une action qui remplit une colonne `text`
            // relevée reçoit un corps plus large, compté dans le budget des
            // envois ; `_hold` le tient jusqu'à la réponse.
            let limit = if api.is_view {
                MAX_BODY
            } else {
                live.action_body[api.target]
            };
            let (body, hold) = match self.action_body(req, limit, user, peer).await {
                Ok(b) => b,
                Err(StatusCode::SERVICE_UNAVAILABLE) => {
                    let mut resp = api_error(live, StatusCode::SERVICE_UNAVAILABLE, "busy");
                    resp.headers_mut()
                        .insert(header::RETRY_AFTER, header::HeaderValue::from_static("5"));
                    return resp;
                }
                Err(s) => {
                    return mark(
                        api_error(live, s, body_code(s)),
                        &format!("{}; {}", body_code(s), body_limit_hint(limit)),
                    );
                }
            };
            _hold = hold;
            let items = if body.is_empty() {
                Vec::new()
            } else if !is_json {
                return unsupported();
            } else {
                match json::parse(&body) {
                    Some(Json::Obj(items)) => items,
                    _ => return bad("invalid_json"),
                }
            };
            for (k, v) in &items {
                match defs.iter().position(|d| d.name == *k) {
                    // Le JSON ne porte jamais un fichier : un champ du même
                    // nom est refusé, `null` compris (le paramètre est
                    // facultatif, E0603, et vaut `null` par l'API).
                    Some(pi) if defs[pi].ty == ColType::File => {
                        taken[pi] = true;
                        fault = fault.or_else(|| Some(file_by_api(&defs[pi])));
                    }
                    Some(pi) if !taken[pi] => {
                        taken[pi] = true;
                        match param_from_json(&defs[pi], Some(v), &live.enums) {
                            Ok(val) => params[pi] = Some(val),
                            Err(b) => fault = fault.or(Some(b)),
                        }
                    }
                    _ => stray = stray.or_else(|| Some(unknown_param(k))),
                }
            }
            for (pi, def) in defs.iter().enumerate() {
                if !taken[pi] {
                    match param_from_json(def, None, &live.enums) {
                        Ok(v) => params[pi] = Some(v),
                        Err(b) => fault = fault.or(Some(b)),
                    }
                }
            }
        }
        // Rapport n° 83, m3 : un numéro de page hors bornes, ou avec un
        // curseur, se dit comme `limit` : le paramètre et l'attendu.
        if api.is_view
            && fault.is_none()
            && let Some(nb) = program.views[api.target].query.numbered
            && let Some(Some(Value::Int(n))) = params.get(nb.param)
        {
            if !(1..=nb.max as i64).contains(n) {
                fault = Some(BadParam {
                    param: "page".into(),
                    expected: format!("an integer from 1 to {}", nb.max),
                });
            } else if *n > 1 && cursor.is_some() {
                fault = Some(BadParam {
                    param: "page".into(),
                    expected: "1 when `cursor` is given: a cursor already names its page".into(),
                });
            }
        }
        // Rapport n° 84, M4 : `null` envoyé pour un paramètre `= absent` qu'un
        // `set` écrit dans une colonne `not null` : refusé, le champ nommé.
        if !api.is_view && fault.is_none() {
            let action = &program.actions[api.target];
            if let Some(&i) = action
                .absent_not_null
                .iter()
                .find(|&&i| taken[i] && matches!(params.get(i), Some(Some(Value::Null))))
            {
                fault = Some(BadParam {
                    param: action.params[i].name.clone(),
                    expected:
                        "a value, not `null`: its column is `not null`; leave the key out to keep the stored value"
                            .into(),
                });
            }
        }
        // Un champ inconnu ne passe pas devant un paramètre absent ou mal formé.
        if let Some(b) = fault.or(stray) {
            if !api.operator
                && let Ok(r) = self.read(program)
            {
                // Un seul budget pour la requête, quel que soit le nombre de
                // vues de l'`or` jugées.
                let spent = std::cell::Cell::new(0);
                let judge = |policy: &Policy, nvals: usize, nslots: usize, not_found: bool, unless: Option<&CExpr>| {
                    refuses(
                        &program.schema,
                        &r,
                        policy,
                        nvals,
                        nslots,
                        &params,
                        user,
                        now,
                        &spent,
                        not_found,
                        unless,
                    )
                };
                let refusal = if api.is_view {
                    // `or` : refusé si toutes les vues refusent ; le budget
                    // épuisé en chemin se dit `too_costly`, comme sur la
                    // voie ordinaire.
                    let views = std::iter::once(api.target)
                        .chain(api.alts.iter().copied())
                        .map(|v| &program.views[v]);
                    let mut verdict = Some(ExecError::Forbidden);
                    for v in views {
                        match judge(
                            &v.policy,
                            v.params.len(),
                            v.nslots,
                            v.not_found,
                            v.not_found_unless.as_ref(),
                        ) {
                            // Le refus de la dernière vue jugée fait la réponse.
                            Some(e @ (ExecError::Forbidden | ExecError::NotFound)) => verdict = Some(e),
                            Some(e @ ExecError::Failed(_)) if exec_code(&e) == "too_costly" => {
                                verdict = Some(e);
                                break;
                            }
                            _ => {
                                verdict = None;
                                break;
                            }
                        }
                    }
                    verdict
                } else {
                    let a = &program.actions[api.target];
                    if a.builtin.is_none() {
                        judge(
                            &a.policy,
                            a.params.len() + a.nlets,
                            a.nslots,
                            a.not_found,
                            a.not_found_unless.as_ref(),
                        )
                    } else {
                        None
                    }
                };
                if let Some(e) = refusal {
                    return api_error(live, exec_status(&e), exec_code(&e));
                }
            }
            return json_bad_param(live, &b);
        }
        let mut args: Vec<Value> = params.into_iter().flatten().collect();
        // Issue #11 : le drapeau de chaque paramètre `= absent`, vrai quand
        // le corps (ou la requête) ne le nomme pas ; `null` envoyé le nomme.
        if !api.is_view {
            for &i in &program.actions[api.target].absent {
                args.push(Value::Bool(!taken[i]));
            }
        }
        if api.is_view {
            // `when (...)` (#43) : seules les vues dont la condition tient
            // sur les paramètres reçus sont essayées ; la dernière n'en a
            // jamais, il en reste donc toujours une.
            let (target, alts): (usize, Vec<usize>) = if api.whens.is_empty() {
                (api.target, api.alts.clone())
            } else {
                let open: Vec<usize> = std::iter::once(api.target)
                    .chain(api.alts.iter().copied())
                    .enumerate()
                    .filter(|(i, _)| {
                        api.whens
                            .get(*i)
                            .and_then(Option::as_ref)
                            .is_none_or(|w| w.holds(&args))
                    })
                    .map(|(_, v)| v)
                    .collect();
                (open[0], open[1..].to_vec())
            };
            // La variante du tri demandé (la clé a été vérifiée plus haut ;
            // les vues d'un `or` déclarent les mêmes).
            let pick = |v: usize| program.views[v].sorted(sort).unwrap_or(&program.views[v]);
            let mut view = pick(target);
            let caller = if api.operator {
                Caller::Operator
            } else {
                Caller::User(user)
            };
            // Rapport n° 48 : un curseur signé pour cette vue (chaque vue
            // d'un `or` a la sienne), ce tri et ces arguments, ou illisible.
            let sort_key = sort.unwrap_or("");
            let reader = if api.operator { None } else { user };
            let key_of = |v: usize| self.cursor_key_for(program, &program.views[v], reader);
            let opened = |v: usize| {
                cursor.map(|t| {
                    key_of(v)
                        .open(
                            &program.views[v].name,
                            sort_key,
                            &cursor_args(&program.views[v], &args),
                            t,
                        )
                        .unwrap_or_else(|| BAD_CURSOR.to_string())
                })
            };
            let limited = std::iter::once(target)
                .chain(alts.iter().copied())
                .map(|v| &program.views[v]);
            let passes = match self.limit_views(limited, user, api.operator, Some(peer)).await {
                Ok(p) => p,
                Err(wait) => {
                    trace.retry_after = Some(wait);
                    return api_error(live, StatusCode::TOO_MANY_REQUESTS, "rate_limited");
                }
            };
            let res = match self.read(program).map_err(ExecError::from) {
                Err(e) => Err(e),
                Ok(r) if alts.is_empty() => {
                    let c = opened(target);
                    let call = crate::results::Call {
                        program,
                        view,
                        params: &args,
                        cursor: c.as_deref(),
                        limit,
                        caller,
                    };
                    let (res, fuel) = self.metered(program, user, api.operator, Some(peer), None, || {
                        self.results.serve(&self.store, r.seq(), &r, &call, None, |r| {
                            run_view_sized(&program.schema, r, view, &args, caller, c.as_deref(), limit, now)
                        })
                    });
                    trace.spent(fuel);
                    seal_next(
                        res,
                        &key_of(target),
                        &program.views[target].name,
                        sort_key,
                        &cursor_args(&program.views[target], &args),
                    )
                }
                // `or` : la première vue dont la règle admet l'appelant
                // répond ; toutes reçoivent les mêmes paramètres.
                Ok(r) => {
                    let targets: Vec<usize> = std::iter::once(target).chain(alts.iter().copied()).collect();
                    let cursors: Vec<Option<String>> = targets.iter().map(|&v| opened(v)).collect();
                    let calls: Vec<ViewCall> = targets
                        .iter()
                        .zip(&cursors)
                        .map(|(&v, c)| ViewCall {
                            view: pick(v),
                            params: &args,
                            cursor: c.as_deref(),
                            limit,
                        })
                        .collect();
                    let spent = std::cell::Cell::new(0u64);
                    let ((i, res), fuel) = self.metered(program, user, api.operator, Some(peer), None, || {
                        self.results
                            .serve_first(&self.store, r.seq(), &r, program, &calls, caller, now, &spent)
                    });
                    trace.spent(fuel);
                    view = pick(targets[i]);
                    seal_next(
                        res,
                        &key_of(targets[i]),
                        &program.views[targets[i]].name,
                        sort_key,
                        &cursor_args(&program.views[targets[i]], &args),
                    )
                }
            };
            trace.exec_us = started.elapsed().as_micros() as u64;
            for p in passes {
                p.settle(res.is_ok());
            }
            match res {
                Ok(res) => {
                    let mut out = String::with_capacity(4096);
                    if view.returns_one {
                        json_object(&res.rows[0], &view.out, &live.enums, &mut out);
                    } else {
                        out.push_str("{\"rows\":");
                        json_rows(&res.rows, &view.out, &live.enums, &mut out);
                        if !api.rows_only {
                            out.push_str(",\"next_cursor\":");
                            match &res.next_cursor {
                                Some(c) => out.push_str(&json_str(c)),
                                None => out.push_str("null"),
                            }
                        }
                        out.push('}');
                    }
                    json(StatusCode::OK, out)
                }
                // Un `check` de la vue : le statut de son code, 400 sans lui.
                Err(e) => api_view_error(live, view, &e),
            }
        } else {
            let action = &program.actions[api.target];
            // `returns <vue>(...)` : les paramètres servent encore après
            // l'action. Sans lui, rien n'est copié.
            let kept = if api.returns.is_some() {
                args.clone()
            } else {
                Vec::new()
            };
            let res = match action.builtin {
                Some(Builtin::ClockRead) => {
                    let fixed = self.clock.fixed();
                    Ok(Written {
                        values: vec![
                            // L'heure réelle est rendue à la seconde entière.
                            Value::Ts(fixed.unwrap_or_else(|| now_micros().div_euclid(1_000_000) * 1_000_000)),
                            Value::Bool(fixed.is_some()),
                        ],
                        ..Default::default()
                    })
                }
                Some(Builtin::ClockSet) => {
                    let at = match args.first() {
                        Some(Value::Ts(t)) => Some(*t),
                        _ => None,
                    };
                    self.writer.send(program.clone(), Write::ClockSet { at }).await
                }
                // La seule action `auth_*` intégrée qu'une route porte : le
                // compte est celui du jeton. La requête qui révoque son
                // propre jeton aboutit, la suivante est refusée.
                Some(Builtin::RevokeTokens) => {
                    self.run(live, api.target, args, user, None, peer, false, Placed::new())
                        .await
                }
                _ => match self
                    .limit_action(&program.actions[api.target], user, api.operator, peer)
                    .await
                {
                    Err(wait) => {
                        trace.retry_after = Some(wait);
                        Err(ExecError::Failed("rate_limited".into()))
                    }
                    Ok(pass) => {
                        let then = api.returns.as_ref().map(|ret| crate::writer::Then {
                            view: ret.view,
                            args: ret.args.clone(),
                            kept: kept.clone(),
                        });
                        let done = self
                            .run_declared(
                                live,
                                api.target,
                                args,
                                user,
                                api.operator,
                                peer,
                                false,
                                Placed::new(),
                                then,
                            )
                            .await;
                        if let Some(p) = pass {
                            p.settle(done.is_ok());
                        }
                        done
                    }
                },
            };
            trace.exec_us = started.elapsed().as_micros() as u64;
            match (res, &api.returns) {
                // L'action est validée ; sa réponse est l'objet de la vue, lue
                // dans la transaction de l'action, juste après elle, sous sa
                // propre règle (une action intégrée : dans une nouvelle
                // lecture). Un refus de la vue donne son erreur : l'écriture
                // reste faite.
                (Ok(written), Some(ret)) => {
                    let view = &program.views[ret.view];
                    let vargs: Vec<Value> = ret
                        .args
                        .iter()
                        .zip(&view.params)
                        .map(|(a, def)| match a {
                            RetSrc::Value(i) => written.values.get(*i).cloned().unwrap_or(Value::Null),
                            RetSrc::Param(i) => kept.get(*i).cloned().unwrap_or(Value::Null),
                            RetSrc::Default => def.default.clone(),
                        })
                        .collect();
                    // Une valeur rendue `null` pour un paramètre obligatoire
                    // ne désigne aucune ligne.
                    let res = if let Some(read) = written.view {
                        // Lue dans la transaction de l'action (writer.rs, `Then`).
                        read
                    } else if vargs
                        .iter()
                        .zip(&view.params)
                        .any(|(v, def)| v.is_null() && !def.nullable)
                    {
                        Err(ExecError::NotFound)
                    } else {
                        self.read(program).map_err(ExecError::from).and_then(|r| {
                            let caller = if api.operator {
                                Caller::Operator
                            } else {
                                Caller::User(user)
                            };
                            // L'horloge est relue : l'action vient d'écrire.
                            let now = self.clock.now();
                            let (res, fuel) = self.metered(program, user, api.operator, Some(peer), None, || {
                                run_view_sized(&program.schema, &r, view, &vargs, caller, None, None, now)
                            });
                            trace.spent(fuel);
                            res
                        })
                    };
                    trace.exec_us = started.elapsed().as_micros() as u64;
                    match res {
                        Ok(res) => {
                            let mut out = String::with_capacity(4096);
                            json_object(&res.rows[0], &view.out, &live.enums, &mut out);
                            json(StatusCode::from_u16(api.status).unwrap_or(StatusCode::OK), out)
                        }
                        Err(e) => {
                            // L'action est validée : la réponse le dit, pour
                            // que l'appelant ne la rejoue pas.
                            let mut resp = api_view_error(live, view, &e);
                            resp.headers_mut().insert(
                                header::HeaderName::from_static("x-lingot-action"),
                                HeaderValue::from_static("committed"),
                            );
                            resp
                        }
                    }
                }
                (Ok(written), None) => {
                    let fields: Vec<Field> = action
                        .returns
                        .iter()
                        .map(|(n, t)| Field {
                            name: n.clone(),
                            ty: Ty::Scalar(*t),
                            object: None,
                        })
                        .collect();
                    let mut out = String::new();
                    json_object(&written.values, &fields, &live.enums, &mut out);
                    json(StatusCode::from_u16(api.status).unwrap_or(StatusCode::OK), out)
                }
                // `check ... status <n>` : le statut du code, 400 sans lui.
                (Err(ExecError::Failed(code)), _) if action_check_code(action, &code) => json_error(
                    StatusCode::from_u16(action.status_of(&code)).unwrap_or(StatusCode::BAD_REQUEST),
                    &code,
                ),
                // Débit déclaré atteint (`limit ...`) : 429, `Retry-After`.
                (Err(ExecError::Failed(code)), _) if code == "rate_limited" => api_error(
                    live,
                    StatusCode::from_u16(action.status_of(&code)).unwrap_or(StatusCode::BAD_REQUEST),
                    &code,
                ),
                (Err(e), _) => {
                    let resp = api_error(live, exec_status(&e), exec_code(&e));
                    match bound_why(self.dev, &e) {
                        Some(why) => mark(resp, &why),
                        None => resp,
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue #26 : un fichier texte assez long est servi en gzip au client
    /// qui l'accepte, sous son propre validateur ; une image, un fichier
    /// court ou un client sans gzip reçoivent la forme brute.
    #[test]
    fn text_files_are_gzipped_once() {
        let css = "body { margin: 0; padding: 0; color: #222; }\n".repeat(40);
        let (raw, gz) = file_bodies("text/css; charset=utf-8", css.as_bytes());
        let gz = gz.expect("gzip form");
        assert!(gz.len() < raw.len());
        assert!(file_bodies("image/png", css.as_bytes()).1.is_none());
        assert!(file_bodies("text/css; charset=utf-8", b"a{b:c}").1.is_none());
        assert!(file_bodies("image/svg+xml", css.as_bytes()).1.is_some());
        assert!(
            file_bodies("application/xml; charset=utf-8", css.as_bytes())
                .1
                .is_some()
        );

        let mut accept = HeaderMap::new();
        accept.insert(header::ACCEPT_ENCODING, HeaderValue::from_static("gzip, br"));
        let r = revalidated(
            &accept,
            "text/css; charset=utf-8",
            "\"abc\"",
            &raw,
            Some(&gz),
            "no-cache",
        );
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers()[header::CONTENT_ENCODING], "gzip");
        assert_eq!(r.headers()[header::ETAG], "\"abc-gz\"");
        assert_eq!(r.headers()[header::VARY], "Accept-Encoding");

        let r = revalidated(
            &HeaderMap::new(),
            "text/css; charset=utf-8",
            "\"abc\"",
            &raw,
            Some(&gz),
            "no-cache",
        );
        assert!(r.headers().get(header::CONTENT_ENCODING).is_none());
        assert_eq!(r.headers()[header::ETAG], "\"abc\"");

        accept.insert(header::IF_NONE_MATCH, HeaderValue::from_static("\"abc-gz\""));
        let r = revalidated(
            &accept,
            "text/css; charset=utf-8",
            "\"abc\"",
            &raw,
            Some(&gz),
            "no-cache",
        );
        assert_eq!(r.status(), StatusCode::NOT_MODIFIED);
        assert!(r.headers().get(header::CONTENT_ENCODING).is_none());

        // Le validateur de la forme brute ne vaut pas pour la forme gzip.
        accept.insert(header::IF_NONE_MATCH, HeaderValue::from_static("\"abc\""));
        let r = revalidated(
            &accept,
            "text/css; charset=utf-8",
            "\"abc\"",
            &raw,
            Some(&gz),
            "no-cache",
        );
        assert_eq!(r.status(), StatusCode::OK);
    }

    /// 10 décembre 2026 : un module d'extension qui piège est une faute du
    /// serveur (500) ; une borne dépassée reste une requête trop coûteuse.
    #[test]
    fn a_trapped_extension_is_a_server_error() {
        let status = |code: &str| exec_status(&ExecError::Failed(code.into()));
        assert_eq!(status("extension_failed"), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(status("too_costly"), StatusCode::BAD_REQUEST);
        assert_eq!(status("unique_violation"), StatusCode::BAD_REQUEST);
    }

    /// 9 décembre 2026 : une réponse qui pose un cookie, de session ou
    /// autre, ne sort jamais en `public`, quelle que soit la page.
    #[test]
    fn a_response_that_sets_a_cookie_is_never_public() {
        let headers = HeaderMap::new();
        // Rapport n° 52, B2 : `s-maxage` pour le cache partagé, le
        // navigateur revalide (règle changée, notée dans les décisions).
        let mut r = cached_page(&headers, 300, &keep_page("<p>page</p>".into(), 0, false, true));
        let public = "public, max-age=0, must-revalidate, s-maxage=300";
        assert_eq!(r.headers()[header::CACHE_CONTROL], public);
        assert!(r.headers().contains_key(header::ETAG));
        never_public_with_cookie(&mut r);
        assert_eq!(r.headers()[header::CACHE_CONTROL], public);
        set_cookie(&mut r, SESSION_COOKIE, "token", 3600, true);
        never_public_with_cookie(&mut r);
        assert_eq!(r.headers()[header::CACHE_CONTROL], "no-store");
        assert!(!r.headers().contains_key(header::ETAG));
        // Une réponse privée qui pose un cookie reste telle quelle.
        let mut p = html(StatusCode::OK, String::new());
        set_cookie(&mut p, ANON_COOKIE, "a", 60, false);
        never_public_with_cookie(&mut p);
        assert_eq!(p.headers()[header::CACHE_CONTROL], "no-store");
    }

    #[test]
    fn a_direct_request_behind_a_declared_proxy_is_told() {
        let text = direct_warning(1, "203.0.113.7".parse().unwrap());
        assert!(
            text.contains("`[server] proxies = 1`") && text.contains("203.0.113.7"),
            "{text}"
        );
        assert!(text.contains("Let only the proxy reach the port"), "{text}");
        // Sans mandataire déclaré, depuis la boucle locale ou avec l'en-tête :
        // rien (la fonction ne s'arrête pas, elle ne dit rien).
        let mut h = HeaderMap::new();
        direct_behind_proxy(0, &h, "203.0.113.7".parse().unwrap());
        direct_behind_proxy(1, &h, "127.0.0.1".parse().unwrap());
        h.insert("x-forwarded-for", "198.51.100.1".parse().unwrap());
        direct_behind_proxy(1, &h, "203.0.113.7".parse().unwrap());
    }

    #[test]
    fn client_address_behind_trusted_proxies() {
        let peer: IpAddr = "10.0.0.1".parse().unwrap();
        let with = |values: &[&str]| {
            let mut h = HeaderMap::new();
            for v in values {
                h.append("x-forwarded-for", HeaderValue::from_str(v).unwrap());
            }
            h
        };
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        // Sans mandataire déclaré, l'en-tête n'est jamais cru.
        assert_eq!(client_addr(0, &with(&["203.0.113.9"]), peer), peer);
        // Un mandataire : la dernière entrée, celle qu'il a écrite ; ce que le client a mis avant est ignoré.
        assert_eq!(
            client_addr(1, &with(&["1.2.3.4, 203.0.113.9"]), peer),
            ip("203.0.113.9")
        );
        assert_eq!(
            client_addr(1, &with(&["1.2.3.4", "2001:db8::7"]), peer),
            ip("2001:db8::7")
        );
        // Deux mandataires : l'avant-dernière.
        assert_eq!(
            client_addr(2, &with(&["6.6.6.6, 203.0.113.9, 172.16.0.2"]), peer),
            ip("203.0.113.9")
        );
        // En-tête absent, trop court ou illisible : l'adresse de la connexion.
        assert_eq!(client_addr(1, &HeaderMap::new(), peer), peer);
        assert_eq!(client_addr(2, &with(&["203.0.113.9"]), peer), peer);
        assert_eq!(client_addr(1, &with(&["unknown"]), peer), peer);
    }

    /// Rapport n° 28 (M2) : une entrée avec port n'est plus jugée illisible,
    /// ce qui mettait tous les visiteurs sur l'adresse du mandataire.
    #[test]
    fn forwarded_entries_with_a_port_are_read() {
        let peer: IpAddr = "10.0.0.1".parse().unwrap();
        let with = |v: &str| {
            let mut h = HeaderMap::new();
            h.append("x-forwarded-for", HeaderValue::from_str(v).unwrap());
            h
        };
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert_eq!(client_addr(1, &with("198.51.100.1:5555"), peer), ip("198.51.100.1"));
        assert_eq!(client_addr(1, &with("[2001:db8::7]:443"), peer), ip("2001:db8::7"));
        assert_eq!(client_addr(1, &with("[2001:db8::7]"), peer), ip("2001:db8::7"));
        assert_eq!(
            client_addr(1, &with("6.6.6.6:1, 198.51.100.1:5555"), peer),
            ip("198.51.100.1")
        );
        // Toujours illisibles : l'adresse de la connexion.
        for bad in [
            "unknown",
            "198.51.100.1:",
            "[2001:db8::7",
            "2001:db8::7]:443",
            "_hidden",
        ] {
            assert_eq!(client_addr(1, &with(bad), peer), peer, "{bad}");
        }
    }
}

/// Les arguments qui scellent un curseur : ceux de la vue, sauf le numéro
/// de page d'une vue `page n numbered k` (issue #4). Un curseur rendu par
/// la page 3 se suit sans répéter `page=3`.
fn cursor_args<'a>(view: &View, args: &'a [Value]) -> std::borrow::Cow<'a, [Value]> {
    match view.query.numbered {
        Some(nb) if args.get(nb.param).is_some_and(|v| *v != Value::Int(1)) => {
            let mut owned = args.to_vec();
            owned[nb.param] = Value::Int(1);
            std::borrow::Cow::Owned(owned)
        }
        _ => std::borrow::Cow::Borrowed(args),
    }
}

/// Signe le curseur suivant d'une vue (rapport n° 48), et celui de la page
/// précédente (tranche 4), sous `key` (commune, ou du lecteur : rapport
/// n° 49) : `view` est le nom de la vue déclarée, `sort` la clé de tri
/// (`""` : l'ordre écrit).
fn seal_next(
    res: Result<lingot_exec::ViewResult, ExecError>,
    key: &crate::cursor::CursorKey,
    view: &str,
    sort: &str,
    args: &[Value],
) -> Result<lingot_exec::ViewResult, ExecError> {
    res.map(|mut r| {
        r.next_cursor = r.next_cursor.and_then(|c| key.seal(view, sort, args, &c));
        r.prev_cursor = r.prev_cursor.and_then(|c| key.seal_before(view, sort, args, &c));
        r
    })
}

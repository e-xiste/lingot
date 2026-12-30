//! Supervision de production intégrée (8 décembre 2026).
//!
//! Active sans configuration, sans service tiers. Ce module tient :
//! - les compteurs et histogrammes de chaque route déclarée (`Routes`, un
//!   par programme servi), écrits sans verrou par la requête ;
//! - les compteurs du fil d'écriture (`WriteStats`) et des appels sortants ;
//! - les dernières erreurs 5xx regroupées par empreinte, et les requêtes les
//!   plus lentes de l'heure, sans paramètre, corps, cookie ni valeur ;
//! - les séries à pas fixe (`series`), échantillonnées toutes les 10 s par
//!   une tâche de fond et persistées dans un fichier à part (`persist`) ;
//! - l'accès humain au tableau de bord (`access`) et les alertes (`alerts`).
//!
//! Cardinalité bornée : une route est une route **déclarée** par la source
//! (plus sept routes du serveur), jamais une URL ni un identifiant.

pub(crate) mod access;
pub(crate) mod alerts;
pub mod hist;
pub mod journal;
pub mod page;
pub(crate) mod persist;
pub mod run;
pub mod series;
pub(crate) mod sys;

use crate::router::Target;
use hist::Hist;
use lingot_check::ir::{Method, Program};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Erreurs 5xx distinctes gardées (par empreinte).
pub const ERRORS_KEEP: usize = 50;
/// Requêtes lentes gardées, par heure (l'heure en cours et la précédente).
pub const SLOW_KEEP: usize = 20;
/// Codes d'échec distincts comptés par route ; au-delà, `other`.
pub const CODES_PER_ROUTE: usize = 16;
/// Longueur maximale d'un message d'erreur interne gardé, en caractères.
pub const MESSAGE_MAX: usize = 160;

/// Classe de statut : 2xx (et 1xx), 3xx, 401, 403, 404, 429, autre 4xx, 5xx.
pub const STATUS_NAMES: [&str; 8] = ["2xx", "3xx", "401", "403", "404", "429", "4xx", "5xx"];

fn status_class(status: u16) -> usize {
    match status {
        0..=299 => 0,
        300..=399 => 1,
        401 => 2,
        403 => 3,
        404 => 4,
        429 => 5,
        400..=499 => 6,
        _ => 7,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Page,
    Action,
    Api,
    Download,
    Static,
    /// Routes du serveur : `/_lingot/*`.
    Lingot,
    /// Aucune route : 404 ou 405.
    Unmatched,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Page => "page",
            Kind::Action => "action",
            Kind::Api => "api",
            Kind::Download => "download",
            Kind::Static => "static",
            Kind::Lingot => "lingot",
            Kind::Unmatched => "unmatched",
        }
    }

    pub fn from_name(s: &str) -> Kind {
        match s {
            "page" => Kind::Page,
            "action" => Kind::Action,
            "api" => Kind::Api,
            "download" => Kind::Download,
            "static" => Kind::Static,
            "lingot" => Kind::Lingot,
            _ => Kind::Unmatched,
        }
    }
}

/// Bandes de compteurs par route : chaque fil d'exécution écrit dans la
/// sienne (`stripe()`), pour que des requêtes simultanées sur la même route
/// ne se disputent pas les mêmes lignes de cache. Un relevé additionne les
/// bandes.
pub const STRIPES: usize = 8;

/// La bande du fil courant, fixée à sa première requête.
pub fn stripe() -> usize {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    thread_local! {
        static STRIPE: usize = NEXT.fetch_add(1, Ordering::Relaxed) % STRIPES;
    }
    STRIPE.with(|s| *s)
}

/// Les compteurs d'une bande, sur leurs propres lignes de cache.
#[repr(align(128))]
#[derive(Default)]
struct Band {
    status: [AtomicU64; 8],
    /// Réponses qui portent un code d'erreur (`X-Lingot-Error`).
    failed: AtomicU64,
    total_us: AtomicU64,
    read_us: AtomicU64,
    write_us: AtomicU64,
}

/// Ce qu'une route a servi depuis le démarrage.
pub struct RouteStats {
    /// Partagé sans copie avec les entrées du journal.
    pub name: Arc<str>,
    pub kind: Kind,
    /// La route écrit (formulaire, action exposée) : son temps d'exécution
    /// compte comme écriture, sinon comme lecture.
    pub writes: bool,
    bands: Box<[Band]>,
    /// Un histogramme par bande (allocations distinctes).
    hists: Box<[Hist]>,
    /// (code, nombre) : codes d'échec vus, `CODES_PER_ROUTE` au plus.
    codes: Mutex<Vec<(String, u64)>>,
    /// Issue #1 : jusqu'à quand (µs de `Monitor::wall`) la route passe par
    /// la voie des requêtes lentes, depuis sa dernière exécution longue.
    slow_until: std::sync::atomic::AtomicI64,
}

/// Une requête qui a pris plus que ce temps de processeur fait passer sa
/// route par la voie des requêtes lentes (issue #1). Du temps de
/// processeur, pas du temps écoulé : une page ordinaire en prend moins
/// d'une milliseconde, et la charge de la machine n'allonge pas ce
/// compte (sinon, sous charge, toutes les routes iraient dans la voie).
pub const LANE_CPU_US: u64 = 10_000;
/// Durée pendant laquelle une route reste dans la voie lente après sa
/// dernière exécution longue : cinq minutes.
pub const LANE_HOLD_US: i64 = 300_000_000;

/// Copie des compteurs d'une route.
#[derive(Clone, Debug, Default)]
pub struct RouteSnap {
    pub status: [u64; 8],
    pub failed: u64,
    pub total_us: u64,
    pub read_us: u64,
    pub write_us: u64,
    pub hist: hist::Counts,
}

impl RouteSnap {
    pub fn requests(&self) -> u64 {
        self.status.iter().sum()
    }
    pub fn refused(&self) -> u64 {
        self.status[2] + self.status[3] + self.status[5]
    }
}

impl RouteStats {
    fn new(name: String, kind: Kind, writes: bool) -> RouteStats {
        RouteStats {
            name: name.into(),
            kind,
            writes,
            bands: (0..STRIPES).map(|_| Band::default()).collect(),
            hists: (0..STRIPES).map(|_| Hist::default()).collect(),
            codes: Mutex::new(Vec::new()),
            slow_until: std::sync::atomic::AtomicI64::new(i64::MIN),
        }
    }

    /// La route passe-t-elle par la voie des requêtes lentes à l'instant
    /// `now` (µs de `Monitor::wall`) ?
    pub fn slow(&self, now: i64) -> bool {
        now < self.slow_until.load(Ordering::Relaxed)
    }

    /// Note le temps de processeur d'une requête servie à l'instant `now`.
    pub fn note_cpu(&self, cpu_us: u64, now: i64) {
        if cpu_us >= LANE_CPU_US {
            self.slow_until
                .store(now.saturating_add(LANE_HOLD_US), Ordering::Relaxed);
        }
    }

    pub fn snap(&self) -> RouteSnap {
        let ld = |a: &AtomicU64| a.load(Ordering::Relaxed);
        let mut out = RouteSnap {
            hist: vec![0; hist::BUCKETS],
            ..RouteSnap::default()
        };
        for b in self.bands.iter() {
            for (s, a) in out.status.iter_mut().zip(&b.status) {
                *s += ld(a);
            }
            out.failed += ld(&b.failed);
            out.total_us += ld(&b.total_us);
            out.read_us += ld(&b.read_us);
            out.write_us += ld(&b.write_us);
        }
        for h in self.hists.iter() {
            hist::add(&mut out.hist, &h.counts());
        }
        out
    }

    /// Mémoire des compteurs d'une route, en octets.
    pub const BYTES: usize = STRIPES * (std::mem::size_of::<Band>() + 8 * hist::BUCKETS) + 128;

    pub fn codes(&self) -> Vec<(String, u64)> {
        self.codes.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}

/// Routes fixes, en tête de chaque table.
pub const UNMATCHED: usize = 0;
pub const STATIC: usize = 1;
pub const HEALTH: usize = 2;
pub const JOBS: usize = 3;
pub const MONITOR: usize = 4;
pub const DEV: usize = 5;
/// Le direct (`/_lingot/live` et son script), servi avant `App::handle`
/// (rapport n° 44, B10).
pub const LIVE: usize = 6;
/// L'aperçu du champ Markdown, compté à part des fichiers servis (rapport
/// n° 57, m1 : un rendu coûteux ne se confond pas avec un fichier).
pub const MARKDOWN: usize = 7;
const FIXED: usize = 8;

/// Les routes d'un programme servi, une entrée par route déclarée. Bâtie
/// avec le programme (`Live`) : un rechargement en mode `dev` en bâtit une
/// neuve, et l'échantillonneur s'y raccroche par les noms.
pub struct Routes {
    pub list: Vec<RouteStats>,
    pages: usize,
    downloads: usize,
    apis: usize,
    /// Rang de la route de formulaire de chaque action (`UNMATCHED` si elle
    /// n'en a pas).
    forms: Vec<usize>,
    /// Rang de la première route OIDC (`start`, puis `callback`, par
    /// fournisseur).
    oidc: usize,
    /// Rang de la première route de choix de la langue.
    langs: usize,
    /// Rang de la première route de recherche d'une référence, et les vues
    /// servies dans l'ordre (rapport n° 58, m1 : une recherche n'est pas un
    /// fichier servi).
    refs: usize,
    ref_views: Vec<usize>,
}

pub fn method_name(m: Method) -> &'static str {
    match m {
        Method::Get => "GET",
        Method::Post => "POST",
        Method::Put => "PUT",
        Method::Patch => "PATCH",
        Method::Delete => "DELETE",
    }
}

impl Routes {
    pub fn new(p: &Program) -> Routes {
        let mut list = vec![
            RouteStats::new("(no route)".into(), Kind::Unmatched, false),
            RouteStats::new("GET /static/*".into(), Kind::Static, false),
            RouteStats::new("GET /_lingot/health".into(), Kind::Lingot, false),
            RouteStats::new("/_lingot/jobs".into(), Kind::Lingot, false),
            RouteStats::new("/_lingot/monitor".into(), Kind::Lingot, false),
            RouteStats::new("GET /_lingot/dev/status".into(), Kind::Lingot, false),
            RouteStats::new("GET /_lingot/live".into(), Kind::Lingot, false),
            RouteStats::new("POST /_lingot/ui/markdown".into(), Kind::Lingot, false),
        ];
        debug_assert_eq!(list.len(), FIXED);
        let pages = list.len();
        for page in &p.pages {
            list.push(RouteStats::new(format!("GET {}", page.path), Kind::Page, false));
        }
        let downloads = list.len();
        for d in &p.downloads {
            list.push(RouteStats::new(format!("GET {}", d.path), Kind::Download, false));
        }
        let apis = list.len();
        for a in &p.apis {
            list.push(RouteStats::new(
                format!("{} {}", method_name(a.method), a.path),
                Kind::Api,
                !a.is_view,
            ));
        }
        let posted = p.form_routes();
        let mut forms = vec![UNMATCHED; p.actions.len()];
        for (i, a) in p.actions.iter().enumerate() {
            if posted[i] {
                forms[i] = list.len();
                list.push(RouteStats::new(format!("POST /_action/{}", a.name), Kind::Action, true));
            }
        }
        // Connexion par un fournisseur d'identité : deux routes par
        // fournisseur déclaré, sous leur nom (jamais `code` ni `state`).
        let oidc = list.len();
        for o in &p.config.oidc {
            list.push(RouteStats::new(
                format!("GET /_lingot/oidc/{}/start", o.name),
                Kind::Lingot,
                false,
            ));
            list.push(RouteStats::new(
                format!("GET /_lingot/oidc/{}/callback", o.name),
                Kind::Lingot,
                true,
            ));
        }
        // Choix de la langue : une route par langue déclarée.
        let langs = list.len();
        for code in &p.config.languages {
            list.push(RouteStats::new(
                format!("GET /_lingot/lang/{code}"),
                Kind::Lingot,
                false,
            ));
        }
        // Recherche d'un champ `ui="reference <vue>"` : une route par vue.
        let refs = list.len();
        for &v in &p.references {
            list.push(RouteStats::new(
                format!("GET /_lingot/ui/reference/{}", p.views[v].name),
                Kind::Lingot,
                false,
            ));
        }
        Routes {
            list,
            pages,
            downloads,
            apis,
            forms,
            oidc,
            langs,
            refs,
            ref_views: p.references.clone(),
        }
    }

    /// Le rang de la route d'une cible du routeur ; `None` : aucune route.
    pub fn slot(&self, t: Option<Target>) -> usize {
        match t {
            None => UNMATCHED,
            Some(Target::Page(i)) => self.pages + i,
            Some(Target::Download(i)) => self.downloads + i,
            Some(Target::Api(i)) => self.apis + i,
            Some(Target::Form(i)) => self.forms.get(i).copied().unwrap_or(UNMATCHED),
            // Feuilles, modules et choix du thème (tranche 4) : des fichiers servis.
            Some(
                Target::Static(_)
                | Target::Public(_)
                | Target::Sitemap
                | Target::Stylesheet
                | Target::UiScript(_)
                | Target::ThemeSheet(_)
                | Target::Theme(_),
            ) => STATIC,
            Some(Target::MarkdownPreview) => MARKDOWN,
            Some(Target::Reference(v)) => self
                .ref_views
                .iter()
                .position(|&x| x == v)
                .map_or(UNMATCHED, |k| self.refs + k),
            Some(Target::Health) => HEALTH,
            Some(Target::DevStatus | Target::DevTry) => DEV,
            Some(Target::Jobs | Target::BatchCancel | Target::BatchesCancel) => JOBS,
            Some(Target::Monitor | Target::MonitorRedeem | Target::MonitorJson | Target::MonitorLogs) => MONITOR,
            Some(Target::OidcStart(i)) => self.oidc + 2 * i,
            Some(Target::OidcCallback(i)) => self.oidc + 2 * i + 1,
            Some(Target::Lang(i)) => self.langs + i,
        }
    }
}

/// Une erreur 5xx, regroupée par empreinte (route, code, message).
#[derive(Clone, Debug, PartialEq)]
pub struct ErrorEntry {
    pub fingerprint: u64,
    pub route: String,
    pub status: u16,
    pub code: String,
    /// Message interne nettoyé (`scrub`) : sans valeur citée ni nombre.
    pub message: String,
    pub count: u64,
    /// Identifiant de la dernière requête en cause (`X-Request-Id`).
    pub request: u64,
    /// Horodatages en microsecondes Unix.
    pub first: i64,
    pub last: i64,
}

/// Une requête lente : sa route et la décomposition de sa durée.
#[derive(Clone, Debug, PartialEq)]
pub struct SlowEntry {
    pub route: String,
    pub status: u16,
    pub total_us: u64,
    /// Exécution d'une route qui lit (vues des `load`, vue exposée).
    pub read_us: u64,
    /// Exécution d'une route qui écrit : hachage éventuel, attente du fil
    /// d'écriture, transaction et validation.
    pub write_us: u64,
    /// Le reste : lecture de la requête, session, paramètres, rendu.
    pub other_us: u64,
    pub at: i64,
    /// Identifiant de la requête (`X-Request-Id`).
    pub request: u64,
}

#[derive(Default)]
struct Slow {
    hour: i64,
    cur: Vec<SlowEntry>,
    prev: Vec<SlowEntry>,
}

/// Compteurs du fil d'écriture, partagés avec lui.
#[derive(Default)]
pub struct WriteStats {
    /// Transactions validées.
    pub commits: AtomicU64,
    /// Validations refusées par la base.
    pub commit_failures: AtomicU64,
    /// Écritures appliquées (une transaction en regroupe plusieurs).
    pub writes: AtomicU64,
    /// Écritures défaites (`check`, refus, erreur).
    pub write_failures: AtomicU64,
    pub commit_us: AtomicU64,
    /// Durée des transactions : application des écritures et validation.
    pub commit_hist: Hist,
}

impl WriteStats {
    pub fn record(&self, us: u64, writes: u64, failed: u64, ok: bool) {
        if ok {
            self.commits.fetch_add(1, Ordering::Relaxed);
        } else {
            self.commit_failures.fetch_add(1, Ordering::Relaxed);
        }
        self.writes.fetch_add(writes, Ordering::Relaxed);
        self.write_failures.fetch_add(failed, Ordering::Relaxed);
        self.commit_us.fetch_add(us, Ordering::Relaxed);
        self.commit_hist.record(us);
    }
}

/// Valeurs relevées par l'échantillonneur (base, processus, files).
#[derive(Default)]
pub struct Gauges {
    pub sessions: AtomicU64,
    pub db_bytes: AtomicU64,
    pub rss_bytes: AtomicU64,
    pub cpu_permille: AtomicU64,
    pub threads: AtomicU64,
    pub effects_pending: AtomicU64,
    pub effects_done: AtomicU64,
    pub effects_failed: AtomicU64,
    pub batches_pending: AtomicU64,
    pub batches_done: AtomicU64,
    pub batches_failed: AtomicU64,
    pub monitor_file_bytes: AtomicU64,
}

/// La supervision d'un serveur.
pub struct Monitor {
    pub started: Instant,
    /// Démarrage, en microsecondes Unix.
    pub started_at: i64,
    errors: Mutex<Vec<ErrorEntry>>,
    slow: Mutex<Slow>,
    /// Durée sous laquelle une requête n'entre pas dans les lentes : la plus
    /// courte des lentes de l'heure quand la liste est pleine, sinon 0.
    slow_floor: AtomicU64,
    /// Heure (numéro depuis l'époque) de la liste des lentes : une heure
    /// neuve ouvre une liste vide, quel que soit le seuil.
    slow_hour: AtomicI64,
    /// Heure murale moins temps monotone depuis `started`, en µs : l'heure
    /// d'une fin de requête se déduit de l'`Instant` déjà lu pour sa durée,
    /// sans second appel à l'horloge. Recalée à chaque relevé (10 s).
    wall_offset: AtomicI64,
    pub writes: Arc<WriteStats>,
    /// Appels sortants : tentatives, reprises programmées, échecs définitifs.
    pub effect_attempts: AtomicU64,
    pub effect_retries: AtomicU64,
    pub effect_failures: AtomicU64,
    pub gauges: Gauges,
    pub journal: journal::Journal,
    pub series: Mutex<series::Series>,
    /// Fichier des séries ; `None` : rien n'est persisté (tests).
    pub(crate) file: Mutex<Option<PathBuf>>,
    /// Fichier de données, pour sa taille.
    pub(crate) data_path: Mutex<Option<PathBuf>>,
    pub(crate) access: access::Access,
    pub(crate) alerts: Mutex<alerts::State>,
    /// Recherches du journal en cours (`/_lingot/monitor/logs`) : chacune
    /// lit les segments dans un fil bloquant, `SEARCHES` à la fois au plus.
    pub(crate) searches: tokio::sync::Semaphore,
}

/// Recherches simultanées du journal au plus.
pub const SEARCHES: usize = 2;

impl Monitor {
    pub fn new(writes: Arc<WriteStats>) -> Monitor {
        Monitor {
            started: Instant::now(),
            started_at: lingot_store::value::now_micros(),
            errors: Mutex::new(Vec::new()),
            slow: Mutex::new(Slow::default()),
            slow_floor: AtomicU64::new(0),
            wall_offset: AtomicI64::new(lingot_store::value::now_micros()),
            slow_hour: AtomicI64::new(i64::MIN),
            writes,
            effect_attempts: AtomicU64::new(0),
            effect_retries: AtomicU64::new(0),
            effect_failures: AtomicU64::new(0),
            gauges: Gauges::default(),
            journal: journal::Journal::default(),
            series: Mutex::new(series::Series::empty()),
            file: Mutex::new(None),
            data_path: Mutex::new(None),
            access: access::Access::default(),
            alerts: Mutex::new(alerts::State::default()),
            searches: tokio::sync::Semaphore::new(SEARCHES),
        }
    }

    /// Note une réponse. `code` : la valeur de `X-Lingot-Error` ; `internal`
    /// : le message interne d'une erreur 5xx, s'il est connu.
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &self,
        routes: &Routes,
        slot: usize,
        status: u16,
        total_us: u64,
        exec_us: u64,
        code: Option<&str>,
        internal: Option<&str>,
        request: u64,
        at: i64,
    ) {
        let Some(r) = routes.list.get(slot) else { return };
        let class = status_class(status);
        let i = stripe();
        let b = &r.bands[i];
        b.status[class].fetch_add(1, Ordering::Relaxed);
        r.hists[i].record(total_us);
        b.total_us.fetch_add(total_us, Ordering::Relaxed);
        if exec_us > 0 {
            if r.writes {
                b.write_us.fetch_add(exec_us, Ordering::Relaxed);
            } else {
                b.read_us.fetch_add(exec_us, Ordering::Relaxed);
            }
        }
        if let Some(code) = code.filter(|c| !c.is_empty()) {
            b.failed.fetch_add(1, Ordering::Relaxed);
            count_code(&r.codes, code);
        }
        if class == 7 {
            self.record_error(&r.name, status, code.unwrap_or(""), internal.unwrap_or(""), at, request);
        }
        let now = at;
        if total_us > self.slow_floor.load(Ordering::Relaxed)
            || now.div_euclid(3_600_000_000) != self.slow_hour.load(Ordering::Relaxed)
        {
            let (read_us, write_us) = if r.writes { (0, exec_us) } else { (exec_us, 0) };
            self.record_slow(SlowEntry {
                route: r.name.to_string(),
                status,
                total_us,
                read_us,
                write_us,
                other_us: total_us.saturating_sub(exec_us),
                at: now,
                request,
            });
        }
    }

    pub fn record_error(&self, route: &str, status: u16, code: &str, message: &str, at: i64, request: u64) {
        let message = scrub(message);
        let code = scrub_code(code);
        let fingerprint = fnv(&[route.as_bytes(), code.as_bytes(), message.as_bytes()]);
        let mut errors = self.errors.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(e) = errors.iter_mut().find(|e| e.fingerprint == fingerprint) {
            e.count += 1;
            e.last = at;
            e.status = status;
            e.request = request;
            return;
        }
        if errors.len() >= ERRORS_KEEP {
            // La moins récemment vue laisse sa place.
            if let Some(i) = errors.iter().enumerate().min_by_key(|(_, e)| e.last).map(|(i, _)| i) {
                errors.swap_remove(i);
            }
        }
        errors.push(ErrorEntry {
            fingerprint,
            route: route.to_string(),
            status,
            code,
            message,
            count: 1,
            request,
            first: at,
            last: at,
        });
    }

    fn record_slow(&self, e: SlowEntry) {
        let hour = e.at.div_euclid(3_600_000_000);
        let mut slow = self.slow.lock().unwrap_or_else(|p| p.into_inner());
        if hour != slow.hour {
            slow.prev = if hour == slow.hour + 1 {
                std::mem::take(&mut slow.cur)
            } else {
                Vec::new()
            };
            slow.cur.clear();
            slow.hour = hour;
        }
        self.slow_hour.store(hour, Ordering::Relaxed);
        if slow.cur.len() >= SLOW_KEEP && slow.cur.last().is_some_and(|l| l.total_us >= e.total_us) {
            return;
        }
        let at = slow.cur.partition_point(|x| x.total_us >= e.total_us);
        slow.cur.insert(at, e);
        slow.cur.truncate(SLOW_KEEP);
        let floor = if slow.cur.len() >= SLOW_KEEP {
            slow.cur.last().map_or(0, |l| l.total_us)
        } else {
            0
        };
        self.slow_floor.store(floor, Ordering::Relaxed);
    }

    /// Les erreurs gardées, la plus récente d'abord.
    pub fn errors(&self) -> Vec<ErrorEntry> {
        let mut v = self.errors.lock().unwrap_or_else(|p| p.into_inner()).clone();
        v.sort_by_key(|a| std::cmp::Reverse(a.last));
        v
    }

    /// Les requêtes les plus lentes de l'heure en cours et de la précédente,
    /// la plus lente d'abord.
    pub fn slow(&self) -> Vec<SlowEntry> {
        let slow = self.slow.lock().unwrap_or_else(|p| p.into_inner());
        let mut v: Vec<SlowEntry> = slow.cur.iter().chain(&slow.prev).cloned().collect();
        v.sort_by_key(|a| std::cmp::Reverse(a.total_us));
        v.truncate(SLOW_KEEP);
        v
    }

    /// Remet erreurs et lentes lues dans le fichier (démarrage).
    pub(crate) fn restore(&self, errors: Vec<ErrorEntry>, slow: Vec<SlowEntry>) {
        *self.errors.lock().unwrap_or_else(|p| p.into_inner()) = errors.into_iter().take(ERRORS_KEEP).collect();
        let mut s = self.slow.lock().unwrap_or_else(|p| p.into_inner());
        let hour = lingot_store::value::now_micros().div_euclid(3_600_000_000);
        s.hour = hour;
        s.prev = slow.into_iter().take(SLOW_KEEP).collect();
        s.cur.clear();
    }

    /// L'heure murale (µs Unix) d'un instant lu par la requête.
    pub fn wall(&self, at: Instant) -> i64 {
        self.wall_offset.load(Ordering::Relaxed) + at.saturating_duration_since(self.started).as_micros() as i64
    }

    /// Recale `wall` sur l'horloge murale (pas de l'horloge système).
    pub fn rebase(&self) {
        let mono = self.started.elapsed().as_micros() as i64;
        self.wall_offset
            .store(lingot_store::value::now_micros() - mono, Ordering::Relaxed);
    }

    pub fn uptime_secs(&self) -> u64 {
        self.started.elapsed().as_secs()
    }
}

fn count_code(codes: &Mutex<Vec<(String, u64)>>, code: &str) {
    let mut codes = codes.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(c) = codes.iter_mut().find(|(k, _)| k == code) {
        c.1 += 1;
        return;
    }
    if codes.len() + 1 < CODES_PER_ROUTE {
        codes.push((code.to_string(), 1));
    } else if let Some(c) = codes.iter_mut().find(|(k, _)| k == "other") {
        c.1 += 1;
    } else {
        codes.push(("other".to_string(), 1));
    }
}

/// Empreinte FNV-1a de 64 bits de plusieurs morceaux.
pub fn fnv(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts {
        for b in p.iter().chain(&[0xff]) {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

/// Un mot plus long est masqué même sans chiffre (rapport n° 42).
/// Les mots des messages d'erreur de redb, de l'exécution et du système
/// tiennent en 16 lettres (« unreadable », « constraint »,
/// « transaction ») ; un jeton aléatoire de 16 caractères ou plus en base64
/// ou en hexadécimal, lui, contient presque toujours un chiffre, et sinon
/// dépasse ce seuil.
pub const WORD_MAX: usize = 16;

/// Caractères de format (catégorie Unicode Cf) qui changent la direction
/// ou cachent du texte : marques et contrôles bidi (U+061C, U+200E,
/// U+200F, U+202A à U+202E, U+2066 à U+2069), largeur nulle (U+200B à
/// U+200D, U+2060 à U+2064, U+FEFF), trait d'union conditionnel, et les
/// autres de la catégorie.
pub fn format_char(c: char) -> bool {
    matches!(
        c,
        '\u{AD}'
            | '\u{600}'..='\u{605}'
            | '\u{61C}'
            | '\u{6DD}'
            | '\u{70F}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
    )
}

/// Caractères d'un « mot » au sens de `scrub` : lettres, chiffres et les
/// signes des jetons base64 et base64url.
fn word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '=')
}

/// Nettoie un code d'échec (`X-Lingot-Error`) : un identifiant choisi par
/// la source ou le serveur (`title_must_not_be_empty`), jamais une valeur.
/// Il garde ses lettres, même au-delà de `WORD_MAX` ; une suite de chiffres
/// devient `N`, tout autre signe qu'une lettre ASCII, `_`, `.` ou `-` est
/// retiré, et le tout est coupé à `MESSAGE_MAX` caractères.
pub fn scrub_code(code: &str) -> String {
    let mut out = String::with_capacity(code.len().min(MESSAGE_MAX));
    let mut digits = false;
    for c in code.chars().take(MESSAGE_MAX) {
        if c.is_ascii_digit() {
            if !digits {
                out.push('N');
            }
            digits = true;
            continue;
        }
        digits = false;
        if c.is_ascii_alphabetic() || matches!(c, '_' | '.' | '-') {
            out.push(c);
        }
    }
    out
}

/// Nettoie un message interne avant de le garder : tout ce qui est entre
/// guillemets, apostrophes ou accents graves devient `…` ; un mot qui
/// contient un chiffre devient `N` en entier (un nombre, mais aussi un
/// jeton hexadécimal ou base64 non cité : `deadbeef9c1f` → `N`), un mot de
/// plus de `WORD_MAX` caractères devient `…` ; les caractères de contrôle
/// sont retirés, et le tout est coupé à `MESSAGE_MAX` caractères. Une
/// valeur de ligne, un e-mail, un identifiant ou un jeton ne passent donc
/// pas ; et deux occurrences de la même erreur ont la même empreinte.
pub fn scrub(msg: &str) -> String {
    let mut out = String::with_capacity(msg.len().min(MESSAGE_MAX));
    let mut word = String::new();
    // Le mot en cours rejoint la sortie, masqué s'il le faut.
    let flush = |word: &mut String, out: &mut String| {
        if word.is_empty() {
            return;
        }
        // Tout chiffre, pas seulement ASCII (`٣`, `３` : rapport n° 44, B8).
        if word.chars().any(char::is_numeric) {
            out.push('N');
        } else if word.chars().count() > WORD_MAX {
            out.push('…');
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    let mut quote: Option<char> = None;
    for c in msg.chars() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
                if q == ' ' {
                    out.push(' ');
                }
            }
            continue;
        }
        if out.chars().count() >= MESSAGE_MAX {
            break;
        }
        // Caractères de format (direction bidi, largeur nulle) : retirés,
        // pour qu'un message ne retourne pas le tableau de bord (rapport
        // n° 44, B8).
        if format_char(c) {
            continue;
        }
        if word_char(c) {
            // Un mot démesuré ne grossit pas sans fin : il sera masqué.
            if word.len() < 4 * MESSAGE_MAX {
                word.push(c);
            }
            continue;
        }
        // `@` : un e-mail non cité perd sa partie locale et son domaine.
        if c == '@' {
            word.clear();
            while out.ends_with(|x: char| x.is_alphanumeric() || matches!(x, '.' | '_' | '-' | '+')) {
                out.pop();
            }
            out.push('…');
            quote = Some(' ');
            continue;
        }
        flush(&mut word, &mut out);
        if matches!(c, '"' | '\'' | '`') {
            quote = Some(c);
            out.push('…');
            continue;
        }
        if c.is_control() {
            out.push(' ');
            continue;
        }
        out.push(c);
    }
    if quote.is_none() {
        flush(&mut word, &mut out);
    }
    let out: String = out.chars().take(MESSAGE_MAX).collect();
    out.trim().to_string()
}

/// Message interne attaché à une réponse 5xx (extension de la réponse,
/// jamais envoyée au client) : la supervision le relève.
#[derive(Clone, Debug)]
pub struct Internal(pub String);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_removes_quoted_values_numbers_and_emails() {
        assert_eq!(
            scrub("unique constraint on `users.email` violated by 'ann@example.com' (row 12345)"),
            "unique constraint on … violated by … (row N)"
        );
        assert_eq!(
            scrub("io error: disk full writing page 77"),
            "io error: disk full writing page N"
        );
        assert_eq!(scrub("sent to bob.smith@mail.example now"), "sent to … now");
        assert_eq!(scrub("a\nb"), "a b");
        assert!(scrub(&"x".repeat(1000)).chars().count() <= MESSAGE_MAX);
    }

    /// Rapport n° 44, B8 : chiffres non ASCII masqués comme les autres ;
    /// caractères de direction et de largeur nulle retirés.
    #[test]
    fn scrub_masks_any_digit_and_drops_format_characters() {
        assert_eq!(scrub("token ٣٤٥abc in header"), "token N in header");
        assert_eq!(scrub("token ３４５ in header"), "token N in header");
        assert_eq!(scrub("bad \u{202E}gnp.exe\u{2069} row"), "bad gnp.exe row");
        assert_eq!(scrub("a\u{200B}b\u{2066}c\u{FEFF}"), "abc");
        assert!(!scrub("x\u{061C}\u{200F}\u{2067}y").chars().any(format_char));
    }

    /// Rapport n° 42, défaut 11 : un jeton non cité ne laisse plus ses
    /// lettres ; un mot ordinaire reste.
    #[test]
    fn scrub_masks_unquoted_tokens_whole() {
        assert_eq!(scrub("bad token deadbeef9c1f in header"), "bad token N in header");
        assert_eq!(
            scrub("session oUnoBKmKqZpTyRwXvLsNdHgFjCbE rejected"),
            "session … rejected"
        );
        assert_eq!(scrub("key=abc+def/ghi7== refused"), "N refused");
        assert_eq!(
            scrub("storage error: transaction unreadable"),
            "storage error: transaction unreadable"
        );
        // Deux jetons différents : la même empreinte.
        assert_eq!(scrub("token a1b2c3 expired"), scrub("token ffee99 expired"));
        assert!(scrub(&"ab1".repeat(10_000)).chars().count() <= MESSAGE_MAX);
    }

    #[test]
    fn same_error_twice_is_one_entry_with_a_count() {
        let m = Monitor::new(Arc::default());
        m.record_error("GET /a", 500, "internal", "storage error: page 12 unreadable", 1, 7);
        m.record_error("GET /a", 500, "internal", "storage error: page 99 unreadable", 2, 8);
        m.record_error("GET /b", 500, "internal", "storage error: page 99 unreadable", 3, 9);
        let e = m.errors();
        assert_eq!(e.len(), 2);
        let a = e.iter().find(|e| e.route == "GET /a").unwrap();
        assert_eq!((a.count, a.first, a.last, a.request), (2, 1, 2, 8));
    }

    #[test]
    fn errors_are_bounded() {
        let m = Monitor::new(Arc::default());
        for i in 0..(ERRORS_KEEP * 3) {
            let route = format!("GET /r{}", char::from(b'a' + (i % 26) as u8));
            m.record_error(&route, 500, &format!("c{}", "x".repeat(i)), "", i as i64, 0);
        }
        assert_eq!(m.errors().len(), ERRORS_KEEP);
    }

    #[test]
    fn slow_list_keeps_the_slowest_and_is_bounded() {
        let m = Monitor::new(Arc::default());
        for us in 1..=500u64 {
            m.record_slow(SlowEntry {
                route: "GET /x".into(),
                status: 200,
                total_us: us,
                read_us: 0,
                write_us: 0,
                other_us: us,
                at: 0,
                request: us,
            });
        }
        let s = m.slow();
        assert_eq!(s.len(), SLOW_KEEP);
        assert_eq!(s[0].total_us, 500);
        assert_eq!(s[SLOW_KEEP - 1].total_us, 500 - SLOW_KEEP as u64 + 1);
        assert_eq!(m.slow_floor.load(Ordering::Relaxed), 481);
    }

    #[test]
    fn counters_written_by_many_threads_add_up() {
        let routes = Routes {
            list: vec![RouteStats::new("GET /x".into(), Kind::Page, false)],
            pages: 0,
            downloads: 0,
            apis: 0,
            forms: Vec::new(),
            oidc: 1,
            langs: 1,
            refs: 1,
            ref_views: Vec::new(),
        };
        let m = Monitor::new(Arc::default());
        std::thread::scope(|s| {
            for t in 0..12u64 {
                let (m, routes) = (&m, &routes);
                s.spawn(move || {
                    for i in 0..1000u64 {
                        let status = if i % 10 == 0 { 404 } else { 200 };
                        m.record(routes, 0, status, 100 + t, 7, None, None, i, 0);
                    }
                });
            }
        });
        let snap = routes.list[0].snap();
        assert_eq!(snap.requests(), 12_000);
        assert_eq!(snap.status[0], 10_800);
        assert_eq!(snap.status[4], 1_200);
        assert_eq!(snap.read_us, 12_000 * 7);
        assert_eq!(snap.hist.iter().sum::<u64>(), 12_000);
        assert_eq!(snap.total_us, (0..12).map(|t| 1000 * (100 + t)).sum::<u64>());
        // Une heure neuve ouvre une liste de lentes neuve, seuil ou pas.
        m.record(&routes, 0, 200, 1, 0, None, None, 1, 3_600_000_000 * 2);
        assert_eq!(m.slow().iter().filter(|e| e.total_us == 1).count(), 1);
        // L'heure murale d'une fin de requête, sans second appel à l'horloge.
        m.rebase();
        let gap = m.wall(Instant::now()) - lingot_store::value::now_micros();
        assert!(gap.abs() < 50_000, "{gap}");
    }

    #[test]
    fn failure_codes_per_route_are_bounded() {
        let codes = Mutex::new(Vec::new());
        for i in 0..100 {
            count_code(&codes, &format!("code_{i}"));
        }
        let c = codes.lock().unwrap();
        assert_eq!(c.len(), CODES_PER_ROUTE);
        assert_eq!(
            c.iter().find(|(k, _)| k == "other").unwrap().1,
            100 - (CODES_PER_ROUTE as u64 - 1)
        );
    }
}

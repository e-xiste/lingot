//! Journal structuré et consultable (8 décembre 2026 ; rapport n° 42).
//!
//! Une entrée par requête (identifiant, route déclarée, méthode, statut,
//! durées, compte en identifiant seulement, code d'erreur), par événement
//! des travaux de fond (appels sortants, travaux par lots, planifiés) et par
//! événement du serveur (démarrage, arrêt, rechargement, ticket échangé,
//! alerte). Jamais d'URL brute, de paramètre, de corps, de cookie, de valeur
//! de ligne ni de secret, ni sur disque ni sur la console.
//!
//! La requête ne fait que remettre l'entrée à une file bornée
//! (`QUEUE` entrées, `try_send`) : un fil à part (`lingot-log`) formate et
//! écrit. File pleine : l'entrée est perdue et comptée (`dropped`).
//!
//! Disque : `<dossier>/.<fichier>.logs/`, dossier `0700`, fichiers `0600`,
//! une ligne JSON par entrée, en deux suites de segments :
//! - `journal-<instant>.jsonl` : requêtes et travaux. Segments de
//!   `SEGMENT_BYTES`, `SEGMENTS_MAX × SEGMENT_BYTES` octets (128 Mio) et
//!   `MAX_AGE` (7 jours) au plus. Chaque classe de lignes a son débit
//!   (rapport n° 44) : requêtes réussies (`info`) `INFO_PER_SEC`,
//!   avertissements de requête (4xx, échecs d'action, refus de charge
//!   `busy`) `WARN_PER_SEC`, 5xx `ERROR_PER_SEC`, travaux de fond
//!   `JOB_PER_SEC`, avec un crédit d'une minute (`BURST_SECONDS`) pour les
//!   pointes ; au-delà elles sont comptées (`sampled_*`) mais pas écrites.
//!   Seuls les événements du serveur sont toujours écrits. Sous un déluge
//!   qui sature toutes les classes à la fois, 128 Mio durent plus de
//!   3 heures (`the_journal_lasts_hours_under_a_sustained_flood`).
//! - `events-<instant>.jsonl` : la part réservée. Les événements du serveur,
//!   et les 5xx jusqu'à `ERRORS_TO_EVENTS_PER_MIN` par minute (au-delà, dans
//!   `journal-`). `EVENT_SEGMENTS_MAX × EVENT_SEGMENT_BYTES` (16 Mio) et
//!   `EVENTS_MAX_AGE` (30 jours) au plus. Aucune requête anonyme n'y écrit,
//!   sauf une 5xx, et celles-ci au plus 6 par minute : même sous un déluge
//!   continu de 5xx, la part tient plus de 7 jours.
//!
//! Au démarrage, le dernier segment de chaque suite est repris s'il a encore
//! de la place : des redémarrages en boucle n'ouvrent pas un segment chacun.
//! La rétention se juge aux octets et à l'âge, jamais au nombre de fichiers.
//!
//! Console (`LINGOT_LOG`) : une ligne texte par requête (défaut de
//! `lingot serve`), avec la route déclarée et non le chemin demandé ; `json`
//! pour les mêmes lignes JSON que le disque (requêtes, travaux, serveur) ;
//! `off` pour rien. Mêmes plafonds que le disque (rapport n° 44 : sous
//! journald, un déluge de lignes ferait tourner les journaux de tout
//! l'hôte), et une ligne par seconde au plus dit combien n'ont pas été
//! écrites.

use lingot_store::value::{ColType, Value, now_micros, write_text};
use lingot_syntax::diag::json_str;
use std::cell::Cell;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

pub const SEGMENT_BYTES: u64 = 16 << 20;
/// Requêtes et travaux : `SEGMENTS_MAX × SEGMENT_BYTES` octets au plus
/// (128 Mio), le segment en cours compté plein.
pub const SEGMENTS_MAX: usize = 8;
pub const MAX_AGE: Duration = Duration::from_secs(7 * 86_400);
/// Part réservée aux événements du serveur et aux 5xx.
pub const EVENT_SEGMENT_BYTES: u64 = 4 << 20;
pub const EVENT_SEGMENTS_MAX: usize = 4;
pub const EVENTS_MAX_AGE: Duration = Duration::from_secs(30 * 86_400);
/// 5xx copiées dans la part réservée, par minute (les suivantes vont au
/// journal des requêtes). 6 par minute × ≈ 260 octets ≈ 2,2 Mio par jour :
/// 16 Mio tiennent plus de 7 jours sous un déluge continu de 5xx.
pub const ERRORS_TO_EVENTS_PER_MIN: u32 = 6;
pub const QUEUE: usize = 16_384;
/// Débits par classe de lignes (rapport n° 44), sur disque comme sur la
/// console : en moyenne, `*_PER_SEC` lignes par seconde ; d'affilée, le
/// crédit de `BURST_SECONDS` secondes (`burst`), qui se reconstitue sous ce
/// débit. Un site dont le trafic moyen reste sous le débit voit donc toutes
/// ses requêtes ; un déluge soutenu n'en écrit que le débit. Calcul vérifié
/// par `the_journal_lasts_hours_under_a_sustained_flood` : les quatre
/// classes saturées ensemble, 128 Mio durent plus de 3 heures ; un flot de
/// `GET` anonymes seul, plus de 7 heures. Les compteurs et histogrammes,
/// eux, voient toutes les requêtes.
pub const INFO_PER_SEC: u32 = 20;
/// Avertissements de requête (4xx, échecs d'action, refus de charge).
pub const WARN_PER_SEC: u32 = 10;
/// 5xx de requête (la part réservée en garde en plus 6 par minute).
pub const ERROR_PER_SEC: u32 = 5;
/// Lignes des travaux de fond (appels sortants, lots, tâches planifiées).
pub const JOB_PER_SEC: u32 = 5;
/// Crédit d'une classe, en secondes de son débit.
pub const BURST_SECONDS: u32 = 60;

/// Lignes d'affilée qu'admet une classe de ce débit.
pub const fn burst(per_sec: u32) -> u32 {
    per_sec * BURST_SECONDS
}

/// Un débit à crédit (algorithme GCRA) sur un seul atomique : l'heure
/// théorique, en microsecondes, où le crédit serait plein de nouveau moins
/// une ligne. Admettre avance cette heure d'un intervalle ; refuser ne fait
/// que la lire (aucune écriture partagée sous un déluge).
#[repr(align(128))]
#[derive(Default)]
struct Rate(AtomicU64);

impl Rate {
    fn take(&self, now: i64, per_sec: u32) -> bool {
        let step = 1_000_000 / i64::from(per_sec.max(1));
        let slack = step * (i64::from(burst(per_sec)) - 1);
        let mut tat = self.0.load(Ordering::Relaxed) as i64;
        loop {
            if tat - now > slack {
                return false;
            }
            let next = tat.max(now) + step;
            match self
                .0
                .compare_exchange_weak(tat as u64, next as u64, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return true,
                Err(cur) => tat = cur as i64,
            }
        }
    }
}

const JOURNAL: &str = "journal";
const EVENTS: &str = "events";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warn,
    Error,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Error => "error",
        }
    }
    pub fn parse(s: &str) -> Option<Level> {
        match s {
            "info" => Some(Level::Info),
            "warn" => Some(Level::Warn),
            "error" => Some(Level::Error),
            _ => None,
        }
    }
}

/// Le niveau de la ligne d'une réponse. Un refus de charge (`429`, ou
/// `503` marqué `busy` : trop d'envois, de connexions OIDC ou de flux à la
/// fois) est un avertissement, pas une erreur du serveur : il tombe sous le
/// plafond des avertissements (rapport n° 44, B1).
pub fn request_level(status: u16, code: Option<&str>) -> Level {
    if status == 429 || code == Some("busy") {
        Level::Warn
    } else if status >= 500 {
        Level::Error
    } else if status >= 400 || code.is_some() {
        Level::Warn
    } else {
        Level::Info
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Request,
    Job,
    Server,
}

impl EntryKind {
    pub fn name(self) -> &'static str {
        match self {
            EntryKind::Request => "request",
            EntryKind::Job => "job",
            EntryKind::Server => "server",
        }
    }
    pub fn parse(s: &str) -> Option<EntryKind> {
        match s {
            "request" => Some(EntryKind::Request),
            "job" => Some(EntryKind::Job),
            "server" => Some(EntryKind::Server),
            _ => None,
        }
    }
}

/// Une entrée, telle que la requête ou la tâche la remet.
pub struct Entry {
    pub at: i64,
    pub level: Level,
    pub kind: EntryKind,
    /// Identifiant de requête ; 0 hors requête.
    pub id: u64,
    /// Route déclarée, ou nom du travail (`effect notify`, `schedule purge`).
    pub route: Arc<str>,
    pub method: &'static str,
    pub status: u16,
    pub total_us: u64,
    pub exec_us: u64,
    /// Carburant dépensé par les lectures de vues de la requête en appels
    /// d'extension (rapport n° 68, m8) ; 0 : aucun appel.
    pub ext_fuel: u64,
    pub user: Option<u64>,
    pub code: String,
    /// Phrase fixe d'un événement (jamais une valeur).
    pub msg: String,
}

impl Entry {
    /// Un événement hors requête.
    pub fn event(level: Level, kind: EntryKind, route: &str, code: &str, msg: &str) -> Entry {
        Entry {
            at: now_micros(),
            level,
            kind,
            id: 0,
            route: route.into(),
            method: "",
            status: 0,
            total_us: 0,
            exec_us: 0,
            ext_fuel: 0,
            user: None,
            code: code.to_string(),
            msg: msg.to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Console {
    Off,
    Text,
    Json,
}

enum Msg {
    Entry(Box<Entry>),
    Flush(mpsc::Sender<()>),
}

/// Tours du réseau de Feistel des identifiants de requête.
const ROUNDS: usize = 4;

pub struct Journal {
    tx: OnceLock<SyncSender<Msg>>,
    /// Entrées perdues, file pleine.
    pub dropped: AtomicU64,
    /// Lignes de travaux non écrites (au-delà de `JOB_PER_SEC`), jugées au
    /// fil d'écriture.
    pub sampled_job: Arc<AtomicU64>,
    /// Entrées écrites sur disque.
    pub written: Arc<AtomicU64>,
    next: AtomicU64,
    /// 24 bits tirés au démarrage, en bits hauts de l'entrée de la
    /// permutation : deux démarrages ne donnent pas les mêmes identifiants.
    prefix: u64,
    /// Clés des tours de la permutation des identifiants (`set_key`).
    keys: [u64; ROUNDS],
    dir: OnceLock<PathBuf>,
    /// Débit de chaque niveau de requête (`info`, `warn`, `error`).
    rates: [Rate; 3],
    /// Requêtes écartées à la source, par bande de fils : `STRIPES` pour
    /// `info`, puis `warn`, puis `error`.
    skipped: Arc<[Padded]>,
}

/// Un compteur seul sur sa ligne de cache.
#[repr(align(128))]
#[derive(Default)]
struct Padded(AtomicU64);

const COUNTER_BITS: u32 = 40;

impl Default for Journal {
    fn default() -> Self {
        let r = lingot_exec::auth::random_bytes::<3>();
        let mut j = Journal {
            tx: OnceLock::new(),
            dropped: AtomicU64::new(0),
            sampled_job: Arc::default(),
            written: Arc::default(),
            next: AtomicU64::new(1),
            prefix: (u64::from(r[0]) << 16 | u64::from(r[1]) << 8 | u64::from(r[2])) << COUNTER_BITS,
            keys: [0; ROUNDS],
            dir: OnceLock::new(),
            rates: [Rate::default(), Rate::default(), Rate::default()],
            skipped: (0..3 * super::STRIPES).map(|_| Padded::default()).collect(),
        };
        // Sans clé du serveur (essais) : une clé tirée au hasard.
        j.set_key(&lingot_exec::auth::random_bytes::<32>());
        j
    }
}

/// Le dossier du journal d'une base : `<dossier>/.<fichier>.logs`.
pub fn dir_path(data_path: &str) -> PathBuf {
    let data = Path::new(data_path);
    let name = data
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    data.with_file_name(format!(".{name}.logs"))
}

/// Identifiant de requête en 16 chiffres hexadécimaux.
pub fn id_hex(id: u64) -> String {
    format!("{id:016x}")
}

/// `id_hex` sans allocation (en-tête `X-Request-Id`).
pub fn id_bytes(id: u64) -> [u8; 16] {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = [0u8; 16];
    for (i, b) in out.iter_mut().enumerate() {
        *b = HEX[(id >> (60 - 4 * i)) as usize & 15];
    }
    out
}

/// Fonction de tour : 32 bits de sortie, une multiplication (les bits du
/// milieu du produit, 29 à 60, dépendent de tous les bits de `r`).
#[inline]
fn round(r: u32, k: u64) -> u32 {
    let x = (u64::from(r) ^ k).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    (x >> 29) as u32
}

impl Journal {
    /// Clés de la permutation des identifiants, tirées de la clé du serveur.
    pub fn set_key(&mut self, key: &[u8; 32]) {
        let d = lingot_exec::auth::hmac_sha256(key, b"lingot\0request-id");
        for (i, k) in self.keys.iter_mut().enumerate() {
            let mut b = [0u8; 8];
            b.copy_from_slice(&d[8 * i..8 * i + 8]);
            *k = u64::from_le_bytes(b);
        }
    }

    /// Permutation à clé de 64 bits (Feistel à 4 tours sur deux moitiés de
    /// 32 bits) : bijective, donc deux numéros distincts donnent deux
    /// identifiants distincts ; sans la clé, deux identifiants ne disent ni
    /// leur ordre ni leur écart.
    #[inline]
    fn permute(&self, x: u64) -> u64 {
        let (mut l, mut r) = ((x >> 32) as u32, x as u32);
        for k in self.keys {
            (l, r) = (r, l ^ round(r, k));
        }
        u64::from(l) << 32 | u64::from(r)
    }

    #[cfg(test)]
    fn unpermute(&self, y: u64) -> u64 {
        let (mut l, mut r) = ((y >> 32) as u32, y as u32);
        for k in self.keys.iter().rev() {
            (l, r) = (r ^ round(l, *k), l);
        }
        u64::from(l) << 32 | u64::from(r)
    }

    /// Un identifiant de requête neuf : un numéro (24 bits tirés au
    /// démarrage, puis un compteur de 40 bits) passé dans la permutation à
    /// clé. Chaque fil prend les numéros par blocs de 1 024 (un seul
    /// compteur partagé coûtait plus que tout le reste du relevé sous des
    /// requêtes simultanées). Unique dans un processus ; jamais 0.
    pub fn request_id(&self) -> u64 {
        const BLOCK: u64 = 1024;
        thread_local! {
            /// (préfixe du journal, prochain numéro, fin du bloc).
            static IDS: Cell<(u64, u64, u64)> = const { Cell::new((0, 0, 0)) };
        }
        let n = IDS.with(|c| {
            let (prefix, mut n, mut end) = c.get();
            if prefix != self.prefix || n >= end {
                n = self.next.fetch_add(BLOCK, Ordering::Relaxed);
                end = n + BLOCK;
            }
            c.set((self.prefix, n + 1, end));
            n
        });
        let id = self.permute(self.prefix | (n & ((1 << COUNTER_BITS) - 1)));
        // Un seul numéro donne 0 (« aucune requête ») : on prend le suivant.
        if id == 0 { self.request_id() } else { id }
    }

    /// L'entrée d'une requête de ce niveau part-elle ? Chaque niveau a son
    /// débit à crédit (`INFO_PER_SEC`, `WARN_PER_SEC`, `ERROR_PER_SEC`, et
    /// `burst` d'affilée) ; au-delà, l'entrée est écartée ici, avant d'être
    /// mise en forme (comptée), pour le disque comme pour la console
    /// (rapport n° 44).
    pub fn admit(&self, level: Level, now: i64) -> bool {
        if !self.active() {
            return false;
        }
        let (w, per_sec) = match level {
            Level::Info => (0, INFO_PER_SEC),
            Level::Warn => (1, WARN_PER_SEC),
            Level::Error => (2, ERROR_PER_SEC),
        };
        if self.rates[w].take(now, per_sec) {
            return true;
        }
        self.skipped[w * super::STRIPES + super::stripe()]
            .0
            .fetch_add(1, Ordering::Relaxed);
        false
    }

    fn skipped_sum(&self, w: usize) -> u64 {
        self.skipped[w * super::STRIPES..(w + 1) * super::STRIPES]
            .iter()
            .map(|p| p.0.load(Ordering::Relaxed))
            .sum()
    }

    /// Requêtes réussies non écrites.
    pub fn sampled_total(&self) -> u64 {
        self.skipped_sum(0)
    }

    /// Avertissements de requête (4xx, échecs, refus de charge) non écrits.
    pub fn sampled_warn_total(&self) -> u64 {
        self.skipped_sum(1)
    }

    /// 5xx de requête non écrites.
    pub fn sampled_error_total(&self) -> u64 {
        self.skipped_sum(2)
    }

    /// Lignes de travaux non écrites.
    pub fn sampled_job_total(&self) -> u64 {
        self.sampled_job.load(Ordering::Relaxed)
    }

    /// Le journal écrit-il quelque part ?
    pub fn active(&self) -> bool {
        self.tx.get().is_some()
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.get().map(PathBuf::as_path)
    }

    /// Remet une entrée au fil du journal, sans attendre. Une entrée de
    /// requête passe d'abord par `admit` (à sa date) : `send_admitted` pour
    /// celle qui y est déjà passée.
    pub fn send(&self, e: Entry) {
        if e.kind == EntryKind::Request && !self.admit(e.level, e.at) {
            return;
        }
        self.send_admitted(e);
    }

    /// Remet une entrée déjà admise (`admit`), sans attendre.
    pub fn send_admitted(&self, e: Entry) {
        if let Some(tx) = self.tx.get()
            && let Err(TrySendError::Full(_)) = tx.try_send(Msg::Entry(Box::new(e)))
        {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn event(&self, level: Level, kind: EntryKind, route: &str, code: &str, msg: &str) {
        if self.active() {
            self.send(Entry::event(level, kind, route, code, msg));
        }
    }

    /// Fait écrire tout ce qui est remis, et l'attend (une seconde au plus).
    pub fn flush(&self) {
        if let Some(tx) = self.tx.get() {
            let (ack, done) = mpsc::channel();
            if tx.send(Msg::Flush(ack)).is_ok() {
                let _ = done.recv_timeout(Duration::from_secs(1));
            }
        }
    }

    /// Démarre le fil du journal. `dir` : `None`, rien sur disque. Sans
    /// disque ni console, rien ne démarre.
    pub fn start(&self, dir: Option<PathBuf>, console: Console) -> Result<(), String> {
        self.start_to(dir, console, std::io::stdout())
    }

    /// `start`, la console écrite dans `out`.
    fn start_to(
        &self,
        dir: Option<PathBuf>,
        console: Console,
        out: impl std::io::Write + Send + 'static,
    ) -> Result<(), String> {
        if dir.is_none() && console == Console::Off {
            return Ok(());
        }
        let disk = match dir {
            Some(d) => {
                let disk = Disk::open(&d).map_err(|e| format!("cannot open the journal `{}`: {e}", d.display()))?;
                let _ = self.dir.set(d);
                Some(disk)
            }
            None => None,
        };
        let (tx, rx) = mpsc::sync_channel::<Msg>(QUEUE);
        let counters = Counters {
            sampled_job: self.sampled_job.clone(),
            written: self.written.clone(),
            skipped: self.skipped.clone(),
        };
        std::thread::Builder::new()
            .name("lingot-log".into())
            .spawn(move || {
                let mut out = std::io::BufWriter::with_capacity(64 * 1024, out);
                run(rx, disk, console, &counters, &mut out)
            })
            .map_err(|e| format!("cannot start the journal thread: {e}"))?;
        let _ = self.tx.set(tx);
        Ok(())
    }
}

struct Counters {
    sampled_job: Arc<AtomicU64>,
    written: Arc<AtomicU64>,
    /// Les requêtes écartées à la source (`Journal::skipped`).
    skipped: Arc<[Padded]>,
}

impl Counters {
    /// Toutes les lignes non écrites jusqu'ici.
    fn not_written(&self) -> u64 {
        self.sampled_job.load(Ordering::Relaxed) + self.skipped.iter().map(|p| p.0.load(Ordering::Relaxed)).sum::<u64>()
    }
}

/// Où va une entrée sur disque.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dest {
    Journal,
    Events,
}

/// Les plafonds du fil d'écriture : le débit à crédit des travaux (les
/// requêtes ont été jugées à la source, `Journal::admit`), et par minute les
/// 5xx copiées dans la part réservée.
#[derive(Default)]
struct Caps {
    /// Heure théorique du débit des travaux (voir `Rate`).
    jobs: i64,
    minute: i64,
    errors: u32,
}

impl Caps {
    /// La destination de `e`, ou `None` : non écrite (plafond).
    fn dest(&mut self, e: &Entry, c: &Counters) -> Option<Dest> {
        let m = e.at.div_euclid(60_000_000);
        if m > self.minute {
            (self.minute, self.errors) = (m, 0);
        }
        match (e.kind, e.level) {
            (EntryKind::Server, _) => Some(Dest::Events),
            (EntryKind::Job, _) => {
                let step = 1_000_000 / i64::from(JOB_PER_SEC);
                if self.jobs - e.at > step * (i64::from(burst(JOB_PER_SEC)) - 1) {
                    c.sampled_job.fetch_add(1, Ordering::Relaxed);
                    return None;
                }
                self.jobs = self.jobs.max(e.at) + step;
                Some(Dest::Journal)
            }
            (EntryKind::Request, Level::Error) if self.errors < ERRORS_TO_EVENTS_PER_MIN => {
                self.errors += 1;
                Some(Dest::Events)
            }
            (EntryKind::Request, _) => Some(Dest::Journal),
        }
    }
}

/// Dit sur la console combien de lignes n'ont pas été écrites depuis la
/// dernière fois : une ligne au plus par seconde (appelée au rythme du
/// vidage du tampon), à chaque `flush` et à l'arrêt.
fn tell_not_written(console: Console, c: &Counters, told: &mut u64, out: &mut impl std::io::Write) {
    if console == Console::Off {
        return;
    }
    let now = c.not_written();
    if now <= *told {
        return;
    }
    let n = now - *told;
    *told = now;
    let msg = format!(
        "{n} log line(s) not written (rate per second: {INFO_PER_SEC} successes, {WARN_PER_SEC} warnings, {ERROR_PER_SEC} errors, {JOB_PER_SEC} jobs, {BURST_SECONDS} s of credit; every request is still counted by /_lingot/monitor)"
    );
    match console {
        Console::Text => {
            let mut ts = String::new();
            write_text(&Value::Ts(now_micros()), ColType::Timestamp, &[], &mut ts);
            let _ = writeln!(out, "{ts} lingot: {msg}");
        }
        _ => {
            let mut line = String::new();
            json_line(
                &Entry::event(Level::Warn, EntryKind::Server, "server", "lines_not_written", &msg),
                &mut line,
            );
            let _ = out.write_all(line.as_bytes());
        }
    }
}

fn run(rx: mpsc::Receiver<Msg>, mut disk: Option<Disk>, console: Console, c: &Counters, out: &mut impl std::io::Write) {
    let mut line = String::with_capacity(512);
    let mut caps = Caps::default();
    let mut last_prune = now_micros();
    let mut last_flush = now_micros();
    let mut told = 0u64;
    loop {
        // Sous un trafic continu, la file ne se tait jamais : le tampon se
        // vide quand même chaque seconde, et le ménage se fait chaque minute.
        let now = now_micros();
        if now - last_flush > 1_000_000 {
            last_flush = now;
            tell_not_written(console, c, &mut told, out);
            let _ = out.flush();
            if let Some(d) = disk.as_mut() {
                d.flush();
                if now - last_prune > 60_000_000 {
                    last_prune = now;
                    d.prune();
                }
            }
        }
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(Msg::Entry(e)) => {
                // Les plafonds se jugent avant de mettre la ligne en forme,
                // et valent pour la console comme pour le disque (rapport
                // n° 44) : au-delà, rien n'est calculé ni écrit.
                let Some(dest) = caps.dest(&e, c) else { continue };
                if console == Console::Text && e.kind == EntryKind::Request {
                    text_line(&e, out);
                }
                if disk.is_none() && console != Console::Json {
                    continue;
                }
                line.clear();
                json_line(&e, &mut line);
                if console == Console::Json {
                    let _ = out.write_all(line.as_bytes());
                }
                if let Some(d) = disk.as_mut()
                    && d.write(dest, line.as_bytes()).is_ok()
                {
                    c.written.fetch_add(1, Ordering::Relaxed);
                }
            }
            Ok(Msg::Flush(ack)) => {
                tell_not_written(console, c, &mut told, out);
                let _ = out.flush();
                if let Some(d) = disk.as_mut() {
                    d.flush();
                }
                let _ = ack.send(());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                last_flush = 0;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    tell_not_written(console, c, &mut told, out);
    let _ = out.flush();
    if let Some(d) = disk.as_mut() {
        d.flush();
    }
}

/// La route sans sa méthode en tête (`GET /items/{id}` → `/items/{id}`).
fn route_path(route: &str) -> &str {
    match route.split_once(' ') {
        Some(("GET" | "POST" | "PUT" | "DELETE", rest)) => rest,
        _ => route,
    }
}

/// La ligne texte de la console (`LINGOT_LOG`, défaut de `lingot serve`) :
/// méthode, **route déclarée** (jamais le chemin demandé, qui peut porter
/// un identifiant ou un jeton), statut, durées, code d'échec.
fn text_line(e: &Entry, out: &mut impl std::io::Write) {
    let mut ts = String::new();
    write_text(&Value::Ts(e.at), ColType::Timestamp, &[], &mut ts);
    let _ = write!(
        out,
        "{ts} {} {} {} total_us={} exec_us={}",
        e.method,
        route_path(&e.route),
        e.status,
        e.total_us,
        e.exec_us
    );
    if e.ext_fuel > 0 {
        let _ = write!(out, " ext_fuel={}", e.ext_fuel);
    }
    if !e.code.is_empty() {
        let _ = write!(out, " error={:?}", e.code);
    }
    let _ = writeln!(out);
}

/// La ligne JSON d'une entrée, fin de ligne comprise.
pub fn json_line(e: &Entry, out: &mut String) {
    use std::fmt::Write;
    let mut ts = String::new();
    write_text(&Value::Ts(e.at), ColType::Timestamp, &[], &mut ts);
    let _ = write!(
        out,
        "{{\"time\":{},\"ts\":{},\"level\":\"{}\",\"kind\":\"{}\"",
        json_str(&ts),
        e.at,
        e.level.name(),
        e.kind.name()
    );
    if e.id != 0 {
        let _ = write!(out, ",\"id\":\"{}\"", id_hex(e.id));
    }
    let _ = write!(out, ",\"route\":{}", json_str(&e.route));
    if !e.method.is_empty() {
        let _ = write!(out, ",\"method\":\"{}\"", e.method);
    }
    if e.status != 0 {
        let _ = write!(out, ",\"status\":{}", e.status);
    }
    if e.kind == EntryKind::Request || e.total_us > 0 {
        let _ = write!(out, ",\"dur_us\":{},\"db_us\":{}", e.total_us, e.exec_us);
    }
    if e.ext_fuel > 0 {
        let _ = write!(out, ",\"ext_fuel\":{}", e.ext_fuel);
    }
    if let Some(u) = e.user {
        let _ = write!(out, ",\"user\":{u}");
    }
    if !e.code.is_empty() {
        let _ = write!(out, ",\"code\":{}", json_str(&e.code));
    }
    if !e.msg.is_empty() {
        let _ = write!(out, ",\"msg\":{}", json_str(&e.msg));
    }
    out.push_str("}\n");
}

/// Les deux suites de segments.
struct Disk {
    journal: Segments,
    events: Segments,
}

impl Disk {
    fn open(dir: &Path) -> std::io::Result<Disk> {
        Ok(Disk {
            journal: Segments::open(dir)?,
            events: Segments::open_kind(dir, EVENTS, EVENT_SEGMENT_BYTES, EVENT_SEGMENTS_MAX, EVENTS_MAX_AGE)?,
        })
    }

    fn write(&mut self, dest: Dest, line: &[u8]) -> std::io::Result<()> {
        match dest {
            Dest::Journal => self.journal.write(line),
            Dest::Events => self.events.write(line),
        }
    }

    fn flush(&mut self) {
        let _ = self.journal.flush();
        let _ = self.events.flush();
    }

    fn prune(&mut self) {
        self.journal.prune();
        self.events.prune();
    }
}

/// Segment en cours d'écriture d'une suite.
struct Segments {
    dir: PathBuf,
    prefix: &'static str,
    file: std::io::BufWriter<std::fs::File>,
    path: PathBuf,
    bytes: u64,
    /// Taille d'un segment (`SEGMENT_BYTES` ; plus petite dans les tests).
    limit: u64,
    /// Octets gardés : `count × limit`.
    count: usize,
    max_age: Duration,
}

fn segment_name(prefix: &str, at: i64) -> String {
    format!("{prefix}-{at:020}.jsonl")
}

/// Instant de début d'un segment, lu dans son nom.
fn segment_start(p: &Path) -> Option<i64> {
    let name = p.file_name()?.to_str()?;
    let rest = name.strip_prefix("journal-").or_else(|| name.strip_prefix("events-"))?;
    rest.strip_suffix(".jsonl")?.parse().ok()
}

/// Les segments d'une suite, du plus ancien au plus récent.
fn segments_of(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut v: Vec<(i64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix) && n.as_bytes().get(prefix.len()) == Some(&b'-'))
        })
        .filter_map(|p| Some((segment_start(&p)?, p)))
        .collect();
    v.sort();
    v.into_iter().map(|(_, p)| p).collect()
}

/// Les segments des requêtes et travaux, du plus ancien au plus récent.
pub fn segments(dir: &Path) -> Vec<PathBuf> {
    segments_of(dir, JOURNAL)
}

/// Les segments de la part réservée (événements du serveur, 5xx).
pub fn event_segments(dir: &Path) -> Vec<PathBuf> {
    segments_of(dir, EVENTS)
}

/// Retire, dans une suite, les plus anciens segments au-delà de `budget`
/// octets (le segment en cours, `keep`, compte pour `limit` : il grandira
/// jusque-là) et ceux de plus de `max_age`. `keep` n'est jamais retiré.
fn prune(dir: &Path, prefix: &str, keep: Option<&Path>, limit: u64, budget: u64, max_age: Duration) {
    let all = segments_of(dir, prefix);
    let old = now_micros() - max_age.as_micros() as i64;
    let mut used = 0u64;
    let mut over = false;
    for (i, p) in all.iter().enumerate().rev() {
        let current = Some(p.as_path()) == keep;
        let size = if current {
            limit
        } else {
            p.metadata().map_or(0, |m| m.len())
        };
        used = used.saturating_add(size);
        if current {
            continue;
        }
        // Un segment est périmé quand le suivant a commencé avant la limite :
        // sa dernière entrée est plus vieille que lui.
        let stale = all.get(i + 1).and_then(|n| segment_start(n)).is_some_and(|s| s < old);
        if over || used > budget || stale {
            over = true;
            let _ = std::fs::remove_file(p);
        }
    }
}

fn create_dir(dir: &Path) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(dir)
}

/// Rouvre `path` en ajout ; rend sa taille. Une dernière ligne coupée (arrêt
/// brutal pendant une écriture) est close par un saut de ligne : la ligne
/// suivante ne s'y colle pas, et la lecture saute la ligne coupée.
fn reopen(path: &Path) -> std::io::Result<(std::fs::File, u64)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::OpenOptions::new().append(true).open(path)?;
    let mut len = file.metadata()?.len();
    if len > 0 {
        let mut r = std::fs::File::open(path)?;
        r.seek(SeekFrom::End(-1))?;
        let mut last = [0u8; 1];
        r.read_exact(&mut last)?;
        if last[0] != b'\n' {
            file.write_all(b"\n")?;
            len += 1;
        }
    }
    Ok((file, len))
}

impl Segments {
    /// La suite des requêtes et travaux.
    fn open(dir: &Path) -> std::io::Result<Segments> {
        Segments::open_kind(dir, JOURNAL, SEGMENT_BYTES, SEGMENTS_MAX, MAX_AGE)
    }

    /// Ouvre une suite : reprend son dernier segment s'il a encore de la
    /// place, sinon en ouvre un neuf.
    fn open_kind(
        dir: &Path,
        prefix: &'static str,
        limit: u64,
        count: usize,
        max_age: Duration,
    ) -> std::io::Result<Segments> {
        create_dir(dir)?;
        let last = segments_of(dir, prefix)
            .pop()
            .filter(|p| p.metadata().is_ok_and(|m| m.len() < limit));
        let (file, path, bytes) = match last.and_then(|p| reopen(&p).ok().map(|(f, n)| (f, p, n))) {
            Some(open) => open,
            None => {
                let (f, p) = new_file(dir, prefix)?;
                (f, p, 0)
            }
        };
        let s = Segments {
            dir: dir.to_path_buf(),
            prefix,
            file: std::io::BufWriter::with_capacity(64 * 1024, file),
            path,
            bytes,
            limit,
            count,
            max_age,
        };
        s.prune();
        Ok(s)
    }

    fn prune(&self) {
        prune(
            &self.dir,
            self.prefix,
            Some(&self.path),
            self.limit,
            self.limit.saturating_mul(self.count as u64),
            self.max_age,
        );
    }

    fn write(&mut self, line: &[u8]) -> std::io::Result<()> {
        if self.bytes + line.len() as u64 > self.limit && self.bytes > 0 {
            self.file.flush()?;
            let (file, path) = new_file(&self.dir, self.prefix)?;
            self.file = std::io::BufWriter::with_capacity(64 * 1024, file);
            self.path = path;
            self.bytes = 0;
            self.prune();
        }
        self.file.write_all(line)?;
        self.bytes += line.len() as u64;
        Ok(())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

fn new_file(dir: &Path, prefix: &str) -> std::io::Result<(std::fs::File, PathBuf)> {
    let mut at = now_micros();
    loop {
        let path = dir.join(segment_name(prefix, at));
        let mut opts = std::fs::OpenOptions::new();
        opts.append(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&path) {
            Ok(f) => return Ok((f, path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => at += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Une entrée relue sur disque.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub time: String,
    pub ts: i64,
    pub level: String,
    pub kind: String,
    pub id: String,
    pub route: String,
    pub method: String,
    pub status: u16,
    pub dur_us: u64,
    pub db_us: u64,
    /// Carburant des appels d'extension des lectures de la requête.
    pub ext_fuel: u64,
    pub user: Option<u64>,
    pub code: String,
    pub msg: String,
}

pub fn parse_line(line: &str) -> Option<Found> {
    let j = lingot_syntax::json::parse(line.as_bytes())?;
    let s = |k: &str| j.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let n = |k: &str| match j.get(k) {
        Some(lingot_syntax::json::Json::Num(t)) => t.parse::<i64>().ok(),
        _ => None,
    };
    Some(Found {
        time: s("time"),
        ts: n("ts")?,
        level: s("level"),
        kind: s("kind"),
        id: s("id"),
        route: s("route"),
        method: s("method"),
        status: n("status").unwrap_or(0) as u16,
        dur_us: n("dur_us").unwrap_or(0) as u64,
        db_us: n("db_us").unwrap_or(0) as u64,
        ext_fuel: n("ext_fuel").unwrap_or(0) as u64,
        user: n("user").map(|u| u as u64),
        code: s("code"),
        msg: s("msg"),
    })
}

/// Filtres de consultation (tableau de bord, `lingot logs`).
#[derive(Clone, Debug, PartialEq)]
pub struct Filter {
    /// Niveau minimal.
    pub level: Level,
    pub kind: Option<EntryKind>,
    /// Morceau du nom de route.
    pub route: String,
    /// `2xx`... ou un statut exact.
    pub status: String,
    /// Entrées postérieures à cet instant (microsecondes Unix).
    pub since: Option<i64>,
    pub until: Option<i64>,
    /// Identifiant de requête exact.
    pub id: String,
    /// Recherche simple dans la ligne entière, sans casse.
    pub q: String,
    pub limit: usize,
}

impl Default for Filter {
    fn default() -> Self {
        Filter {
            level: Level::Info,
            kind: None,
            route: String::new(),
            status: String::new(),
            since: None,
            until: None,
            id: String::new(),
            q: String::new(),
            limit: 200,
        }
    }
}

/// Lit une durée relative : `15m`, `1h`, `24h`, `7d`, `30s`. `None` pour
/// toute autre chaîne, y compris non ASCII ou trop grande (arithmétique
/// vérifiée : rien ne panique ni ne déborde, quelle que soit l'entrée).
pub fn parse_since(s: &str) -> Option<i64> {
    let unit = s.chars().last()?;
    let n: i64 = s[..s.len() - unit.len_utf8()].parse().ok().filter(|n| *n > 0)?;
    let secs = match unit {
        's' => Some(n),
        'm' => n.checked_mul(60),
        'h' => n.checked_mul(3600),
        'd' => n.checked_mul(86_400),
        _ => None,
    }?;
    secs.checked_mul(1_000_000)
}

fn status_ok(v: &str) -> bool {
    !v.is_empty() && v.len() <= 3 && v.bytes().all(|b| b.is_ascii_digit() || b == b'x')
}

fn id_ok(v: &str) -> bool {
    !v.is_empty() && v.len() <= 16 && v.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Filter {
    /// Bâtit le filtre depuis des paires (`level`, `kind`, `route`, `status`,
    /// `since`, `id`, `q`, `limit`). Une valeur illisible est ignorée.
    pub fn from_pairs(pairs: &[(String, String)], now: i64) -> Filter {
        let mut f = Filter::default();
        for (k, v) in pairs {
            let v = v.trim();
            match k.as_str() {
                "level" => f.level = Level::parse(v).unwrap_or(Level::Info),
                "kind" => f.kind = EntryKind::parse(v),
                "route" => f.route = v.chars().take(200).collect(),
                "status" if status_ok(v) => f.status = v.to_string(),
                "since" => f.since = parse_since(v).and_then(|d| now.checked_sub(d)),
                "id" if id_ok(v) => f.id = v.to_ascii_lowercase(),
                "q" => f.q = v.chars().take(200).collect::<String>().to_lowercase(),
                "limit" => f.limit = v.parse().unwrap_or(200).clamp(1, 1000),
                _ => {}
            }
        }
        f
    }

    /// La première clé dont la valeur ne se lit pas (`lingot logs` la
    /// refuse, plutôt que de l'ignorer en silence) ; `None` si tout se lit.
    pub fn invalid_pair(pairs: &[(String, String)]) -> Option<&str> {
        pairs
            .iter()
            .find(|(k, v)| {
                let v = v.trim();
                !match k.as_str() {
                    "level" => Level::parse(v).is_some(),
                    "kind" => EntryKind::parse(v).is_some(),
                    "status" => status_ok(v),
                    "since" => parse_since(v).is_some(),
                    "id" => id_ok(v),
                    "limit" => v.parse::<usize>().is_ok_and(|n| (1..=1000).contains(&n)),
                    _ => true,
                }
            })
            .map(|(k, _)| k.as_str())
    }

    fn matches_text(&self, line: &str) -> bool {
        self.q.is_empty() || line.to_lowercase().contains(&self.q)
    }

    pub fn matches(&self, e: &Found) -> bool {
        Level::parse(&e.level).unwrap_or(Level::Info) >= self.level
            && self.kind.is_none_or(|k| k.name() == e.kind)
            && (self.route.is_empty() || e.route.contains(&self.route))
            && (self.status.is_empty() || status_matches(&self.status, e.status))
            && self.since.is_none_or(|s| e.ts >= s)
            && self.until.is_none_or(|u| e.ts <= u)
            && (self.id.is_empty() || e.id == self.id)
    }

    /// Une ligne brute passe-t-elle le filtre ?
    pub fn accept(&self, line: &str) -> Option<Found> {
        if !self.matches_text(line) {
            return None;
        }
        if !self.id.is_empty() && !line.contains(&self.id) {
            return None;
        }
        let e = parse_line(line)?;
        self.matches(&e).then_some(e)
    }
}

fn status_matches(want: &str, status: u16) -> bool {
    match want.as_bytes() {
        [c @ b'0'..=b'9', b'x', b'x'] => status / 100 == u16::from(c - b'0'),
        _ => want.parse::<u16>().is_ok_and(|w| w == status),
    }
}

/// Ce que rend une recherche.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Results {
    /// Au plus `limit` entrées, la plus récente d'abord.
    pub found: Vec<Found>,
    /// Lignes sautées : pas de l'UTF-8 (fin de segment coupée, disque
    /// abîmé). Le reste du segment est lu.
    pub unreadable: u64,
    /// La recherche s'est arrêtée à son échéance, avant d'avoir tout lu.
    pub truncated: bool,
}

/// Cherche dans le journal et la part réservée, du plus récent au plus
/// ancien ; s'arrête à `deadline` s'il y en a une.
pub fn search(dir: &Path, f: &Filter, deadline: Option<Instant>) -> Results {
    let mut r = Results::default();
    // La part réservée d'abord : à date égale, ses entrées passent devant.
    for prefix in [EVENTS, JOURNAL] {
        scan(dir, prefix, f, deadline, &mut r);
    }
    r.found.sort_by_key(|a| std::cmp::Reverse(a.ts));
    r.found.truncate(f.limit);
    r
}

fn scan(dir: &Path, prefix: &str, f: &Filter, deadline: Option<Instant>, r: &mut Results) {
    let late = || deadline.is_some_and(|d| Instant::now() >= d);
    let mut found = Vec::new();
    let all = segments_of(dir, prefix);
    'segments: for (i, p) in all.iter().enumerate().rev() {
        // Tout ce segment est plus récent que `until` : on passe.
        if let (Some(u), Some(start)) = (f.until, segment_start(p))
            && start > u
        {
            continue;
        }
        if late() {
            r.truncated = true;
            break;
        }
        let Ok(bytes) = std::fs::read(p) else { continue };
        // Ligne à ligne : une ligne qui n'est pas de l'UTF-8 est sautée et
        // comptée, les autres restent lisibles.
        for (n, raw) in bytes.split(|b| *b == b'\n').rev().enumerate() {
            if raw.is_empty() {
                continue;
            }
            if n % 4096 == 4095 && late() {
                r.truncated = true;
                break 'segments;
            }
            let Ok(line) = std::str::from_utf8(raw) else {
                r.unreadable += 1;
                continue;
            };
            if let Some(e) = f.accept(line) {
                found.push(e);
                if found.len() >= f.limit {
                    break 'segments;
                }
            }
        }
        // Les segments plus anciens finissent avant le début de celui-ci.
        if let (Some(s), Some(start)) = (f.since, segment_start(&all[i]))
            && start < s
        {
            break;
        }
    }
    r.found.extend(found);
}

/// Cherche sans échéance ; rend au plus `f.limit` entrées, la plus récente
/// d'abord.
pub fn query(dir: &Path, f: &Filter) -> Vec<Found> {
    search(dir, f, None).found
}

/// Taille totale du journal sur disque (deux suites), en octets.
pub fn disk_bytes(dir: &Path) -> u64 {
    segments(dir)
        .iter()
        .chain(&event_segments(dir))
        .filter_map(|p| p.metadata().ok())
        .map(|m| m.len())
        .sum()
}
#[cfg(test)]
mod tests {
    use super::*;

    fn entry(level: Level, route: &str, status: u16, code: &str) -> Entry {
        Entry {
            at: now_micros(),
            level,
            kind: EntryKind::Request,
            id: 0x00ab_cdef_0000_0001,
            route: route.into(),
            method: "GET",
            status,
            total_us: 1200,
            exec_us: 300,
            ext_fuel: 0,
            user: Some(12),
            code: code.into(),
            msg: String::new(),
        }
    }

    /// Rapport n° 68 (m8) : le carburant dépensé par les lectures d'une
    /// requête se lit au journal, et seulement quand il y en a.
    #[test]
    fn the_fuel_of_extension_calls_is_written_and_read_back() {
        let mut e = entry(Level::Info, "GET /offers", 200, "");
        let (mut line, mut out) = (String::new(), Vec::new());
        json_line(&e, &mut line);
        text_line(&e, &mut out);
        assert!(!line.contains("ext_fuel"), "{line}");
        assert!(!String::from_utf8(out).unwrap().contains("ext_fuel"));
        assert_eq!(parse_line(line.trim()).unwrap().ext_fuel, 0);
        e.ext_fuel = 512_000;
        let (mut line, mut out) = (String::new(), Vec::new());
        json_line(&e, &mut line);
        text_line(&e, &mut out);
        assert!(line.contains(",\"ext_fuel\":512000"), "{line}");
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains(" exec_us=300 ext_fuel=512000"), "{text}");
        assert_eq!(parse_line(line.trim()).unwrap().ext_fuel, 512_000);
    }

    #[test]
    fn a_line_reads_back_and_never_carries_the_raw_path() {
        let mut line = String::new();
        json_line(&entry(Level::Warn, "GET /items/{id}", 403, "forbidden"), &mut line);
        assert!(line.ends_with('\n'));
        assert!(!line.contains("/items/42"), "{line}");
        assert!(!line.contains("secret"), "{line}");
        let f = parse_line(line.trim()).unwrap();
        assert_eq!(f.route, "GET /items/{id}");
        assert_eq!((f.status, f.user, f.code.as_str()), (403, Some(12), "forbidden"));
        assert_eq!(f.id, "00abcdef00000001");
    }

    #[test]
    fn filters_select_by_level_status_route_id_and_text() {
        let now = now_micros();
        let mk = |lvl, route: &str, status, code: &str| {
            let mut s = String::new();
            json_line(&entry(lvl, route, status, code), &mut s);
            s
        };
        let a = mk(Level::Info, "GET /a", 200, "");
        let b = mk(Level::Error, "POST /_action/save", 500, "internal");
        let pairs = |p: &[(&str, &str)]| -> Vec<(String, String)> {
            p.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
        };
        let f = Filter::from_pairs(&pairs(&[("level", "warn")]), now);
        assert!(f.accept(&a).is_none() && f.accept(&b).is_some());
        let f = Filter::from_pairs(&pairs(&[("status", "5xx")]), now);
        assert!(f.accept(&a).is_none() && f.accept(&b).is_some());
        let f = Filter::from_pairs(&pairs(&[("status", "200")]), now);
        assert!(f.accept(&a).is_some());
        let f = Filter::from_pairs(&pairs(&[("route", "_action")]), now);
        assert!(f.accept(&a).is_none() && f.accept(&b).is_some());
        let f = Filter::from_pairs(&pairs(&[("q", "INTERNAL")]), now);
        assert!(f.accept(&b).is_some() && f.accept(&a).is_none());
        let f = Filter::from_pairs(&pairs(&[("id", "00ABCDEF00000001")]), now);
        assert!(f.accept(&a).is_some());
        let f = Filter::from_pairs(&pairs(&[("since", "1h")]), now + 7_200_000_000);
        assert!(f.accept(&a).is_none());
        // Des valeurs illisibles sont ignorées, pas interprétées.
        let f = Filter::from_pairs(&pairs(&[("status", "abc"), ("id", "zz"), ("since", "x")]), now);
        assert_eq!(f, Filter::default());
    }

    #[test]
    fn the_journal_rotates_and_stays_bounded() {
        let dir = std::env::temp_dir().join(format!("lingot-journal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut seg = Segments::open(&dir).unwrap();
        seg.limit = 1000;
        let line = vec![b'x'; 100];
        // Cinquante segments écrits : `SEGMENTS_MAX` gardés.
        for _ in 0..500 {
            seg.write(&line).unwrap();
        }
        seg.flush().unwrap();
        assert_eq!(segments(&dir).len(), SEGMENTS_MAX);
        assert!(disk_bytes(&dir) <= 1000 * SEGMENTS_MAX as u64);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = std::fs::metadata(&dir).unwrap().permissions().mode();
            assert_eq!(m & 0o777, 0o700);
            let f = std::fs::metadata(&segments(&dir)[0]).unwrap().permissions().mode();
            assert_eq!(f & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn query_finds_the_newest_first_and_respects_the_limit() {
        let dir = std::env::temp_dir().join(format!("lingot-journal-q-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let j = Journal::default();
        j.start(Some(dir.clone()), Console::Off).unwrap();
        for i in 0..30u16 {
            let mut e = entry(Level::Info, "GET /a", 200 + i, "");
            e.id = j.request_id();
            j.send(e);
        }
        j.event(Level::Warn, EntryKind::Server, "server", "started", "server started");
        j.flush();
        let found = query(
            &dir,
            &Filter {
                limit: 5,
                ..Filter::default()
            },
        );
        assert_eq!(found.len(), 5);
        assert_eq!(found[0].kind, "server");
        assert_eq!(found[1].status, 229);
        assert_eq!(j.written.load(Ordering::Relaxed), 31);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Au-delà du crédit des requêtes réussies, les suivantes sont comptées
    /// sans être écrites ; un avertissement passe toujours. Changement
    /// délibéré (rapport n° 44, 8 décembre 2026) : le plafond était de
    /// `INFO_PER_SEC` par seconde civile ; c'est maintenant un débit à
    /// crédit, `burst(INFO_PER_SEC)` d'affilée.
    #[test]
    fn successful_requests_are_capped_per_second_and_counted() {
        let dir = std::env::temp_dir().join(format!("lingot-journal-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let j = Journal::default();
        j.start(Some(dir.clone()), Console::Off).unwrap();
        let at = 1_800_000_000_000_000;
        let n = u64::from(burst(INFO_PER_SEC)) + 500;
        for i in 0..n {
            let mut e = entry(Level::Info, "GET /a", 200, "");
            e.at = at + i as i64;
            j.send(e);
            if i % 4096 == 0 {
                j.flush();
            }
        }
        let mut w = entry(Level::Warn, "GET /a", 404, "no_route");
        w.at = at + n as i64;
        j.send(w);
        j.flush();
        assert_eq!(j.written.load(Ordering::Relaxed), u64::from(burst(INFO_PER_SEC)) + 1);
        assert_eq!(j.sampled_total(), 500);
        assert_eq!(j.dropped.load(Ordering::Relaxed), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Disque seul : le plafond se juge à la source, par seconde ; les
    /// avertissements passent toujours ; les ids en octets valent les ids
    /// en texte.
    #[test]
    fn the_source_admits_a_bounded_number_of_successes_per_second() {
        let dir = std::env::temp_dir().join(format!("lingot-journal-admit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let j = Journal::default();
        assert!(!j.admit(Level::Error, 0), "nothing is admitted before start");
        j.start(Some(dir.clone()), Console::Off).unwrap();
        // Changement délibéré (rapport n° 44) : le crédit, puis le débit.
        let t = 1_800_000_000_000_000;
        let admitted = (0..burst(INFO_PER_SEC) + 100)
            .filter(|i| j.admit(Level::Info, t + i64::from(*i)))
            .count();
        assert_eq!(admitted, burst(INFO_PER_SEC) as usize);
        assert_eq!(j.sampled_total(), 100);
        assert!(j.admit(Level::Warn, t + 5000));
        assert!(j.admit(Level::Info, t + 1_000_000), "a new second starts over");
        // Crédit reconstitué (deux minutes plus tard), puis un déluge
        // soutenu de 1 000 par seconde pendant 10 s : le crédit et le débit.
        let t = t + 120_000_000;
        let admitted = (0..10_000i64).filter(|i| j.admit(Level::Info, t + i * 1_000)).count();
        let want = (burst(INFO_PER_SEC) + 10 * INFO_PER_SEC) as usize;
        assert!(admitted.abs_diff(want) <= 1, "{admitted} for {want}");
        for id in [0u64, 1, 0xae88_6700_0000_1a8e, u64::MAX] {
            assert_eq!(std::str::from_utf8(&id_bytes(id)).unwrap(), id_hex(id));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn request_ids_are_distinct() {
        let j = Journal::default();
        let a = j.request_id();
        let b = j.request_id();
        assert_ne!(a, b);
        assert_eq!(id_hex(a).len(), 16);
        // Plusieurs fils, plusieurs blocs : aucun doublon.
        let mut all: Vec<u64> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..4)
                .map(|_| s.spawn(|| (0..3000).map(|_| j.request_id()).collect::<Vec<_>>()))
                .collect();
            hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        all.push(a);
        all.push(b);
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n);
        // Un autre journal dans le même fil ne reprend pas le bloc du premier
        // (changement délibéré du rapport n° 42 : le préfixe ne se lit plus
        // dans l'identifiant, il se retrouve en défaisant la permutation).
        let k = Journal::default();
        assert_eq!(k.unpermute(k.request_id()) >> 40, k.prefix >> 40);
    }

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lingot-journal-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// Rapport n° 42, défaut 1 : `since=1é` faisait paniquer `split_at` (et
    /// tomber le serveur, `panic = "abort"`) ; `99999999999999999d`
    /// débordait. Aucune entrée ne panique ; une valeur illisible est
    /// ignorée par la page et nommée pour `lingot logs`.
    #[test]
    fn parse_since_never_panics_and_never_overflows() {
        for s in [
            "1é",
            "é",
            "",
            "é1",
            "1ß",
            "１h",
            "99999999999999999d",
            "9223372036854775807s",
            "9223372036854775807d",
            "-1h",
            "0m",
            "1",
            "h",
            "+",
            "\u{0}",
            "1\u{10FFFF}",
        ] {
            assert_eq!(parse_since(s), None, "{s:?}");
        }
        assert_eq!(parse_since("15m"), Some(900_000_000));
        assert_eq!(parse_since("7d"), Some(7 * 86_400 * 1_000_000));
        let now = now_micros();
        for k in ["level", "kind", "route", "status", "since", "id", "q", "limit", "x"] {
            for v in ["1é", "é", "", "ẍẍ", "99999999999999999d", "\u{FFFD}", "x\u{301}x"] {
                let pairs = vec![(k.to_string(), v.to_string())];
                let _ = Filter::from_pairs(&pairs, now);
                let _ = Filter::invalid_pair(&pairs);
            }
        }
        let pairs = |p: &[(&str, &str)]| -> Vec<(String, String)> {
            p.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
        };
        assert_eq!(Filter::invalid_pair(&pairs(&[("since", "1é")])), Some("since"));
        assert_eq!(
            Filter::invalid_pair(&pairs(&[("since", "1h"), ("limit", "0")])),
            Some("limit")
        );
        assert_eq!(
            Filter::invalid_pair(&pairs(&[("level", "warn"), ("status", "5xx"), ("id", "ab")])),
            None
        );
        assert!(!status_matches("xxx", 500));
    }

    /// Rapport n° 42, défaut 2 : les avertissements de requête (404 d'un
    /// anonyme) ont leur propre plafond par seconde, compté ; les 5xx et
    /// les événements du serveur partent toujours.
    #[test]
    fn warnings_are_capped_per_second_and_counted() {
        let dir = tmp("warn");
        let j = Journal::default();
        j.start(Some(dir.clone()), Console::Off).unwrap();
        // Changement délibéré (rapport n° 44) : le crédit, puis le débit.
        let at = 1_800_000_000_000_000;
        let n = u64::from(burst(WARN_PER_SEC)) + 300;
        for i in 0..n {
            let mut e = entry(Level::Warn, "(no route)", 404, "no_route");
            e.at = at + i as i64;
            j.send(e);
            if i % 4096 == 0 {
                j.flush();
            }
        }
        let mut e = entry(Level::Error, "GET /a", 500, "internal");
        e.at = at + n as i64;
        j.send(e);
        let mut e = Entry::event(Level::Info, EntryKind::Server, "server", "started", "server started");
        e.at = at + n as i64;
        j.send(e);
        j.flush();
        assert_eq!(j.written.load(Ordering::Relaxed), u64::from(burst(WARN_PER_SEC)) + 2);
        assert_eq!(j.sampled_warn_total(), 300);
        assert_eq!(j.sampled_total(), 0);
        // À la source aussi, le crédit reconstitué.
        let t = at + 1_000_000 * i64::from(BURST_SECONDS);
        let admitted = (0..burst(WARN_PER_SEC) + 40)
            .filter(|i| j.admit(Level::Warn, t + i64::from(*i)))
            .count();
        assert_eq!(admitted, burst(WARN_PER_SEC) as usize);
        assert_eq!(j.sampled_warn_total(), 340);
        assert!(j.admit(Level::Error, t + 1), "errors always pass");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn counters() -> Counters {
        Counters {
            sampled_job: Arc::default(),
            written: Arc::default(),
            skipped: Arc::new([]),
        }
    }

    /// Rapport n° 42, défaut 2 : la part réservée. Un déluge de requêtes
    /// fait tourner le journal des requêtes jusqu'à sa borne ; le
    /// démarrage, le ticket échangé, l'alerte et la 5xx restent.
    #[test]
    fn server_events_survive_a_flood_of_requests() {
        let dir = tmp("flood");
        let mut d = Disk {
            journal: Segments::open_kind(&dir, JOURNAL, 2_000, 8, MAX_AGE).unwrap(),
            events: Segments::open_kind(&dir, EVENTS, 1_000, 4, EVENTS_MAX_AGE).unwrap(),
        };
        let c = counters();
        let mut caps = Caps::default();
        let at = 1_800_000_000_000_000;
        let mut put = |e: &Entry, d: &mut Disk| {
            if let Some(dest) = caps.dest(e, &c) {
                let mut line = String::new();
                json_line(e, &mut line);
                d.write(dest, line.as_bytes()).unwrap();
            }
        };
        for code in ["started", "ticket_redeemed", "p95"] {
            let mut e = Entry::event(Level::Info, EntryKind::Server, "server", code, "event");
            e.at = at;
            put(&e, &mut d);
        }
        let mut five = entry(Level::Error, "GET /a", 500, "internal");
        five.at = at;
        put(&five, &mut d);
        // Le déluge : vingt secondes de 404 et de requêtes réussies.
        for i in 0..20_000i64 {
            let lvl = if i % 2 == 0 { Level::Warn } else { Level::Info };
            let mut e = entry(lvl, "(no route)", 404, "");
            e.at = at + 1_000 * i;
            put(&e, &mut d);
        }
        d.flush();
        assert!(segments(&dir).len() <= 8, "the request journal stays bounded");
        assert!(disk_bytes(&dir) <= 8 * 2_000 + 4 * 1_000);
        let f = Filter {
            kind: Some(EntryKind::Server),
            ..Filter::default()
        };
        let codes: Vec<String> = query(&dir, &f).into_iter().map(|e| e.code).collect();
        for code in ["started", "ticket_redeemed", "p95"] {
            assert!(codes.iter().any(|c| c == code), "{code} lost: {codes:?}");
        }
        let f = Filter {
            status: "5xx".into(),
            ..Filter::default()
        };
        assert_eq!(query(&dir, &f).len(), 1, "the 5xx is kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Au plus `ERRORS_TO_EVENTS_PER_MIN` 5xx par minute dans la part
    /// réservée ; les suivantes vont au journal des requêtes (toujours
    /// écrites).
    #[test]
    fn errors_go_to_the_reserved_part_within_a_per_minute_cap() {
        let c = counters();
        let mut caps = Caps::default();
        let mut e = entry(Level::Error, "GET /a", 500, "internal");
        e.at = 1_800_000_000_000_000;
        let dests: Vec<_> = (0..10).map(|_| caps.dest(&e, &c)).collect();
        let reserved = dests.iter().filter(|d| **d == Some(Dest::Events)).count();
        assert_eq!(reserved, ERRORS_TO_EVENTS_PER_MIN as usize);
        assert!(dests.iter().all(Option::is_some), "a 5xx is always written");
        e.at += 60_000_000;
        assert_eq!(caps.dest(&e, &c), Some(Dest::Events), "a new minute");
        let j = Entry::event(Level::Error, EntryKind::Job, "effect x", "failed", "");
        assert_eq!(caps.dest(&j, &c), Some(Dest::Journal));
    }

    /// Rapport n° 42, défaut 3 : des redémarrages en boucle ne suppriment
    /// plus l'historique ; le dernier segment est repris, et une dernière
    /// ligne coupée est close.
    #[test]
    fn restarts_do_not_erase_the_journal() {
        let dir = tmp("restarts");
        create_dir(&dir).unwrap();
        let t = now_micros() - 3_600_000_000;
        let mut old = Vec::new();
        for i in 0..7i64 {
            let p = dir.join(segment_name(JOURNAL, t + i));
            std::fs::write(&p, b"{\"ts\":1}\n").unwrap();
            old.push(p);
        }
        // La dernière ligne du dernier segment est coupée (arrêt brutal).
        std::fs::write(old.last().unwrap(), b"{\"ts\":1}\n{\"ts\":").unwrap();
        for _ in 0..20 {
            let mut s = Segments::open(&dir).unwrap();
            s.write(b"{\"ts\":2}\n").unwrap();
            s.flush().unwrap();
        }
        for p in &old {
            assert!(p.exists(), "{} was removed", p.display());
        }
        assert_eq!(segments(&dir).len(), 7, "the last segment is reused");
        let last = std::fs::read_to_string(old.last().unwrap()).unwrap();
        assert!(last.starts_with("{\"ts\":1}\n{\"ts\":\n{\"ts\":2}\n"), "{last}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Rapport n° 42, défaut 7 : un octet invalide ne cache plus que sa
    /// ligne, comptée ; une recherche s'arrête à son échéance.
    #[test]
    fn an_invalid_byte_hides_only_its_line() {
        let dir = tmp("utf8");
        let j = Journal::default();
        j.start(Some(dir.clone()), Console::Off).unwrap();
        for _ in 0..3 {
            j.send(entry(Level::Info, "GET /café", 200, ""));
        }
        j.flush();
        let seg = segments(&dir).pop().unwrap();
        let mut f = std::fs::OpenOptions::new().append(true).open(&seg).unwrap();
        f.write_all(b"{\"ts\":1,\"route\":\"GET /caf\xc3\n").unwrap();
        let mut good = String::new();
        json_line(&entry(Level::Info, "GET /après", 200, ""), &mut good);
        f.write_all(good.as_bytes()).unwrap();
        drop(f);
        let r = search(&dir, &Filter::default(), None);
        assert_eq!(r.found.len(), 4, "{r:?}");
        assert_eq!(r.unreadable, 1);
        assert!(!r.truncated);
        let late = search(&dir, &Filter::default(), Some(Instant::now()));
        assert!(late.truncated && late.found.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Rapport n° 42, défaut 8 : la ligne console porte la route déclarée,
    /// jamais le chemin demandé.
    #[test]
    fn the_console_line_carries_the_declared_route() {
        let mut out = Vec::new();
        text_line(&entry(Level::Warn, "GET /reset/{token}", 404, "no_route"), &mut out);
        let line = String::from_utf8(out).unwrap();
        assert!(
            line.contains(" GET /reset/{token} 404 total_us=1200 exec_us=300"),
            "{line}"
        );
        let mut out = Vec::new();
        text_line(&entry(Level::Info, "(no route)", 404, ""), &mut out);
        assert!(String::from_utf8(out).unwrap().contains(" GET (no route) 404 "));
    }

    /// Rapport n° 42, défaut 6 : l'identifiant ne trahit plus le volume.
    /// Permutation à clé, bijective ; deux identifiants qui se suivent ne
    /// partagent ni préfixe ni écart constant.
    #[test]
    fn request_ids_are_a_keyed_permutation() {
        let j = Journal::default();
        for x in [0u64, 1, 2, 0xffff_ffff, 1 << 40, u64::MAX, 0x1234_5678_9abc_def0] {
            assert_eq!(j.unpermute(j.permute(x)), x);
        }
        let ids: Vec<u64> = (0..2000).map(|_| j.request_id()).collect();
        let same_prefix = ids.windows(2).filter(|w| w[0] >> 40 == w[1] >> 40).count();
        assert!(same_prefix < 10, "{same_prefix} neighbours share their top 24 bits");
        let rising = ids.windows(2).filter(|w| w[1] > w[0]).count();
        assert!((600..1400).contains(&rising), "{rising}");
        let gaps: std::collections::HashSet<u64> = ids.windows(2).map(|w| w[1].wrapping_sub(w[0])).collect();
        assert!(gaps.len() > 1900, "gaps tell the volume");
        // La clé du serveur fixe la permutation.
        let (mut a, mut b) = (Journal::default(), Journal::default());
        a.set_key(&[3u8; 32]);
        b.set_key(&[3u8; 32]);
        assert_eq!(a.permute(42), b.permute(42));
        b.set_key(&[4u8; 32]);
        assert_ne!(a.permute(42), b.permute(42));
    }

    /// Rapport n° 44, B1 : un compte ordinaire écrivait 100 000 lignes 503
    /// `busy` en une seconde (les erreurs passaient toujours). Un refus de
    /// charge est un avertissement ; les 5xx ont leur propre plafond, à la
    /// source comme au fil d'écriture, le surplus compté ; la part
    /// réservée garde son échantillon ; les événements du serveur passent.
    #[test]
    fn load_refusals_and_errors_are_capped_per_second() {
        assert_eq!(request_level(503, Some("busy")), Level::Warn);
        assert_eq!(request_level(429, Some("too_many_requests")), Level::Warn);
        assert_eq!(request_level(500, Some("internal")), Level::Error);
        assert_eq!(request_level(404, Some("no_route")), Level::Warn);
        assert_eq!(request_level(200, None), Level::Info);
        let dir = tmp("errcap");
        let j = Journal::default();
        j.start(Some(dir.clone()), Console::Off).unwrap();
        // 100 000 refus en une seconde, comme au rapport : le crédit des
        // erreurs, puis rien.
        let at = 1_800_000_000_000_000;
        for i in 0..100_000i64 {
            let mut e = entry(Level::Error, "POST /_action/attach", 500, "internal");
            e.at = at + i / 100;
            j.send(e);
            if i % 4096 == 0 {
                j.flush();
            }
        }
        let mut e = Entry::event(Level::Info, EntryKind::Server, "server", "started", "server started");
        e.at = at + 1_000_000;
        j.send(e);
        j.flush();
        let cap = u64::from(burst(ERROR_PER_SEC));
        assert_eq!(
            j.written.load(Ordering::Relaxed),
            cap + 1,
            "the credit, and the server event"
        );
        assert_eq!(j.sampled_error_total(), 100_000 - cap);
        let f = Filter {
            status: "5xx".into(),
            limit: 1_000,
            ..Filter::default()
        };
        let found = query(&dir, &f);
        assert_eq!(found.len() as u64, cap);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Rapport n° 44, B3 : le plafond des requêtes réussies (2 000 par
    /// seconde, ≈ 450 Kio/s) faisait tourner 128 Mio en 5 minutes sous des
    /// `GET` anonymes. Le calcul, sur des lignes longues (route de 48
    /// caractères, compte, code d'échec, durées de 7 chiffres) : toutes les
    /// classes saturées ensemble, plus de 3 heures ; un flot anonyme de
    /// `GET` seul, plus de 7 heures ; un flot de 404 seul, plus de 12.
    #[test]
    fn the_journal_lasts_hours_under_a_sustained_flood() {
        let route = "GET /notebooks/{notebook_id}/pages/{page_id}/x";
        let len = |level: Level, kind: EntryKind, status: u16, code: &str| {
            let mut e = entry(level, route, status, code);
            e.kind = kind;
            e.id = u64::MAX;
            e.user = Some(9_999_999_999);
            (e.total_us, e.exec_us) = (9_999_999, 9_999_999);
            let mut line = String::new();
            json_line(&e, &mut line);
            line.len() as u64
        };
        // Le crédit d'une minute ne compte qu'une fois : il se reconstitue
        // seulement sous le débit.
        let info = len(Level::Info, EntryKind::Request, 200, "");
        let warn = len(Level::Warn, EntryKind::Request, 404, "title_must_not_be_empty");
        let error = len(Level::Error, EntryKind::Request, 503, "internal");
        let job = len(Level::Error, EntryKind::Job, 0, "status_503_from_webhook");
        let per_sec = u64::from(INFO_PER_SEC) * info
            + u64::from(WARN_PER_SEC) * warn
            + u64::from(ERROR_PER_SEC) * error
            + u64::from(JOB_PER_SEC) * job;
        let budget = SEGMENTS_MAX as u64 * SEGMENT_BYTES;
        let hours = |bps: u64| budget / bps / 3_600;
        eprintln!(
            "lines: info {info} B, warn {warn} B, error {error} B, job {job} B; saturated {per_sec} B/s, {} min; GET flood {} min; 404 flood {} min",
            budget / per_sec / 60,
            budget / (u64::from(INFO_PER_SEC) * info) / 60,
            budget / (u64::from(WARN_PER_SEC) * warn) / 60
        );
        assert!(hours(per_sec) >= 3, "all classes: {per_sec} B/s, {} h", hours(per_sec));
        assert!(
            hours(u64::from(INFO_PER_SEC) * info) >= 7,
            "anonymous GET: {info} B per line"
        );
        assert!(hours(u64::from(WARN_PER_SEC) * warn) >= 12, "404: {warn} B per line");
    }

    /// Rapport n° 44, B2 : la console écrivait chaque requête (7 Mo/s sous
    /// un déluge anonyme, et journald efface alors l'hôte entier). Elle suit
    /// les plafonds du disque, et dit combien de lignes manquent, en une
    /// ligne au plus par seconde.
    #[test]
    fn the_console_has_the_same_caps_and_says_what_it_dropped() {
        #[derive(Clone, Default)]
        struct Shared(Arc<std::sync::Mutex<Vec<u8>>>);
        impl std::io::Write for Shared {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        for console in [Console::Text, Console::Json] {
            let j = Journal::default();
            let out = Shared::default();
            j.start_to(None, console, out.clone()).unwrap();
            let at = 1_800_000_000_000_000;
            let n = 10_000i64;
            for i in 0..n {
                let (lvl, status) = if i % 2 == 0 {
                    (Level::Info, 200)
                } else {
                    (Level::Warn, 404)
                };
                let mut e = entry(lvl, "GET /login", status, "");
                e.at = at + i;
                j.send(e);
                if i % 4096 == 0 {
                    j.flush();
                }
            }
            j.flush();
            let text = String::from_utf8(out.0.lock().unwrap().clone()).unwrap();
            let lines: Vec<&str> = text.lines().filter(|l| !l.contains("not written")).collect();
            let shown = (burst(INFO_PER_SEC) + burst(WARN_PER_SEC)) as usize;
            assert_eq!(lines.len(), shown, "{console:?}");
            let told: u64 = text
                .lines()
                .filter_map(|l| {
                    l.split(" log line(s) not written")
                        .next()?
                        .rsplit(['"', ' '])
                        .next()?
                        .parse::<u64>()
                        .ok()
                })
                .sum();
            assert_eq!(told, n as u64 - shown as u64, "{console:?}: {text:.300}");
            if console == Console::Json {
                assert!(text.contains("\"code\":\"lines_not_written\""));
            }
        }
    }

    /// Rapport n° 44, B2 : à la source aussi, que la console écrive ou
    /// non (avant, la console désactivait le plafond de la source).
    #[test]
    fn the_source_caps_hold_with_a_console() {
        let j = Journal::default();
        j.start(None, Console::Text).unwrap();
        let t = 1_800_000_000_000_000;
        let admitted = (0..burst(INFO_PER_SEC) + 50)
            .filter(|i| j.admit(Level::Info, t + i64::from(*i)))
            .count();
        assert_eq!(admitted, burst(INFO_PER_SEC) as usize);
        assert_eq!(j.sampled_total(), 50);
    }
}

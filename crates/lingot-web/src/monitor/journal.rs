//! Journal structuré et consultable (8 décembre 2026).
//!
//! Une entrée par requête (identifiant, route déclarée, méthode, statut,
//! durées, compte en identifiant seulement, code d'erreur), par événement
//! des travaux de fond (appels sortants, travaux par lots, planifiés) et par
//! événement du serveur (démarrage, arrêt, migration, rechargement, alerte).
//! Jamais d'URL brute, de paramètre, de corps, de cookie, de valeur de
//! ligne ni de secret.
//!
//! La requête ne fait que remettre l'entrée à une file bornée
//! (`QUEUE` entrées, `try_send`) : un fil à part (`lingot-log`) formate et
//! écrit. File pleine : l'entrée est perdue et comptée (`dropped`).
//!
//! Disque : `<dossier>/.<fichier>.logs/journal-<instant>.jsonl`, une ligne
//! JSON par entrée, dossier `0700`, fichiers `0600`. Un segment neuf à
//! chaque démarrage et tous les `SEGMENT_BYTES` ; `SEGMENTS_MAX` segments
//! gardés au plus (128 Mio) et aucun de plus de `MAX_AGE` (7 jours). Les
//! requêtes réussies ou refusées sans erreur (niveau `info`) sont écrites à
//! `INFO_PER_SEC` par seconde au plus ; au-delà elles sont comptées
//! (`sampled`) mais pas écrites. Avertissements et erreurs le sont toujours.
//!
//! Console (`LINGOT_LOG`) : la ligne texte d'avant pour chaque requête
//! (défaut de `lingot serve`), `json` pour les mêmes lignes JSON que le
//! disque (requêtes, travaux, serveur), `off` pour rien.

use lingot_store::value::{ColType, Value, now_micros, write_text};
use lingot_syntax::diag::json_str;
use std::cell::Cell;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

pub const SEGMENT_BYTES: u64 = 16 << 20;
pub const SEGMENTS_MAX: usize = 8;
pub const MAX_AGE: Duration = Duration::from_secs(7 * 86_400);
pub const QUEUE: usize = 16_384;
pub const INFO_PER_SEC: u32 = 2_000;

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
    pub user: Option<u64>,
    pub code: String,
    /// Phrase fixe d'un événement (jamais une valeur).
    pub msg: String,
    /// Console texte seulement (format d'avant) : le chemin de la requête,
    /// sans chaîne de requête. Jamais écrit sur disque.
    pub path: String,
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
            user: None,
            code: code.to_string(),
            msg: msg.to_string(),
            path: String::new(),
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

pub struct Journal {
    tx: OnceLock<SyncSender<Msg>>,
    /// Entrées perdues, file pleine.
    pub dropped: AtomicU64,
    /// Requêtes `info` non écrites sur disque (au-delà de `INFO_PER_SEC`).
    pub sampled: Arc<AtomicU64>,
    /// Entrées écrites sur disque.
    pub written: Arc<AtomicU64>,
    next: AtomicU64,
    prefix: u64,
    dir: OnceLock<PathBuf>,
    /// Le disque seul écrit les requêtes : le plafond se juge à la source.
    disk_only: AtomicBool,
    /// Seconde courante (bits hauts) et requêtes réussies admises pendant
    /// elle (`WINDOW_BITS` bits bas).
    window: AtomicU64,
    /// Requêtes réussies écartées à la source, par bande de fils.
    skipped: Box<[Padded]>,
}

/// Un compteur seul sur sa ligne de cache.
#[repr(align(128))]
#[derive(Default)]
struct Padded(AtomicU64);

const WINDOW_BITS: u32 = 24;

impl Default for Journal {
    fn default() -> Self {
        let r = lingot_exec::auth::random_bytes::<3>();
        Journal {
            tx: OnceLock::new(),
            dropped: AtomicU64::new(0),
            sampled: Arc::default(),
            written: Arc::default(),
            next: AtomicU64::new(1),
            prefix: (u64::from(r[0]) << 16 | u64::from(r[1]) << 8 | u64::from(r[2])) << 40,
            dir: OnceLock::new(),
            disk_only: AtomicBool::new(false),
            window: AtomicU64::new(0),
            skipped: (0..super::STRIPES).map(|_| Padded::default()).collect(),
        }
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

impl Journal {
    /// Un identifiant de requête neuf : 24 bits tirés au démarrage, puis un
    /// compteur. Unique dans un processus, et presque sûrement d'un
    /// démarrage à l'autre.
    /// Un identifiant neuf. Chaque fil prend les numéros par blocs de 1 024
    /// (un seul compteur partagé coûtait plus que tout le reste du relevé
    /// sous des requêtes simultanées) : uniques, pas dans l'ordre du temps.
    pub fn request_id(&self) -> u64 {
        const BLOCK: u64 = 1024;
        thread_local! {
            /// (préfixe du journal, prochain numéro, fin du bloc).
            static IDS: Cell<(u64, u64, u64)> = const { Cell::new((0, 0, 0)) };
        }
        IDS.with(|c| {
            let (prefix, mut n, mut end) = c.get();
            if prefix != self.prefix || n >= end {
                n = self.next.fetch_add(BLOCK, Ordering::Relaxed);
                end = n + BLOCK;
            }
            c.set((self.prefix, n + 1, end));
            self.prefix | (n & ((1 << 40) - 1))
        })
    }

    /// L'entrée d'une requête de ce niveau part-elle ? Quand seul le disque
    /// écrit les requêtes, au-delà de `INFO_PER_SEC` requêtes réussies dans
    /// la même seconde, les suivantes sont écartées ici, avant d'être mises
    /// en forme (comptées dans `sampled_total`). Avertissements et erreurs
    /// partent toujours.
    pub fn admit(&self, level: Level, now: i64) -> bool {
        if !self.active() {
            return false;
        }
        if level != Level::Info || !self.disk_only.load(Ordering::Relaxed) {
            return true;
        }
        let second = now.div_euclid(1_000_000) as u64;
        let w = self.window.load(Ordering::Relaxed);
        if w >> WINDOW_BITS == second {
            if w & ((1 << WINDOW_BITS) - 1) >= u64::from(INFO_PER_SEC) {
                self.skipped[super::stripe()].0.fetch_add(1, Ordering::Relaxed);
                return false;
            }
            self.window.fetch_add(1, Ordering::Relaxed);
            return true;
        }
        // Seconde neuve : un seul fil la remet à zéro, les autres comptent.
        if self
            .window
            .compare_exchange(w, second << WINDOW_BITS | 1, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
        {
            self.window.fetch_add(1, Ordering::Relaxed);
        }
        true
    }

    /// Requêtes réussies non écrites : écartées à la source et par le fil
    /// d'écriture.
    pub fn sampled_total(&self) -> u64 {
        self.sampled.load(Ordering::Relaxed) + self.skipped.iter().map(|p| p.0.load(Ordering::Relaxed)).sum::<u64>()
    }

    /// Le journal écrit-il quelque part ?
    pub fn active(&self) -> bool {
        self.tx.get().is_some()
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.get().map(PathBuf::as_path)
    }

    /// Remet une entrée au fil du journal, sans attendre.
    pub fn send(&self, e: Entry) {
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
        if dir.is_none() && console == Console::Off {
            return Ok(());
        }
        self.disk_only
            .store(dir.is_some() && console == Console::Off, Ordering::Relaxed);
        let disk = match dir {
            Some(d) => {
                let seg = Segments::open(&d).map_err(|e| format!("cannot open the journal `{}`: {e}", d.display()))?;
                let _ = self.dir.set(d);
                Some(seg)
            }
            None => None,
        };
        let (tx, rx) = mpsc::sync_channel::<Msg>(QUEUE);
        let sampled = self.sampled.clone();
        let written = self.written.clone();
        std::thread::Builder::new()
            .name("lingot-log".into())
            .spawn(move || run(rx, disk, console, &sampled, &written))
            .map_err(|e| format!("cannot start the journal thread: {e}"))?;
        let _ = self.tx.set(tx);
        Ok(())
    }
}

fn run(
    rx: mpsc::Receiver<Msg>,
    mut disk: Option<Segments>,
    console: Console,
    sampled: &AtomicU64,
    written: &AtomicU64,
) {
    let mut out = std::io::BufWriter::with_capacity(64 * 1024, std::io::stdout());
    let mut line = String::with_capacity(512);
    // Requêtes `info` écrites pendant la seconde en cours.
    let (mut second, mut in_second) = (0i64, 0u32);
    let mut last_prune = now_micros();
    let mut last_flush = now_micros();
    loop {
        // Sous un trafic continu, la file ne se tait jamais : le tampon se
        // vide quand même chaque seconde, et le ménage se fait chaque minute.
        let now = now_micros();
        if now - last_flush > 1_000_000 {
            last_flush = now;
            let _ = out.flush();
            if let Some(d) = disk.as_mut() {
                let _ = d.flush();
                if now - last_prune > 60_000_000 {
                    last_prune = now;
                    prune(&d.dir, None);
                }
            }
        }
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(Msg::Entry(e)) => {
                // Le plafond des requêtes réussies se juge avant de mettre la
                // ligne en forme : au-delà, rien n'est calculé pour le disque.
                let mut to_disk = disk.is_some();
                if to_disk {
                    let s = e.at.div_euclid(1_000_000);
                    if s != second {
                        (second, in_second) = (s, 0);
                    }
                    if e.kind == EntryKind::Request && e.level == Level::Info {
                        if in_second >= INFO_PER_SEC {
                            sampled.fetch_add(1, Ordering::Relaxed);
                            to_disk = false;
                        } else {
                            in_second += 1;
                        }
                    }
                }
                if console == Console::Text && e.kind == EntryKind::Request {
                    text_line(&e, &mut out);
                }
                if !to_disk && console != Console::Json {
                    continue;
                }
                line.clear();
                json_line(&e, &mut line);
                if console == Console::Json {
                    let _ = out.write_all(line.as_bytes());
                }
                if to_disk
                    && let Some(d) = disk.as_mut()
                    && d.write(line.as_bytes()).is_ok()
                {
                    written.fetch_add(1, Ordering::Relaxed);
                }
            }
            Ok(Msg::Flush(ack)) => {
                let _ = out.flush();
                if let Some(d) = disk.as_mut() {
                    let _ = d.flush();
                }
                let _ = ack.send(());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                last_flush = 0;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let _ = out.flush();
    if let Some(d) = disk.as_mut() {
        let _ = d.flush();
    }
}

/// La ligne texte d'avant le journal (`LINGOT_LOG`), inchangée.
fn text_line(e: &Entry, out: &mut impl std::io::Write) {
    let mut ts = String::new();
    write_text(&Value::Ts(e.at), ColType::Timestamp, &[], &mut ts);
    let _ = write!(
        out,
        "{ts} {} {} {} total_us={} exec_us={}",
        e.method, e.path, e.status, e.total_us, e.exec_us
    );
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

/// Segment en cours d'écriture.
struct Segments {
    dir: PathBuf,
    file: std::io::BufWriter<std::fs::File>,
    bytes: u64,
    /// Taille d'un segment (`SEGMENT_BYTES` ; plus petite dans les tests).
    limit: u64,
}

fn segment_name(at: i64) -> String {
    format!("journal-{at:020}.jsonl")
}

/// Instant de début d'un segment, lu dans son nom.
fn segment_start(p: &Path) -> Option<i64> {
    p.file_name()?
        .to_str()?
        .strip_prefix("journal-")?
        .strip_suffix(".jsonl")?
        .parse()
        .ok()
}

/// Les segments d'un dossier, du plus ancien au plus récent.
pub fn segments(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<(i64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter_map(|p| Some((segment_start(&p)?, p)))
        .collect();
    v.sort();
    v.into_iter().map(|(_, p)| p).collect()
}

/// Retire les segments en trop (`SEGMENTS_MAX`, le plus ancien d'abord) et
/// ceux de plus de `MAX_AGE`. `keep` : le segment en cours, jamais retiré.
fn prune(dir: &Path, keep: Option<&Path>) {
    let all = segments(dir);
    let over = all.len().saturating_sub(SEGMENTS_MAX);
    let old = now_micros() - MAX_AGE.as_micros() as i64;
    for (i, p) in all.iter().enumerate() {
        if Some(p.as_path()) == keep {
            continue;
        }
        // Un segment est périmé quand le suivant a commencé avant la limite :
        // sa dernière entrée est plus vieille que lui.
        let next_start = all.get(i + 1).and_then(|n| segment_start(n));
        if i < over || next_start.is_some_and(|s| s < old) {
            let _ = std::fs::remove_file(p);
        }
    }
}

impl Segments {
    fn open(dir: &Path) -> std::io::Result<Segments> {
        let mut b = std::fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(dir)?;
        let (file, path) = new_file(dir)?;
        prune(dir, Some(&path));
        Ok(Segments {
            dir: dir.to_path_buf(),
            file: std::io::BufWriter::with_capacity(64 * 1024, file),
            bytes: 0,
            limit: SEGMENT_BYTES,
        })
    }

    fn write(&mut self, line: &[u8]) -> std::io::Result<()> {
        if self.bytes + line.len() as u64 > self.limit {
            self.file.flush()?;
            let (file, path) = new_file(&self.dir)?;
            self.file = std::io::BufWriter::with_capacity(64 * 1024, file);
            self.bytes = 0;
            prune(&self.dir, Some(&path));
        }
        self.file.write_all(line)?;
        self.bytes += line.len() as u64;
        Ok(())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

fn new_file(dir: &Path) -> std::io::Result<(std::fs::File, PathBuf)> {
    let mut at = now_micros();
    loop {
        let path = dir.join(segment_name(at));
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

/// Lit une durée relative : `15m`, `1h`, `24h`, `7d`, `30s`.
pub fn parse_since(s: &str) -> Option<i64> {
    let (n, unit) = s.split_at(s.len().checked_sub(1)?);
    let n: i64 = n.parse().ok().filter(|n| *n > 0)?;
    let secs = match unit {
        "s" => n,
        "m" => n * 60,
        "h" => n * 3600,
        "d" => n * 86_400,
        _ => return None,
    };
    Some(secs.saturating_mul(1_000_000))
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
                "status" if v.len() <= 3 && v.bytes().all(|b| b.is_ascii_digit() || b == b'x') => {
                    f.status = v.to_string()
                }
                "since" => f.since = parse_since(v).map(|d| now - d),
                "id" if v.len() <= 16 && v.bytes().all(|b| b.is_ascii_hexdigit()) => f.id = v.to_ascii_lowercase(),
                "q" => f.q = v.chars().take(200).collect::<String>().to_lowercase(),
                "limit" => f.limit = v.parse().unwrap_or(200).clamp(1, 1000),
                _ => {}
            }
        }
        f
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
        [c, b'x', b'x'] => status / 100 == u16::from(c - b'0'),
        _ => want.parse::<u16>().is_ok_and(|w| w == status),
    }
}

/// Cherche dans le journal, du plus récent au plus ancien ; rend au plus
/// `f.limit` entrées, la plus récente d'abord.
pub fn query(dir: &Path, f: &Filter) -> Vec<Found> {
    let mut out = Vec::new();
    let all = segments(dir);
    for (i, p) in all.iter().enumerate().rev() {
        // Tout ce segment est plus récent que `until` : on passe.
        if let (Some(u), Some(start)) = (f.until, segment_start(p))
            && start > u
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(p) else { continue };
        for line in text.lines().rev() {
            if let Some(e) = f.accept(line) {
                out.push(e);
                if out.len() >= f.limit {
                    return out;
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
    out
}

/// Taille totale du journal sur disque, en octets.
pub fn disk_bytes(dir: &Path) -> u64 {
    segments(dir)
        .iter()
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
            user: Some(12),
            code: code.into(),
            msg: String::new(),
            path: "/items/42?secret=1".into(),
        }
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

    /// Au-delà de `INFO_PER_SEC` requêtes réussies dans la même seconde, les
    /// suivantes sont comptées sans être écrites ; un avertissement passe
    /// toujours.
    #[test]
    fn successful_requests_are_capped_per_second_and_counted() {
        let dir = std::env::temp_dir().join(format!("lingot-journal-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let j = Journal::default();
        j.start(Some(dir.clone()), Console::Off).unwrap();
        let at = 1_800_000_000_000_000;
        let n = INFO_PER_SEC as u64 + 500;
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
        assert_eq!(j.written.load(Ordering::Relaxed), INFO_PER_SEC as u64 + 1);
        assert_eq!(j.sampled.load(Ordering::Relaxed), 500);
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
        let t = 1_800_000_000_000_000;
        let admitted = (0..INFO_PER_SEC + 100)
            .filter(|i| j.admit(Level::Info, t + i64::from(*i)))
            .count();
        assert_eq!(admitted, INFO_PER_SEC as usize);
        assert_eq!(j.sampled_total(), 100);
        assert!(j.admit(Level::Warn, t + 5000));
        assert!(j.admit(Level::Info, t + 1_000_000), "a new second starts over");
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
        // Un autre journal dans le même fil ne reprend pas le bloc du premier.
        let k = Journal::default();
        assert_eq!(k.request_id() >> 40, k.prefix >> 40);
    }
}

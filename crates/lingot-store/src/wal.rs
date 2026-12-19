//! Journal d'écriture en tête (19 décembre 2026, issue #28).
//!
//! Une validation redb durable écrit chaque page touchée, éparse dans le
//! fichier, puis attend le `fsync` : 2 à 3 ms sur le disque de mesure, avec
//! des pics de 10 à 80 ms. Un ajout séquentiel suivi d'un `fsync` coûte
//! 0,6 ms. Le journal fait donc ceci :
//!
//! - chaque transaction se valide dans redb **sans** `fsync`, puis ses
//!   écritures (clé, valeur, par arbre) s'ajoutent au fichier `<base>.wal`,
//!   et c'est ce fichier qui reçoit le `fsync` avant la réponse ;
//! - de temps en temps, un **point de reprise** valide redb avec `fsync` et
//!   tire un nouvel identifiant de journal, rangé dans `meta` (`wal:id`) par
//!   la même validation : les entrées d'avant ne comptent plus, le fichier
//!   se réécrit depuis le début ;
//! - à l'ouverture, les entrées qui portent l'identifiant rangé dans la base
//!   sont rejouées, dans l'ordre, puis un point de reprise est posé.
//!
//! Rejouer est sûr même si la base contient déjà une partie des entrées :
//! chaque entrée pose ou retire des clés entières, et après une suite
//! d'écritures la valeur d'une clé est la dernière écrite, quel que soit
//! l'état de départ parmi les états intermédiaires de la suite.
//!
//! Le fichier est rempli de zéros à sa création, une fois : un `fdatasync`
//! sur une place déjà écrite n'a pas de métadonnée à faire durer (le
//! `fallocate` seul laisserait des étendues « non écrites », que le système
//! convertit en journalisant).
//!
//! Format d'une entrée, petit-boutiste : longueur `u32` de la charge,
//! empreinte `u64` (SHA-256 tronqué de l'identifiant, du rang et de la
//! charge), identifiant `u64`, rang `u64` (0, 1, 2… depuis le point de
//! reprise), charge. La lecture s'arrête à la première entrée de longueur
//! nulle, d'empreinte fausse, d'un autre identifiant ou d'un autre rang :
//! une entrée à moitié écrite ou laissée d'un journal précédent ne passe
//! jamais.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// Clé de l'identifiant du journal dans l'arbre `meta`.
pub const KEY_WAL: &[u8] = b"wal:id";

/// Taille maximale du fichier.
pub const CAPACITY: u64 = 16 << 20;

/// Taille à la création, remplie de zéros. Le fichier grandit ensuite par
/// doublement jusqu'à `CAPACITY`, chaque pas rempli de zéros et synchronisé
/// avec ses métadonnées : une entrée écrite dans l'espace déjà alloué ne
/// paie que `fdatasync`. Une petite application n'occupe que 1 Mio, et un
/// volume plein (tmpfs de quelques Mio) n'empêche pas le démarrage : un pas
/// refusé renvoie l'entrée au point de reprise, qui la rend durable.
pub const INITIAL: u64 = 1 << 20;

/// Sous cette place libre à côté de la base, le journal s'efface : chaque
/// validation redevient durable, comme avant lui. Une base validée sans
/// `fsync` doit être réparée par redb après un arrêt brutal, et cette
/// réparation écrit : sur un volume qui se remplit, le serveur arrêté
/// brutalement ne redémarrait plus (rapport n° 75). Validée durablement, la
/// base reste propre et redémarre même sur un volume plein.
pub const LOW_SPACE: u64 = 64 << 20;

/// La place libre n'est relue qu'à cet intervalle.
const SPACE_CHECK: std::time::Duration = std::time::Duration::from_millis(500);

/// Au-delà, les écritures d'une transaction ne vont pas au journal : elle se
/// valide avec `fsync` et pose un point de reprise (import, gros lot).
pub const MAX_RECORD: usize = 4 << 20;

/// Point de reprise quand le journal dépasse ceci…
pub const CHECKPOINT_BYTES: u64 = 8 << 20;
/// … ou ce nombre d'entrées…
pub const CHECKPOINT_RECORDS: u64 = 20_000;
/// … ou quand le dernier point de reprise a cet âge et qu'une entrée attend.
pub const CHECKPOINT_AGE: std::time::Duration = std::time::Duration::from_secs(5);

const HEADER: usize = 4 + 8 + 8 + 8;

const OP_PUT: u8 = 1;
const OP_DEL: u8 = 2;
const OP_CLEAR: u8 = 3;

/// Le fichier du journal de la base `data`.
pub fn path_of(data: &Path) -> PathBuf {
    let mut s = data.as_os_str().to_os_string();
    s.push(".wal");
    PathBuf::from(s)
}

/// Les écritures d'une transaction, dans leur ordre. `None` une fois la
/// limite (`MAX_RECORD`) passée : la transaction se validera durablement.
#[derive(Default)]
pub struct Log {
    buf: Vec<u8>,
    over: bool,
}

impl Log {
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty() && !self.over
    }

    /// La limite est passée : rien de ce journal ne sera écrit.
    pub fn overflowed(&self) -> bool {
        self.over
    }

    fn op(&mut self, op: u8, tree: &str, key: &[u8], val: Option<&[u8]>) {
        if self.over {
            return;
        }
        let need = 1 + 2 + tree.len() + 4 + key.len() + val.map_or(0, |v| 4 + v.len());
        if self.buf.len() + need > MAX_RECORD || tree.len() > u16::MAX as usize {
            self.over = true;
            self.buf = Vec::new();
            return;
        }
        self.buf.push(op);
        self.buf.extend_from_slice(&(tree.len() as u16).to_le_bytes());
        self.buf.extend_from_slice(tree.as_bytes());
        if op == OP_CLEAR {
            return;
        }
        self.buf.extend_from_slice(&(key.len() as u32).to_le_bytes());
        self.buf.extend_from_slice(key);
        if let Some(v) = val {
            self.buf.extend_from_slice(&(v.len() as u32).to_le_bytes());
            self.buf.extend_from_slice(v);
        }
    }

    pub fn put(&mut self, tree: &str, key: &[u8], val: &[u8]) {
        self.op(OP_PUT, tree, key, Some(val));
    }

    pub fn del(&mut self, tree: &str, key: &[u8]) {
        self.op(OP_DEL, tree, key, None);
    }

    pub fn clear(&mut self, tree: &str) {
        self.op(OP_CLEAR, tree, &[], None);
    }
}

/// Une écriture lue dans une entrée.
#[derive(Debug, PartialEq, Eq)]
pub enum Op<'a> {
    Put(&'a str, &'a [u8], &'a [u8]),
    Del(&'a str, &'a [u8]),
    Clear(&'a str),
}

/// Lit les écritures d'une charge. `None` : charge mal formée (ne devrait
/// pas arriver sous une empreinte juste).
pub fn ops(mut p: &[u8]) -> Option<Vec<Op<'_>>> {
    fn take<'a>(p: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
        if p.len() < n {
            return None;
        }
        let (a, b) = p.split_at(n);
        *p = b;
        Some(a)
    }
    fn len32(p: &mut &[u8]) -> Option<usize> {
        Some(u32::from_le_bytes(take(p, 4)?.try_into().ok()?) as usize)
    }
    let mut out = Vec::new();
    while !p.is_empty() {
        let op = take(&mut p, 1)?[0];
        let n = u16::from_le_bytes(take(&mut p, 2)?.try_into().ok()?) as usize;
        let tree = std::str::from_utf8(take(&mut p, n)?).ok()?;
        match op {
            OP_CLEAR => out.push(Op::Clear(tree)),
            OP_PUT | OP_DEL => {
                let k = len32(&mut p)?;
                let key = take(&mut p, k)?;
                if op == OP_PUT {
                    let v = len32(&mut p)?;
                    out.push(Op::Put(tree, key, take(&mut p, v)?));
                } else {
                    out.push(Op::Del(tree, key));
                }
            }
            _ => return None,
        }
    }
    Some(out)
}

fn digest(id: u64, seq: u64, payload: &[u8]) -> u64 {
    let mut h = Sha256::new();
    h.update(id.to_le_bytes());
    h.update(seq.to_le_bytes());
    h.update(payload);
    let d = h.finalize();
    u64::from_le_bytes(d[..8].try_into().unwrap_or([0; 8]))
}

/// Un identifiant de journal neuf : distinct du précédent et, en pratique,
/// de celui de toute autre base (instant, processus, compteur, précédent).
pub fn fresh_id(previous: u64) -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut h = Sha256::new();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    h.update(now.to_le_bytes());
    h.update(std::process::id().to_le_bytes());
    h.update(COUNTER.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    h.update(previous.to_le_bytes());
    let d = h.finalize();
    let id = u64::from_le_bytes(d[..8].try_into().unwrap_or([0; 8]));
    // 0 veut dire « pas de journal » dans `meta` : jamais tiré.
    if id == 0 || id == previous {
        id ^ 0x9e37_79b9_7f4a_7c15
    } else {
        id
    }
}

/// Les charges des entrées valides de `path` pour l'identifiant `id`, dans
/// l'ordre. Fichier absent : aucune.
pub fn read(path: &Path, id: u64) -> std::io::Result<Vec<Vec<u8>>> {
    let mut f = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut all = Vec::new();
    f.read_to_end(&mut all)?;
    let mut out = Vec::new();
    let mut at = 0usize;
    let mut seq = 0u64;
    while at + HEADER <= all.len() {
        let h = &all[at..at + HEADER];
        let len = u32::from_le_bytes(h[0..4].try_into().unwrap_or([0; 4])) as usize;
        let sum = u64::from_le_bytes(h[4..12].try_into().unwrap_or([0; 8]));
        let rid = u64::from_le_bytes(h[12..20].try_into().unwrap_or([0; 8]));
        let rseq = u64::from_le_bytes(h[20..28].try_into().unwrap_or([0; 8]));
        if len == 0 || rid != id || rseq != seq || at + HEADER + len > all.len() {
            break;
        }
        let payload = &all[at + HEADER..at + HEADER + len];
        if digest(rid, rseq, payload) != sum {
            break;
        }
        out.push(payload.to_vec());
        at += HEADER + len;
        seq += 1;
    }
    Ok(out)
}

/// Le journal ouvert d'une base.
pub struct Wal {
    file: File,
    /// Identifiant courant, celui que `meta` porte depuis le dernier point
    /// de reprise.
    pub id: u64,
    seq: u64,
    at: u64,
    /// Octets alloués (remplis de zéros ou d'entrées).
    size: u64,
    since: std::time::Instant,
    /// Une écriture du journal a échoué et le point de reprise aussi : plus
    /// aucune écriture n'est acceptée.
    pub broken: bool,
    /// Des entrées ont été ajoutées sans `fsync`.
    unsynced: bool,
    /// Aucun point de reprise depuis l'ouverture : `id` n'est pas encore
    /// celui de la base ; le premier en pose un avant toute entrée.
    pub pending: bool,
    /// Dossier de la base, pour la place libre.
    dir: PathBuf,
    /// Dernier relevé de la place libre : sous `LOW_SPACE` ?
    low: bool,
    checked: Option<std::time::Instant>,
}

impl Wal {
    /// Ouvre (ou crée, rempli de zéros) le journal de `data`, pour
    /// l'identifiant `id` qu'un point de reprise vient de poser.
    pub fn open(data: &Path, id: u64) -> std::io::Result<Wal> {
        let path = path_of(data);
        let mut o = OpenOptions::new();
        o.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut file = o.open(&path)?;
        let len = file.metadata()?.len();
        if len < INITIAL {
            file.seek(SeekFrom::Start(0))?;
            file.write_all(&vec![0u8; INITIAL as usize])?;
            file.sync_all()?;
            sync_parent(&path);
        }
        Ok(Wal {
            file,
            id,
            seq: 0,
            at: 0,
            size: len.clamp(INITIAL, CAPACITY),
            since: std::time::Instant::now(),
            broken: false,
            unsynced: false,
            pending: false,
            dir: path
                .parent()
                .filter(|d| !d.as_os_str().is_empty())
                .map_or_else(|| PathBuf::from("."), Path::to_path_buf),
            low: false,
            checked: None,
        })
    }

    /// La place libre du volume est sous `LOW_SPACE` (relue au plus toutes
    /// les 500 ms). Annonce chaque passage d'un état à l'autre.
    pub fn low_space(&mut self) -> bool {
        if self.checked.is_some_and(|t| t.elapsed() < SPACE_CHECK) {
            return self.low;
        }
        self.checked = Some(std::time::Instant::now());
        let low = free_bytes(&self.dir).is_some_and(|free| free < LOW_SPACE);
        if low != self.low {
            if low {
                eprintln!(
                    "lingot: warning: less than {} MiB free beside the data file: the write-ahead log is set aside, each write is made durable on its own (about four times slower) until space is freed",
                    LOW_SPACE >> 20
                );
            } else {
                eprintln!("lingot: space is back beside the data file: writes go through the write-ahead log again");
            }
            self.low = low;
        }
        low
    }

    /// Ajoute une entrée ; `sync` : `fdatasync` avant de rendre la main.
    /// `Ok(false)` : elle ne tient pas dans le fichier (point de reprise à
    /// poser, qui la rend durable).
    pub fn append(&mut self, log: &Log, sync: bool) -> std::io::Result<bool> {
        let len = log.buf.len();
        let end = self.at + (HEADER + len) as u64;
        if end > CAPACITY {
            return Ok(false);
        }
        if end > self.size && !self.grow(end) {
            return Ok(false);
        }
        let mut rec = Vec::with_capacity(HEADER + len);
        rec.extend_from_slice(&(len as u32).to_le_bytes());
        rec.extend_from_slice(&digest(self.id, self.seq, &log.buf).to_le_bytes());
        rec.extend_from_slice(&self.id.to_le_bytes());
        rec.extend_from_slice(&self.seq.to_le_bytes());
        rec.extend_from_slice(&log.buf);
        write_at(&self.file, &rec, self.at)?;
        if sync {
            self.file.sync_data()?;
            self.unsynced = false;
        } else {
            self.unsynced = true;
        }
        self.at += rec.len() as u64;
        self.seq += 1;
        Ok(true)
    }

    /// Agrandit le fichier jusqu'à couvrir `end` (doublement, borné à
    /// `CAPACITY`), zéros synchronisés avec les métadonnées. `false` si le
    /// volume refuse : l'appelant pose un point de reprise.
    fn grow(&mut self, end: u64) -> bool {
        let mut size = self.size.max(INITIAL);
        while size < end {
            size = (size * 2).min(CAPACITY);
        }
        let zeros = vec![0u8; 1 << 20];
        let mut at = self.size;
        while at < size {
            let n = (size - at).min(zeros.len() as u64) as usize;
            if write_at(&self.file, &zeros[..n], at).is_err() {
                return false;
            }
            at += n as u64;
        }
        if self.file.sync_all().is_err() {
            return false;
        }
        self.size = size;
        true
    }

    /// Octets alloués au fichier.
    pub fn allocated(&self) -> u64 {
        self.size
    }

    /// Rend durable ce qui a été ajouté sans `fsync`.
    pub fn sync(&mut self) -> std::io::Result<()> {
        if self.unsynced {
            self.file.sync_data()?;
            self.unsynced = false;
        }
        Ok(())
    }

    /// Un point de reprise vient de poser `id` : le journal repart de zéro.
    pub fn reset(&mut self, id: u64) {
        self.id = id;
        self.seq = 0;
        self.at = 0;
        self.since = std::time::Instant::now();
        self.unsynced = false;
        self.pending = false;
    }

    /// La base porte tout ce que le journal tient (fermeture propre) :
    /// efface la première entrée, synchronisé. Rien ne se rejouera.
    pub fn invalidate(&mut self) -> std::io::Result<()> {
        write_at(&self.file, &[0u8; HEADER], 0)?;
        self.file.sync_data()?;
        self.reset(self.id);
        Ok(())
    }

    /// Entrées depuis le dernier point de reprise.
    pub fn records(&self) -> u64 {
        self.seq
    }

    /// Un point de reprise est dû.
    pub fn due(&self) -> bool {
        self.seq > 0
            && (self.at >= CHECKPOINT_BYTES || self.seq >= CHECKPOINT_RECORDS || self.since.elapsed() >= CHECKPOINT_AGE)
    }
}

/// Octets libres pour ce processus sur le volume de `dir` ; `None` si
/// illisible (le journal reste alors en service).
#[cfg(unix)]
fn free_bytes(dir: &Path) -> Option<u64> {
    let s = rustix::fs::statvfs(dir).ok()?;
    Some(s.f_bavail.saturating_mul(s.f_frsize))
}

#[cfg(not(unix))]
fn free_bytes(_dir: &Path) -> Option<u64> {
    None
}

#[cfg(unix)]
fn write_at(f: &File, buf: &[u8], at: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(f, buf, at)
}

#[cfg(windows)]
fn write_at(f: &File, mut buf: &[u8], mut at: u64) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        let n = f.seek_write(buf, at)?;
        if n == 0 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        buf = &buf[n..];
        at += n as u64;
    }
    Ok(())
}

fn sync_parent(path: &Path) {
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        let dir = if dir.as_os_str().is_empty() {
            Path::new(".")
        } else {
            dir
        };
        if let Ok(d) = File::open(dir) {
            let _ = d.sync_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("lingot-wal-{}-{}", std::process::id(), fresh_id(0)));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn entries_round_trip_and_stop_at_a_torn_or_foreign_one() {
        let d = dir();
        let data = d.join("x.redb");
        let mut w = Wal::open(&data, 7).unwrap();
        assert_eq!(std::fs::metadata(path_of(&data)).unwrap().len(), INITIAL);
        let mut a = Log::default();
        a.put("t", b"k1", b"v1");
        a.del("t", b"k0");
        a.clear("u");
        assert!(w.append(&a, true).unwrap());
        let mut b = Log::default();
        b.put("t", b"k2", b"v2");
        assert!(w.append(&b, false).unwrap());
        w.sync().unwrap();
        let got = read(&path_of(&data), 7).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(
            ops(&got[0]).unwrap(),
            vec![Op::Put("t", b"k1", b"v1"), Op::Del("t", b"k0"), Op::Clear("u")]
        );
        // Un autre identifiant : rien.
        assert!(read(&path_of(&data), 8).unwrap().is_empty());
        // Entrée abîmée : la lecture s'arrête avant elle.
        let mut bytes = std::fs::read(path_of(&data)).unwrap();
        let second = HEADER + a.buf.len();
        bytes[second + HEADER] ^= 1;
        std::fs::write(path_of(&data), &bytes).unwrap();
        assert_eq!(read(&path_of(&data), 7).unwrap().len(), 1);
        // Après un point de reprise, l'ancienne suite ne compte plus, même
        // au-delà de ce qui a été réécrit.
        let mut w = Wal::open(&data, 7).unwrap();
        w.reset(9);
        let mut c = Log::default();
        c.put("t", b"k3", b"v3");
        assert!(w.append(&c, true).unwrap());
        assert_eq!(read(&path_of(&data), 9).unwrap().len(), 1);
        assert!(read(&path_of(&data), 7).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_log_past_its_limit_keeps_nothing() {
        let mut l = Log::default();
        let big = vec![0u8; MAX_RECORD / 2];
        l.put("t", b"a", &big);
        assert!(!l.overflowed());
        l.put("t", b"b", &big);
        assert!(l.overflowed());
        assert!(!l.is_empty());
        assert!(l.buf.is_empty());
    }

    #[test]
    fn fresh_ids_differ() {
        let a = fresh_id(1);
        let b = fresh_id(a);
        assert_ne!(a, b);
        assert_ne!(a, 0);
    }

    #[test]
    fn the_file_grows_by_doubling_and_entries_beyond_the_first_mebibyte_round_trip() {
        let d = dir();
        let data = d.join("g.redb");
        let mut w = Wal::open(&data, 9).unwrap();
        let mut big = Log::default();
        big.put("t", b"k", &vec![7u8; 300 << 10]);
        for _ in 0..5 {
            assert!(w.append(&big, true).unwrap());
        }
        // 5 × 300 Kio : deux doublements, 1 → 2 Mio.
        assert_eq!(w.allocated(), 2 << 20);
        assert_eq!(std::fs::metadata(path_of(&data)).unwrap().len(), 2 << 20);
        assert_eq!(read(&path_of(&data), 9).unwrap().len(), 5);
        // Rouvert, le fichier garde sa taille et repart de l'espace alloué.
        drop(w);
        let w = Wal::open(&data, 10).unwrap();
        assert_eq!(w.allocated(), 2 << 20);
    }
}

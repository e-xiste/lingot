//! Magasin d'objets des fichiers téléversés (10 décembre 2026).
//!
//! Le contenu d'un fichier ne vit plus dans la base : il est rangé dans un
//! magasin **adressé par son empreinte SHA-256**, une fois quel que soit le
//! nombre de lignes qui le portent. La base ne garde que la référence de
//! chaque fichier (`files/refs` : référence → empreinte, taille, compte qui
//! l'a envoyé) et le compte des références de chaque objet (`objects`).
//!
//! - **Magasin local** (le défaut) : `<dossier>/.<fichier>.objects/ab/<64
//!   chiffres hexadécimaux>`, à côté de la base. Le chemin d'un objet ne
//!   dérive que de son empreinte (32 octets écrits en hexadécimal) : aucun
//!   nom venu d'une requête ne touche au disque.
//! - **Magasin compatible S3** (`[storage] backend = "s3"`) : écrit dans
//!   `lingot-web`, derrière le même trait.
//!
//! Un objet est écrit **avant** la transaction qui le référence (réception
//! en flux dans un fichier d'attente, `tmp/`, puis renommage), jamais dedans :
//! une action qui échoue laisse un objet que personne ne référence, que le
//! ramasse-miettes retire (`collect`). Un objet n'est jamais modifié : son
//! adresse est son contenu.
//!
//! Les bases d'avant ce magasin (format 4) gardaient le contenu dans l'arbre
//! `files` ; il y reste lisible (`locate` rend `Legacy`) jusqu'à
//! `lingot migrate`, qui le déplace (`migrate_legacy`).

use crate::db::{Reader, Store, StoreError, WriteTx};
use crate::rows::id_key;
use crate::schema::{TREE_FILE_REFS, TREE_FILES, TREE_META, TREE_OBJECTS, TREE_OBJECTS_BY_ACCOUNT};
use crate::value::FileKind;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Empreinte SHA-256 d'un contenu : l'adresse de son objet.
pub type Sha = [u8; 32];

/// Empreinte d'un contenu entier.
pub fn sha256(bytes: &[u8]) -> Sha {
    Sha256::digest(bytes).into()
}

/// Empreinte calculée au fil des octets (réception, lecture vérifiée).
#[derive(Clone, Default)]
pub struct Hasher(Sha256);

impl Hasher {
    pub fn new() -> Hasher {
        Hasher(Sha256::new())
    }

    pub fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    pub fn finish(self) -> Sha {
        self.0.finalize().into()
    }
}

/// L'empreinte en 64 chiffres hexadécimaux minuscules (`ETag`, nom d'objet).
pub fn hex(s: &Sha) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for b in s {
        out.push(D[(b >> 4) as usize] as char);
        out.push(D[(b & 15) as usize] as char);
    }
    out
}

/// Lit 64 chiffres hexadécimaux **minuscules**, rien d'autre : un nom
/// d'objet ou une version de fichier écrite par Lingot.
pub fn parse_hex(s: &str) -> Option<Sha> {
    let b = s.as_bytes();
    if b.len() != 64 {
        return None;
    }
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = digit(b[2 * i])? << 4 | digit(b[2 * i + 1])?;
    }
    Some(out)
}

/// Lecture d'un objet, ou d'une partie.
pub type ObjectRead = Box<dyn Read + Send>;

/// La marque d'un objet d'un magasin local : elle change dès que le fichier
/// est modifié ou remplacé (rapport n° 59, M1). Une vérification
/// d'empreinte retenue avec une marque ne vaut que tant que l'objet la
/// porte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub len: u64,
    /// Dernière écriture du contenu, en nanosecondes Unix.
    pub modified: i128,
    /// Dernier changement de l'inode (contenu ou attributs) : `utimes` ne
    /// le remet pas en arrière. 0 hors d'Unix.
    pub changed: i128,
    /// Numéro d'inode : un fichier renommé par-dessus en a un autre. 0 hors
    /// d'Unix.
    pub inode: u64,
}

impl Stamp {
    pub fn of(path: &Path) -> Option<Stamp> {
        let m = std::fs::metadata(path).ok()?;
        let modified = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos() as i128);
        #[cfg(unix)]
        let (changed, inode) = {
            use std::os::unix::fs::MetadataExt;
            (m.ctime() as i128 * 1_000_000_000 + m.ctime_nsec() as i128, m.ino())
        };
        #[cfg(not(unix))]
        let (changed, inode) = (0, 0);
        Some(Stamp {
            len: m.len(),
            modified,
            changed,
            inode,
        })
    }
}

/// Un magasin d'objets. Toutes les opérations sont bloquantes : le serveur
/// les appelle hors de ses fils asynchrones.
pub trait ObjectStore: Send + Sync {
    /// `local` ou `s3`.
    fn kind(&self) -> &'static str;
    /// Où sont les objets, pour les messages (chemin, ou point d'accès et
    /// seau ; jamais une clé).
    fn describe(&self) -> String;
    /// Dossier des fichiers en cours de réception : toujours local.
    fn spool_dir(&self) -> &Path;
    /// Range sous `sha` le contenu du fichier d'attente `spool` (écrit,
    /// `size` octets ; le magasin le synchronise s'il le garde). Le fichier
    /// peut être consommé (renommé) ; l'appelant retire ce qui en reste.
    /// Durable au retour.
    fn put_spooled(&self, sha: &Sha, size: u64, spool: &Path) -> io::Result<()>;
    /// Range `bytes` sous `sha` (son empreinte). Durable au retour.
    fn put_bytes(&self, sha: &Sha, bytes: &[u8]) -> io::Result<()>;
    /// `len` octets de l'objet à partir de `start`. `NotFound` s'il manque.
    fn read(&self, sha: &Sha, start: u64, len: u64) -> io::Result<ObjectRead>;
    /// Taille de l'objet ; `None` s'il manque.
    fn size(&self, sha: &Sha) -> io::Result<Option<u64>>;
    /// Retire l'objet ; sans erreur s'il manque déjà.
    fn delete(&self, sha: &Sha) -> io::Result<()>;
    /// Chaque objet : son empreinte et l'instant de sa dernière écriture
    /// (microsecondes Unix). `f` rend `false` pour arrêter.
    fn list(&self, f: &mut dyn FnMut(Sha, i64) -> bool) -> io::Result<()>;
    /// Racine d'un magasin local (sauvegarde par liens) ; `None` ailleurs.
    fn local_root(&self) -> Option<&Path> {
        None
    }
    /// La marque de l'objet (magasin local) ; `None` s'il manque, ou si le
    /// magasin n'en a pas.
    fn stamp(&self, _sha: &Sha) -> Option<Stamp> {
        None
    }
    /// Lecture et envoi directs par adresses signées (un seau) ; `None`
    /// pour un magasin dont le serveur porte lui-même les octets.
    fn direct(&self) -> Option<&dyn Direct> {
        None
    }
}

/// Le nom d'un objet en attente de confirmation : 128 bits tirés au hasard
/// par le serveur, jamais par le client.
pub type PendingId = [u8; 16];

/// Un objet envoyé directement au seau, confirmé : sa taille réelle et ses
/// premiers octets (assez pour reconnaître son type).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adopted {
    pub size: u64,
    pub head: Vec<u8>,
}

/// Octets de tête lus à la confirmation d'un envoi direct.
pub const ADOPT_HEAD: u64 = 16;

/// Un seau qui signe des adresses de courte durée (refonte du stockage, 10
/// décembre 2026) : le navigateur y lit et y envoie les octets sans passer
/// par le serveur. Signer ne demande aucun appel au seau ; `adopt`,
/// `drop_pending` et `sweep_pending` sont bloquants.
pub trait Direct: Send + Sync {
    /// Origine du seau (`https://hôte[:port]`), pour la politique de
    /// contenu des pages.
    fn origin(&self) -> &str;
    /// Durée de validité d'une adresse signée, en secondes.
    fn ttl(&self) -> u64;
    /// Adresse signée de lecture de l'objet `sha`. Le type, la disposition
    /// et la règle de cache de la réponse sont fixés dans la signature. `now`
    /// (secondes Unix) est ramené à la demi-durée : deux demandes proches
    /// reçoivent la même adresse, que le cache du navigateur reconnaît.
    fn get_url(&self, sha: &Sha, content_type: &str, disposition: &str, cache: &str, now: i64) -> String;
    /// Adresse signée d'envoi (`PUT`) vers l'objet d'attente `id`, pour
    /// exactement `size` octets (`Content-Length` est signé).
    fn put_url(&self, id: &PendingId, size: u64) -> String;
    /// Confirme l'objet d'attente `id` : le copie dans le seau sous `sha`
    /// (une clé qu'aucune adresse signée d'envoi n'a jamais nommée), relit
    /// la taille et la tête de la copie, retire l'attente. `None` : rien
    /// n'a été envoyé sous `id`.
    fn adopt(&self, id: &PendingId, sha: &Sha) -> io::Result<Option<Adopted>>;
    /// Retire l'objet d'attente `id` ; sans erreur s'il manque.
    fn drop_pending(&self, id: &PendingId) -> io::Result<()>;
    /// Durée de validité d'une adresse d'envoi, en secondes : courte et
    /// indépendante de `ttl` (rapport n° 61, G1). Elle ne borne que le
    /// début de l'envoi, pas sa durée.
    fn put_ttl(&self) -> u64;
    /// Retire les objets d'attente que `keep` ne retient pas ; rend leur
    /// nombre. Le serveur retient les envois de sa table ; hors service,
    /// rien n'est retenu.
    fn sweep_pending(&self, keep: &dyn Fn(&PendingId) -> bool) -> io::Result<u64>;
    /// Objets et octets présents sous le préfixe d'attente.
    fn pending_usage(&self) -> io::Result<(u64, u64)>;
}

/// L'identifiant d'un objet envoyé directement au seau : le serveur n'en a
/// pas vu les octets, donc pas d'empreinte. Seize octets tirés au hasard,
/// puis seize octets nuls : une empreinte SHA-256 ne finit par 128 bits
/// nuls qu'avec une probabilité de 2⁻¹²⁸. Un tel objet n'est jamais comparé
/// à une empreinte (`verify --deep`, service local).
pub fn opaque_id(random: PendingId) -> Sha {
    let mut id = [0u8; 32];
    id[..16].copy_from_slice(&random);
    id
}

/// `sha` nomme un objet envoyé directement au seau (`opaque_id`).
pub fn is_opaque(sha: &Sha) -> bool {
    sha[16..].iter().all(|b| *b == 0)
}

/// Le dossier du magasin local d'une base : `<dossier>/.<fichier>.objects`,
/// à côté de la base (liens symboliques suivis, comme le verrou).
pub fn local_root_of(data: &Path) -> PathBuf {
    let data = crate::lock::resolve(data).unwrap_or_else(|_| data.to_path_buf());
    crate::lock::beside(&data, "objects")
}

/// Dossier des fichiers d'attente d'une base dont le magasin n'est pas
/// local : `<dossier>/.<fichier>.spool`.
pub fn spool_of(data: &Path) -> PathBuf {
    let data = crate::lock::resolve(data).unwrap_or_else(|_| data.to_path_buf());
    crate::lock::beside(&data, "spool")
}

fn micros(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_micros() as i64)
}

/// Synchronise un dossier (une entrée créée ou renommée devient durable).
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::fs::File::open(dir)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

/// Magasin local : un fichier par objet, `0600`, dossiers `0700`.
pub struct LocalObjects {
    root: PathBuf,
    spool: PathBuf,
}

impl LocalObjects {
    pub fn new(root: PathBuf) -> LocalObjects {
        let spool = root.join("tmp");
        LocalObjects { root, spool }
    }

    /// Le magasin local de la base `data`.
    pub fn beside(data: &Path) -> LocalObjects {
        LocalObjects::new(local_root_of(data))
    }

    /// Chemin d'un objet : `<racine>/ab/<64 chiffres>`. Rien d'autre que
    /// l'empreinte : jamais de traversée.
    pub fn path_of(&self, sha: &Sha) -> PathBuf {
        let h = hex(sha);
        self.root.join(&h[..2]).join(h)
    }
}

impl ObjectStore for LocalObjects {
    fn kind(&self) -> &'static str {
        "local"
    }

    fn describe(&self) -> String {
        format!("`{}`", self.root.display())
    }

    fn spool_dir(&self) -> &Path {
        &self.spool
    }

    fn put_spooled(&self, sha: &Sha, _size: u64, spool: &Path) -> io::Result<()> {
        let dest = self.path_of(sha);
        let dir = dest.parent().unwrap_or(&self.root);
        crate::backup::create_private_dir(dir)?;
        // Synchronisé ici, hors des fils du serveur, et non à la fin de la
        // réception (rapport n° 59, G1).
        std::fs::File::open(spool)?.sync_all()?;
        // Par-dessus un objet de même empreinte : même contenu, et l'objet
        // reçoit une date neuve (le ramasse-miettes l'épargne).
        std::fs::rename(spool, &dest)?;
        sync_dir(dir)
    }

    fn put_bytes(&self, sha: &Sha, bytes: &[u8]) -> io::Result<()> {
        let mut s = Spool::create(&self.spool, u64::MAX)?;
        s.write(bytes)?;
        let done = s.finish()?;
        self.put_spooled(sha, done.size, done.path())
    }

    fn read(&self, sha: &Sha, start: u64, len: u64) -> io::Result<ObjectRead> {
        let mut f = std::fs::File::open(self.path_of(sha))?;
        if start > 0 {
            f.seek(SeekFrom::Start(start))?;
        }
        Ok(Box::new(f.take(len)))
    }

    fn size(&self, sha: &Sha) -> io::Result<Option<u64>> {
        match std::fs::metadata(self.path_of(sha)) {
            Ok(m) => Ok(Some(m.len())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn delete(&self, sha: &Sha) -> io::Result<()> {
        match std::fs::remove_file(self.path_of(sha)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn list(&self, f: &mut dyn FnMut(Sha, i64) -> bool) -> io::Result<()> {
        let top = match std::fs::read_dir(&self.root) {
            Ok(d) => d,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        let mut dirs: Vec<String> = Vec::new();
        for e in top {
            let name = e?.file_name().to_string_lossy().into_owned();
            if name.len() == 2 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
                dirs.push(name);
            }
        }
        dirs.sort();
        for d in dirs {
            for e in std::fs::read_dir(self.root.join(&d))? {
                let e = e?;
                let name = e.file_name().to_string_lossy().into_owned();
                let Some(sha) = parse_hex(&name).filter(|_| name.starts_with(&d)) else {
                    continue;
                };
                let meta = e.metadata()?;
                if !meta.is_file() {
                    continue;
                }
                let at = meta.modified().map_or(0, micros);
                if !f(sha, at) {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    fn local_root(&self) -> Option<&Path> {
        Some(&self.root)
    }

    fn stamp(&self, sha: &Sha) -> Option<Stamp> {
        Stamp::of(&self.path_of(sha))
    }
}

static SPOOL_SEQ: AtomicU64 = AtomicU64::new(0);

/// Octets du début d'un contenu gardés pour reconnaître son type.
const HEAD: usize = 16;

/// Un fichier en cours de réception : écrit sur le disque au fil des
/// octets, jamais gardé en mémoire, empreinte et taille calculées en même
/// temps. Au-delà de `limit` octets, plus rien n'est écrit (la taille
/// continue d'être comptée) : l'envoi sera refusé (`file_too_large`). Le
/// fichier disparaît avec la valeur s'il n'a pas été rangé.
pub struct Spool {
    file: Option<std::fs::File>,
    path: PathBuf,
    hasher: Sha256,
    size: u64,
    limit: u64,
    head: Vec<u8>,
}

impl Spool {
    /// Un fichier d'attente neuf dans `dir` (créé en `0700` s'il manque),
    /// `0600`, jamais par-dessus un autre.
    pub fn create(dir: &Path, limit: u64) -> io::Result<Spool> {
        crate::backup::create_private_dir(dir)?;
        let n = SPOOL_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let path = dir.join(format!("{}-{n}-{nanos}.part", std::process::id()));
        // Inscrit avant d'exister : le nettoyage du démarrage ne le prend
        // jamais pour un reste.
        own_spools().insert(path.clone());
        let file = crate::backup::create_private(&path).inspect_err(|_| {
            own_spools().remove(&path);
        })?;
        Ok(Spool {
            file: Some(file),
            path,
            hasher: Sha256::new(),
            size: 0,
            limit,
            head: Vec::with_capacity(HEAD),
        })
    }

    /// Ajoute des octets.
    pub fn write(&mut self, data: &[u8]) -> io::Result<()> {
        if self.head.len() < HEAD {
            let n = (HEAD - self.head.len()).min(data.len());
            self.head.extend_from_slice(&data[..n]);
        }
        let before = self.size;
        self.size += data.len() as u64;
        if before >= self.limit {
            return Ok(());
        }
        if self.size > self.limit {
            // Le fichier dépasse : il ne sera jamais rangé, rien de plus
            // n'est écrit ni haché.
            self.file = None;
            let _ = std::fs::remove_file(&self.path);
            return Ok(());
        }
        self.hasher.update(data);
        match self.file.as_mut() {
            Some(f) => f.write_all(data),
            None => Ok(()),
        }
    }

    /// Octets reçus, au-delà de la borne compris.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Le fichier est plus grand que sa borne.
    pub fn over(&self) -> bool {
        self.size > self.limit
    }

    /// Le contenu reçu en entier, son empreinte et son type. Pas encore
    /// synchronisé : `put_spooled` s'en charge, hors des fils du serveur.
    pub fn finish(mut self) -> io::Result<Spooled> {
        let Some(file) = self.file.take() else {
            return Err(io::Error::other("the file is larger than its bound"));
        };
        drop(file);
        let hasher = std::mem::take(&mut self.hasher);
        let path = std::mem::take(&mut self.path);
        Ok(Spooled {
            path,
            sha: hasher.finalize().into(),
            size: self.size,
            kind: FileKind::sniff(&self.head),
        })
    }
}

impl Drop for Spool {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            self.file = None;
            let _ = std::fs::remove_file(&self.path);
            own_spools().remove(&self.path);
        }
    }
}

/// Un fichier reçu en entier, sur le disque, pas encore rangé. Disparaît
/// avec la valeur (rangé ou non).
#[derive(Debug)]
pub struct Spooled {
    path: PathBuf,
    pub sha: Sha,
    pub size: u64,
    pub kind: FileKind,
}

impl Spooled {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Le contenu entier, s'il fait au plus `max` octets (réduction d'une
    /// image, bornée par `max_image_input_bytes`).
    pub fn read_all(&self, max: u64) -> io::Result<Vec<u8>> {
        if self.size > max {
            return Err(io::Error::other("the file is larger than its bound"));
        }
        let mut out = Vec::with_capacity(self.size as usize);
        std::fs::File::open(&self.path)?.take(max).read_to_end(&mut out)?;
        Ok(out)
    }

    /// Range le contenu dans le magasin.
    pub fn place(&self, objects: &dyn ObjectStore) -> io::Result<()> {
        objects.put_spooled(&self.sha, self.size, &self.path)
    }
}

impl Drop for Spooled {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        own_spools().remove(&self.path);
    }
}

/// Les fichiers d'attente que ce processus tient en ce moment (rapport
/// n° 60, m9). Par nom et non par date : l'heure d'un fichier peut
/// précéder de quelques millisecondes, ou d'une seconde selon le système de
/// fichiers, l'instant où il a été créé.
fn own_spools() -> std::sync::MutexGuard<'static, std::collections::HashSet<PathBuf>> {
    static OWN: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<PathBuf>>> = std::sync::OnceLock::new();
    OWN.get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------------------
// Références et comptes, dans la base.

/// Arbre d'une sauvegarde qui porte les objets d'un magasin local :
/// clé = empreinte puis rang du morceau, valeur = 1 Mio au plus. Jamais
/// dans une base servie.
pub const BACKUP_OBJECTS: &str = "backup/objects";

/// Total des octets rangés (objets distincts), dans `meta`.
pub const KEY_TOTAL: &[u8] = b"objects:bytes";

/// Longueur d'une entrée de `files/refs` : empreinte, taille, compte.
const REF_LEN: usize = 48;

/// Quotas du magasin (`[storage] max_bytes`, `max_account_bytes`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quota {
    /// Octets rangés par l'application, objets distincts.
    pub max_bytes: Option<u64>,
    /// Octets des fichiers d'un compte, chaque référence comptée.
    pub max_account_bytes: Option<u64>,
}

/// Refus d'une référence neuve.
#[derive(Debug, PartialEq, Eq)]
pub enum LinkError {
    /// `[storage] max_bytes` serait dépassé.
    AppFull,
    /// `[storage] max_account_bytes` serait dépassé pour ce compte.
    AccountFull,
    Store(StoreError),
}

impl From<StoreError> for LinkError {
    fn from(e: StoreError) -> Self {
        LinkError::Store(e)
    }
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(a)
}

fn read_u64(r: &impl Reader, tree: usize, key: &[u8]) -> Result<u64, StoreError> {
    let mut buf = Vec::new();
    Ok(if r.get(tree, key, &mut buf)? && buf.len() >= 8 {
        u64_at(&buf, 0)
    } else {
        0
    })
}

/// Écriture d'une entrée : dans le journal d'annulation, ou brute (import).
fn put(w: &WriteTx, raw: bool, tree: usize, key: &[u8], val: &[u8]) -> Result<(), StoreError> {
    if raw {
        w.put_raw(tree, key, val).map(|_| ())
    } else {
        w.put(tree, key, val)
    }
}

/// Une référence de fichier : son objet, sa taille, le compte qui l'a
/// envoyé (0 : aucun).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileRef {
    pub sha: Sha,
    pub size: u64,
    pub owner: u64,
}

impl FileRef {
    fn encode(&self) -> [u8; REF_LEN] {
        let mut out = [0u8; REF_LEN];
        out[..32].copy_from_slice(&self.sha);
        out[32..40].copy_from_slice(&self.size.to_le_bytes());
        out[40..48].copy_from_slice(&self.owner.to_le_bytes());
        out
    }

    pub fn decode(b: &[u8]) -> Option<FileRef> {
        if b.len() != REF_LEN {
            return None;
        }
        let mut sha = [0u8; 32];
        sha.copy_from_slice(&b[..32]);
        Some(FileRef {
            sha,
            size: u64_at(b, 32),
            owner: u64_at(b, 40),
        })
    }
}

/// Inscrit la référence `reference` vers l'objet `sha` (déjà rangé) :
/// une référence de plus pour l'objet, sa taille au compte de `owner`.
/// Refusée si un quota serait dépassé. `raw` : hors du journal
/// d'annulation (import, migration ; la transaction entière est défaite en
/// cas d'échec).
pub fn link(w: &WriteTx, reference: u64, f: FileRef, quota: &Quota, raw: bool) -> Result<(), LinkError> {
    let mut buf = Vec::new();
    let refs = if w.get(TREE_OBJECTS, &f.sha, &mut buf)? && buf.len() == 16 {
        u64_at(&buf, 0)
    } else {
        0
    };
    if refs == 0 {
        let total = read_u64(w, TREE_META, KEY_TOTAL)?.saturating_add(f.size);
        if quota.max_bytes.is_some_and(|m| total > m) {
            return Err(LinkError::AppFull);
        }
        put(w, raw, TREE_META, KEY_TOTAL, &total.to_le_bytes())?;
    }
    if f.owner != 0 {
        let key = f.owner.to_be_bytes();
        let used = read_u64(w, TREE_OBJECTS_BY_ACCOUNT, &key)?.saturating_add(f.size);
        if quota.max_account_bytes.is_some_and(|m| used > m) {
            return Err(LinkError::AccountFull);
        }
        put(w, raw, TREE_OBJECTS_BY_ACCOUNT, &key, &used.to_le_bytes())?;
    }
    let mut entry = [0u8; 16];
    entry[..8].copy_from_slice(&(refs + 1).to_le_bytes());
    entry[8..].copy_from_slice(&f.size.to_le_bytes());
    put(w, raw, TREE_OBJECTS, &f.sha, &entry)?;
    put(w, raw, TREE_FILE_REFS, &id_key(reference), &f.encode())?;
    Ok(())
}

/// Retire la référence `reference` : une référence de moins pour son objet
/// (l'objet sans référence est retiré du magasin dès que la transaction est
/// validée durablement, `reap`), sa taille rendue au compte. Un contenu d'avant le magasin (arbre `files`) est supprimé.
pub fn unlink(w: &WriteTx, reference: u64) -> Result<(), StoreError> {
    let key = id_key(reference);
    let mut buf = Vec::new();
    if !w.get(TREE_FILE_REFS, &key, &mut buf)? {
        w.del(TREE_FILES, &key)?;
        return Ok(());
    }
    let Some(f) = FileRef::decode(&buf) else {
        return Err(StoreError(format!("file reference {reference} is unreadable")));
    };
    w.del(TREE_FILE_REFS, &key)?;
    if w.get(TREE_OBJECTS, &f.sha, &mut buf)? && buf.len() == 16 {
        let refs = u64_at(&buf, 0);
        let size = u64_at(&buf, 8);
        if refs <= 1 {
            // Dernière référence : l'objet part dès la validation (rapport
            // n° 60, G1), pas au ramasse-miettes.
            w.orphaned(f.sha);
            w.del(TREE_OBJECTS, &f.sha)?;
            let total = read_u64(w, TREE_META, KEY_TOTAL)?.saturating_sub(size);
            w.put(TREE_META, KEY_TOTAL, &total.to_le_bytes())?;
        } else {
            buf[..8].copy_from_slice(&(refs - 1).to_le_bytes());
            w.put(TREE_OBJECTS, &f.sha, &buf)?;
        }
    }
    if f.owner != 0 {
        let key = f.owner.to_be_bytes();
        let used = read_u64(w, TREE_OBJECTS_BY_ACCOUNT, &key)?.saturating_sub(f.size);
        if used == 0 {
            w.del(TREE_OBJECTS_BY_ACCOUNT, &key)?;
        } else {
            w.put(TREE_OBJECTS_BY_ACCOUNT, &key, &used.to_le_bytes())?;
        }
    }
    Ok(())
}

/// Où est le contenu d'une référence.
#[derive(Debug, PartialEq, Eq)]
pub enum Located {
    /// Dans le magasin.
    Object(FileRef),
    /// Encore dans la base (format 4, avant `lingot migrate`).
    Legacy(Vec<u8>),
    Missing,
}

/// Le contenu de la référence `reference`, lu dans la transaction `r`.
pub fn locate(r: &impl Reader, reference: u64) -> Result<Located, StoreError> {
    let key = id_key(reference);
    let mut buf = Vec::new();
    if r.get(TREE_FILE_REFS, &key, &mut buf)? {
        return FileRef::decode(&buf)
            .map(Located::Object)
            .ok_or_else(|| StoreError(format!("file reference {reference} is unreadable")));
    }
    if r.get(TREE_FILES, &key, &mut buf)? {
        return Ok(Located::Legacy(buf));
    }
    Ok(Located::Missing)
}

/// Le contenu entier d'une référence, empreinte vérifiée : pour l'export,
/// les essais, les petits fichiers. `None` si la référence manque.
pub fn content(r: &impl Reader, objects: &dyn ObjectStore, reference: u64) -> Result<Option<Vec<u8>>, StoreError> {
    match locate(r, reference)? {
        Located::Missing => Ok(None),
        Located::Legacy(v) => Ok(Some(v)),
        Located::Object(f) => {
            let mut out = Vec::with_capacity(f.size as usize);
            objects.read(&f.sha, 0, f.size)?.read_to_end(&mut out)?;
            if out.len() as u64 != f.size || sha256(&out) != f.sha {
                return Err(StoreError(format!(
                    "object {} does not match its SHA-256 fingerprint: the object store is damaged",
                    hex(&f.sha)
                )));
            }
            Ok(Some(out))
        }
    }
}

/// Tous les contenus rangés : (référence, octets), dans l'ordre des
/// références. Pour les essais et le contrôle d'une petite base.
pub fn all_contents(store: &Store) -> Result<Vec<(u64, Vec<u8>)>, StoreError> {
    let r = store.read()?;
    let objects = store.objects();
    let mut refs: Vec<u64> = Vec::new();
    for tree in [TREE_FILE_REFS, TREE_FILES] {
        r.scan(tree, Bound::Unbounded, Bound::Unbounded, &mut |k, _| {
            if let Ok(a) = <[u8; 8]>::try_from(k) {
                refs.push(u64::from_be_bytes(a));
            }
            Ok(true)
        })?;
    }
    refs.sort_unstable();
    let mut out = Vec::with_capacity(refs.len());
    for reference in refs {
        if let Some(c) = content(&r, &*objects, reference)? {
            out.push((reference, c));
        }
    }
    Ok(out)
}

/// Ce que la base dit du magasin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Références de fichiers (lignes qui portent un fichier).
    pub refs: u64,
    /// Objets distincts.
    pub objects: u64,
    /// Octets des objets distincts.
    pub bytes: u64,
    /// Contenus encore dans la base (avant `lingot migrate`).
    pub legacy: u64,
}

pub fn usage(r: &impl Reader) -> Result<Usage, StoreError> {
    let count = |tree: usize| -> Result<u64, StoreError> {
        let mut n = 0u64;
        r.scan(tree, Bound::Unbounded, Bound::Unbounded, &mut |_, _| {
            n += 1;
            Ok(true)
        })?;
        Ok(n)
    };
    Ok(Usage {
        refs: count(TREE_FILE_REFS)?,
        objects: count(TREE_OBJECTS)?,
        bytes: read_u64(r, TREE_META, KEY_TOTAL)?,
        legacy: count(TREE_FILES)?,
    })
}

/// Octets des fichiers d'un compte.
pub fn account_bytes(r: &impl Reader, user: u64) -> Result<u64, StoreError> {
    read_u64(r, TREE_OBJECTS_BY_ACCOUNT, &user.to_be_bytes())
}

/// Octets rangés par l'application (objets distincts), sans parcours.
pub fn stored_bytes(r: &impl Reader) -> Result<u64, StoreError> {
    read_u64(r, TREE_META, KEY_TOTAL)
}

/// Objets présents dans le magasin qu'aucune ligne ne référence, et leur
/// poids (rapport n° 63, G1 et m2) : l'envoi d'une action en cours, le
/// reste d'un arrêt brutal, ou ce que le ramasse-miettes n'a pas encore
/// retiré. Lu dans le magasin, pas dans la base : c'est ce que le disque
/// ou le seau porte en plus de ce que `usage` annonce.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unreferenced {
    pub objects: u64,
    pub bytes: u64,
}

pub fn unreferenced(r: &impl Reader, objects: &dyn ObjectStore) -> Result<Unreferenced, StoreError> {
    let mut all: Vec<Sha> = Vec::new();
    objects.list(&mut |sha, _| {
        all.push(sha);
        true
    })?;
    let mut out = Unreferenced::default();
    for sha in all {
        if !r.contains(TREE_OBJECTS, &sha)? {
            out.objects += 1;
            out.bytes += objects.size(&sha)?.unwrap_or(0);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Envois en cours et ramasse-miettes.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    /// Envois en cours qui rangent ou référencent cet objet.
    Uses(usize),
    /// Le ramasse-miettes le retire en ce moment.
    Deleting,
}

/// Les objets qu'un envoi en cours va référencer : le ramasse-miettes ne les
/// retire pas. Un envoi prend sa place **avant** de ranger son objet et la
/// rend après la validation (ou l'échec) de son action ; le ramasse-miettes
/// marque un objet avant de le retirer, et un envoi qui le trouve marqué
/// attend la fin du retrait, puis range l'objet de nouveau.
#[derive(Default)]
pub struct Inflight {
    map: Mutex<HashMap<Sha, Slot>>,
    /// Tenu **en écriture** par une sauvegarde qui recopie les objets, **en
    /// lecture** par tout ce qui retire un objet (ramasse-miettes, retrait
    /// immédiat) : jamais une sauvegarde et un retrait à la fois, mais
    /// autant de retraits ensemble qu'il en vient (rapport n° 60, G2 : un
    /// verrou exclusif entre retraits en faisait abandonner un sur trois).
    pause: RwLock<()>,
    /// Objets qui ont perdu leur dernière référence, à retirer (`reap`).
    orphans: Mutex<Orphans>,
    /// Appelé quand `orphans` reçoit de quoi retirer : le serveur y lance
    /// `reap` hors du fil d'écriture.
    wake: RwLock<Option<Box<dyn Fn() + Send + Sync>>>,
    /// Octets des objets rangés pour une action qui n'est pas finie
    /// (rapport n° 63, G1) : ils comptent dans les quotas dès qu'ils sont
    /// admis, avant qu'une ligne les référence.
    reserved: Mutex<Reserved>,
}

#[derive(Default)]
struct Reserved {
    /// Octets en cours pour l'application (objets neufs).
    total: u64,
    /// Octets en cours par compte.
    accounts: HashMap<u64, u64>,
    /// Objets en cours, tous comptes confondus.
    count: u64,
}

/// La part des quotas que tient un objet rangé pour une action en cours :
/// rendue en la lâchant (action validée, refusée ou abandonnée).
pub struct Reservation {
    owner: Arc<Inflight>,
    account: u64,
    app_bytes: u64,
    account_bytes: u64,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut r = self.owner.reserved.lock().unwrap_or_else(|p| p.into_inner());
        r.total = r.total.saturating_sub(self.app_bytes);
        r.count = r.count.saturating_sub(1);
        if let Some(held) = r.accounts.get_mut(&self.account) {
            *held = held.saturating_sub(self.account_bytes);
            if *held == 0 {
                r.accounts.remove(&self.account);
            }
        }
    }
}

/// Ce que les actions en cours tiennent dans le magasin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InFlight {
    pub bytes: u64,
    pub objects: u64,
}

#[derive(Default)]
struct Orphans {
    /// À retirer maintenant.
    ready: std::collections::HashSet<Sha>,
    /// Déréférencés par une transaction validée sans `fsync` : après une
    /// panne, la base peut revenir à l'état où elle les référence encore.
    /// Ils attendent la validation durable suivante.
    parked: Vec<Sha>,
}

/// Place d'un envoi en cours : rendue en la lâchant.
pub struct Hold {
    owner: Arc<Inflight>,
    sha: Sha,
}

impl Drop for Hold {
    fn drop(&mut self) {
        let mut m = self.owner.map.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(Slot::Uses(n)) = m.get_mut(&self.sha) {
            if *n <= 1 {
                m.remove(&self.sha);
            } else {
                *n -= 1;
            }
        }
    }
}

impl Inflight {
    pub fn new() -> Arc<Inflight> {
        Arc::new(Inflight::default())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Sha, Slot>> {
        self.map.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Prend une place pour `sha`. `None` : le ramasse-miettes retire cet
    /// objet en ce moment ; réessayer un peu plus tard.
    pub fn try_hold(self: &Arc<Self>, sha: &Sha) -> Option<Hold> {
        let mut m = self.lock();
        match m.get_mut(sha) {
            Some(Slot::Deleting) => return None,
            Some(Slot::Uses(n)) => *n += 1,
            None => {
                m.insert(*sha, Slot::Uses(1));
            }
        }
        Some(Hold {
            owner: self.clone(),
            sha: *sha,
        })
    }

    /// Prend une place, en attendant la fin d'un retrait (bloquant).
    pub fn hold(self: &Arc<Self>, sha: &Sha) -> Hold {
        loop {
            if let Some(h) = self.try_hold(sha) {
                return h;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn begin_delete(&self, sha: &Sha) -> bool {
        let mut m = self.lock();
        if m.contains_key(sha) {
            return false;
        }
        m.insert(*sha, Slot::Deleting);
        true
    }

    fn end_delete(&self, sha: &Sha) {
        let mut m = self.lock();
        if m.get(sha) == Some(&Slot::Deleting) {
            m.remove(sha);
        }
    }

    /// Une sauvegarde recopie les objets : aucun objet n'est retiré tant
    /// que la garde vit.
    pub fn pause(&self) -> std::sync::RwLockWriteGuard<'_, ()> {
        self.pause.write().unwrap_or_else(|p| p.into_inner())
    }

    /// Des objets ont perdu leur dernière référence dans une transaction
    /// validée. `durable` : validée avec `fsync` ; sinon ils attendent la
    /// validation durable suivante.
    pub(crate) fn orphaned(&self, shas: Vec<Sha>, durable: bool) {
        let wake = {
            let mut o = self.orphans.lock().unwrap_or_else(|p| p.into_inner());
            if durable {
                let parked = std::mem::take(&mut o.parked);
                o.ready.extend(parked);
                o.ready.extend(shas);
            } else {
                o.parked.extend(shas);
            }
            durable && !o.ready.is_empty()
        };
        if wake && let Some(f) = &*self.wake.read().unwrap_or_else(|p| p.into_inner()) {
            f();
        }
    }

    /// Un objet à réexaminer au prochain `reap` (place rendue sans que
    /// l'objet ait été référencé, retrait remis pendant une sauvegarde).
    pub fn orphan(&self, sha: Sha) {
        self.orphans.lock().unwrap_or_else(|p| p.into_inner()).ready.insert(sha);
    }

    /// Ce que le serveur lance quand des objets sont à retirer.
    pub fn on_orphans(&self, wake: Box<dyn Fn() + Send + Sync>) {
        *self.wake.write().unwrap_or_else(|p| p.into_inner()) = Some(wake);
    }

    /// Admet dans les quotas un objet de `bytes` octets que `account`
    /// (0 : aucun compte) fait ranger pour une action en cours (rapport
    /// n° 63, G1). `stored` : ce que la base compte déjà (application,
    /// compte). `fresh` : l'objet n'est pas encore dans le magasin ; un
    /// contenu déjà rangé ne pèse pas une seconde fois sur l'application.
    ///
    /// Les octets en cours s'ajoutent aux octets rangés. Une seule
    /// tolérance : un compte (ou une application) sans autre objet en
    /// cours est admis même au-delà, parce que l'action peut retirer un
    /// fichier dans la même transaction (remplacement) ; la transaction
    /// juge alors le compte exact (`link`). Un appelant ne tient donc
    /// jamais plus d'un objet en cours au-delà de son quota. `None` : refus
    /// (`quota_exceeded`).
    pub fn reserve(
        self: &Arc<Self>,
        account: u64,
        bytes: u64,
        fresh: bool,
        quota: &Quota,
        stored: (u64, u64),
    ) -> Option<Reservation> {
        let mut r = self.reserved.lock().unwrap_or_else(|p| p.into_inner());
        let app_bytes = if fresh { bytes } else { 0 };
        if let Some(max) = quota.max_bytes
            && r.count > 0
            && stored.0.saturating_add(r.total).saturating_add(app_bytes) > max
        {
            return None;
        }
        let mut account_bytes = 0;
        if account != 0 {
            let held = r.accounts.get(&account).copied();
            if let (Some(max), Some(held)) = (quota.max_account_bytes, held)
                && stored.1.saturating_add(held).saturating_add(bytes) > max
            {
                return None;
            }
            // Zéro octet ne s'inscrit pas : l'entrée ne serait pas rendue.
            if bytes > 0 {
                *r.accounts.entry(account).or_insert(0) += bytes;
                account_bytes = bytes;
            }
        }
        r.total += app_bytes;
        r.count += 1;
        Some(Reservation {
            owner: self.clone(),
            account,
            app_bytes,
            account_bytes,
        })
    }

    /// Ce que les actions en cours tiennent.
    pub fn in_flight(&self) -> InFlight {
        let r = self.reserved.lock().unwrap_or_else(|p| p.into_inner());
        InFlight {
            bytes: r.total,
            objects: r.count,
        }
    }

    /// Octets en cours pour `account`.
    pub fn in_flight_of(&self, account: u64) -> u64 {
        let r = self.reserved.lock().unwrap_or_else(|p| p.into_inner());
        r.accounts.get(&account).copied().unwrap_or(0)
    }

    /// Objets en attente de retrait.
    pub fn orphans(&self) -> usize {
        let o = self.orphans.lock().unwrap_or_else(|p| p.into_inner());
        o.ready.len() + o.parked.len()
    }
}

/// Retire du magasin les objets qui ont perdu leur dernière référence
/// (rapport n° 60, G1) : une ligne supprimée ou un fichier remplacé rend
/// ses octets tout de suite, et un compte sous son quota ne remplit plus le
/// disque en envoyant puis en supprimant. Même protocole que `collect` :
/// l'objet est marqué, la base relue, puis il est retiré ; un envoi du même
/// contenu qui le trouve marqué attend et le range de nouveau. Un objet
/// qu'un envoi tient, ou tout objet pendant une sauvegarde qui recopie le
/// magasin, reste dans la file : il est repris à l'appel suivant, et par le
/// ramasse-miettes en dernier recours. Rend le nombre d'objets retirés.
pub fn reap(store: &Store, objects: &dyn ObjectStore) -> Result<u64, StoreError> {
    let inflight = store.inflight();
    let Ok(_shared) = inflight.pause.try_read() else {
        return Ok(0);
    };
    let todo: Vec<Sha> = {
        let mut o = inflight.orphans.lock().unwrap_or_else(|p| p.into_inner());
        o.ready.drain().collect()
    };
    let mut removed = 0;
    let mut failure = None;
    for sha in todo {
        if failure.is_some() {
            inflight.orphan(sha);
            continue;
        }
        match reap_one(store, objects, &inflight, &sha) {
            Ok(Reaped::Removed) => removed += 1,
            Ok(Reaped::Referenced) => {}
            // Tenu par un envoi : celui-ci le référencera, ou rendra sa
            // place et le remettra dans la file.
            Ok(Reaped::Held) => {}
            Err(e) => {
                inflight.orphan(sha);
                failure = Some(e);
            }
        }
    }
    match failure {
        Some(e) => Err(e),
        None => Ok(removed),
    }
}

enum Reaped {
    Removed,
    Referenced,
    Held,
}

fn reap_one(store: &Store, objects: &dyn ObjectStore, inflight: &Inflight, sha: &Sha) -> Result<Reaped, StoreError> {
    if !inflight.begin_delete(sha) {
        return Ok(Reaped::Held);
    }
    // Relue après la marque : une action validée entre-temps a rendu sa
    // place, mais sa référence est dans la base.
    let referenced = store.read().and_then(|r| r.contains(TREE_OBJECTS, sha));
    let outcome = match referenced {
        Ok(false) => objects.delete(sha).map(|_| Reaped::Removed).map_err(StoreError::from),
        Ok(true) => Ok(Reaped::Referenced),
        Err(e) => Err(e),
    };
    inflight.end_delete(sha);
    outcome
}

/// Rend la place `hold` et retire son objet si plus rien ne le référence ni
/// ne le tient : la sortie de tout envoi, que son action ait écrit ou non.
/// Pendant une sauvegarde, le retrait est remis (`reap`).
pub fn release(store: &Store, objects: &dyn ObjectStore, hold: Hold) -> Result<bool, StoreError> {
    let inflight = hold.owner.clone();
    let sha = hold.sha;
    drop(hold);
    let Ok(_shared) = inflight.pause.try_read() else {
        inflight.orphan(sha);
        return Ok(false);
    };
    match reap_one(store, objects, &inflight, &sha) {
        Ok(Reaped::Removed) => Ok(true),
        Ok(_) => Ok(false),
        Err(e) => {
            inflight.orphan(sha);
            Err(e)
        }
    }
}

/// Retire tout de suite l'objet tenu par `hold`, si aucune ligne ne le
/// référence et qu'aucun autre envoi ne le tient (rapport n° 59, G2) :
/// l'objet d'une action refusée, ou d'une action qui n'a rien écrit, ne
/// reste pas sur le disque jusqu'au ramasse-miettes. La place est rendue
/// dans tous les cas. Même protocole que `collect` (voir `release`, que
/// ceci appelle). Rapport n° 60, G2 : le retrait n'est plus abandonné quand
/// un autre retrait est en cours (ils se font ensemble) ; pendant une
/// sauvegarde qui recopie les objets, il est remis dans la file de `reap`.
/// Rend vrai si l'objet a été retiré.
pub fn discard(store: &Store, objects: &dyn ObjectStore, hold: Hold) -> Result<bool, StoreError> {
    release(store, objects, hold)
}

/// Délai avant qu'un objet sans référence soit retiré : un envoi en cours
/// dans un autre processus (passation), une sauvegarde qui le recopie, ont
/// fini bien avant.
pub const GC_GRACE: Duration = Duration::from_secs(3600);

/// Un fichier d'attente plus vieux que ceci est un reste d'arrêt brutal.
pub const SPOOL_GRACE: Duration = Duration::from_secs(24 * 3600);

/// Le processus qui a créé le fichier d'attente `name`
/// (`<pid>-<n>-<nanos>.part`, voir `Spool::create`).
fn spool_pid(name: &str) -> Option<u32> {
    let stem = name.strip_suffix(".part")?;
    let mut it = stem.split('-');
    let pid = it.next()?.parse().ok()?;
    let rest: Vec<&str> = it.collect();
    (rest.len() == 2
        && rest
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())))
    .then_some(pid)
}

/// Retire de `dir` les fichiers d'attente d'un processus qui n'existe plus
/// (arrêt brutal pendant un envoi ; rapport n° 59, m5) : au démarrage du
/// serveur, sans attendre `SPOOL_GRACE`. Seuls les noms qu'écrit Lingot ;
/// ceux de ce processus et d'un processus vivant (passation en cours)
/// restent. Sans `/proc`, rien n'est retiré : le ramasse-miettes s'en
/// charge après `SPOOL_GRACE`. Rend le nombre de fichiers retirés.
pub fn sweep_spools(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let me = std::process::id();
    let mut removed = 0;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(pid) = spool_pid(&name) else { continue };
        if pid == me || crate::backup::process_alive(pid) != Some(false) {
            continue;
        }
        let is_file = e.path().symlink_metadata().is_ok_and(|m| m.is_file());
        if is_file && std::fs::remove_file(e.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// `sweep_spools`, au démarrage du serveur (rapport n° 60, m9). Dans un
/// conteneur le serveur porte le même numéro de processus à chaque
/// démarrage : un fichier d'attente à ce numéro que ce processus n'a pas
/// créé est le reste d'un arrêt brutal, et il est retiré lui aussi.
pub fn sweep_spools_at_start(dir: &Path) -> u64 {
    let mut removed = sweep_spools(dir);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return removed;
    };
    let me = std::process::id();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if spool_pid(&name) != Some(me) {
            continue;
        }
        let path = e.path();
        let left = path.symlink_metadata().is_ok_and(|m| m.is_file()) && !own_spools().contains(&path);
        if left && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Ce que le ramasse-miettes a fait.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Collected {
    /// Objets vus dans le magasin.
    pub seen: u64,
    /// Objets sans référence retirés.
    pub deleted: u64,
    /// Objets sans référence gardés : plus récents que le délai, ou pris
    /// par un envoi en cours.
    pub kept: u64,
    /// Fichiers d'attente abandonnés retirés.
    pub spools: u64,
}

/// Retire les objets qu'aucune référence ne nomme et qui ont plus de
/// `grace` : ligne supprimée, fichier remplacé, envoi abandonné ou action
/// en échec. Sûr face aux écritures concurrentes : un objet pris par un
/// envoi en cours (`Inflight`) est épargné, et la base est relue après
/// l'avoir marqué. Retire aussi les fichiers d'attente de plus de
/// `SPOOL_GRACE`.
pub fn collect(
    store: &Store,
    objects: &dyn ObjectStore,
    inflight: &Inflight,
    grace: Duration,
    now: SystemTime,
) -> Result<Collected, StoreError> {
    let _shared = inflight.pause.read().unwrap_or_else(|p| p.into_inner());
    let mut done = Collected::default();
    let limit = micros(now) - grace.as_micros() as i64;
    let mut old: Vec<Sha> = Vec::new();
    objects.list(&mut |sha, at| {
        done.seen += 1;
        if at <= limit {
            old.push(sha);
        } else {
            done.kept += 1;
        }
        true
    })?;
    for chunk in old.chunks(1024) {
        let candidates: Vec<Sha> = {
            let r = store.read()?;
            let mut out = Vec::new();
            for sha in chunk {
                if !r.contains(TREE_OBJECTS, sha)? {
                    out.push(*sha);
                }
            }
            out
        };
        for sha in candidates {
            if !inflight.begin_delete(&sha) {
                done.kept += 1;
                continue;
            }
            // Relue après la marque : une action validée entre-temps a
            // rendu sa place, mais sa référence est dans la base.
            let referenced = store.read().and_then(|r| r.contains(TREE_OBJECTS, &sha));
            let outcome = match referenced {
                Ok(false) => objects.delete(&sha).map(|_| true).map_err(StoreError::from),
                Ok(true) => Ok(false),
                Err(e) => Err(e),
            };
            inflight.end_delete(&sha);
            if outcome? {
                done.deleted += 1;
            }
        }
    }
    // Fichiers d'attente laissés par un arrêt brutal.
    let spool_limit = micros(now) - SPOOL_GRACE.as_micros() as i64;
    if let Ok(dir) = std::fs::read_dir(objects.spool_dir()) {
        for e in dir.flatten() {
            let stale = e
                .metadata()
                .ok()
                .filter(|m| m.is_file())
                .and_then(|m| m.modified().ok())
                .is_some_and(|t| micros(t) <= spool_limit);
            if stale && std::fs::remove_file(e.path()).is_ok() {
                done.spools += 1;
            }
        }
    }
    Ok(done)
}

// ---------------------------------------------------------------------------
// Contrôle et migration.

/// Un défaut du magasin : une référence dont l'objet manque, ou ne
/// correspond plus à son empreinte.
#[derive(Debug, PartialEq, Eq)]
pub struct Damage {
    pub sha: Sha,
    pub missing: bool,
}

/// Contrôle chaque objet référencé : présent, de la bonne taille, et (si
/// `deep`) de la bonne empreinte.
pub fn verify(r: &impl Reader, objects: &dyn ObjectStore, deep: bool) -> Result<(u64, Vec<Damage>), StoreError> {
    let mut all: Vec<(Sha, u64)> = Vec::new();
    r.scan(TREE_OBJECTS, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        if let (Ok(sha), true) = (<[u8; 32]>::try_from(k), v.len() == 16) {
            all.push((sha, u64_at(v, 8)));
        }
        Ok(true)
    })?;
    let mut damaged = Vec::new();
    for (sha, size) in &all {
        let found = objects.size(sha)?;
        if found != Some(*size) {
            damaged.push(Damage {
                sha: *sha,
                missing: found.is_none(),
            });
            continue;
        }
        // Un objet envoyé directement au seau n'a pas d'empreinte : sa
        // présence et sa taille sont tout ce qui se contrôle.
        if deep && !is_opaque(sha) {
            let mut h = Hasher::new();
            let mut rd = objects.read(sha, 0, *size)?;
            let mut buf = vec![0u8; 1 << 16];
            loop {
                let n = rd.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            if h.finish() != *sha {
                damaged.push(Damage {
                    sha: *sha,
                    missing: false,
                });
            }
        }
    }
    Ok((all.len() as u64, damaged))
}

/// Une ligne qui porte un objet : sa table, son identifiant, la colonne
/// `file` et le nom du fichier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    pub table: String,
    pub id: u64,
    pub column: String,
    pub name: String,
}

/// Les lignes qui portent chacun des objets `shas` (rapport n° 59, M2 :
/// `storage verify` ne nommait que l'empreinte). Un historique ne porte pas
/// de contenu : il n'est pas parcouru.
pub fn holders(
    r: &impl Reader,
    schema: &crate::schema::Schema,
    shas: &[Sha],
) -> Result<HashMap<Sha, Vec<Holder>>, StoreError> {
    let mut out: HashMap<Sha, Vec<Holder>> = HashMap::new();
    if shas.is_empty() {
        return Ok(out);
    }
    // Les références qui mènent à l'un de ces objets.
    let mut refs: HashMap<u64, Sha> = HashMap::new();
    r.scan(TREE_FILE_REFS, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        if let (Ok(id), Some(f)) = (<[u8; 8]>::try_from(k), FileRef::decode(v))
            && shas.contains(&f.sha)
        {
            refs.insert(u64::from_be_bytes(id), f.sha);
        }
        Ok(true)
    })?;
    for t in &schema.tables {
        if crate::schema::history_base(&t.name).is_some() {
            continue;
        }
        let cols: Vec<usize> = (0..t.cols.len())
            .filter(|c| t.cols[*c].ty == crate::value::ColType::File)
            .collect();
        if cols.is_empty() {
            continue;
        }
        r.scan(t.tree, Bound::Unbounded, Bound::Unbounded, &mut |k, row| {
            let Ok(key) = <[u8; 8]>::try_from(k) else {
                return Ok(true);
            };
            let id = u64::from_be_bytes(key);
            if !t.layout.is_well_formed(row) {
                return Ok(true);
            }
            for &c in &cols {
                if let crate::value::Value::File(f) = t.layout.get(row, id, c)
                    && let Some(sha) = refs.get(&f.blob)
                {
                    out.entry(*sha).or_default().push(Holder {
                        table: t.name.clone(),
                        id,
                        column: t.cols[c].name.to_string(),
                        name: f.name.to_string(),
                    });
                }
            }
            Ok(true)
        })?;
    }
    Ok(out)
}

/// Ce que la migration a déplacé.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Migrated {
    pub files: u64,
    pub bytes: u64,
}

/// Déplace dans le magasin les contenus que la base garde encore (arbre
/// `files`, bases d'avant le magasin), par paquets de `batch` : chaque
/// contenu est rangé, puis sa référence passe au magasin dans une
/// transaction durable. Interrompue, elle reprend où elle s'était arrêtée.
/// Les contenus déplacés ne sont au compte d'aucun utilisateur.
pub fn migrate_legacy(
    store: &Store,
    objects: &dyn ObjectStore,
    batch: usize,
    stop: &dyn Fn() -> bool,
) -> Result<Migrated, StoreError> {
    let mut done = Migrated::default();
    loop {
        if stop() {
            return Ok(done);
        }
        let mut moved: Vec<(u64, Sha, u64)> = Vec::new();
        {
            let r = store.read()?;
            let mut err: Option<io::Error> = None;
            r.scan(TREE_FILES, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
                let Ok(a) = <[u8; 8]>::try_from(k) else {
                    return Ok(true);
                };
                let sha = sha256(v);
                if let Err(e) = objects.put_bytes(&sha, v) {
                    err = Some(e);
                    return Ok(false);
                }
                moved.push((u64::from_be_bytes(a), sha, v.len() as u64));
                Ok(moved.len() < batch)
            })?;
            if let Some(e) = err {
                return Err(e.into());
            }
        }
        if moved.is_empty() {
            return Ok(done);
        }
        store.write(true, |w| {
            for (reference, sha, size) in &moved {
                if !w.del(TREE_FILES, &id_key(*reference))? {
                    continue;
                }
                let f = FileRef {
                    sha: *sha,
                    size: *size,
                    owner: 0,
                };
                link(w, *reference, f, &Quota::default(), true).map_err(|e| match e {
                    LinkError::Store(e) => e,
                    _ => StoreError("quota".into()),
                })?;
                done.files += 1;
                done.bytes += size;
            }
            w.forget_undo();
            Ok::<_, StoreError>(())
        })?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lingot-objects-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn hex_round_trip_and_strict_parsing() {
        let s = sha256(b"abc");
        let h = hex(&s);
        assert_eq!(h, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(parse_hex(&h), Some(s));
        assert_eq!(parse_hex(&h.to_uppercase()), None);
        assert_eq!(parse_hex(&h[..63]), None);
        assert_eq!(parse_hex("../../etc/passwd"), None);
    }

    #[test]
    fn a_local_object_lives_under_its_fingerprint_only() {
        let d = dir("local");
        let o = LocalObjects::new(d.join("objects"));
        let sha = sha256(b"hello");
        o.put_bytes(&sha, b"hello").unwrap();
        let p = o.path_of(&sha);
        assert!(p.starts_with(d.join("objects")));
        assert_eq!(std::fs::read(&p).unwrap(), b"hello");
        let mut part = String::new();
        o.read(&sha, 1, 3).unwrap().read_to_string(&mut part).unwrap();
        assert_eq!(part, "ell");
        let mut seen = Vec::new();
        o.list(&mut |s, _| {
            seen.push(s);
            true
        })
        .unwrap();
        assert_eq!(seen, vec![sha]);
        o.delete(&sha).unwrap();
        o.delete(&sha).unwrap();
        assert_eq!(o.size(&sha).unwrap(), None);
        // Le dossier d'attente est vide : rien n'y reste.
        assert_eq!(std::fs::read_dir(o.spool_dir()).unwrap().count(), 0);
    }

    #[test]
    fn a_spool_over_its_bound_writes_nothing_more_and_disappears() {
        let d = dir("spool");
        let mut s = Spool::create(&d, 4).unwrap();
        s.write(b"abc").unwrap();
        s.write(b"defgh").unwrap();
        assert!(s.over());
        assert_eq!(s.size(), 8);
        assert!(s.finish().is_err());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
        let mut s = Spool::create(&d, 100).unwrap();
        s.write(b"%PDF-1.7").unwrap();
        let done = s.finish().unwrap();
        assert_eq!(
            (done.size, done.kind, done.sha),
            (8, FileKind::Pdf, sha256(b"%PDF-1.7"))
        );
        let p = done.path().to_path_buf();
        drop(done);
        assert!(!p.exists());
    }

    /// Une base d'avant le magasin (contenus dans l'arbre `files`) : la
    /// migration range chaque contenu dans le magasin, passe sa référence à
    /// `files/refs`, vide l'arbre `files`, et la base compactée rapetisse.
    #[test]
    fn legacy_contents_move_to_the_store_and_the_data_file_shrinks() {
        let d = dir("migrate");
        let data = d.join("data.redb");
        let trees: Vec<String> = crate::schema::SYS_TREES.iter().map(|s| s.to_string()).collect();
        let store = Store::open(&data, &trees, 8 << 20).unwrap();
        let contents: Vec<Vec<u8>> = (0..40u8).map(|i| vec![i; 200_000 + i as usize]).collect();
        store
            .write(true, |w| {
                for (i, c) in contents.iter().enumerate() {
                    w.put(TREE_FILES, &id_key(i as u64 + 1), c)?;
                }
                // Le même contenu sous deux références.
                w.put(TREE_FILES, &id_key(100), &contents[0])?;
                Ok::<_, StoreError>(())
            })
            .unwrap();
        let before = std::fs::metadata(&data).unwrap().len();
        let objects = LocalObjects::beside(&data);
        let m = migrate_legacy(&store, &objects, 7, &|| false).unwrap();
        assert_eq!(m.files, 41);
        let u = usage(&store.read().unwrap()).unwrap();
        assert_eq!((u.refs, u.objects, u.legacy), (41, 40, 0));
        for (i, c) in contents.iter().enumerate() {
            let r = store.read().unwrap();
            assert_eq!(content(&r, &objects, i as u64 + 1).unwrap().as_ref(), Some(c));
        }
        assert_eq!(
            content(&store.read().unwrap(), &objects, 100).unwrap().as_ref(),
            Some(&contents[0])
        );
        // Rien à refaire.
        assert_eq!(migrate_legacy(&store, &objects, 7, &|| false).unwrap().files, 0);
        store.compact().unwrap();
        drop(store);
        let after = std::fs::metadata(&data).unwrap().len();
        assert!(after * 4 < before, "{before} -> {after}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_hold_keeps_the_collector_away_until_it_is_dropped() {
        let f = Inflight::new();
        let sha = sha256(b"x");
        let h = f.try_hold(&sha).unwrap();
        assert!(!f.begin_delete(&sha));
        drop(h);
        assert!(f.begin_delete(&sha));
        assert!(f.try_hold(&sha).is_none());
        f.end_delete(&sha);
        assert!(f.try_hold(&sha).is_some());
    }
}

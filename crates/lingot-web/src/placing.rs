//! Rangement des fichiers d'une action dans le magasin d'objets, avant sa
//! transaction (rapport n° 63, G1).
//!
//! Un fichier reçu, une image réduite ou un fichier produit par une
//! fonction d'extension est rangé hors du fil d'écriture, puis la
//! transaction le référence. Entre les deux, l'objet n'appartient à aucune
//! ligne. Trois règles tiennent cet intervalle :
//!
//! - **la place suit l'objet, pas la requête.** L'écriture se fait sur un
//!   fil bloquant ; la garde `Kept` naît sur ce fil, avant le premier
//!   octet, et c'est sa fin qui retire l'objet si rien ne le référence. Une
//!   requête abandonnée pendant l'écriture lâche l'attente, pas la garde :
//!   le fil va au bout, rend la garde à personne, et l'objet part. Avant,
//!   la place vivait dans la requête : coupée pendant l'écriture, elle
//!   laissait un objet que rien ne retirait avant une heure ;
//! - **l'objet compte dans les quotas dès qu'il est admis**
//!   (`Inflight::reserve`), avant d'être écrit : un compte ne tient pas
//!   dans le magasin, par des requêtes en cours, plus que son quota (à un
//!   objet près, voir `reserve`) ;
//! - **l'écriture va au bout.** L'action part au fil d'écriture dans une
//!   tâche détachée qui garde les places jusqu'à la validation
//!   (`Placed::suspend`) : une requête abandonnée pendant que son écriture
//!   attend ne fait plus retirer un objet que la transaction va
//!   référencer.

use lingot_store::Store;
use lingot_store::objects::{Hold, Reservation, Sha, Spooled};
use std::sync::Arc;
use std::time::Duration;

/// Un fichier à ranger dans le magasin d'objets.
pub(crate) enum Placing {
    /// Reçu en flux sur le disque.
    Spooled(Spooled),
    /// Produit en mémoire (image réduite, fichier d'un module), avec son
    /// empreinte.
    Bytes(Sha, Vec<u8>),
}

impl Placing {
    fn sha(&self) -> Sha {
        match self {
            Placing::Spooled(s) => s.sha,
            Placing::Bytes(sha, _) => *sha,
        }
    }

    fn size(&self) -> u64 {
        match self {
            Placing::Spooled(s) => s.size,
            Placing::Bytes(_, b) => b.len() as u64,
        }
    }
}

/// Pourquoi un fichier n'a pas été rangé.
#[derive(Debug)]
pub(crate) enum Refused {
    /// Les objets en cours et les fichiers rangés du compte, ou de
    /// l'application, dépasseraient un quota : `quota_exceeded`.
    Quota,
    /// Le magasin refuse l'écriture.
    Store(String),
}

/// Un objet rangé pour une action en cours : sa place face au
/// ramasse-miettes, et sa part des quotas. Lâchée armée, elle retire
/// l'objet si aucune ligne ne le référence et qu'aucun autre envoi ne le
/// tient (`objects::release`), sur le fil où elle tombe.
pub(crate) struct Kept {
    store: Arc<Store>,
    hold: Option<Hold>,
    _reserved: Option<Reservation>,
    armed: bool,
    /// Déjà confiée à un fil bloquant : si ce fil ne tourne pas (arrêt du
    /// serveur), la place est rendue sans retrait.
    deferred: bool,
}

impl Kept {
    /// Une place déjà prise, sans part de quota (envoi direct au seau,
    /// compté à part).
    pub(crate) fn held(store: Arc<Store>, hold: Hold) -> Kept {
        Kept {
            store,
            hold: Some(hold),
            _reserved: None,
            armed: true,
            deferred: false,
        }
    }
}

impl Kept {
    /// Rend la place sur ce fil (bloquant) : l'objet part s'il est sans
    /// référence.
    fn release(mut self) {
        self.release_here();
    }

    fn release_here(&mut self) {
        let Some(hold) = self.hold.take() else { return };
        if !self.armed {
            return;
        }
        let objects = self.store.objects();
        if let Err(e) = lingot_store::objects::release(&self.store, &*objects, hold) {
            eprintln!("lingot: cannot remove an unreferenced object: {e}");
        }
    }
}

impl Drop for Kept {
    /// Lâchée sans `release` (requête abandonnée, erreur) : le retrait parle
    /// au disque ou au seau, donc il part sur un fil bloquant quand le
    /// serveur en a ; la part des quotas le suit.
    fn drop(&mut self) {
        if self.hold.is_none() || !self.armed || self.deferred {
            return;
        }
        match tokio::runtime::Handle::try_current() {
            Ok(rt) => {
                let mut moved = Kept {
                    store: self.store.clone(),
                    hold: self.hold.take(),
                    _reserved: self._reserved.take(),
                    armed: true,
                    deferred: true,
                };
                rt.spawn_blocking(move || moved.release_here());
            }
            Err(_) => self.release_here(),
        }
    }
}

/// Les objets rangés pour une action, tenus jusqu'à sa fin. Rapport n° 59,
/// G2 : un objet créé par cet envoi et que rien ne référence à la fin
/// (action refusée ou défaite, action qui n'a rien écrit) est retiré tout
/// de suite, pas une heure plus tard par le ramasse-miettes.
pub(crate) struct Placed {
    items: Vec<Kept>,
}

impl Placed {
    pub(crate) fn new() -> Placed {
        Placed { items: Vec::new() }
    }

    pub(crate) fn push(&mut self, kept: Kept) {
        self.items.push(kept);
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// L'action part au fil d'écriture : tant qu'elle n'est pas revenue,
    /// lâcher ces places ne retire rien (la transaction peut encore
    /// référencer les objets ; le ramasse-miettes s'en chargera sinon).
    pub(crate) fn suspend(&mut self) {
        for k in &mut self.items {
            k.armed = false;
        }
    }

    /// L'action est revenue du fil d'écriture.
    pub(crate) fn resume(&mut self) {
        for k in &mut self.items {
            k.armed = true;
        }
    }

    /// L'action est finie : rend les places, et retire ce qui est resté sans
    /// référence.
    pub(crate) async fn settle(mut self) {
        let items = std::mem::take(&mut self.items);
        if !items.is_empty() {
            let _ = tokio::task::spawn_blocking(move || items.into_iter().for_each(Kept::release)).await;
        }
    }
}

impl Drop for Placed {
    /// Sortie avant la fin de l'action (refus, client parti) : même retrait,
    /// sans l'attendre, hors des fils du serveur quand il y en a.
    fn drop(&mut self) {
        let items = std::mem::take(&mut self.items);
        if !items.is_empty()
            && let Ok(rt) = tokio::runtime::Handle::try_current()
        {
            rt.spawn_blocking(move || items.into_iter().for_each(Kept::release));
        }
    }
}

/// Range `what` dans le magasin de `store` pour le compte `owner`, hors des
/// fils du serveur. La place est prise avant l'écriture (un retrait en
/// cours du même contenu est attendu), la part des quotas aussi. La garde
/// rendue tient les deux ; voir le module pour ce qui se passe quand
/// l'appelant n'attend plus.
pub(crate) async fn place(store: &Arc<Store>, what: Placing, owner: Option<u64>) -> Result<Kept, Refused> {
    let sha = what.sha();
    let inflight = store.inflight();
    let hold = loop {
        if let Some(h) = inflight.try_hold(&sha) {
            break h;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    let store = store.clone();
    let done = tokio::task::spawn_blocking(move || {
        let objects = store.objects();
        let account = owner.unwrap_or(0);
        let fresh = matches!(objects.size(&sha), Ok(None));
        let quota = store.quota();
        let stored = if quota.max_bytes.is_some() || quota.max_account_bytes.is_some() {
            let read = store.read().and_then(|r| {
                Ok((
                    lingot_store::objects::stored_bytes(&r)?,
                    lingot_store::objects::account_bytes(&r, account)?,
                ))
            });
            match read {
                Ok(s) => s,
                Err(e) => return Err(Refused::Store(format!("cannot read the storage quotas: {e}"))),
            }
        } else {
            (0, 0)
        };
        let Some(reserved) = inflight.reserve(account, what.size(), fresh, &quota, stored) else {
            return Err(Refused::Quota);
        };
        // La garde existe avant le premier octet écrit : toute sortie d'ici
        // (erreur, panique, appelant parti) passe par sa fin.
        let kept = Kept {
            store: store.clone(),
            hold: Some(hold),
            _reserved: Some(reserved),
            armed: true,
            deferred: false,
        };
        let put = match &what {
            Placing::Spooled(s) => s.place(&*objects),
            Placing::Bytes(sha, bytes) => objects.put_bytes(sha, bytes),
        };
        match put {
            Ok(()) => Ok(kept),
            Err(e) => Err(Refused::Store(format!("cannot store a received file: {e}"))),
        }
    })
    .await;
    match done {
        Ok(r) => r,
        Err(e) => Err(Refused::Store(format!("cannot store a received file: {e}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lingot_store::objects::{LocalObjects, ObjectRead, ObjectStore, Quota, sha256};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Un magasin local dont l'écriture attend qu'on la laisse passer.
    struct Slow {
        inner: LocalObjects,
        entered: AtomicBool,
        open: AtomicBool,
    }

    impl ObjectStore for Slow {
        fn kind(&self) -> &'static str {
            "local"
        }
        fn describe(&self) -> String {
            self.inner.describe()
        }
        fn spool_dir(&self) -> &Path {
            self.inner.spool_dir()
        }
        fn put_spooled(&self, sha: &Sha, size: u64, spool: &Path) -> std::io::Result<()> {
            self.inner.put_spooled(sha, size, spool)
        }
        fn put_bytes(&self, sha: &Sha, bytes: &[u8]) -> std::io::Result<()> {
            self.entered.store(true, Ordering::SeqCst);
            while !self.open.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(2));
            }
            self.inner.put_bytes(sha, bytes)
        }
        fn read(&self, sha: &Sha, start: u64, len: u64) -> std::io::Result<ObjectRead> {
            self.inner.read(sha, start, len)
        }
        fn size(&self, sha: &Sha) -> std::io::Result<Option<u64>> {
            self.inner.size(sha)
        }
        fn delete(&self, sha: &Sha) -> std::io::Result<()> {
            self.inner.delete(sha)
        }
        fn list(&self, f: &mut dyn FnMut(Sha, i64) -> bool) -> std::io::Result<()> {
            self.inner.list(f)
        }
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lingot-placing-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn open(name: &str, quota: Quota) -> (Arc<Store>, Arc<Slow>, PathBuf) {
        let d = dir(name);
        let trees: Vec<String> = lingot_store::schema::SYS_TREES.iter().map(|t| t.to_string()).collect();
        let store = Arc::new(Store::open(&d.join("data.redb"), &trees, 1 << 20).unwrap());
        let slow = Arc::new(Slow {
            inner: LocalObjects::new(d.join("objects")),
            entered: AtomicBool::new(false),
            open: AtomicBool::new(false),
        });
        store.set_objects(slow.clone(), quota);
        (store, slow, d)
    }

    async fn until(f: impl Fn() -> bool) {
        for _ in 0..2000 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        panic!("the condition never held");
    }

    /// Rapport n° 63, G1. La requête est abandonnée pendant que son fichier
    /// s'écrit : l'écriture va au bout, puis l'objet est retiré et sa part
    /// des quotas rendue. Avant la correction la place vivait dans la
    /// requête : l'objet restait, hors de tout compte, une heure.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn r63_a_request_dropped_while_its_file_is_written_leaves_no_object() {
        let (store, slow, d) = open("dropped", Quota::default());
        let bytes = vec![7u8; 4096];
        let sha = sha256(&bytes);
        let task = tokio::spawn({
            let store = store.clone();
            async move { place(&store, Placing::Bytes(sha, bytes), Some(1)).await.map(|_| ()) }
        });
        until(|| slow.entered.load(Ordering::SeqCst)).await;
        // L'objet compte déjà, avant d'être écrit.
        assert_eq!(store.inflight().in_flight().bytes, 4096);
        assert_eq!(store.inflight().in_flight_of(1), 4096);
        // Le client part : la requête n'attend plus l'écriture.
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        slow.open.store(true, Ordering::SeqCst);
        until(|| store.inflight().in_flight().objects == 0).await;
        until(|| slow.inner.size(&sha).unwrap().is_none()).await;
        assert_eq!(store.inflight().in_flight_of(1), 0);
        let mut left = 0;
        slow.inner
            .list(&mut |_, _| {
                left += 1;
                true
            })
            .unwrap();
        assert_eq!(left, 0, "nothing stays in the object store");
        let _ = std::fs::remove_dir_all(d);
    }

    /// Les objets en cours comptent dans le quota du compte et dans celui
    /// de l'application : le deuxième objet d'un compte au-delà de son
    /// quota est refusé avant d'être écrit, puis admis quand le premier a
    /// rendu sa part.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn r63_objects_in_flight_count_in_the_quotas() {
        let quota = Quota {
            max_bytes: Some(10_000),
            max_account_bytes: Some(5_000),
        };
        let (store, slow, d) = open("quota", quota);
        slow.open.store(true, Ordering::SeqCst);
        let file = |n: u8, len: usize| {
            let bytes = vec![n; len];
            Placing::Bytes(sha256(&bytes), bytes)
        };
        let a1 = place(&store, file(1, 3_000), Some(1)).await.unwrap();
        assert!(
            matches!(place(&store, file(2, 3_000), Some(1)).await, Err(Refused::Quota)),
            "3000 in flight + 3000 is over the 5000 of the account"
        );
        // Un autre compte a son propre quota, sous celui de l'application.
        let b1 = place(&store, file(3, 4_000), Some(2)).await.unwrap();
        assert!(
            matches!(place(&store, file(4, 4_000), Some(3)).await, Err(Refused::Quota)),
            "7000 in flight + 4000 is over the 10000 of the application"
        );
        assert_eq!(store.inflight().in_flight().bytes, 7_000);
        // Rien n'a été écrit pour les refus.
        assert!(slow.inner.size(&sha256(&vec![2u8; 3_000])).unwrap().is_none());
        assert!(slow.inner.size(&sha256(&vec![4u8; 4_000])).unwrap().is_none());
        // La part rendue (action finie), le compte est admis de nouveau.
        let mut placed = Placed::new();
        placed.push(a1);
        placed.settle().await;
        assert_eq!(store.inflight().in_flight_of(1), 0);
        let a2 = place(&store, file(2, 3_000), Some(1)).await.unwrap();
        drop((a2, b1));
        until(|| store.inflight().in_flight() == Default::default()).await;
        let _ = std::fs::remove_dir_all(d);
    }

    /// Un compte sans autre objet en cours est admis même si le fichier ne
    /// tient pas à côté de ce qu'il a déjà : l'action peut remplacer un
    /// fichier, et la transaction juge le compte exact.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn r63_one_object_in_flight_is_left_to_the_transaction() {
        let inflight = lingot_store::objects::Inflight::new();
        let quota = Quota {
            max_bytes: None,
            max_account_bytes: Some(5_000),
        };
        // 4000 octets rangés, 2000 de plus : au-delà, mais seul en cours.
        let first = inflight.reserve(1, 2_000, true, &quota, (4_000, 4_000));
        assert!(first.is_some());
        assert!(inflight.reserve(1, 10, true, &quota, (4_000, 4_000)).is_none());
        drop(first);
        assert!(inflight.reserve(1, 10, true, &quota, (4_000, 4_000)).is_some());
    }

    /// Pendant que l'action attend le fil d'écriture, lâcher les places ne
    /// retire rien : la transaction peut encore référencer l'objet.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn r63_a_suspended_place_removes_nothing() {
        let (store, slow, d) = open("suspended", Quota::default());
        slow.open.store(true, Ordering::SeqCst);
        let bytes = vec![9u8; 100];
        let sha = sha256(&bytes);
        let mut placed = Placed::new();
        placed.push(place(&store, Placing::Bytes(sha, bytes.clone()), None).await.unwrap());
        placed.suspend();
        drop(placed);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(slow.inner.size(&sha).unwrap(), Some(100));
        // Revenue du fil d'écriture sans référence : l'objet part.
        let mut placed = Placed::new();
        placed.push(place(&store, Placing::Bytes(sha, bytes), None).await.unwrap());
        placed.suspend();
        placed.resume();
        placed.settle().await;
        assert!(slow.inner.size(&sha).unwrap().is_none());
        let _ = std::fs::remove_dir_all(d);
    }
}

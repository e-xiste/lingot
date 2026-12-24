//! Réduction des images reçues (`photo file as image(1600)`), hors des fils
//! du serveur.
//!
//! En service (`lingot serve`, `lingot dev`), chaque image est réduite par un
//! processus à part, le binaire en cours relancé par `/proc/self/exe` en
//! `lingot __reduce-image <côté> <taille au plus> <octets>`, avec pour seule
//! variable d'environnement `MIMALLOC_ARENA_RESERVE` (`CHILD_ARENAS`), l'image sur son entrée, le résultat sur sa sortie. Le
//! processus se borne lui-même avant de lire l'image (`confine` : mémoire,
//! processeur, fichiers, aucun nouveau privilège). Un décodeur qui
//! paniquerait (le binaire s'arrête au lieu de dérouler la pile), bouclerait
//! ou déborderait sur une entrée hostile n'emporte que ce processus : il est
//! tué au bout de `DEADLINE`, ou par ses limites, et l'envoi reçoit
//! `not_an_image`. La mémoire du décodage est rendue au système à la sortie
//! du processus, pas gardée par l'allocateur du serveur.
//!
//! Sans binaire désigné (les essais qui montent un `App` dans leur propre
//! processus), la réduction se fait sur un fil bloquant du même processus.

use lingot_image::{Format, MAX_MEMORY, Refusal};
use std::path::PathBuf;
use std::sync::RwLock;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Durée d'une réduction, au plus, processus compris. Une photo de 12 Mpx
/// se réduit en moins d'une demi-seconde sur un demi-cœur.
pub const DEADLINE: Duration = Duration::from_secs(10);
/// Attente d'une place libre, au plus ; au-delà, 503.
pub const WAIT: Duration = Duration::from_secs(20);
/// Réserve d'adresses de l'allocateur (mimalloc, issue #2) dans le processus
/// de réduction : aucune. La réserve par défaut (1 Gio) dépasse son espace
/// d'adresses (`child_memory`) ; une réserve de 32 Mio faisait échouer toute
/// allocation plus grande qu'elle (les pixels d'une PNG de 3000 × 3000 :
/// 36 Mo), l'allocateur cherchant une nouvelle réserve au-delà de la borne
/// (contre-essai de #2). Sans réserve, chaque grande allocation est
/// demandée au système à sa taille. Le serveur garde la réserve par
/// défaut : avec 32 Mio, la page d'accueil de la Todo perdait 5 % de débit.
pub const CHILD_ARENAS: &str = "0";

/// Espace d'adresses du processus de réduction hors image et hors
/// réduction : le binaire projeté (12 Mio), la pile, l'allocateur.
const CHILD_BASE: u64 = 32 << 20;

/// Espace d'adresses accordé au processus qui réduit une image de `len`
/// octets (`RLIMIT_AS`) : la base, l'image, la réduction estimée
/// (`MAX_MEMORY`) et moitié autant de marge pour l'allocateur. Une entrée
/// qui dépasserait l'estimation voit son allocation refusée : le processus
/// s'arrête, l'envoi reçoit `not_an_image`, le serveur n'en sent rien.
pub fn child_memory(len: usize) -> u64 {
    CHILD_BASE + len as u64 + MAX_MEMORY + MAX_MEMORY / 2
}

/// Réductions simultanées : une par cœur, quatre au plus, et pas plus que
/// la moitié de la mémoire du groupe de contrôle n'en tient
/// (`child_memory` de la plus grande image admise) ; une au moins. Dans
/// 192 Mio (Fil), une ; sur huit cœurs et 512 Mio, une aussi, là où quatre
/// faisaient tuer le serveur par le noyau (rapport n° 45).
pub fn places(cores: usize, memory: Option<u64>, input_max: usize) -> usize {
    let by_memory = memory.map_or(usize::MAX, |m| (m / 2 / child_memory(input_max)) as usize);
    cores.clamp(1, 4).min(by_memory).max(1)
}

/// Le processus de réduction (`lingot __reduce-image`) : arguments lus,
/// limites posées, puis l'image réduite. Code 2 : arguments ou limites
/// refusés, lu par le serveur comme `not_an_image`.
pub fn run_worker(args: &[String]) -> i32 {
    let Some((side, max_bytes, len)) = lingot_image::worker::args(args) else {
        return 2;
    };
    if confine(len).is_err() {
        return 2;
    }
    lingot_image::worker::run(side, max_bytes, len)
}

/// Bornes du processus de réduction, posées par lui-même avant de lire
/// l'image, sans `unsafe` (`rustix`). Aucun nouveau privilège (un binaire
/// `setuid` lancé ne gagnerait rien) ; espace d'adresses et données
/// (`child_memory`) ; 11 s de processeur (le serveur le tue à 10 s) ;
/// aucun fichier ouvert de plus (les trois descripteurs hérités suffisent),
/// aucun fichier écrit, aucune image mémoire à l'arrêt. Pas de borne du
/// nombre de processus : `RLIMIT_NPROC` compte aussi les fils, et le
/// décodeur JPEG décode chaque composante sur un fil.
#[cfg(target_os = "linux")]
fn confine(len: usize) -> std::io::Result<()> {
    use rustix::process::{Resource, Rlimit, setrlimit};
    let both = |n: u64| Rlimit {
        current: Some(n),
        maximum: Some(n),
    };
    rustix::thread::set_no_new_privs(true).map_err(os)?;
    let memory = child_memory(len);
    let cpu = Rlimit {
        current: Some(DEADLINE.as_secs() + 1),
        maximum: Some(DEADLINE.as_secs() + 2),
    };
    for (resource, limit) in [
        (Resource::As, both(memory)),
        (Resource::Data, both(memory - CHILD_BASE / 2)),
        (Resource::Cpu, cpu),
        (Resource::Nofile, both(3)),
        (Resource::Fsize, both(0)),
        (Resource::Core, both(0)),
    ] {
        setrlimit(resource, limit).map_err(os)?;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn os(e: rustix::io::Errno) -> std::io::Error {
    std::io::Error::from_raw_os_error(e.raw_os_error())
}

#[cfg(not(target_os = "linux"))]
fn confine(_len: usize) -> std::io::Result<()> {
    Ok(())
}

/// Rend le serveur illisible par un autre processus du même compte : ni
/// `/proc/<pid>/environ` (les secrets passent par l'environnement), ni
/// `/proc/<pid>/mem`, ni `ptrace`, ni image mémoire après un arrêt. Le
/// processus de réduction, relancé par `execve`, ne l'hérite pas.
#[cfg(target_os = "linux")]
pub fn hide_from_same_user() -> std::io::Result<()> {
    rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable).map_err(os)?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub fn hide_from_same_user() -> std::io::Result<()> {
    Ok(())
}

/// Le binaire à relancer pour réduire : `/proc/self/exe`, qui désigne le
/// binaire en cours même s'il a été supprimé ou remplacé depuis le
/// démarrage (déploiement par renommage) : le serveur et le processus de
/// réduction sont toujours de la même version. Sans `/proc` (hors Linux,
/// `/proc` non monté), le chemin du binaire au démarrage.
pub fn self_binary() -> Option<PathBuf> {
    let proc = PathBuf::from("/proc/self/exe");
    if proc.exists() {
        Some(proc)
    } else {
        std::env::current_exe().ok()
    }
}

/// Issue d'une réduction.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Done(Format, Vec<u8>),
    Refused(Refusal),
    /// Toutes les places sont prises depuis `WAIT` : 503.
    Busy,
}

pub struct Reducer {
    /// Réductions en cours au plus (`places`). Chacune demande au plus
    /// `child_memory`.
    slots: tokio::sync::Semaphore,
    /// Le binaire `lingot` qui réduit dans un processus à part ; `None` :
    /// sur un fil bloquant de ce processus.
    worker: RwLock<Option<PathBuf>>,
    /// `DEADLINE`, plus court dans les essais.
    deadline: Duration,
}

impl Default for Reducer {
    fn default() -> Self {
        Self::new()
    }
}

impl Reducer {
    /// Une place par cœur, quatre au plus, sans regarder la mémoire.
    pub fn new() -> Reducer {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        Reducer::with_places(places(cores, None, 0))
    }

    pub fn with_places(n: usize) -> Reducer {
        Reducer {
            slots: tokio::sync::Semaphore::new(n.max(1)),
            worker: RwLock::new(None),
            deadline: DEADLINE,
        }
    }

    /// Places libres.
    pub fn free_places(&self) -> usize {
        self.slots.available_permits()
    }

    /// Désigne le binaire qui réduit dans un processus à part.
    pub fn set_worker(&self, path: Option<PathBuf>) {
        *self.worker.write().unwrap_or_else(|p| p.into_inner()) = path;
    }

    pub fn worker(&self) -> Option<PathBuf> {
        self.worker.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Réduit `data` pour tenir dans un carré de `side` px, en un fichier de
    /// `max_bytes` octets au plus (`max_file_bytes`) : au-delà,
    /// `Refusal::Oversized`, sans que rien de plus soit lu.
    pub async fn reduce(&self, data: &[u8], side: u32, max_bytes: usize) -> Outcome {
        // Ni JPEG, ni PNG, ni WebP : refusé sans rien lancer.
        if !lingot_image::readable(data) {
            return Outcome::Refused(Refusal::NotAnImage("only JPEG, PNG and WebP images are read"));
        }
        let Ok(Ok(_slot)) = tokio::time::timeout(WAIT, self.slots.acquire()).await else {
            return Outcome::Busy;
        };
        match self.worker() {
            Some(path) => in_child(&path, data, side, max_bytes, self.deadline).await,
            None => {
                let data = data.to_vec();
                let job = tokio::task::spawn_blocking(move || lingot_image::reduce_within(&data, side, max_bytes));
                match tokio::time::timeout(self.deadline, job).await {
                    Ok(Ok(Ok(r))) => Outcome::Done(r.format, r.bytes),
                    Ok(Ok(Err(refusal))) => Outcome::Refused(refusal),
                    _ => Outcome::Refused(Refusal::NotAnImage("the image could not be reduced in time")),
                }
            }
        }
    }
}

const FAILED: Outcome = Outcome::Refused(Refusal::NotAnImage("the image could not be read"));

async fn in_child(path: &PathBuf, data: &[u8], side: u32, max_bytes: usize, deadline: Duration) -> Outcome {
    let spawned = tokio::process::Command::new(path)
        .arg("__reduce-image")
        .arg(side.to_string())
        .arg(max_bytes.to_string())
        .arg(data.len().to_string())
        .env_clear()
        .env("MIMALLOC_ARENA_RESERVE", CHILD_ARENAS)
        .current_dir("/")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            eprintln!("lingot: cannot start the image reducer `{}`: {e}", path.display());
            return Outcome::Busy;
        }
    };
    let (Some(mut stdin), Some(mut stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return FAILED;
    };
    let run = async {
        let write = async {
            // Un processus qui s'arrête avant d'avoir tout lu ferme le tube :
            // l'erreur d'écriture est sans objet, sa réponse dit la suite.
            let _ = stdin.write_all(data).await;
            drop(stdin);
        };
        // L'octet de tête, puis l'image : `max_bytes` octets au plus (et un
        // pour voir le dépassement), lus dans le tampon qui sera rendu.
        let read = async {
            let head = lingot_image::worker::head(stdout.read_u8().await.ok());
            let mut img = Vec::new();
            if head.is_ok()
                && (&mut stdout)
                    .take(max_bytes as u64 + 1)
                    .read_to_end(&mut img)
                    .await
                    .is_err()
            {
                return None;
            }
            Some((head, img))
        };
        let ((), answer) = tokio::join!(write, read);
        let (head, img) = answer?;
        if img.len() > max_bytes {
            // Plus que la borne : le processus est tué sans être attendu.
            return Some(Outcome::Refused(Refusal::Oversized));
        }
        if !child.wait().await.is_ok_and(|s| s.success()) {
            return None;
        }
        Some(match head {
            Ok(format) if !img.is_empty() => Outcome::Done(format, img),
            Ok(_) => FAILED,
            Err(refusal) => Outcome::Refused(refusal),
        })
    };
    // Panique, signal, limite atteinte, sortie illisible, délai dépassé : le
    // processus est tué en même temps que `child` (`kill_on_drop`).
    tokio::time::timeout(deadline, run)
        .await
        .ok()
        .flatten()
        .unwrap_or(FAILED)
}

/// Nom d'origine d'une image réduite : son extension dit le format produit
/// (`IMG_0042.HEIC` devient `IMG_0042.jpg`). Le nom est nettoyé, puis sa
/// racine coupée pour que la racine et l'extension tiennent ensemble dans
/// `FILE_NAME_MAX_CHARS` : un nom de 300 caractères garde son `.jpg`.
pub fn reduced_name(name: &str, format: Format) -> String {
    let ext = match format {
        Format::Jpeg => "jpg",
        Format::Png => "png",
    };
    let name = lingot_store::value::clean_file_name(name);
    let stem = match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name.as_str(),
    };
    if stem.is_empty() {
        return format!("image.{ext}");
    }
    let room = lingot_store::value::FILE_NAME_MAX_CHARS - ext.len() - 1;
    let stem: String = stem.chars().take(room).collect();
    format!("{stem}.{ext}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_takes_the_extension_of_the_produced_format() {
        assert_eq!(reduced_name("IMG_0042.HEIC", Format::Jpeg), "IMG_0042.jpg");
        assert_eq!(reduced_name("sticker.webp", Format::Png), "sticker.png");
        assert_eq!(reduced_name("photo", Format::Jpeg), "photo.jpg");
        assert_eq!(reduced_name(".jpg", Format::Jpeg), ".jpg.jpg");
        assert_eq!(reduced_name("", Format::Jpeg), "image.jpg");
        assert_eq!(reduced_name("a.b.c.png", Format::Jpeg), "a.b.c.jpg");
    }

    /// Rapport n° 45 (D9) : un nom trop long perdait son extension, coupée
    /// après coup par `FileValue::received`. 24 décembre 2026 (issue #11) :
    /// la borne passe à 1 024 caractères, l'essai l'allonge d'autant.
    #[test]
    fn a_long_name_keeps_its_extension() {
        let long = format!("{}.HEIC", "x".repeat(1100));
        let name = reduced_name(&long, Format::Jpeg);
        assert!(name.ends_with(".jpg"), "{name}");
        assert_eq!(name.chars().count(), lingot_store::value::FILE_NAME_MAX_CHARS);
        let stored = lingot_store::value::FileValue::received(&name, b"\xFF\xD8\xFF");
        assert!(stored.name.ends_with(".jpg"), "{}", stored.name);
        // Plusieurs octets par caractère : compté en caractères.
        let wide = format!("{}.png", "é".repeat(1100));
        let name = reduced_name(&wide, Format::Png);
        assert!(name.ends_with(".png"));
        assert_eq!(name.chars().count(), lingot_store::value::FILE_NAME_MAX_CHARS);
        assert_eq!(reduced_name("a/b\\c.webp", Format::Jpeg), "c.jpg");
    }

    /// Rapport n° 45 (D2) : les places suivent aussi la mémoire du groupe de
    /// contrôle, pas seulement les cœurs.
    #[test]
    fn places_follow_the_memory_as_well_as_the_cores() {
        const MIB: u64 = 1 << 20;
        // Pas de limite : les cœurs, quatre au plus.
        assert_eq!(places(8, None, 16 << 20), 4);
        assert_eq!(places(2, None, 16 << 20), 2);
        assert_eq!(places(0, None, 16 << 20), 1);
        // Fil : 192 Mio, 12 Mio d'image au plus, huit cœurs : une place.
        assert_eq!(places(8, Some(192 * MIB), 12 << 20), 1);
        // 256 Mio sur quatre cœurs : une ; 1 Gio : quatre au plus.
        assert_eq!(places(4, Some(256 * MIB), 16 << 20), 1);
        assert!(places(8, Some(1024 * MIB), 16 << 20) >= 3);
        // Chaque place tient son processus entier dans la moitié de la mémoire.
        for mem in [192, 256, 512, 1024, 4096] {
            let n = places(8, Some(mem * MIB), 64 << 20) as u64;
            assert!(n == 1 || n * child_memory(64 << 20) <= mem * MIB / 2, "{mem}");
        }
        // La borne vaut la réduction estimée, l'image et la base.
        assert!(child_memory(16 << 20) >= MAX_MEMORY + (16 << 20));
        assert!(child_memory(16 << 20) <= 160 * MIB);
    }

    #[tokio::test]
    async fn a_non_image_is_refused_without_a_worker() {
        let r = Reducer::new();
        r.set_worker(Some(PathBuf::from("/nonexistent/lingot")));
        assert_eq!(
            r.reduce(b"GIF89a....", 256, 1000).await,
            Outcome::Refused(Refusal::NotAnImage("only JPEG, PNG and WebP images are read"))
        );
    }

    /// Un faux réducteur : un script shell à la place du binaire.
    fn script(name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("lingot-reducer-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("lingot");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        path
    }

    const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0 whatever";

    /// Un processus qui boucle est tué au délai ; un processus qui meurt
    /// d'un signal (la panique d'un décodeur arrête le binaire) ou qui sort
    /// en erreur donne `not_an_image`. Sans variable d'environnement.
    #[tokio::test]
    async fn a_hung_or_crashed_reducer_gives_not_an_image() {
        let unread = Outcome::Refused(Refusal::NotAnImage("the image could not be read"));
        let mut r = Reducer::new();
        r.deadline = Duration::from_millis(300);
        let pid_file = std::env::temp_dir().join(format!("lingot-reducer-{}-pid.txt", std::process::id()));
        let hung = script(
            "hung",
            &format!("echo $$ > {}\nwhile :; do :; done", pid_file.display()),
        );
        r.set_worker(Some(hung));
        let t = std::time::Instant::now();
        assert_eq!(r.reduce(JPEG, 256, 1000).await, unread);
        assert!(t.elapsed() < Duration::from_secs(5));
        // Le processus a été tué : son numéro ne désigne plus un processus vivant.
        let pid = std::fs::read_to_string(&pid_file).unwrap();
        let mut gone = false;
        for _ in 0..50 {
            let stat = std::fs::read_to_string(format!("/proc/{}/stat", pid.trim())).unwrap_or_default();
            // Absent, ou zombie (`Z`) en attente d'être recueilli.
            if stat.is_empty() || stat.split(") ").nth(1).is_some_and(|s| s.starts_with('Z')) {
                gone = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(gone, "the hung reducer {pid} is still running");

        r.set_worker(Some(script("abort", "kill -ABRT $$")));
        assert_eq!(r.reduce(JPEG, 256, 1000).await, unread);
        r.set_worker(Some(script("fail", "exit 3")));
        assert_eq!(r.reduce(JPEG, 256, 1000).await, unread);
        // Sortie admise : l'octet de tête dit la suite.
        r.set_worker(Some(script("large", "cat > /dev/null; printf 'lbecause'")));
        assert_eq!(
            r.reduce(JPEG, 256, 1000).await,
            Outcome::Refused(Refusal::TooLarge("the image is too large to be reduced"))
        );
        // Ni la configuration ni les secrets du serveur ne passent.
        let env = std::env::temp_dir().join(format!("lingot-reducer-{}-env.txt", std::process::id()));
        r.set_worker(Some(script("env", &format!("env > {}; printf 'n'", env.display()))));
        assert_eq!(r.reduce(JPEG, 256, 1000).await, unread);
        let seen = std::fs::read_to_string(&env).unwrap();
        assert!(!seen.contains("CARGO"), "{seen}");
        assert!(!seen.contains("HOME="), "{seen}");
    }

    /// Rapport n° 45 (D3) : la taille admise du fichier produit passe au
    /// processus, et le serveur n'en lit pas plus : une réponse de 8 Mio
    /// pour une borne de 1 000 octets est refusée après 1 001 octets lus,
    /// sans attendre la fin du processus.
    #[tokio::test]
    async fn the_server_reads_no_more_than_the_produced_file_bound() {
        let mut r = Reducer::new();
        r.deadline = Duration::from_secs(5);
        let args = std::env::temp_dir().join(format!("lingot-reducer-{}-args.txt", std::process::id()));
        r.set_worker(Some(script(
            "args",
            &format!("echo \"$@\" > {}; cat > /dev/null; printf 'o'", args.display()),
        )));
        assert_eq!(r.reduce(JPEG, 256, 1000).await, Outcome::Refused(Refusal::Oversized));
        assert_eq!(
            std::fs::read_to_string(&args).unwrap().trim(),
            format!("__reduce-image 256 1000 {}", JPEG.len())
        );
        // Un processus qui écrirait plus que la borne : coupé à la borne.
        r.set_worker(Some(script(
            "flood",
            "cat > /dev/null; printf 'j'; head -c 8388608 /dev/zero; sleep 30",
        )));
        let t = std::time::Instant::now();
        assert_eq!(r.reduce(JPEG, 256, 1000).await, Outcome::Refused(Refusal::Oversized));
        assert!(t.elapsed() < Duration::from_secs(4), "{:?}", t.elapsed());
        // Juste à la borne : rendu tel quel.
        r.set_worker(Some(script(
            "exact",
            "cat > /dev/null; printf 'p'; head -c 1000 /dev/zero",
        )));
        assert_eq!(
            r.reduce(JPEG, 256, 1000).await,
            Outcome::Done(Format::Png, vec![0; 1000])
        );
        // Une tête d'image sans image : illisible.
        r.set_worker(Some(script("empty", "cat > /dev/null; printf 'j'")));
        assert_eq!(r.reduce(JPEG, 256, 1000).await, FAILED);
    }

    #[tokio::test]
    async fn a_reducer_that_cannot_start_is_busy_not_a_refusal() {
        let r = Reducer::new();
        r.set_worker(Some(PathBuf::from("/nonexistent/lingot")));
        assert_eq!(r.reduce(b"\xFF\xD8\xFF\xE0", 256, 1000).await, Outcome::Busy);
    }

    /// Rapport n° 45 (D7) : le binaire relancé est celui en cours.
    #[test]
    fn the_reducer_is_the_running_binary() {
        let exe = self_binary().unwrap();
        if std::path::Path::new("/proc/self/exe").exists() {
            assert_eq!(exe, PathBuf::from("/proc/self/exe"));
        }
    }
}

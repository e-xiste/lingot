//! Réduction des images reçues (`photo file as image(1600)`), hors des fils
//! du serveur.
//!
//! En service (`lingot serve`, `lingot dev`), chaque image est réduite par un
//! processus à part, le même binaire lancé en `lingot __reduce-image <côté>`,
//! sans variable d'environnement, l'image sur son entrée, le résultat sur sa
//! sortie. Un décodeur qui paniquerait (le binaire s'arrête au lieu de
//! dérouler la pile), bouclerait ou déborderait sur une entrée hostile
//! n'emporte que ce processus : il est tué au bout de `DEADLINE`, et
//! l'envoi reçoit `not_an_image`. La mémoire du décodage est rendue au
//! système à la sortie du processus, pas gardée par l'allocateur du
//! serveur.
//!
//! Sans binaire désigné (les essais qui montent un `App` dans leur propre
//! processus), la réduction se fait sur un fil bloquant du même processus.

pub use lingot_image::worker::run as run_worker;
use lingot_image::{Format, Refusal};
use std::path::PathBuf;
use std::sync::RwLock;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Durée d'une réduction, au plus, processus compris. Une photo de 12 Mpx
/// se réduit en moins d'une demi-seconde sur un demi-cœur.
pub const DEADLINE: Duration = Duration::from_secs(10);
/// Attente d'une place libre, au plus ; au-delà, 503.
pub const WAIT: Duration = Duration::from_secs(20);
/// Réponse du processus lue au plus : l'image produite et son octet de tête.
const MAX_OUTPUT: u64 = (lingot_image::MAX_INPUT_BYTES as u64) + 1;

/// Issue d'une réduction.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Done(Format, Vec<u8>),
    Refused(Refusal),
    /// Toutes les places sont prises depuis `WAIT` : 503.
    Busy,
}

pub struct Reducer {
    /// Réductions en cours au plus : une par cœur disponible, quatre au
    /// plus. Chacune décode au plus `lingot_image::MAX_MEMORY` (64 Mio).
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
    pub fn new() -> Reducer {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        Reducer {
            slots: tokio::sync::Semaphore::new(cores.clamp(1, 4)),
            worker: RwLock::new(None),
            deadline: DEADLINE,
        }
    }

    /// Désigne le binaire qui réduit dans un processus à part.
    pub fn set_worker(&self, path: Option<PathBuf>) {
        *self.worker.write().unwrap_or_else(|p| p.into_inner()) = path;
    }

    pub fn worker(&self) -> Option<PathBuf> {
        self.worker.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Réduit `data` pour tenir dans un carré de `side` px.
    pub async fn reduce(&self, data: &[u8], side: u32) -> Outcome {
        // Ni JPEG, ni PNG, ni WebP : refusé sans rien lancer.
        if !lingot_image::readable(data) {
            return Outcome::Refused(Refusal::NotAnImage("only JPEG, PNG and WebP images are read"));
        }
        let Ok(Ok(_slot)) = tokio::time::timeout(WAIT, self.slots.acquire()).await else {
            return Outcome::Busy;
        };
        match self.worker() {
            Some(path) => in_child(&path, data, side, self.deadline).await,
            None => {
                let data = data.to_vec();
                let job = tokio::task::spawn_blocking(move || lingot_image::reduce(&data, side));
                match tokio::time::timeout(self.deadline, job).await {
                    Ok(Ok(Ok(r))) => Outcome::Done(r.format, r.bytes),
                    Ok(Ok(Err(refusal))) => Outcome::Refused(refusal),
                    _ => Outcome::Refused(Refusal::NotAnImage("the image could not be reduced in time")),
                }
            }
        }
    }
}

async fn in_child(path: &PathBuf, data: &[u8], side: u32, deadline: Duration) -> Outcome {
    const FAILED: Outcome = Outcome::Refused(Refusal::NotAnImage("the image could not be read"));
    let spawned = tokio::process::Command::new(path)
        .arg("__reduce-image")
        .arg(side.to_string())
        .env_clear()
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
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return FAILED;
    };
    let run = async {
        let write = async {
            // Un processus qui s'arrête avant d'avoir tout lu ferme le tube :
            // l'erreur d'écriture est sans objet, sa réponse dit la suite.
            let _ = stdin.write_all(data).await;
            drop(stdin);
        };
        let read = async {
            let mut out = Vec::new();
            let ok = stdout.take(MAX_OUTPUT).read_to_end(&mut out).await.is_ok();
            (ok, out)
        };
        let ((), (ok, out)) = tokio::join!(write, read);
        let status = child.wait().await;
        (ok && status.is_ok_and(|s| s.success()), out)
    };
    match tokio::time::timeout(deadline, run).await {
        Ok((true, out)) => match lingot_image::worker::decode(&out) {
            Ok((format, img)) => Outcome::Done(format, img.to_vec()),
            Err(refusal) => Outcome::Refused(refusal),
        },
        // Panique, signal, sortie illisible, délai dépassé : le processus
        // est tué en même temps que `child` (`kill_on_drop`).
        _ => FAILED,
    }
}

/// Nom d'origine d'une image réduite : son extension dit le format produit
/// (`IMG_0042.HEIC` devient `IMG_0042.jpg`).
pub fn reduced_name(name: &str, format: Format) -> String {
    let ext = match format {
        Format::Jpeg => "jpg",
        Format::Png => "png",
    };
    let stem = match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name,
    };
    if stem.is_empty() {
        format!("image.{ext}")
    } else {
        format!("{stem}.{ext}")
    }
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

    #[tokio::test]
    async fn a_non_image_is_refused_without_a_worker() {
        let r = Reducer::new();
        r.set_worker(Some(PathBuf::from("/nonexistent/lingot")));
        assert_eq!(
            r.reduce(b"GIF89a....", 256).await,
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
        assert_eq!(r.reduce(JPEG, 256).await, unread);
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
        assert_eq!(r.reduce(JPEG, 256).await, unread);
        r.set_worker(Some(script("fail", "exit 3")));
        assert_eq!(r.reduce(JPEG, 256).await, unread);
        // Sortie admise : l'octet de tête dit la suite.
        r.set_worker(Some(script("large", "cat > /dev/null; printf 'lbecause'")));
        assert_eq!(
            r.reduce(JPEG, 256).await,
            Outcome::Refused(Refusal::TooLarge("the image is too large to be reduced"))
        );
        // Ni la configuration ni les secrets du serveur ne passent.
        let env = std::env::temp_dir().join(format!("lingot-reducer-{}-env.txt", std::process::id()));
        r.set_worker(Some(script("env", &format!("env > {}; printf 'n'", env.display()))));
        assert_eq!(r.reduce(JPEG, 256).await, unread);
        let seen = std::fs::read_to_string(&env).unwrap();
        assert!(!seen.contains("CARGO"), "{seen}");
        assert!(!seen.contains("HOME="), "{seen}");
    }

    #[tokio::test]
    async fn a_reducer_that_cannot_start_is_busy_not_a_refusal() {
        let r = Reducer::new();
        r.set_worker(Some(PathBuf::from("/nonexistent/lingot")));
        assert_eq!(r.reduce(b"\xFF\xD8\xFF\xE0", 256).await, Outcome::Busy);
    }
}

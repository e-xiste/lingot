//! Sauvegarde à chaud demandée par `lingot backup`, sur une socket Unix.
//!
//! Le serveur tient le fichier de données (redb n'admet qu'un processus) :
//! c'est donc lui qui copie un instantané, hors du fil d'écriture et sans le
//! bloquer. Il écoute pour cela une socket Unix à côté de la base,
//! `<dossier>/.<fichier>.sock`, en `0600` : ce sont les droits du système de
//! fichiers qui authentifient (seul le compte du serveur s'y connecte) ;
//! aucun secret ne circule, aucun port n'est écouté pour cela.
//!
//! Protocole : le client envoie la ligne `lingot-backup 1` ; le serveur
//! répond une ligne, `ok <nom du fichier>` ou `err <code>`, puis ferme ;
//! pendant la copie, il envoie `wait` toutes les dix secondes (rapport
//! n° 35 : le client s'arrête après 30 s sans un octet). La
//! demande est bornée (64 octets, 5 s). Le fichier est écrit dans
//! `[data] backup_dir`, sous un nom que le serveur choisit
//! (`<nom>-<instant>-<aléa>.redb`) ; la demande ne donne aucun chemin. Une
//! sauvegarde à la fois par dossier : une seconde demande pendant la
//! première reçoit `err backup_in_progress`.

use crate::app::App;
use lingot_store::Store;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// La ligne que le client envoie.
pub const REQUEST: &str = "lingot-backup 1";
/// La même, qui laisse hors de la sauvegarde un objet manquant ou altéré
/// (rapport n° 59, M2 : `lingot backup --skip-damaged`).
pub const REQUEST_SKIP: &str = "lingot-backup 1 skip-damaged";

/// `lingot monitor` : les mesures du serveur, une ligne `ok <json>`.
pub const MONITOR_REQUEST: &str = "lingot-monitor 1";

/// `lingot monitor` : un ticket du tableau de bord, une ligne
/// `ok <ticket> <port>` (voir `monitor::access`).
pub const TICKET_REQUEST: &str = "lingot-monitor-ticket 1";

/// Taille maximale de la demande, fin de ligne comprise.
const REQUEST_MAX: usize = 64;

/// Temps laissé au client pour envoyer sa demande.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// La socket de sauvegarde d'une base : `<dossier>/.<fichier>.sock`, à côté
/// du fichier de données, relative au dossier du processus comme lui. Un
/// lien symbolique vers la base désigne la socket de la base (rapport
/// n° 56, M2), comme son verrou.
pub fn socket_path(data_path: &str) -> PathBuf {
    let data = Path::new(data_path);
    let data = lingot_store::lock::resolve(data).unwrap_or_else(|_| data.to_path_buf());
    lingot_store::lock::beside(&data, "sock")
}

/// Dossiers où une sauvegarde est en cours.
static BUSY: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Place d'une sauvegarde dans un dossier ; rendue à la fin.
struct Busy(PathBuf);

impl Busy {
    fn take(dir: &Path) -> Option<Busy> {
        let mut busy = BUSY.lock().unwrap_or_else(|p| p.into_inner());
        if busy.iter().any(|d| d == dir) {
            return None;
        }
        busy.push(dir.to_path_buf());
        Some(Busy(dir.to_path_buf()))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        let mut busy = BUSY.lock().unwrap_or_else(|p| p.into_inner());
        busy.retain(|d| d != &self.0);
    }
}

/// Attend la fin des sauvegardes à chaud en cours, `limit` au plus : la
/// base n'est fermée qu'après (rapport n° 55 : fermée pendant une copie, la
/// sauvegarde échouait).
pub(crate) async fn wait_idle(limit: Duration) {
    let until = tokio::time::Instant::now() + limit;
    while !BUSY.lock().unwrap_or_else(|p| p.into_inner()).is_empty() && tokio::time::Instant::now() < until {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Vrai pendant une passation : les copies en cours s'arrêtent.
static INTERRUPT: AtomicBool = AtomicBool::new(false);

/// Avant une passation (rapport n° 56, m2) : les sauvegardes à chaud en
/// cours sont interrompues au lieu d'être attendues (une copie de 3 s
/// retenait d'autant les nouvelles connexions). Leur fichier temporaire est
/// retiré, et la socket se ferme sans réponse : `lingot backup` redemande la
/// sauvegarde au nouveau processus.
pub(crate) async fn interrupt() {
    INTERRUPT.store(true, Ordering::SeqCst);
    wait_idle(INTERRUPT_WAIT).await;
    INTERRUPT.store(false, Ordering::SeqCst);
}

/// Temps laissé à une copie pour voir l'interruption : elle la consulte
/// toutes les quelques milliers de lignes.
const INTERRUPT_WAIT: Duration = Duration::from_secs(2);

/// Fait la sauvegarde ; rend le nom du fichier écrit dans `dir`, ou le code
/// de l'échec. `gone` : le client est parti, la copie s'arrête.
fn run(store: &Store, dir: &Path, name: &str, gone: &AtomicBool, skip_damaged: bool) -> Result<String, &'static str> {
    let _busy = Busy::take(dir).ok_or("backup_in_progress")?;
    let failed = |e: &dyn std::fmt::Display| {
        eprintln!("lingot: backup failed: {e}");
        "backup_failed"
    };
    lingot_store::backup::create_private_dir(dir).map_err(|e| failed(&e))?;
    let started = Instant::now();
    // Un nom imprévisible ; s'il est pris (ce qui ne se devine pas), un autre.
    let mut tries = 0;
    let (dest, s) = loop {
        let nonce = lingot_exec::auth::random_bytes::<8>();
        let dest = dir.join(lingot_store::backup::backup_name(
            name,
            lingot_store::value::now_micros(),
            nonce,
        ));
        let cancel = || INTERRUPT.load(Ordering::Relaxed) || gone.load(Ordering::Relaxed);
        match store.backup_with(&dest, &cancel, skip_damaged) {
            Ok(s) => break (dest, s),
            Err(e) if e.code == "backup_exists" && tries < 3 => tries += 1,
            Err(e) if e.code == lingot_store::backup::INTERRUPTED => {
                eprintln!("lingot: backup interrupted ({})", e.message);
                return Err(lingot_store::backup::INTERRUPTED);
            }
            // Un objet abîmé (rapport n° 59, M2) : la commande reçoit ce
            // code et dit quoi lancer.
            Err(e) if e.code == "backup_object" => {
                eprintln!("lingot: backup failed: {e}");
                return Err("backup_object");
            }
            Err(e) => return Err(failed(&e)),
        }
    };
    let file = dest
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    eprintln!(
        "lingot: backup written to {} ({} bytes) in {:.2} s",
        dest.display(),
        s.bytes,
        started.elapsed().as_secs_f64()
    );
    Ok(file)
}

/// La socket de sauvegarde ouverte par le serveur : retirée à l'arrêt
/// propre, si c'est encore elle.
pub(crate) struct Socket {
    path: PathBuf,
    #[cfg(unix)]
    id: (u64, u64),
}

impl Drop for Socket {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if let Ok(m) = self.path.symlink_metadata()
                && (m.dev(), m.ino()) == self.id
            {
                let _ = std::fs::remove_file(&self.path);
            }
        }
    }
}

/// Ouvre la socket de sauvegarde et sert les demandes jusqu'à l'arrêt du
/// serveur. À appeler dans le runtime. La socket naît dans un dossier
/// privé (`0700`), y reçoit ses droits (`0600`), puis prend son nom par
/// renommage : à aucun instant un autre compte ne peut s'y connecter. Un
/// reste d'un serveur arrêté sans nettoyer est remplacé (le verrou de la
/// base, déjà pris, dit qu'aucun autre serveur ne la sert).
///
/// `takeover` : où remettre une demande de passation (`lingot serve <app>
/// --takeover`, module `upgrade`) ; `None` (`lingot dev`) : refusée.
#[cfg(unix)]
pub(crate) fn listen(app: &Arc<App>, takeover: Option<Takeover>) -> Result<Socket, String> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    let path = socket_path(&app.live().program.config.data_path);
    let cannot = |e: &dyn std::fmt::Display| {
        format!(
            "error[backup_socket]: cannot open the backup socket `{}`: {e}\n  fix: check that the folder of `[data] path` is writable by the server's account",
            path.display()
        )
    };
    let hex: String = lingot_exec::auth::random_bytes::<8>()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let private = path.with_file_name(format!(".lingot-sock-{hex}"));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&private)
        .map_err(|e| cannot(&e))?;
    let inner = private.join("s");
    let bound = std::os::unix::net::UnixListener::bind(&inner).and_then(|l| {
        std::fs::set_permissions(&inner, std::fs::Permissions::from_mode(0o600))?;
        std::fs::rename(&inner, &path)?;
        Ok(l)
    });
    let _ = std::fs::remove_file(&inner);
    let _ = std::fs::remove_dir(&private);
    let std_listener = bound.map_err(|e| cannot(&e))?;
    let m = path.symlink_metadata().map_err(|e| cannot(&e))?;
    let socket = Socket {
        path: path.clone(),
        id: (m.dev(), m.ino()),
    };
    std_listener.set_nonblocking(true).map_err(|e| cannot(&e))?;
    let listener = tokio::net::UnixListener::from_std(std_listener).map_err(|e| cannot(&e))?;
    let app = app.clone();
    let mut stopping = app.stopping.subscribe();
    tokio::spawn(async move {
        loop {
            let accepted = tokio::select! {
                a = listener.accept() => a,
                _ = stopping.wait_for(|s| *s) => return,
            };
            let Ok((stream, _)) = accepted else {
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            tokio::spawn(answer(app.clone(), stream, takeover.clone()));
        }
    });
    Ok(socket)
}

/// Hors Unix : pas de socket, pas de sauvegarde à chaud (`lingot backup`
/// le dit).
#[cfg(not(unix))]
pub(crate) fn listen(_app: &Arc<App>, _takeover: Option<Takeover>) -> Result<Socket, String> {
    Ok(Socket { path: PathBuf::new() })
}

/// Où remettre la connexion d'un processus qui demande la passation, avec le
/// reste de sa ligne (`2 <jeton>`).
pub(crate) type Takeover = tokio::sync::mpsc::Sender<(tokio::net::UnixStream, String)>;

/// Lit une demande, fait la sauvegarde, répond.
#[cfg(unix)]
async fn answer(app: Arc<App>, stream: tokio::net::UnixStream, takeover: Option<Takeover>) {
    let mut buf = Vec::with_capacity(REQUEST_MAX);
    let read = async {
        let mut chunk = [0u8; REQUEST_MAX];
        while !buf.contains(&b'\n') && buf.len() < REQUEST_MAX {
            stream.readable().await?;
            match stream.try_read(&mut chunk[..REQUEST_MAX - buf.len()]) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
        }
        Ok::<(), std::io::Error>(())
    };
    let ok = matches!(tokio::time::timeout(REQUEST_TIMEOUT, read).await, Ok(Ok(())));
    let asked = buf.strip_suffix(b"\n");
    // La supervision : même socket, mêmes droits (le compte du serveur).
    if ok && asked == Some(MONITOR_REQUEST.as_bytes()) {
        let live = app.live();
        let body = crate::monitor::page::json(&app, &live, crate::monitor::page::Range::Hour, false);
        send(&stream, format!("ok {body}\n").as_bytes()).await;
        return;
    }
    // Mise à jour sans coupure : la connexion est remise au serveur, qui
    // passe ses ports et attend le `go` (module `upgrade`).
    #[cfg(target_os = "linux")]
    if ok
        && let Some(rest) = asked
            .and_then(|a| a.strip_prefix(crate::upgrade::REQUEST.as_bytes()))
            .and_then(|r| r.strip_prefix(b" "))
    {
        let Some(tx) = takeover else {
            crate::upgrade::refuse(&stream, "unsupported").await;
            return;
        };
        let rest = String::from_utf8_lossy(rest).into_owned();
        if let Err(e) = tx.try_send((stream, rest)) {
            let (stream, _) = match e {
                tokio::sync::mpsc::error::TrySendError::Full(s) | tokio::sync::mpsc::error::TrySendError::Closed(s) => {
                    s
                }
            };
            crate::upgrade::refuse(&stream, "busy").await;
        }
        return;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = takeover;
    if ok && asked == Some(TICKET_REQUEST.as_bytes()) {
        let port = app.live().program.config.port;
        app.monitor.journal.event(
            crate::monitor::journal::Level::Info,
            crate::monitor::journal::EntryKind::Server,
            "socket",
            "ticket_issued",
            "a dashboard ticket was issued on the Unix socket",
        );
        send(&stream, format!("ok {} {port}\n", app.monitor_ticket()).as_bytes()).await;
        return;
    }
    let skip_damaged = asked == Some(REQUEST_SKIP.as_bytes());
    if !ok || (asked != Some(REQUEST.as_bytes()) && !skip_damaged) {
        send(&stream, b"err bad_request\n").await;
        return;
    }
    // Rapport n° 56, m8 : la demande d'un client déjà parti (le serveur était
    // figé, le client a abandonné après 30 s) n'est pas exécutée ; sinon
    // elle laissait une sauvegarde que personne ne viendrait prendre, et
    // tenait la place de la suivante.
    if client_gone(&stream) {
        return;
    }
    let store = app.store.clone();
    let (dir, name) = {
        let live = app.live();
        let config = &live.program.config;
        (PathBuf::from(&config.backup_dir), config.name.clone())
    };
    let gone = Arc::new(AtomicBool::new(false));
    let mut job = {
        let (dir, gone) = (dir.clone(), gone.clone());
        tokio::task::spawn_blocking(move || run(&store, &dir, &name, &gone, skip_damaged))
    };
    // Pendant la copie, une ligne `wait` toutes les `KEEPALIVE` : la
    // commande n'attend jamais plus de 30 s sans un octet (rapport n° 35),
    // même pour une grosse base. Un client parti arrête la copie.
    let mut tick = tokio::time::interval(KEEPALIVE);
    tick.tick().await;
    let mut listening = true;
    let done = loop {
        tokio::select! {
            done = &mut job => break done,
            _ = tick.tick(), if listening => {
                listening = send(&stream, b"wait\n").await;
                if !listening {
                    gone.store(true, Ordering::Relaxed);
                }
            }
            r = stream.readable(), if listening => {
                if r.is_err() || client_gone(&stream) {
                    listening = false;
                    gone.store(true, Ordering::Relaxed);
                }
            }
        }
    };
    let line = match done {
        Ok(Ok(file)) => {
            // Personne pour la prendre : elle ne reste pas dans le dossier.
            if !send(&stream, format!("ok {file}\n").as_bytes()).await {
                let _ = std::fs::remove_file(dir.join(&file));
                eprintln!("lingot: backup `{file}` removed: the client left before it was handed over");
            }
            return;
        }
        // Interrompue (passation, client parti) : la socket se ferme sans
        // réponse, et la commande réessaie.
        Ok(Err(code)) if code == lingot_store::backup::INTERRUPTED => return,
        Ok(Err(code)) => format!("err {code}\n"),
        Err(_) => "err backup_failed\n".to_string(),
    };
    send(&stream, line.as_bytes()).await;
}

/// Vrai si le client a fermé sa connexion : la lecture rend la fin du flux.
/// Un octet de plus (ce que le protocole n'envoie pas) est lu et ignoré.
#[cfg(unix)]
fn client_gone(stream: &tokio::net::UnixStream) -> bool {
    let mut byte = [0u8; 1];
    match stream.try_read(&mut byte) {
        Ok(0) => true,
        Ok(_) => false,
        Err(e) => e.kind() != std::io::ErrorKind::WouldBlock,
    }
}

/// Intervalle des lignes `wait` pendant une sauvegarde.
#[cfg(unix)]
const KEEPALIVE: Duration = Duration::from_secs(10);

/// Écrit `bytes` sur la socket ; faux si le client est parti.
#[cfg(unix)]
async fn send(stream: &tokio::net::UnixStream, bytes: &[u8]) -> bool {
    let mut rest = bytes;
    while !rest.is_empty() {
        if stream.writable().await.is_err() {
            return false;
        }
        match stream.try_write(rest) {
            Ok(n) => rest = &rest[n..],
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(_) => return false,
        }
    }
    true
}

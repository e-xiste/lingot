//! Mise à jour sans coupure (9 décembre 2026) : un nouveau processus, nouveau
//! binaire ou nouvelle source, prend la main sur un serveur en marche sans
//! qu'une requête soit perdue.
//!
//! redb n'admet qu'un ouvreur : les deux processus ne servent jamais en même
//! temps. Les ports d'écoute, eux, passent de l'un à l'autre sans être
//! refermés : une connexion qui arrive pendant la passation attend dans la
//! file du noyau, et le nouveau processus l'accepte. Déroulé :
//!
//! 1. SIGUSR2 : l'ancien lance `<binaire> serve <app> --takeover`, le binaire
//!    au chemin où il a été lancé (un fichier remplacé est le nouveau
//!    binaire). L'exploitant peut aussi lancer cette commande lui-même.
//! 2. Le nouveau vérifie la source, les secrets et le certificat, sans rien
//!    ouvrir : un échec, il sort, l'ancien continue, rien n'est coupé.
//! 3. Il se connecte à la socket Unix du serveur (celle de `lingot backup`,
//!    `0600`) et envoie `lingot-takeover 2 <jeton>`. L'ancien n'admet que le
//!    processus qu'il a lancé lui-même (rapport n° 55, M3) : le jeton reçu
//!    par son environnement, et le pid du pair (`SO_PEERCRED`) égal à celui
//!    de cet enfant. Il lui passe alors son verrou de service et ses ports
//!    (`SCM_RIGHTS`) avec la ligne `ok <pid> <n>`.
//! 4. Le nouveau vérifie les ports (un `port` changé demande un
//!    redémarrage) et répond `go`.
//! 5. L'ancien laisse finir les téléversements en cours en servant encore,
//!    cesse d'accepter, finit les requêtes en cours, ferme la base, écrit la
//!    supervision, puis `closed <instant>` (microsecondes Unix de l'arrêt
//!    des acceptations).
//! 6. Le nouveau ouvre la base. Échec (schéma différent : `lingot migrate`
//!    d'abord) : `failed`, et l'ancien rouvre la base et reprend. Sinon il
//!    prévient systemd (`MAINPID`, `READY=1`), envoie `ready`, et accepte ;
//!    l'ancien sort avec le code 0. Sans verdict en `VERDICT` (rapport
//!    n° 55, M2), l'ancien tue le nouveau (SIGKILL) et reprend.
//!
//! Aucun `unsafe` : les descripteurs passent par `rustix::net::sendmsg` et
//! `recvmsg`, qui rendent des `OwnedFd`.

use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer, SendAncillaryMessage, SendFlags,
};
use std::io::{IoSlice, IoSliceMut, Read, Write};
use std::mem::MaybeUninit;
use std::net::TcpListener;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Le début de la ligne que le nouveau processus envoie :
/// `lingot-takeover 2 <jeton>`.
pub const REQUEST: &str = "lingot-takeover";

/// Version du protocole (2 depuis le rapport n° 55 : jeton, verrou).
const VERSION: &str = "2";

/// La variable d'environnement qui porte le jeton au processus lancé.
pub const TOKEN_ENV: &str = "LINGOT_TAKEOVER_TOKEN";

/// Descripteurs passés au plus : le verrou de service, le port du serveur
/// et celui de la redirection.
const MAX_FDS: usize = 3;

/// Délai laissé au nouveau processus, après `closed`, pour ouvrir la base et
/// dire `ready` ou `failed` (rapport n° 55, M2) ; `LINGOT_TAKEOVER_SECONDS`
/// le change. Ouvrir une base d'un million de lignes prend moins de 100 ms.
pub const VERDICT: Duration = Duration::from_secs(10);

/// `LINGOT_TAKEOVER_SECONDS` (1 à 600), sinon `VERDICT` ; une valeur
/// refusée est dite (rapport n° 56, m4). À lire une fois, au démarrage.
pub fn verdict_limit() -> Duration {
    crate::env_seconds("LINGOT_TAKEOVER_SECONDS", VERDICT)
}

/// Délai laissé au processus lancé au signal pour demander les ports
/// (rapport n° 56, observation de M1) : passé ce délai, il est tué, et une
/// mise à jour suivante redevient possible. Vérifier la source, les secrets
/// et le certificat prend moins d'une seconde.
pub const LAUNCH: Duration = Duration::from_secs(60);

/// Délai laissé à un successeur tué pour sortir, avant d'aller plus loin.
pub const REAP: Duration = Duration::from_secs(5);

/// Un jeton neuf : 16 octets aléatoires en hexadécimal.
pub fn new_token() -> String {
    lingot_exec::auth::random_bytes::<16>()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Le processus que ce serveur a lancé pour prendre la main : son jeton et
/// son pid tant qu'il n'a pas été admis, et son pid tant qu'il n'a pas été
/// récolté (`child`). Vide hors d'une mise à jour.
pub struct Expected {
    slot: std::sync::Mutex<Option<(String, u32)>>,
    /// L'enfant en vie (pas encore récolté par `wait`) ; `None` ensuite.
    child: tokio::sync::watch::Sender<Option<u32>>,
}

impl Default for Expected {
    fn default() -> Expected {
        Expected {
            slot: std::sync::Mutex::new(None),
            child: tokio::sync::watch::channel(None).0,
        }
    }
}

/// Ce que vaut une demande de passation.
#[derive(Debug, PartialEq, Eq)]
enum Admission {
    Admitted,
    /// Le bon jeton, mais pas le pid de l'enfant lancé (le sien) : une
    /// enveloppe qui lance Lingot sans `exec` (rapport n° 56, m7).
    NotTheChild(u32),
    Denied,
}

impl Expected {
    /// Le mutex, tenu pendant le lancement : l'enfant ne peut pas être jugé
    /// avant que son pid soit noté.
    pub fn hold(&self) -> std::sync::MutexGuard<'_, Option<(String, u32)>> {
        self.slot.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// L'enfant `pid` est lancé.
    pub fn started(&self, pid: u32) {
        self.child.send_replace(Some(pid));
    }

    /// Vrai si l'enfant `pid` n'a pas encore demandé les ports.
    pub fn waiting(&self, pid: u32) -> bool {
        self.hold().as_ref().is_some_and(|(_, p)| *p == pid)
    }

    /// L'enfant `pid` est sorti et récolté : oublié.
    pub fn reaped(&self, pid: u32) {
        let mut e = self.hold();
        if e.as_ref().is_some_and(|(_, p)| *p == pid) {
            *e = None;
        }
        drop(e);
        self.child.send_if_modified(|c| {
            let mine = *c == Some(pid);
            if mine {
                *c = None;
            }
            mine
        });
    }

    /// Tue l'enfant `pid` (SIGKILL) s'il est en vie, et attend qu'il soit
    /// récolté, `REAP` au plus (rapport n° 56, M1) : un successeur refusé ne
    /// garde ni le verrou ni les ports. Un `pid` qui n'est pas l'enfant de
    /// ce serveur (essais) n'est jamais visé. Faux si l'enfant vit encore.
    pub async fn kill_and_reap(&self, pid: u32) -> bool {
        self.kill_and_reap_after(pid, Duration::ZERO).await
    }

    /// Comme `kill_and_reap`, mais laisse d'abord à l'enfant `grace` pour
    /// sortir de lui-même. Un successeur qui a dit `err` écrit ensuite la
    /// raison de son refus (« run `lingot migrate` first ») puis sort : le
    /// tuer aussitôt perdait parfois ce message (10 décembre 2026).
    pub async fn kill_and_reap_after(&self, pid: u32, grace: Duration) -> bool {
        if *self.child.borrow() != Some(pid) {
            return true;
        }
        if !grace.is_zero() {
            let mut rx = self.child.subscribe();
            if tokio::time::timeout(grace, rx.wait_for(|c| *c != Some(pid)))
                .await
                .is_ok()
            {
                return true;
            }
        }
        kill(pid);
        let mut rx = self.child.subscribe();
        tokio::time::timeout(REAP, rx.wait_for(|c| *c != Some(pid)))
            .await
            .is_ok()
    }

    /// L'enfant en vie, s'il y en a un.
    pub fn running(&self) -> Option<u32> {
        *self.child.borrow()
    }

    /// Juge `token` et `pid` ; le jeton ne sert qu'une fois.
    fn admit(&self, token: &str, pid: u32) -> Admission {
        let mut e = self.hold();
        let Some((t, p)) = e.as_ref() else {
            return Admission::Denied;
        };
        if !same(t.as_bytes(), token.as_bytes()) {
            return Admission::Denied;
        }
        if *p != pid {
            return Admission::NotTheChild(*p);
        }
        *e = None;
        Admission::Admitted
    }
}

/// Une demande de passation refusée : pourquoi, et l'enfant admis, à tuer,
/// s'il avait déjà reçu le verrou et les ports.
#[derive(Debug)]
pub struct Refused {
    pub message: String,
    pub admitted: Option<u32>,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Comparaison en temps constant.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Tue le processus `pid` (un successeur muet) ; une erreur est ignorée.
pub fn kill(pid: u32) {
    if let Some(p) = i32::try_from(pid).ok().and_then(rustix::process::Pid::from_raw) {
        let _ = rustix::process::kill_process(p, rustix::process::Signal::KILL);
    }
}

/// Longueur maximale d'une ligne du protocole.
const LINE_MAX: usize = 64;

/// Temps laissé à l'autre côté pour une réponse courte (`ok`, `go`).
const SHORT: Duration = Duration::from_secs(10);

/// Le binaire à relancer pour une mise à jour : le chemin par lequel ce
/// processus a été lancé, relevé au démarrage. Un binaire remplacé à ce
/// chemin (`install`, `mv`) est le nouveau ; `/proc/self/exe` désignerait
/// l'ancien.
pub fn binary() -> PathBuf {
    let argv0 = std::env::args_os().next().map(PathBuf::from);
    match argv0 {
        Some(p) if p.components().count() > 1 => {
            if p.is_absolute() {
                p
            } else {
                std::env::current_dir().map(|d| d.join(&p)).unwrap_or(p)
            }
        }
        _ => std::env::current_exe().unwrap_or_else(|_| PathBuf::from("lingot")),
    }
}

/// Prévient systemd (`Type=notify`) : `READY=1`, `MAINPID=<pid>`,
/// `STOPPING=1`. Sans `NOTIFY_SOCKET`, rien. Une erreur est ignorée : le
/// serveur ne dépend pas de systemd.
pub fn notify(state: &str) {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::{SocketAddr, UnixDatagram};
    let Some(path) = std::env::var_os("NOTIFY_SOCKET") else {
        return;
    };
    let Ok(sock) = UnixDatagram::unbound() else {
        return;
    };
    let bytes = path.as_encoded_bytes();
    let addr = match bytes.strip_prefix(b"@") {
        Some(name) => SocketAddr::from_abstract_name(name),
        None => SocketAddr::from_pathname(Path::new(&path)),
    };
    if let Ok(addr) = addr {
        let _ = sock.send_to_addr(state.as_bytes(), &addr);
    }
}

fn io_err(e: rustix::io::Errno) -> std::io::Error {
    std::io::Error::from_raw_os_error(e.raw_os_error())
}

// ---------------------------------------------------------------------------
// Côté de l'ancien processus (asynchrone, dans le runtime).

/// Le processus qui prend la main, vu de l'ancien, après son `go`.
pub struct Successor {
    stream: tokio::net::UnixStream,
    pub pid: u32,
}

/// Lit une ligne (sans sa fin) en `limit` au plus ; `None` : rien de lisible,
/// connexion fermée ou délai passé.
async fn read_line(stream: &tokio::net::UnixStream, limit: Option<Duration>) -> Option<String> {
    let mut buf = Vec::with_capacity(LINE_MAX);
    let read = async {
        let mut chunk = [0u8; LINE_MAX];
        while !buf.contains(&b'\n') && buf.len() < LINE_MAX {
            stream.readable().await.ok()?;
            match stream.try_read(&mut chunk[..LINE_MAX - buf.len()]) {
                Ok(0) => return None,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => return None,
            }
        }
        Some(())
    };
    match limit {
        Some(l) => tokio::time::timeout(l, read).await.ok()??,
        None => read.await?,
    }
    let end = buf.iter().position(|b| *b == b'\n')?;
    String::from_utf8(buf[..end].to_vec()).ok()
}

/// Écrit `bytes` sur la socket ; faux si l'autre côté est parti.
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

/// Offre le verrou et les ports `fds` au processus qui les demande avec
/// `asked` (le reste de sa ligne : `2 <jeton>`), et attend son `go`. Seul est
/// admis l'enfant que ce serveur a lancé (`expected`) : même compte, même
/// pid, même jeton.
pub async fn offer(
    stream: tokio::net::UnixStream,
    asked: &str,
    expected: &Expected,
    fds: &[OwnedFd],
) -> Result<Successor, Refused> {
    let refused = |message: String| Refused {
        message,
        admitted: None,
    };
    let cred =
        rustix::net::sockopt::socket_peercred(&stream).map_err(|e| refused(format!("cannot read the peer: {e}")))?;
    if cred.uid != rustix::process::getuid() {
        refuse(&stream, "denied").await;
        return Err(refused("the process that asked runs under another account".into()));
    }
    let pid = cred.pid.as_raw_nonzero().get() as u32;
    let token = match asked.split_once(' ') {
        Some((VERSION, token)) => token,
        _ => {
            refuse(&stream, "version").await;
            // La version seule : le reste de la ligne peut être un jeton.
            let version: String = asked.split(' ').next().unwrap_or("").chars().take(8).collect();
            return Err(refused(format!(
                "process {pid} speaks another version of the takeover protocol (`{}`)",
                version.escape_debug()
            )));
        }
    };
    match expected.admit(token, pid) {
        Admission::Admitted => {}
        Admission::NotTheChild(child) => {
            refuse(&stream, "wrapper").await;
            return Err(refused(format!(
                "process {pid} sent the token of process {child}, which this server started on SIGUSR2, but is not that process: the binary at the launch path is a script that starts lingot without `exec`"
            )));
        }
        Admission::Denied => {
            refuse(&stream, "denied").await;
            return Err(refused(format!(
                "process {pid} was not started by this server for an update (SIGUSR2)"
            )));
        }
    }
    let admitted = |message: String| Refused {
        message,
        admitted: Some(pid),
    };
    let line = format!("ok {} {}\n", std::process::id(), fds.len());
    let borrowed: Vec<BorrowedFd<'_>> = fds.iter().take(MAX_FDS).map(|f| f.as_fd()).collect();
    let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(MAX_FDS))];
    let sent = stream
        .async_io(tokio::io::Interest::WRITABLE, || {
            let mut control = SendAncillaryBuffer::new(&mut space);
            if !control.push(SendAncillaryMessage::ScmRights(&borrowed)) {
                return Err(std::io::Error::other("ancillary buffer too small"));
            }
            rustix::net::sendmsg(
                &stream,
                &[IoSlice::new(line.as_bytes())],
                &mut control,
                SendFlags::empty(),
            )
            .map_err(io_err)
        })
        .await
        .map_err(|e| admitted(format!("cannot pass the listening sockets: {e}")))?;
    if sent < line.len() && !send(&stream, &line.as_bytes()[sent..]).await {
        return Err(admitted("the process that asked has gone".into()));
    }
    match read_line(&stream, Some(SHORT)).await.as_deref() {
        Some("go") => Ok(Successor { stream, pid }),
        Some(other) if other.starts_with("err ") => Err(admitted(format!(
            "process {pid} gave up: {}",
            other[4..].escape_debug()
        ))),
        _ => Err(admitted(format!("process {pid} did not confirm"))),
    }
}

/// Refuse une demande : `err <code>`.
pub async fn refuse(stream: &tokio::net::UnixStream, code: &str) {
    send(stream, format!("err {code}\n").as_bytes()).await;
}

impl Successor {
    /// La base est fermée : le successeur peut l'ouvrir. `stopped_at` :
    /// microsecondes Unix de l'arrêt des acceptations.
    pub async fn closed(&self, stopped_at: i64) -> bool {
        send(&self.stream, format!("closed {stopped_at}\n").as_bytes()).await
    }

    /// Attend le verdict, `limit` au plus.
    pub async fn verdict(self, limit: Duration) -> Verdict {
        match tokio::time::timeout(limit, read_line(&self.stream, None)).await {
            Ok(Some(line)) if line == "ready" => Verdict::Ready,
            Ok(_) => Verdict::Failed,
            Err(_) => Verdict::Silent,
        }
    }
}

/// Ce qu'a dit le successeur après `closed`.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Il sert.
    Ready,
    /// Il a échoué (`failed`, ou il est parti).
    Failed,
    /// Rien dans le délai : il est tué, l'ancien reprend.
    Silent,
}

// ---------------------------------------------------------------------------
// Côté du nouveau processus (bloquant, avant le runtime).

/// Le processus servi jusqu'ici, vu de celui qui prend la main.
pub struct Predecessor {
    stream: UnixStream,
    pub pid: u32,
}

/// Ce qui est reçu : le verrou de service, le port du serveur, et celui de
/// la redirection s'il y en avait un.
pub struct Received {
    /// Pris par `run_with` ; `None` ensuite.
    pub lock: Option<std::fs::File>,
    pub main: TcpListener,
    pub redirect: Option<TcpListener>,
}

/// Lit une ligne sur une socket bloquante (délai de la socket).
fn read_line_blocking(stream: &mut UnixStream, mut buf: Vec<u8>) -> Result<String, String> {
    let mut chunk = [0u8; LINE_MAX];
    while !buf.contains(&b'\n') && buf.len() < LINE_MAX {
        match stream.read(&mut chunk[..LINE_MAX - buf.len()]) {
            Ok(0) => return Err("the running server closed the connection".into()),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(format!("no answer from the running server: {e}")),
        }
    }
    let end = buf
        .iter()
        .position(|b| *b == b'\n')
        .ok_or("unreadable answer from the running server")?;
    String::from_utf8(buf[..end].to_vec()).map_err(|_| "unreadable answer from the running server".into())
}

fn fail(msg: impl std::fmt::Display, fix: &str) -> String {
    format!("error[takeover]: {msg}\n  fix: {fix}")
}

/// Demande ses ports au serveur qui sert la base de `socket`. `port` et
/// `redirect` : ceux de la nouvelle configuration ; un port différent de
/// celui du serveur en marche est refusé avant toute passation. `token` :
/// celui que le serveur a donné à ce processus en le lançant ; sans lui,
/// rien n'est demandé.
pub fn take_over(
    socket: &Path,
    port: u16,
    redirect: Option<u16>,
    token: Option<&str>,
) -> Result<(Predecessor, Received), String> {
    let mut stream = UnixStream::connect(socket).map_err(|e| {
        fail(
            format!("no running server to take over: cannot connect to `{}`: {e}", socket.display()),
            "start the server with `lingot serve <app>`, without `--takeover`; or check that `[data] path` is the one of the running server",
        )
    })?;
    let token = token.filter(|t| !t.is_empty() && t.len() <= 64 && t.bytes().all(|b| b.is_ascii_hexdigit()));
    let Some(token) = token else {
        let pid = rustix::net::sockopt::socket_peercred(&stream)
            .map(|c| c.pid.as_raw_nonzero().get().to_string())
            .unwrap_or_else(|_| "<pid>".into());
        return Err(fail(
            "`--takeover` is started by the running server itself, on SIGUSR2; the server hands its ports to no other process",
            &format!(
                "send SIGUSR2 to the running server: `kill -USR2 {pid}`, or `systemctl reload <unit>` under systemd"
            ),
        ));
    };
    let _ = stream.set_read_timeout(Some(SHORT));
    let _ = stream.set_write_timeout(Some(SHORT));
    stream
        .write_all(format!("{REQUEST} {VERSION} {token}\n").as_bytes())
        .map_err(|e| fail(format!("cannot ask the running server: {e}"), "retry"))?;
    let mut buf = [0u8; LINE_MAX];
    let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(MAX_FDS))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let got = rustix::net::recvmsg(
        &stream,
        &mut [IoSliceMut::new(&mut buf)],
        &mut control,
        RecvFlags::CMSG_CLOEXEC,
    )
    .map_err(|e| fail(format!("no answer from the running server: {e}"), "retry"))?;
    let mut fds: Vec<OwnedFd> = Vec::new();
    for msg in control.drain() {
        if let RecvAncillaryMessage::ScmRights(rights) = msg {
            fds.extend(rights);
        }
    }
    let line = read_line_blocking(&mut stream, buf[..got.bytes].to_vec()).map_err(|e| fail(e, "retry"))?;
    let mut words = line.split(' ');
    let (pid, count) = match (words.next(), words.next(), words.next()) {
        (Some("ok"), Some(pid), Some(n)) => (pid.parse::<u32>().ok(), n.parse::<usize>().ok()),
        (Some("err"), Some(code), _) => {
            let fix = match code {
                "unsupported" => "a `lingot dev` server reloads its source by itself; only `lingot serve` hands over",
                "busy" => "another process is already taking over; wait for it to finish",
                "denied" => "only the process that the running server starts on SIGUSR2 may take over: send it SIGUSR2",
                "wrapper" => {
                    "the binary at the launch path of the running server must be lingot, or a script that ends with `exec /path/to/lingot \"$@\"`: without `exec`, the process that asks is not the one the server started"
                }
                "lock" => {
                    "the lock file next to the data file was removed or replaced while the server ran: read its log, stop it (SIGTERM), then start it"
                }
                "version" | "bad_request" => {
                    "the running server is an older version that cannot hand over to this one: stop it (SIGTERM), then start this one"
                }
                _ => "retry",
            };
            return Err(fail(format!("the running server refused: {code}"), fix));
        }
        _ => (None, None),
    };
    let (Some(pid), Some(count)) = (pid, count) else {
        return Err(fail(
            format!("unreadable answer from the running server: `{line}`"),
            "retry",
        ));
    };
    if count != fds.len() || count < 2 {
        return Err(fail(
            "the running server did not pass its lock and listening sockets",
            "retry",
        ));
    }
    let mut fds = fds.into_iter();
    let lock = fds
        .next()
        .map(std::fs::File::from)
        .ok_or_else(|| fail("no lock", "retry"))?;
    let mut listeners = fds.map(TcpListener::from);
    let main = listeners.next().ok_or_else(|| fail("no listening socket", "retry"))?;
    let old_redirect = listeners.next();
    let local = |l: &TcpListener| l.local_addr().map(|a| a.port()).ok();
    let mut refuse = |msg: String| {
        let _ = stream.write_all(b"err ports\n");
        Err(fail(
            msg,
            "a new `port` or `http_redirect_port` applies after a restart: stop the server (SIGTERM), then start it",
        ))
    };
    if local(&main) != Some(port) {
        return refuse(format!(
            "the running server listens on port {}, the new configuration on port {port}",
            local(&main).map_or("?".into(), |p| p.to_string())
        ));
    }
    // Une redirection ajoutée : son port est libre, le nouveau l'ouvrira.
    // Retirée : le port est fermé. Déplacée : redémarrer.
    let redirect = match (old_redirect, redirect) {
        (Some(l), Some(p)) if local(&l) == Some(p) => Some(l),
        (Some(l), Some(p)) => {
            return refuse(format!(
                "the running server redirects plain HTTP from port {}, the new configuration from port {p}",
                local(&l).map_or("?".into(), |p| p.to_string())
            ));
        }
        _ => None,
    };
    Ok((
        Predecessor { stream, pid },
        Received {
            lock: Some(lock),
            main,
            redirect,
        },
    ))
}

impl Predecessor {
    /// Confirme : l'ancien cesse d'accepter et ferme la base.
    pub fn go(&mut self) -> Result<(), String> {
        self.stream
            .write_all(b"go\n")
            .map_err(|e| fail(format!("the running server has gone: {e}"), "retry"))
    }

    /// Attend que l'ancien ait fermé la base, `limit` au plus. Rend
    /// l'instant (microsecondes Unix) où il a cessé d'accepter.
    pub fn wait_closed(&mut self, limit: Duration) -> Result<i64, String> {
        let _ = self.stream.set_read_timeout(Some(limit));
        let line = read_line_blocking(&mut self.stream, Vec::new()).map_err(|e| {
            fail(
                e,
                "look at the log of the running server; it serves again when this process exits",
            )
        })?;
        line.strip_prefix("closed ")
            .and_then(|t| t.parse::<i64>().ok())
            .ok_or_else(|| fail(format!("unreadable answer from the running server: `{line}`"), "retry"))
    }

    /// Le nouveau sert : l'ancien peut sortir.
    pub fn ready(mut self) {
        let _ = self.stream.write_all(b"ready\n");
    }

    /// Le nouveau n'a pas pu servir : l'ancien rouvre la base et reprend.
    pub fn failed(mut self) {
        let _ = self.stream.write_all(b"failed\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un faux serveur sur `path` : il lit la demande, puis `offer` avec
    /// `expected` ; rend l'issue de l'offre et, si elle aboutit, le verdict.
    fn old_side(
        path: &Path,
        expected: Expected,
        fds: Vec<OwnedFd>,
        verdict: Duration,
    ) -> std::thread::JoinHandle<Result<(u32, Verdict), String>> {
        let server = std::os::unix::net::UnixListener::bind(path).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        std::thread::spawn(move || {
            rt.block_on(async move {
                server.set_nonblocking(true).unwrap();
                let server = tokio::net::UnixListener::from_std(server).unwrap();
                let (stream, _) = server.accept().await.unwrap();
                let line = read_line(&stream, Some(SHORT)).await.unwrap();
                let asked = line.strip_prefix("lingot-takeover ").unwrap().to_string();
                let successor = offer(stream, &asked, &expected, &fds).await.map_err(|e| e.message)?;
                let pid = successor.pid;
                drop(fds);
                assert!(successor.closed(42).await);
                Ok((pid, successor.verdict(verdict).await))
            })
        })
    }

    fn scratch(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("lingot-upgrade-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.sock");
        (dir, path)
    }

    fn lock_fd(dir: &Path) -> OwnedFd {
        OwnedFd::from(std::fs::File::create(dir.join("l")).unwrap())
    }

    /// Le verrou et les ports passent d'un côté à l'autre et restent les
    /// mêmes : une connexion faite avant la passation est acceptée après,
    /// par le côté qui les a reçus.
    #[test]
    fn the_listening_sockets_cross_and_keep_their_waiting_connections() {
        let (dir, path) = scratch("cross");
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = tcp.local_addr().unwrap().port();
        let expected = Expected::default();
        let token = new_token();
        *expected.hold() = Some((token.clone(), std::process::id()));
        let fds = vec![lock_fd(&dir), OwnedFd::from(tcp)];
        let old = old_side(&path, expected, fds, SHORT);
        // Une connexion qui attend dans la file pendant la passation.
        let waiting = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (mut before, got) = take_over(&path, port, None, Some(&token)).unwrap();
        assert!(got.redirect.is_none());
        before.go().unwrap();
        assert_eq!(before.wait_closed(SHORT).unwrap(), 42);
        let (accepted, peer) = got.main.accept().unwrap();
        assert_eq!(peer, waiting.local_addr().unwrap());
        drop(accepted);
        before.ready();
        let (pid, verdict) = old.join().unwrap().unwrap();
        assert_eq!(pid, std::process::id());
        assert_eq!(verdict, Verdict::Ready, "the old side reads `ready`");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_changed_port_is_refused_before_anything_stops() {
        let (dir, path) = scratch("port");
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = tcp.local_addr().unwrap().port();
        let expected = Expected::default();
        let token = new_token();
        *expected.hold() = Some((token.clone(), std::process::id()));
        let old = old_side(&path, expected, vec![lock_fd(&dir), OwnedFd::from(tcp)], SHORT);
        let e = take_over(&path, port.wrapping_add(1).max(1), None, Some(&token))
            .err()
            .unwrap();
        assert!(
            e.starts_with("error[takeover]: the running server listens on port"),
            "{e}"
        );
        assert!(e.contains("fix:"), "{e}");
        let refused = old.join().unwrap().unwrap_err();
        assert!(refused.contains("gave up: ports"), "{refused}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Rapport n° 55, M3 : un processus du même compte que le serveur n'a
    /// pas lancé (mauvais jeton, ou pas le pid de l'enfant) ne reçoit rien.
    /// Rapport n° 56, m7 (changement délibéré du 10 décembre 2026) : le bon
    /// jeton depuis un autre pid est refusé de même, mais la correction dit
    /// l'enveloppe sans `exec`.
    #[test]
    fn only_the_child_the_server_started_receives_the_ports() {
        for (case, token, pid, code, fix, why) in [
            (
                "token",
                "00".repeat(16),
                std::process::id(),
                "denied",
                "send it SIGUSR2",
                "was not started by this server",
            ),
            (
                "pid",
                String::new(),
                std::process::id() + 1,
                "wrapper",
                "exec /path/to/lingot",
                "starts lingot without `exec`",
            ),
        ] {
            let (dir, path) = scratch(case);
            let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = tcp.local_addr().unwrap().port();
            let expected = Expected::default();
            let real = new_token();
            *expected.hold() = Some((real.clone(), pid));
            let old = old_side(&path, expected, vec![lock_fd(&dir), OwnedFd::from(tcp)], SHORT);
            let sent = if token.is_empty() { real } else { token };
            let e = take_over(&path, port, None, Some(&sent)).err().unwrap();
            assert!(
                e.contains(&format!("the running server refused: {code}")),
                "{case}: {e}"
            );
            assert!(e.contains(fix), "{case}: {e}");
            let refused = old.join().unwrap().unwrap_err();
            assert!(refused.contains(why), "{case}: {refused}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// Rapport n° 56, M1 : seul l'enfant en vie de ce serveur est tué ; un
    /// pid qui ne l'est pas (ici, celui des essais) n'est jamais visé.
    #[test]
    fn only_the_living_child_is_killed() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let expected = Expected::default();
            assert!(expected.kill_and_reap(std::process::id()).await);
            let mut child = tokio::process::Command::new("sleep").arg("30").spawn().unwrap();
            let pid = child.id().unwrap();
            expected.started(pid);
            assert_eq!(expected.running(), Some(pid));
            let reaper = async {
                let _ = child.wait().await;
                expected.reaped(pid);
            };
            let started = std::time::Instant::now();
            let (killed, ()) = tokio::join!(expected.kill_and_reap(pid), reaper);
            assert!(killed);
            assert!(started.elapsed() < Duration::from_secs(3));
            assert_eq!(expected.running(), None);
        });
    }

    /// Lancé à la main, sans jeton : rien n'est demandé, la correction dit
    /// d'envoyer SIGUSR2 au serveur, dont le pid est donné.
    #[test]
    fn by_hand_the_takeover_says_to_send_sigusr2() {
        let (dir, path) = scratch("hand");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let e = take_over(&path, 8080, None, None).err().unwrap();
        assert!(e.contains("started by the running server itself"), "{e}");
        assert!(e.contains(&format!("kill -USR2 {}", std::process::id())), "{e}");
        // Rien n'a été écrit sur la socket.
        let (mut s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
        assert!(matches!(s.read(&mut [0u8; 8]), Ok(0) | Err(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Rapport n° 55, M2 : un successeur muet après `closed` ne retient
    /// l'ancien que le délai du verdict.
    #[test]
    fn a_silent_successor_gets_no_more_than_the_verdict_delay() {
        let (dir, path) = scratch("silent");
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = tcp.local_addr().unwrap().port();
        let expected = Expected::default();
        let token = new_token();
        *expected.hold() = Some((token.clone(), std::process::id()));
        let limit = Duration::from_millis(300);
        let old = old_side(&path, expected, vec![lock_fd(&dir), OwnedFd::from(tcp)], limit);
        let (mut before, _got) = take_over(&path, port, None, Some(&token)).unwrap();
        before.go().unwrap();
        before.wait_closed(SHORT).unwrap();
        let started = std::time::Instant::now();
        let (_, verdict) = old.join().unwrap().unwrap();
        assert_eq!(verdict, Verdict::Silent);
        assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
        drop(before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_server_the_takeover_says_how_to_start() {
        let e = take_over(Path::new("/nonexistent/.x.redb.sock"), 8080, None, Some("ab"))
            .err()
            .unwrap();
        assert!(e.contains("no running server to take over"), "{e}");
        assert!(e.contains("without `--takeover`"), "{e}");
    }
}

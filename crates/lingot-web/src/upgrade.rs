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
//!    `0600`) et envoie `lingot-takeover 1` ; l'ancien lui passe ses ports
//!    (`SCM_RIGHTS`) avec la ligne `ok <pid> <n>`.
//! 4. Le nouveau vérifie les ports (un `port` changé demande un
//!    redémarrage) et répond `go`.
//! 5. L'ancien cesse d'accepter, finit les requêtes en cours, ferme la base,
//!    écrit la supervision, puis `closed <instant>` (microsecondes Unix de
//!    l'arrêt des acceptations).
//! 6. Le nouveau ouvre la base. Échec (schéma différent : `lingot migrate`
//!    d'abord) : `failed`, et l'ancien rouvre la base et reprend. Sinon il
//!    prévient systemd (`MAINPID`, `READY=1`), envoie `ready`, et accepte ;
//!    l'ancien sort avec le code 0.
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

/// La ligne que le nouveau processus envoie.
pub const REQUEST: &str = "lingot-takeover 1";

/// Ports passés au plus : le port du serveur et celui de la redirection.
const MAX_FDS: usize = 2;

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

/// Offre les ports `fds` au processus qui les demande, et attend son `go`.
/// Seul un processus du compte du serveur est admis (la socket est déjà
/// `0600`).
pub async fn offer(stream: tokio::net::UnixStream, fds: &[OwnedFd]) -> Result<Successor, String> {
    let cred = rustix::net::sockopt::socket_peercred(&stream).map_err(|e| format!("cannot read the peer: {e}"))?;
    if cred.uid != rustix::process::getuid() {
        return Err("the process that asked runs under another account".into());
    }
    let pid = cred.pid.as_raw_nonzero().get() as u32;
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
        .map_err(|e| format!("cannot pass the listening sockets: {e}"))?;
    if sent < line.len() && !send(&stream, &line.as_bytes()[sent..]).await {
        return Err("the process that asked has gone".into());
    }
    match read_line(&stream, Some(SHORT)).await.as_deref() {
        Some("go") => Ok(Successor { stream, pid }),
        Some(other) if other.starts_with("err ") => Err(format!("process {pid} gave up: {}", &other[4..])),
        _ => Err(format!("process {pid} did not confirm")),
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

    /// Attend le verdict : vrai si le successeur sert (`ready`), faux s'il a
    /// échoué (`failed`, ou disparu).
    pub async fn verdict(self) -> bool {
        read_line(&self.stream, None).await.as_deref() == Some("ready")
    }
}

// ---------------------------------------------------------------------------
// Côté du nouveau processus (bloquant, avant le runtime).

/// Le processus servi jusqu'ici, vu de celui qui prend la main.
pub struct Predecessor {
    stream: UnixStream,
    pub pid: u32,
}

/// Les ports reçus : celui du serveur, et celui de la redirection s'il y en
/// avait un.
pub struct Received {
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
/// celui du serveur en marche est refusé avant toute passation.
pub fn take_over(socket: &Path, port: u16, redirect: Option<u16>) -> Result<(Predecessor, Received), String> {
    let mut stream = UnixStream::connect(socket).map_err(|e| {
        fail(
            format!("no running server to take over: cannot connect to `{}`: {e}", socket.display()),
            "start the server with `lingot serve <app>`, without `--takeover`; or check that `[data] path` is the one of the running server",
        )
    })?;
    let _ = stream.set_read_timeout(Some(SHORT));
    let _ = stream.set_write_timeout(Some(SHORT));
    stream
        .write_all(format!("{REQUEST}\n").as_bytes())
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
    if count != fds.len() || count == 0 {
        return Err(fail("the running server did not pass its listening sockets", "retry"));
    }
    let mut listeners = fds.into_iter().map(TcpListener::from);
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
    Ok((Predecessor { stream, pid }, Received { main, redirect }))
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

    /// Les ports passent d'un côté à l'autre et restent les mêmes sockets :
    /// une connexion faite avant la passation est acceptée après, par le
    /// côté qui les a reçus.
    #[test]
    fn the_listening_sockets_cross_and_keep_their_waiting_connections() {
        let dir = std::env::temp_dir().join(format!("lingot-upgrade-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("s.sock");
        let _ = std::fs::remove_file(&path);
        let server = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = tcp.local_addr().unwrap().port();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let old = std::thread::spawn(move || {
            rt.block_on(async move {
                server.set_nonblocking(true).unwrap();
                let server = tokio::net::UnixListener::from_std(server).unwrap();
                let (stream, _) = server.accept().await.unwrap();
                assert_eq!(read_line(&stream, Some(SHORT)).await.as_deref(), Some(REQUEST));
                let fds = vec![OwnedFd::from(tcp)];
                let successor = offer(stream, &fds).await.unwrap();
                assert_eq!(successor.pid, std::process::id());
                drop(fds);
                assert!(successor.closed(42).await);
                successor.verdict().await
            })
        });
        // Une connexion qui attend dans la file pendant la passation.
        let waiting = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (mut before, got) = take_over(&path, port, None).unwrap();
        assert!(got.redirect.is_none());
        before.go().unwrap();
        assert_eq!(before.wait_closed(SHORT).unwrap(), 42);
        let (accepted, peer) = got.main.accept().unwrap();
        assert_eq!(peer, waiting.local_addr().unwrap());
        drop(accepted);
        before.ready();
        assert!(old.join().unwrap(), "the old side reads `ready`");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_changed_port_is_refused_before_anything_stops() {
        let dir = std::env::temp_dir().join(format!("lingot-upgrade-port-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("s.sock");
        let _ = std::fs::remove_file(&path);
        let server = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = tcp.local_addr().unwrap().port();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let old = std::thread::spawn(move || {
            rt.block_on(async move {
                server.set_nonblocking(true).unwrap();
                let server = tokio::net::UnixListener::from_std(server).unwrap();
                let (stream, _) = server.accept().await.unwrap();
                let _ = read_line(&stream, Some(SHORT)).await;
                offer(stream, &[OwnedFd::from(tcp)]).await.err()
            })
        });
        let e = take_over(&path, port.wrapping_add(1).max(1), None).err().unwrap();
        assert!(
            e.starts_with("error[takeover]: the running server listens on port"),
            "{e}"
        );
        assert!(e.contains("fix:"), "{e}");
        let refused = old.join().unwrap().unwrap();
        assert!(refused.contains("gave up: ports"), "{refused}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_server_the_takeover_says_how_to_start() {
        let e = take_over(Path::new("/nonexistent/.x.redb.sock"), 8080, None)
            .err()
            .unwrap();
        assert!(e.contains("no running server to take over"), "{e}");
        assert!(e.contains("without `--takeover`"), "{e}");
    }
}

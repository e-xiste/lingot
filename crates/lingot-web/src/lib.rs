//! lingot-web : serveur hyper, routeur, sessions, formulaires, rendu des
//! gabarits, passerelle JSON, modes `serve` et `dev`.

pub mod app;
mod backup;
mod batches;
pub mod client;
pub mod clock;
pub mod csv;
mod cursor;
mod effects;
mod flash;
pub mod fragment;
pub mod images;
pub mod lang;
mod limiter;
pub mod live;
pub mod monitor;
pub mod multipart;
pub mod oidc;
mod pagecache;
pub mod render;
pub mod retention;
pub mod router;
mod schedule;
pub mod text;
mod uploads;
pub mod writer;

use app::{App, Live};
pub use backup::{MONITOR_REQUEST, REQUEST as BACKUP_REQUEST, TICKET_REQUEST, socket_path as backup_socket_path};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use lingot_check::ir::Program;
use lingot_check::{SourceSet, check};
use lingot_store::Store;
pub use lingot_store::migrate::{Mode as SchemaMode, Outcome as Migration, Refusal};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Production : refuse de démarrer si le schéma enregistré diffère
    /// (`lingot migrate` applique la migration).
    Serve,
    /// Développement : recharge la source à chaque changement, et migre la
    /// base quand le schéma change.
    Dev,
}

/// Taille du cache de redb, en octets (`LINGOT_CACHE_MB`, 512 par défaut).
pub fn cache_bytes() -> usize {
    std::env::var("LINGOT_CACHE_MB")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(512)
        << 20
}

/// Vérifie la source d'une application. En cas d'erreur, rend leur texte.
pub fn load_program(app_dir: &Path) -> Result<Program, String> {
    let src = SourceSet::load(app_dir).map_err(|e| format!("cannot read `{}`: {e}", app_dir.display()))?;
    let res = check(&src);
    match res.program {
        Some(p) => {
            // `today()` suit le fuseau de l'application.
            lingot_store::tz::set(lingot_store::tz::Tz::load(&p.config.timezone)?);
            lingot_exec::set_row_budget(p.config.max_rows_read);
            Ok(p)
        }
        None => {
            let mut out = String::new();
            for e in &res.errors {
                out.push_str(&e.to_text());
                out.push_str("\n\n");
            }
            out.push_str(&format!("{} error(s)", res.errors.len()));
            Err(out)
        }
    }
}

/// Met la base au schéma du programme, selon `mode` : comparer, refuser
/// (`lingot serve`), appliquer (`lingot migrate`, `lingot dev`) ou dérouler
/// sans écrire (`--dry-run`). Les déclarations `migrate` de la source disent
/// ce qui peut être supprimé ou renommé.
pub fn migrate_schema(store: &Store, program: &Program, mode: SchemaMode) -> Result<Migration, Refusal> {
    migrate_schema_gated(store, program, mode, &|| ())
}

/// Comme `migrate_schema`. `gate` est appelé juste avant la validation qui
/// écrit la migration (voir `lingot_store::migrate::sync_gated`).
pub fn migrate_schema_gated(
    store: &Store,
    program: &Program,
    mode: SchemaMode,
    gate: &dyn Fn(),
) -> Result<Migration, Refusal> {
    // Relevé avant de migrer : les travaux par lots en attente dont
    // l'instruction, une table ou un index n'est plus le même sont clos par
    // le serveur sans être exécutés. Le plan le dit.
    let closing = batches::stale_notice(store, program, "will be");
    let mut done = lingot_store::migrate::sync_gated(store, &program.schema, &program.migrations, mode, gate)?;
    if !done.plan.is_empty() {
        done.plan.extend(closing);
    }
    Ok(done)
}

/// Compare le schéma du programme à celui enregistré dans la base, et
/// l'enregistre. `migrate` : appliquer la migration (mode `dev`) au lieu de
/// refuser en la montrant.
pub fn sync_schema(store: &Store, program: &Program, migrate: bool) -> Result<(), String> {
    let mode = if migrate { SchemaMode::Apply } else { SchemaMode::Refuse };
    let done = migrate_schema(store, program, mode).map_err(|e| e.to_string())?;
    if done.applied {
        eprintln!("lingot: schema migrated");
        for line in &done.plan {
            eprintln!("  {line}");
        }
    }
    // Les compteurs des travaux par lots suivent la file, même après le
    // passage d'un binaire qui l'a vidée.
    store
        .write(true, lingot_exec::batches::recount_pending)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Ouvre la base d'une application selon son `lingot.toml`. Le chemin des
/// données est relatif au répertoire courant.
pub fn open_store(program: &Program) -> Result<Store, String> {
    let path = PathBuf::from(&program.config.data_path);
    // Un fichier que le processus précédent n'a pas fermé (coupure, `kill -9`)
    // est relu en entier avant de servir : l'opérateur sait pourquoi il attend.
    let on_repair = || eprintln!("lingot: the data file was not closed cleanly, checking it ...");
    // Une base neuve naît en 0600 : elle porte les hachages des mots de
    // passe et la clé du serveur.
    lingot_store::backup::create_private_data_file(&path)
        .map_err(|e| format!("cannot create `{}`: {e}", path.display()))?;
    if let Some(mode) = lingot_store::backup::shared_mode(&path) {
        eprintln!(
            "lingot: warning: `{}` can be read by other users of this system (mode {mode:o}); it holds the password hashes and the server key: run `chmod 600 {}`",
            path.display(),
            path.display()
        );
    }
    Store::open_reporting(&path, &program.schema.trees, cache_bytes(), on_repair).map_err(|e| {
        if lingot_store::backup::already_open(&e) {
            format!(
                "error[{}]: `{}` is open in another process (a running `lingot serve` or `lingot dev`, or a `lingot restore` in progress)\n  fix: stop that process, or wait for the restore to finish, then retry",
                lingot_store::backup::IN_USE,
                path.display()
            )
        } else {
            format!("cannot open `{}`: {e}", path.display())
        }
    })
}

/// Date de modification la plus récente des sources.
fn stamp(app_dir: &Path) -> Option<(std::time::SystemTime, usize)> {
    let mut newest = std::time::UNIX_EPOCH;
    let mut count = 0;
    let mut visit = |dir: &Path| {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                if let Ok(m) = e.metadata()
                    && m.is_file()
                {
                    count += 1;
                    if let Ok(t) = m.modified() {
                        newest = newest.max(t);
                    }
                }
            }
        }
    };
    visit(app_dir);
    visit(&app_dir.join("templates"));
    visit(&app_dir.join("static"));
    visit(&app_dir.join("messages"));
    visit(&app_dir.join("public"));
    visit(&app_dir.join("public").join(".well-known"));
    Some((newest, count))
}

/// Le secret de l'opérateur : la valeur de la variable d'environnement que
/// nomme `[operator] token_env`. Seul endroit où elle est lue.
pub fn operator_token(program: &Program) -> Option<String> {
    let op = program.config.operator.as_ref()?;
    std::env::var(&op.token_env).ok().filter(|t| !t.is_empty())
}

/// Les secrets des effets et des fournisseurs d'identité du programme : pour
/// chaque `secret('NOM')` et chaque `client_secret = "NOM"`, la
/// valeur de la variable d'environnement `LINGOT_SECRET_<NOM>`. Seul endroit
/// où elles sont lues. Rend (nom, valeur) pour ceux qui sont définis, et les
/// noms de ceux qui manquent : variable absente, vide, ou dont la valeur ne
/// tient pas dans un en-tête (retour à la ligne, caractère de contrôle).
pub fn effect_secrets(program: &Program) -> (Vec<(String, String)>, Vec<String>) {
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for name in program.secret_names() {
        let var = format!("{}{name}", lingot_check::ir::SECRET_ENV_PREFIX);
        match std::env::var(&var) {
            Ok(v) if !v.is_empty() && lingot_exec::effects::header_value_ok(&v) => found.push((name.to_string(), v)),
            _ => missing.push(name.to_string()),
        }
    }
    (found, missing)
}

fn missing_secrets(missing: &[String]) -> String {
    let vars: Vec<String> = missing
        .iter()
        .map(|n| format!("`{}{n}`", lingot_check::ir::SECRET_ENV_PREFIX))
        .collect();
    format!(
        "missing secret(s) for the effects, the identity providers or the monitor alerts webhook: set the environment variable(s) {} (one line, no control character)",
        vars.join(", ")
    )
}

/// Recharge la source. En cas d'échec, la version servie reste en place.
pub fn reload(app: &App, app_dir: &Path) -> Result<String, String> {
    let program = load_program(app_dir)?;
    let live = app.live();
    // Jusqu'à la fin : ni lecture ouverte ni lot d'écritures commencé pendant
    // que le schéma de la base change.
    let mut base = match app.base.write() {
        Ok(b) => b,
        Err(p) => p.into_inner(),
    };
    let applied = app
        .store
        .set_trees(&program.schema.trees)
        .map_err(|e| e.to_string())
        .and_then(|_| sync_schema(&app.store, &program, true));
    if let Err(e) = applied {
        // La liste des arbres doit rester celle du programme servi.
        let _ = app.store.set_trees(&live.program.schema.trees);
        return Err(format!("lingot: {e}"));
    }
    let mut summary = format!(
        "{} views, {} actions, {} pages",
        program.views.len(),
        program.declared_actions(),
        program.pages.len()
    );
    if program.config.port != live.program.config.port {
        summary.push_str("; the new `port` applies after a restart");
    }
    // Le secret de l'opérateur est lu une fois, au démarrage ; il n'est relu
    // que si la source nomme une autre variable d'environnement.
    let env_name = |p: &Program| p.config.operator.as_ref().map(|o| o.token_env.clone());
    let token = if env_name(&program) == env_name(&live.program) {
        live.operator_token()
    } else {
        operator_token(&program)
    };
    // Les secrets déjà connus sont gardés ; l'environnement donne les nouveaux.
    let (read, _) = effect_secrets(&program);
    let mut secrets: Vec<(String, String)> = Vec::new();
    for name in program.secret_names() {
        let known = live.secrets().get(name).cloned();
        if let Some(v) = known.or_else(|| read.iter().find(|s| s.0 == name).map(|s| s.1.clone())) {
            secrets.push((name.to_string(), v));
        } else {
            eprintln!(
                "lingot: {}; the effects that read them will fail",
                missing_secrets(&[name.to_string()])
            );
        }
    }
    let live = Live::with_secrets(program, token, secrets);
    *base = live.program.clone();
    app.set_live(live);
    drop(base);
    // Les pages en direct relisent la nouvelle version, et leurs flux
    // suivent les tables qu'elle leur fait lire.
    app.hub.everyone();
    Ok(summary)
}

/// Mode `dev` : surveille les sources et recharge le programme.
fn watch(app: Arc<App>, app_dir: PathBuf) {
    let spawned = std::thread::Builder::new().name("lingot-watch".into()).spawn(move || {
        let mut seen = stamp(&app_dir);
        loop {
            std::thread::sleep(Duration::from_millis(300));
            // Le serveur s'arrête : plus de rechargement, la base va fermer.
            if app.stopping() {
                return;
            }
            let now = stamp(&app_dir);
            if now == seen {
                continue;
            }
            seen = now;
            // Une panique du compilateur ne doit jamais arrêter le serveur.
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reload(&app, &app_dir)));
            let error = match outcome {
                Ok(Ok(summary)) => {
                    eprintln!("lingot: reloaded ({summary})");
                    app.monitor.journal.event(
                        monitor::journal::Level::Info,
                        monitor::journal::EntryKind::Server,
                        "server",
                        "reloaded",
                        "source reloaded",
                    );
                    None
                }
                Ok(Err(e)) => Some(e),
                Err(_) => Some("internal error while checking the source (this is a Lingot bug)".to_string()),
            };
            if let Some(e) = &error {
                eprintln!("{e}\nlingot: keeping the previous version");
                app.monitor.journal.event(
                    monitor::journal::Level::Warn,
                    monitor::journal::EntryKind::Server,
                    "server",
                    "reload_refused",
                    "source reload refused; the previous version is served",
                );
            }
            app.set_dev_error(error);
        }
    });
    if spawned.is_err() {
        eprintln!("lingot: reload disabled (cannot start the watcher thread)");
    }
}

/// Prépare l'application : vérification, base, schéma.
pub fn prepare(app_dir: &Path, mode: Mode) -> Result<Arc<App>, String> {
    let program = load_program(app_dir)?;
    let store = Arc::new(open_store(&program)?);
    sync_schema(&store, &program, mode == Mode::Dev)?;
    // Console : la ligne texte d'avant par requête (`lingot serve`), des
    // lignes JSON (`LINGOT_LOG=json`), ou rien (`off`, et `lingot dev`).
    let console = match (mode, std::env::var("LINGOT_LOG").as_deref()) {
        (_, Ok("off")) | (Mode::Dev, _) => monitor::journal::Console::Off,
        (_, Ok("json")) => monitor::journal::Console::Json,
        (Mode::Serve, _) => monitor::journal::Console::Text,
    };
    let token = operator_token(&program);
    // Un effet sans son secret ne peut qu'échouer : `serve` ne démarre pas,
    // `dev` prévient et laisse échouer le travail.
    let (secrets, missing) = effect_secrets(&program);
    if !missing.is_empty() {
        if mode == Mode::Serve {
            return Err(missing_secrets(&missing));
        }
        eprintln!(
            "lingot: {}; the effects that read them will fail",
            missing_secrets(&missing)
        );
    }
    let data_path = program.config.data_path.clone();
    let app = App::with_secrets(store, program, None, mode == Mode::Dev, token, secrets)?;
    // La supervision : séries relues du fichier d'à côté, journal sur disque.
    *app.monitor.data_path.lock().unwrap_or_else(|p| p.into_inner()) = Some(PathBuf::from(&data_path));
    // Le journal d'abord : un fichier des séries illisible y est signalé.
    app.monitor
        .journal
        .start(Some(monitor::journal::dir_path(&data_path)), console)?;
    monitor::run::load(&app, monitor::persist::file_path(&data_path));
    Ok(app)
}

/// Sert l'application sur `listener` jusqu'à l'arrêt du processus. Les
/// travaux planifiés vivent le temps de cet appel : ils s'arrêtent avec lui.
pub async fn serve_on(app: Arc<App>, listener: tokio::net::TcpListener) -> std::io::Result<()> {
    let _ = serve_until(app, listener, std::future::pending(), Duration::ZERO).await;
    Ok(())
}

/// Délai laissé par défaut aux requêtes en cours quand le serveur s'arrête
/// (`LINGOT_STOP_SECONDS`). Dix secondes : une requête ordinaire dure
/// quelques millisecondes, et l'arrêt entier tient dans les délais usuels
/// des lanceurs (30 s pour Kubernetes, 90 s pour systemd).
pub const STOP_GRACE: Duration = Duration::from_secs(10);

/// Délai laissé, à l'arrêt, à une connexion dont la requête n'est pas encore
/// arrivée en entier (en-têtes ou corps incomplets au moment du signal). Un
/// client honnête finit d'envoyer en quelques millisecondes ; un client qui
/// envoie au compte-gouttes ne retient pas l'arrêt.
pub const STOP_UNREAD: Duration = Duration::from_secs(1);

/// Marge laissée aux connexions pour se fermer une fois leur délai écoulé.
const STOP_SLACK: Duration = Duration::from_millis(500);

/// Délai de plus, après celui des requêtes, pour finir l'écriture en cours
/// et fermer la base. Passé ce délai le processus sort sans fermer : le
/// démarrage suivant vérifiera le fichier.
const STOP_CLOSE: Duration = Duration::from_secs(30);

/// Délai laissé aux requêtes en cours à l'arrêt, en secondes entières :
/// `LINGOT_STOP_SECONDS`, sinon `STOP_GRACE`.
pub fn stop_grace() -> Duration {
    std::env::var("LINGOT_STOP_SECONDS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map_or(STOP_GRACE, Duration::from_secs)
}

/// Où en est la requête que sert une connexion : ce que l'arrêt lui doit.
pub(crate) struct Phase(AtomicU8);

/// Aucune requête reçue : connexion au repos, en-têtes en cours de lecture,
/// ou réponse précédente déjà partie.
const WAITING: u8 = 0;
/// En-têtes lus, corps encore attendu.
const RECEIVING: u8 = 1;
/// Requête reçue en entier : elle est traitée, ou sa réponse part.
const SERVING: u8 = 2;

impl Phase {
    /// Le corps de la requête est arrivé en entier.
    pub(crate) fn received(&self) {
        self.0.store(SERVING, Ordering::Relaxed);
    }
}

/// Le corps d'une réponse, qui note la fin de sa requête quand hyper le
/// lâche : la réponse est alors écrite, ou la connexion est finie.
struct Tracked<B> {
    inner: B,
    phase: Arc<Phase>,
}

impl<B> Drop for Tracked<B> {
    fn drop(&mut self) {
        self.phase.0.store(WAITING, Ordering::Relaxed);
    }
}

impl<B: hyper::body::Body + Unpin> hyper::body::Body for Tracked<B> {
    type Data = B::Data;
    type Error = B::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<hyper::body::Frame<B::Data>, B::Error>>> {
        Pin::new(&mut self.get_mut().inner).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> hyper::body::SizeHint {
        self.inner.size_hint()
    }
}

/// Connexions coupées par un arrêt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cut {
    /// Leur requête n'était pas arrivée en entier `STOP_UNREAD` après le
    /// signal : rien n'en a été acquitté.
    pub unread: usize,
    /// Leur requête, reçue en entier, n'a pas fini dans le délai.
    pub busy: usize,
}

/// Sert l'application sur `listener` jusqu'à ce que `stop` aboutisse, puis
/// arrête le serveur dans l'ordre :
/// 1. plus aucune connexion n'est acceptée ; les travaux de fond
///    (planifications, appels sortants, lots) n'entament plus rien ; les flux
///    `lingot-live` se terminent ;
/// 2. chaque connexion finit la requête qu'elle sert puis se ferme, dans la
///    limite de `grace` ; une connexion dont la requête n'est pas arrivée en
///    entier (en-têtes ou corps) n'a que `STOP_UNREAD` pour la finir ;
/// 3. le fil d'écriture valide ce qu'il a reçu, puis se termine.
///
/// Au retour plus aucune écriture n'est en cours ni ne commencera : la base
/// peut être fermée (`Store::close`). Rend les connexions coupées ; leurs
/// requêtes n'ont pas reçu de réponse.
pub async fn serve_until(
    app: Arc<App>,
    listener: tokio::net::TcpListener,
    stop: impl Future<Output = ()>,
    grace: Duration,
) -> Cut {
    let schedules = schedule::start(app.clone());
    let effects = effects::start(app.clone());
    let batches = batches::start(app.clone());
    let retention = retention::start(app.clone());
    let sampler = monitor::run::start(app.clone());
    // Chaque connexion tient un émetteur jusqu'à sa fin : la réception rend
    // `None` quand il n'en reste aucune.
    let (alive, mut all_closed) = tokio::sync::mpsc::channel::<()>(1);
    // Connexions coupées à l'arrêt : celles dont la requête n'arrivait pas,
    // celles dont la requête n'a pas fini. Chaque connexion se range
    // elle-même dans l'un ou l'autre, jamais les deux.
    let cut = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0)));
    let unread_grace = STOP_UNREAD.min(grace);
    tokio::pin!(stop);
    loop {
        let accepted = tokio::select! {
            a = listener.accept() => a,
            () = &mut stop => break,
        };
        let (stream, peer) = match accepted {
            Ok(s) => s,
            Err(e) => {
                // Descripteurs épuisés, connexion avortée : on attend et on reprend.
                eprintln!("lingot: accept failed: {e}");
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            }
        };
        let _ = stream.set_nodelay(true);
        let app = app.clone();
        let alive = alive.clone();
        let mut stopping = app.stopping.subscribe();
        let cut = cut.clone();
        tokio::spawn(async move {
            let _alive = alive;
            let phase = Arc::new(Phase(AtomicU8::new(WAITING)));
            let seen = phase.clone();
            let service = service_fn(move |mut req: hyper::Request<hyper::body::Incoming>| {
                let app = app.clone();
                let phase = seen.clone();
                async move {
                    // Les en-têtes sont lus. Sans corps, la requête est là en
                    // entier ; sinon elle le sera quand `App` aura lu le
                    // corps, et le dira par cette extension.
                    let whole = hyper::body::Body::is_end_stream(req.body());
                    phase
                        .0
                        .store(if whole { SERVING } else { RECEIVING }, Ordering::Relaxed);
                    req.extensions_mut().insert(phase.clone());
                    let started = std::time::Instant::now();
                    let resp = match live::route(&app, &req, peer.ip()) {
                        Some(mut r) => {
                            live::note(&app, &mut r, req.method(), started);
                            r
                        }
                        None => live::full(app.handle(req, peer.ip()).await),
                    };
                    // Une réponse est prête, corps lu ou non (refus avant de
                    // le lire) : elle part.
                    phase.received();
                    Ok::<_, std::convert::Infallible>(resp.map(|inner| Tracked { inner, phase }))
                }
            });
            let mut builder = http1::Builder::new();
            builder
                .timer(TokioTimer::new())
                .header_read_timeout(Duration::from_secs(30));
            let conn = builder.serve_connection(TokioIo::new(stream), service);
            tokio::pin!(conn);
            let stopped = async move {
                let _ = stopping.wait_for(|s| *s).await;
            };
            // Une connexion fermée par le client n'est pas une erreur à signaler.
            tokio::select! {
                _ = conn.as_mut() => {}
                () = stopped => {
                    // La requête en cours reçoit sa réponse, puis la connexion
                    // se ferme ; une connexion au repos se ferme tout de suite.
                    let deadline = tokio::time::Instant::now() + grace;
                    conn.as_mut().graceful_shutdown();
                    tokio::select! {
                        _ = conn.as_mut() => return,
                        () = tokio::time::sleep(unread_grace) => {}
                    }
                    // Une requête qui n'est toujours pas arrivée en entier
                    // (en-têtes ou corps au compte-gouttes) ne retient pas
                    // l'arrêt : la connexion est lâchée. Rien n'en a été
                    // acquitté.
                    if phase.0.load(Ordering::Relaxed) != SERVING {
                        cut.0.fetch_add(1, Ordering::Relaxed);
                        return;
                    }
                    // Une requête reçue en entier a le délai entier. Passé
                    // ce délai la connexion est lâchée : pas de réponse, même
                    // si son écriture, déjà remise au fil d'écriture, aboutit.
                    tokio::select! {
                        _ = conn.as_mut() => {}
                        () = tokio::time::sleep_until(deadline) => {
                            cut.1.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            }
        });
    }
    // Le port est rendu : un autre processus peut l'écouter dès maintenant.
    drop(listener);
    app.stopping.send_replace(true);
    // Ce qu'ils ont déjà remis au fil d'écriture va à son terme ; un appel
    // sortant interrompu repart au démarrage suivant.
    drop((schedules, effects, batches, retention, sampler));
    let left = alive.downgrade();
    drop(alive);
    // Chaque connexion se ferme d'elle-même au plus tard à la fin du délai ;
    // la marge couvre une tâche que le runtime n'a pas encore reprise.
    let late = match tokio::time::timeout(grace + STOP_SLACK, all_closed.recv()).await {
        Ok(_) => 0,
        Err(_) => left.strong_count(),
    };
    app.writer.stop().await;
    Cut {
        unread: cut.0.load(Ordering::Relaxed),
        busy: cut.1.load(Ordering::Relaxed) + late,
    }
}

/// Aboutit au premier SIGTERM ou SIGINT, en l'annonçant. Dès lors, un
/// second signal, ou `limit` écoulé, fait sortir le processus sur-le-champ
/// avec le code 1, sans fermer la base : l'arrêt ne peut pas rester bloqué.
#[cfg(unix)]
fn stop_signal(grace: Duration, limit: Duration) -> std::io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    // Inscrits avant que le serveur ne s'annonce : aucun signal n'est manqué.
    let mut term = signal(SignalKind::terminate())?;
    let mut int = signal(SignalKind::interrupt())?;
    let (first, stop) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(async move {
        let name = tokio::select! {
            _ = term.recv() => "SIGTERM",
            _ = int.recv() => "SIGINT",
        };
        eprintln!(
            "lingot: {name} received, stopping (waiting up to {} s for the requests in progress)",
            grace.as_secs()
        );
        let _ = first.send(());
        // Un fil et non une tâche : il tient même si le runtime est saturé.
        let watchdog = std::thread::Builder::new().name("lingot-stop".into()).spawn(move || {
            std::thread::sleep(limit);
            eprintln!(
                "lingot: not stopped after {} s, exiting without closing the data file",
                limit.as_secs()
            );
            std::process::exit(1);
        });
        if watchdog.is_err() {
            eprintln!("lingot: cannot start the stop timer; a second signal still exits at once");
        }
        tokio::select! {
            _ = term.recv() => {}
            _ = int.recv() => {}
        }
        eprintln!("lingot: second signal, exiting without closing the data file");
        std::process::exit(1);
    });
    Ok(async move {
        let _ = stop.await;
    })
}

/// Hors Unix : Ctrl-C seulement, mêmes règles.
#[cfg(not(unix))]
fn stop_signal(grace: Duration, limit: Duration) -> std::io::Result<impl Future<Output = ()>> {
    let (first, stop) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_err() {
            return std::future::pending::<()>().await;
        }
        eprintln!(
            "lingot: interrupt received, stopping (waiting up to {} s for the requests in progress)",
            grace.as_secs()
        );
        let _ = first.send(());
        tokio::select! {
            _ = tokio::signal::ctrl_c() => eprintln!("lingot: second signal, exiting without closing the data file"),
            () = tokio::time::sleep(limit) => eprintln!(
                "lingot: not stopped after {} s, exiting without closing the data file",
                limit.as_secs()
            ),
        }
        std::process::exit(1);
    });
    Ok(async move {
        // Émetteur lâché (signal illisible) : le serveur ne s'arrête pas.
        if stop.await.is_err() {
            std::future::pending::<()>().await;
        }
    })
}

/// SIGTERM ou SIGINT pendant une commande qui écrit en une seule transaction
/// (`lingot migrate`) : tant que la validation n'a pas commencé, le signal
/// écrit `lingot: interrupted, nothing was written` et sort avec le code
/// habituel (143 pour SIGTERM, 130 pour SIGINT). Une fois la validation
/// commencée, le signal est ignoré : la commande finit.
pub struct Interrupt {
    /// Faux : rien n'est écrit. Vrai : la validation a commencé. Le verrou
    /// départage le signal et la validation : celui qui le prend d'abord
    /// décide, l'autre attend.
    committing: Arc<std::sync::Mutex<bool>>,
}

impl Interrupt {
    /// Commence à guetter les signaux. Rend la main quand ils sont guettés.
    pub fn watch() -> Interrupt {
        let committing = Arc::new(std::sync::Mutex::new(false));
        #[cfg(unix)]
        {
            let seen = committing.clone();
            let (ready, watching) = mpsc::channel::<()>();
            let spawned = std::thread::Builder::new()
                .name("lingot-interrupt".into())
                .spawn(move || {
                    use tokio::signal::unix::{SignalKind, signal};
                    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
                        return;
                    };
                    rt.block_on(async {
                        let (Ok(mut term), Ok(mut int)) =
                            (signal(SignalKind::terminate()), signal(SignalKind::interrupt()))
                        else {
                            return;
                        };
                        let _ = ready.send(());
                        loop {
                            let code = tokio::select! {
                                _ = term.recv() => 143,
                                _ = int.recv() => 130,
                            };
                            let committing = match seen.lock() {
                                Ok(c) => c,
                                Err(p) => p.into_inner(),
                            };
                            if !*committing {
                                // Le verrou est tenu jusqu'à la sortie : la
                                // validation ne peut plus commencer.
                                eprintln!("lingot: interrupted, nothing was written");
                                std::process::exit(code);
                            }
                        }
                    });
                });
            // Sans ce fil, un signal arrête la commande comme avant, sans
            // message.
            if spawned.is_ok() {
                let _ = watching.recv();
            }
        }
        Interrupt { committing }
    }

    /// À appeler juste avant la validation : dès lors un signal n'interrompt
    /// plus la commande. Ne rend pas la main si un signal l'a déjà fait.
    pub fn committing(&self) {
        let mut committing = match self.committing.lock() {
            Ok(c) => c,
            Err(p) => p.into_inner(),
        };
        *committing = true;
    }
}

/// Commandes `lingot serve` et `lingot dev` : bloque jusqu'à l'arrêt, sur
/// SIGTERM ou SIGINT. La base est fermée avant le retour, quelle que soit
/// l'issue : le démarrage suivant n'a rien à réparer. `Ok` dès que la base
/// est fermée proprement, même si des connexions ont été coupées : la ligne
/// d'arrêt les compte.
pub fn run(app_dir: &Path, mode: Mode) -> Result<(), String> {
    // Un autre processus du même compte ne lit ni l'environnement (les
    // secrets) ni la mémoire du serveur (rapport n° 45).
    if let Err(e) = images::hide_from_same_user() {
        eprintln!("lingot: warning: cannot make the server unreadable by other processes of its user: {e}");
    }
    let app = prepare(app_dir, mode)?;
    // Les images reçues (`file as image(n)`) sont réduites par ce même
    // binaire, relancé par `/proc/self/exe` en `lingot __reduce-image`, dans
    // un processus à part.
    app.images.set_worker(images::self_binary());
    let port = app.live().program.config.port;
    let grace = stop_grace();
    let served = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())
        .and_then(|rt| {
            let served = rt.block_on(async {
                let addr = SocketAddr::from(([0, 0, 0, 0], port));
                let listener = tokio::net::TcpListener::bind(addr)
                    .await
                    .map_err(|e| format!("cannot listen on port {port}: {e}"))?;
                let stop = stop_signal(grace, grace + STOP_CLOSE).map_err(|e| format!("cannot watch signals: {e}"))?;
                // Restes d'une copie interrompue, puis la socket de
                // sauvegarde, retirée à l'arrêt propre.
                let backup_dir = app.live().program.config.backup_dir.clone();
                for name in lingot_store::backup::sweep_orphans(Path::new(&backup_dir)) {
                    eprintln!("lingot: removed `{name}` from `{backup_dir}`, left by an interrupted backup");
                }
                // Comme pour une base lisible par d'autres : signalé, pas
                // changé (rapport n° 35).
                if let Some(mode) = lingot_store::backup::open_dir_mode(Path::new(&backup_dir)) {
                    eprintln!(
                        "lingot: warning: other users of this system can add, rename or remove files in `{backup_dir}` (mode {mode:o}); they could replace a backup the server has just written: run `chmod 700 {backup_dir}`"
                    );
                }
                // Le dossier du fichier de données (rapport n° 36, BC) : un
                // autre compte qui peut y écrire renommerait la base, la
                // socket de sauvegarde ou `backups`, et mettrait les siens à
                // la place. Signalé, pas changé.
                let data_path = PathBuf::from(&app.live().program.config.data_path);
                let data_dir = match data_path.parent() {
                    Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
                    _ => PathBuf::from("."),
                };
                if let Some(mode) = lingot_store::backup::open_dir_mode(&data_dir) {
                    let d = data_dir.display();
                    eprintln!(
                        "lingot: warning: other users of this system can add, rename or remove files in `{d}`, the folder of the data file (mode {mode:o}); they could put their own file in place of the data file, its backup socket or the backup folder: run `chmod 700 {d}`"
                    );
                }
                let _socket = backup::listen(&app)?;
                app.monitor.journal.event(
                    monitor::journal::Level::Info,
                    monitor::journal::EntryKind::Server,
                    "server",
                    "started",
                    if mode == Mode::Dev { "server started (dev)" } else { "server started" },
                );
                eprintln!(
                    "lingot: serving `{}` on http://localhost:{port} ({})",
                    app.live().program.config.name,
                    if mode == Mode::Dev { "dev" } else { "production" }
                );
                if mode == Mode::Dev {
                    watch(app.clone(), app_dir.to_path_buf());
                }
                Ok::<Cut, String>(serve_until(app.clone(), listener, stop, grace).await)
            });
            // Le fil d'écriture est arrêté, ou n'a jamais rien reçu (port
            // pris) : aucune écriture en cours, la fermeture est immédiate.
            // Le runtime vit encore, pour le second signal.
            let closed = app.store.close();
            // Les séries et le journal de la supervision, écrits à l'arrêt.
            monitor::run::save(&app);
            app.monitor.journal.event(
                monitor::journal::Level::Info,
                monitor::journal::EntryKind::Server,
                "server",
                "stopped",
                "server stopped",
            );
            app.flush_log();
            // Sans attendre une tâche encore occupée : le processus sort.
            rt.shutdown_background();
            let cut = served?;
            closed.map_err(|e| format!("the data file was not closed cleanly ({e}); the next start will check it"))?;
            Ok(cut)
        });
    match served? {
        Cut { unread: 0, busy: 0 } => eprintln!("lingot: stopped"),
        cut => eprintln!(
            "lingot: stopped, the data file is closed; {} connection(s) were cut: {} had not sent a whole request {} s after the signal, {} still busy after {} s",
            cut.unread + cut.busy,
            cut.unread,
            STOP_UNREAD.min(grace).as_secs(),
            cut.busy,
            grace.as_secs()
        ),
    }
    Ok(())
}

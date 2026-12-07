//! lingot-web : serveur hyper, routeur, sessions, formulaires, rendu des
//! gabarits, passerelle JSON, modes `serve` et `dev`.

pub mod app;
mod batches;
pub mod client;
pub mod clock;
mod effects;
pub mod live;
pub mod multipart;
pub mod render;
pub mod router;
mod schedule;
pub mod text;
pub mod writer;

use app::{App, Live, LogLine};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use lingot_check::ir::Program;
use lingot_check::{SourceSet, check};
use lingot_store::Store;
pub use lingot_store::migrate::{Mode as SchemaMode, Outcome as Migration, Refusal};
use std::io::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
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
    // Relevé avant de migrer : les travaux par lots en attente dont
    // l'instruction, une table ou un index n'est plus le même sont clos par
    // le serveur sans être exécutés. Le plan le dit.
    let closing = batches::stale_notice(store, program, "will be");
    let mut done = lingot_store::migrate::sync(store, &program.schema, &program.migrations, mode)?;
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
    Ok(())
}

/// Ouvre la base d'une application selon son `lingot.toml`. Le chemin des
/// données est relatif au répertoire courant.
pub fn open_store(program: &Program) -> Result<Store, String> {
    let path = PathBuf::from(&program.config.data_path);
    // Un fichier que le processus précédent n'a pas fermé (coupure, `kill -9`)
    // est relu en entier avant de servir : l'opérateur sait pourquoi il attend.
    let on_repair = || eprintln!("lingot: the data file was not closed cleanly, checking it ...");
    Store::open_reporting(&path, &program.schema.trees, cache_bytes(), on_repair)
        .map_err(|e| format!("cannot open `{}`: {e}", path.display()))
}

/// Démarre le fil du journal des requêtes. Rend son entrée, et le canal où
/// il accuse chaque vidage demandé (ligne de méthode vide, voir
/// `App::flush_log`).
fn start_logger() -> (mpsc::Sender<LogLine>, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel::<LogLine>();
    let (flushed, ack) = mpsc::channel::<()>();
    let spawned = std::thread::Builder::new().name("lingot-log".into()).spawn(move || {
        let mut out = std::io::BufWriter::with_capacity(64 * 1024, std::io::stdout());
        loop {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(l) if l.method.is_empty() => {
                    let _ = out.flush();
                    let _ = flushed.send(());
                }
                Ok(l) => {
                    let mut ts = String::new();
                    lingot_store::value::write_text(
                        &lingot_store::value::Value::Ts(lingot_store::value::now_micros()),
                        lingot_store::value::ColType::Timestamp,
                        &[],
                        &mut ts,
                    );
                    let _ = write!(
                        out,
                        "{ts} {} {} {} total_us={} exec_us={}",
                        l.method, l.path, l.status, l.total_us, l.exec_us
                    );
                    if !l.error.is_empty() {
                        let _ = write!(out, " error={:?}", l.error);
                    }
                    let _ = writeln!(out);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let _ = out.flush();
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    if spawned.is_err() {
        eprintln!("lingot: request log disabled (cannot start its thread)");
    }
    (tx, ack)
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
    Some((newest, count))
}

/// Le secret de l'opérateur : la valeur de la variable d'environnement que
/// nomme `[operator] token_env`. Seul endroit où elle est lue.
pub fn operator_token(program: &Program) -> Option<String> {
    let op = program.config.operator.as_ref()?;
    std::env::var(&op.token_env).ok().filter(|t| !t.is_empty())
}

/// Les secrets des effets du programme : pour chaque `secret('NOM')`, la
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
        "missing secret(s) for the effects: set the environment variable(s) {} (one line, no control character)",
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
                    None
                }
                Ok(Err(e)) => Some(e),
                Err(_) => Some("internal error while checking the source (this is a Lingot bug)".to_string()),
            };
            if let Some(e) = &error {
                eprintln!("{e}\nlingot: keeping the previous version");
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
    let (log, log_flushed) = match (mode, std::env::var("LINGOT_LOG").as_deref()) {
        (_, Ok("off")) | (Mode::Dev, _) => (None, None),
        (Mode::Serve, _) => {
            let (log, flushed) = start_logger();
            (Some(log), Some(flushed))
        }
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
    let app = App::with_secrets(store, program, log, mode == Mode::Dev, token, secrets)?;
    if let Ok(mut slot) = app.log_flushed.lock() {
        *slot = log_flushed;
    }
    Ok(app)
}

/// Sert l'application sur `listener` jusqu'à l'arrêt du processus. Les
/// travaux planifiés vivent le temps de cet appel : ils s'arrêtent avec lui.
pub async fn serve_on(app: Arc<App>, listener: tokio::net::TcpListener) -> std::io::Result<()> {
    serve_until(app, listener, std::future::pending(), Duration::ZERO).await;
    Ok(())
}

/// Délai laissé par défaut aux requêtes en cours quand le serveur s'arrête
/// (`LINGOT_STOP_SECONDS`). Dix secondes : une requête ordinaire dure
/// quelques millisecondes, et l'arrêt entier tient dans les délais usuels
/// des lanceurs (30 s pour Kubernetes, 90 s pour systemd).
pub const STOP_GRACE: Duration = Duration::from_secs(10);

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

/// Sert l'application sur `listener` jusqu'à ce que `stop` aboutisse, puis
/// arrête le serveur dans l'ordre :
/// 1. plus aucune connexion n'est acceptée ; les travaux de fond
///    (planifications, appels sortants, lots) n'entament plus rien ; les flux
///    `lingot-live` se terminent ;
/// 2. chaque connexion finit la requête qu'elle sert puis se ferme, dans la
///    limite de `grace` ;
/// 3. le fil d'écriture valide ce qu'il a reçu, puis se termine.
///
/// Au retour plus aucune écriture n'est en cours ni ne commencera : la base
/// peut être fermée (`Store::close`). Rend le nombre de connexions encore
/// occupées à la fin du délai ; leurs requêtes n'aboutiront pas.
pub async fn serve_until(
    app: Arc<App>,
    listener: tokio::net::TcpListener,
    stop: impl Future<Output = ()>,
    grace: Duration,
) -> usize {
    let schedules = schedule::start(app.clone());
    let effects = effects::start(app.clone());
    let batches = batches::start(app.clone());
    // Chaque connexion tient un émetteur jusqu'à sa fin : la réception rend
    // `None` quand il n'en reste aucune.
    let (alive, mut all_closed) = tokio::sync::mpsc::channel::<()>(1);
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
        tokio::spawn(async move {
            let _alive = alive;
            let service = service_fn(move |req| {
                let app = app.clone();
                async move {
                    let resp = match live::route(&app, &req, peer.ip()) {
                        Some(r) => r,
                        None => live::full(app.handle(req, peer.ip()).await),
                    };
                    Ok::<_, std::convert::Infallible>(resp)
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
                    conn.as_mut().graceful_shutdown();
                    let _ = conn.await;
                }
            }
        });
    }
    // Le port est rendu : un autre processus peut l'écouter dès maintenant.
    drop(listener);
    app.stopping.send_replace(true);
    // Ce qu'ils ont déjà remis au fil d'écriture va à son terme ; un appel
    // sortant interrompu repart au démarrage suivant.
    drop((schedules, effects, batches));
    let busy = alive.downgrade();
    drop(alive);
    let cut = match tokio::time::timeout(grace, all_closed.recv()).await {
        Ok(_) => 0,
        Err(_) => busy.strong_count(),
    };
    app.writer.stop().await;
    cut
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

/// Commandes `lingot serve` et `lingot dev` : bloque jusqu'à l'arrêt, sur
/// SIGTERM ou SIGINT. La base est fermée avant le retour, quelle que soit
/// l'issue : le démarrage suivant n'a rien à réparer.
pub fn run(app_dir: &Path, mode: Mode) -> Result<(), String> {
    let app = prepare(app_dir, mode)?;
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
                eprintln!(
                    "lingot: serving `{}` on http://localhost:{port} ({})",
                    app.live().program.config.name,
                    if mode == Mode::Dev { "dev" } else { "production" }
                );
                if mode == Mode::Dev {
                    watch(app.clone(), app_dir.to_path_buf());
                }
                Ok::<usize, String>(serve_until(app.clone(), listener, stop, grace).await)
            });
            // Le fil d'écriture est arrêté, ou n'a jamais rien reçu (port
            // pris) : aucune écriture en cours, la fermeture est immédiate.
            // Le runtime vit encore, pour le second signal.
            let closed = app.store.close();
            app.flush_log();
            // Sans attendre une tâche encore occupée : le processus sort.
            rt.shutdown_background();
            let cut = served?;
            closed.map_err(|e| format!("the data file was not closed cleanly ({e}); the next start will check it"))?;
            Ok(cut)
        });
    match served? {
        0 => {
            eprintln!("lingot: stopped");
            Ok(())
        }
        cut => Err(format!(
            "stopped, the data file is closed; {cut} connection(s) still busy after {} s were cut",
            grace.as_secs()
        )),
    }
}

//! lingot-web : serveur hyper, routeur, sessions, formulaires, rendu des
//! gabarits, passerelle JSON, modes `serve` et `dev`.

pub mod app;
pub mod clock;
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
use lingot_store::schema::TREE_META;
use lingot_store::{Reader, Store, StoreError};
use std::io::Write as _;
use std::net::SocketAddr;
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Production : refuse de démarrer si le schéma enregistré diffère.
    Serve,
    /// Développement : recharge la source à chaque changement.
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

fn has_rows(store: &Store, program: &Program) -> Result<bool, StoreError> {
    let r = store.read()?;
    for t in &program.schema.tables {
        let mut any = false;
        r.scan(t.tree, Bound::Unbounded, Bound::Unbounded, &mut |_, _| {
            any = true;
            Ok(false)
        })?;
        if any {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Compare le schéma du programme à celui enregistré dans la base, et
/// l'enregistre. `rebuild` : reconstruire les index s'ils ont changé (mode
/// `dev`) au lieu de refuser.
pub fn sync_schema(store: &Store, program: &Program, rebuild: bool) -> Result<(), String> {
    let (tables, indexes) = program.schema.fingerprint();
    let get = |key: &[u8]| -> Result<Option<String>, StoreError> {
        let r = store.read()?;
        let mut buf = Vec::new();
        Ok(if r.get(TREE_META, key, &mut buf)? {
            String::from_utf8(buf).ok()
        } else {
            None
        })
    };
    let old_tables = get(b"schema:tables").map_err(|e| e.to_string())?;
    let old_indexes = get(b"schema:indexes").map_err(|e| e.to_string())?;
    let populated = has_rows(store, program).map_err(|e| e.to_string())?;
    if let Some(old) = &old_tables
        && *old != tables
        && populated
    {
        return Err("the tables declared by the source differ from the tables of the data file, and Lingot v0 does not migrate data.\n  fix: restore the previous table declarations, or delete the data file and import again".into());
    }
    let index_change = old_indexes.as_ref().is_some_and(|old| *old != indexes) && populated;
    if index_change && !rebuild {
        return Err("the indexes deduced from the source differ from the indexes of the data file.\n  fix: run `lingot dev <app>` once to rebuild them, or import the data again".into());
    }
    store
        .write(true, |w| -> Result<(), StoreError> {
            if index_change {
                lingot_store::import::rebuild_indexes(w, &program.schema)?;
            }
            w.put(TREE_META, b"schema:tables", tables.as_bytes())?;
            w.put(TREE_META, b"schema:indexes", indexes.as_bytes())?;
            w.forget_undo();
            Ok(())
        })
        .map_err(|e| e.to_string())
}

/// Ouvre la base d'une application selon son `lingot.toml`. Le chemin des
/// données est relatif au répertoire courant.
pub fn open_store(program: &Program) -> Result<Store, String> {
    let path = PathBuf::from(&program.config.data_path);
    Store::open(&path, &program.schema.trees, cache_bytes())
        .map_err(|e| format!("cannot open `{}`: {e}", path.display()))
}

fn start_logger() -> mpsc::Sender<LogLine> {
    let (tx, rx) = mpsc::channel::<LogLine>();
    let spawned = std::thread::Builder::new().name("lingot-log".into()).spawn(move || {
        let mut out = std::io::BufWriter::with_capacity(64 * 1024, std::io::stdout());
        loop {
            match rx.recv_timeout(Duration::from_millis(500)) {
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
    tx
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

/// Recharge la source. En cas d'échec, la version servie reste en place.
pub fn reload(app: &App, app_dir: &Path) -> Result<String, String> {
    let program = load_program(app_dir)?;
    let live = app.live();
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
    app.set_live(Live::with_operator(program, token));
    // Les pages en direct relisent la nouvelle version.
    app.changes.send_modify(|n| *n += 1);
    Ok(summary)
}

/// Mode `dev` : surveille les sources et recharge le programme.
fn watch(app: Arc<App>, app_dir: PathBuf) {
    let spawned = std::thread::Builder::new().name("lingot-watch".into()).spawn(move || {
        let mut seen = stamp(&app_dir);
        loop {
            std::thread::sleep(Duration::from_millis(300));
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
    let log = match (mode, std::env::var("LINGOT_LOG").as_deref()) {
        (_, Ok("off")) => None,
        (Mode::Serve, _) => Some(start_logger()),
        (Mode::Dev, _) => None,
    };
    let token = operator_token(&program);
    App::with_operator(store, program, log, mode == Mode::Dev, token)
}

/// Sert l'application sur `listener` jusqu'à l'arrêt du processus. Les
/// travaux planifiés vivent le temps de cet appel : ils s'arrêtent avec lui.
pub async fn serve_on(app: Arc<App>, listener: tokio::net::TcpListener) -> std::io::Result<()> {
    let _schedules = schedule::start(app.clone());
    loop {
        let (stream, peer) = match listener.accept().await {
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
        tokio::spawn(async move {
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
            // Une connexion fermée par le client n'est pas une erreur à signaler.
            let _ = builder.serve_connection(TokioIo::new(stream), service).await;
        });
    }
}

/// Commandes `lingot serve` et `lingot dev` : bloque jusqu'à l'arrêt.
pub fn run(app_dir: &Path, mode: Mode) -> Result<(), String> {
    let app = prepare(app_dir, mode)?;
    let port = app.live().program.config.port;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async {
        let addr = SocketAddr::from(([0, 0, 0, 0], port));
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|e| format!("cannot listen on port {port}: {e}"))?;
        eprintln!(
            "lingot: serving `{}` on http://localhost:{port} ({})",
            app.live().program.config.name,
            if mode == Mode::Dev { "dev" } else { "production" }
        );
        if mode == Mode::Dev {
            watch(app.clone(), app_dir.to_path_buf());
        }
        serve_on(app, listener).await.map_err(|e| e.to_string())
    })
}

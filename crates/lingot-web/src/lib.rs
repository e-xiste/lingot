//! lingot-web : serveur hyper, routeur, sessions, formulaires, rendu des
//! gabarits, passerelle JSON, modes `serve` et `dev`.

pub mod app;
mod backup;
mod batches;
pub mod client;
pub mod clock;
pub mod csv;
mod cursor;
mod declared;
pub mod direct;
mod effects;
pub mod extgate;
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
mod placing;
pub mod render;
pub mod results;
pub mod retention;
pub mod router;
pub mod s3;
mod schedule;
pub mod serve;
pub mod text;
pub mod tls;
#[cfg(target_os = "linux")]
pub mod upgrade;
mod uploads;
mod writeback;
pub mod writer;

use app::{App, Live};
pub use backup::{
    MONITOR_REQUEST, REQUEST as BACKUP_REQUEST, REQUEST_SKIP as BACKUP_REQUEST_SKIP, TICKET_REQUEST,
    socket_path as backup_socket_path,
};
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
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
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

/// Taille du cache de redb, en octets : `LINGOT_CACHE_MB`, sinon un huitième
/// de la mémoire de la machine, entre 64 et 512 Mio (15 décembre 2026 : le
/// défaut fixe de 512 prenait la moitié d'une machine de 1 Gio). Le cache se
/// remplit à mesure des lectures et des écritures, jusqu'à ce plafond, et ne
/// rend pas ses pages : une petite base ne coûte que sa taille.
///
/// Issue #2 (21 décembre 2026) : un défaut de 32 Mio a été essayé, puis
/// retiré. Il ramenait la mémoire de Notes de 1,2 Go à 300 Mo, mais la Todo
/// au million de tâches perdait la moitié de son débit sur la page d'une
/// liste (128 Mio suffisent à ses lectures) et sur le mélange qui suit
/// 1,5 million de créations (256 Mio). Ce qui ne redescendait pas après un
/// pic, c'était l'émiettement de l'allocateur de la glibc, réglé par mimalloc.
///
/// Contre-essai du 21 décembre 2026 : une valeur illisible prenait le défaut
/// en silence, et une valeur énorme débordait en zéro. Elle est maintenant
/// refusée au démarrage (`cache_setting`) ; le défaut suit aussi la limite
/// du groupe de contrôle, comme le budget des envois.
pub fn cache_bytes() -> usize {
    cache_setting().unwrap_or_else(|_| default_cache_mb(memory_mb()) << 20)
}

/// Place du cache des résultats de vues (#27) : un seizième du cache de
/// stockage, entre 4 et 64 Mio.
pub fn results_budget() -> usize {
    (cache_bytes() / 16).clamp(4 << 20, 64 << 20)
}

/// Le cache demandé par `LINGOT_CACHE_MB`, en octets, ou le défaut ; `Err` :
/// la valeur n'est pas un nombre entier de Mio entre 0 et la mémoire de la
/// machine (ou de son groupe de contrôle).
pub fn cache_setting() -> Result<usize, String> {
    let asked = std::env::var("LINGOT_CACHE_MB").ok();
    cache_mb(asked.as_deref(), memory_mb()).map(|mb| mb << 20)
}

/// Plus grande valeur admise quand la mémoire est inconnue : 1 Tio.
const MAX_CACHE_MB: usize = 1 << 20;

fn cache_mb(asked: Option<&str>, memory: Option<usize>) -> Result<usize, String> {
    let Some(v) = asked else {
        return Ok(default_cache_mb(memory));
    };
    let max = memory.unwrap_or(MAX_CACHE_MB).min(MAX_CACHE_MB);
    match v.parse::<usize>() {
        Ok(mb) if mb <= max => Ok(mb),
        _ => Err(format!(
            "error: LINGOT_CACHE_MB=`{v}` is not a whole number of MiB between 0 and {max} (the memory of this machine or of its control group)\n  fix: set LINGOT_CACHE_MB to a number such as {}, or unset it to use one eighth of the memory",
            default_cache_mb(memory)
        )),
    }
}

/// Le cache par défaut, en Mio, d'une machine de `memory` Mio (`None` :
/// inconnue).
fn default_cache_mb(memory: Option<usize>) -> usize {
    memory.map_or(512, |m| (m / 8).clamp(64, 512))
}

/// Mémoire dont dispose le processus, en Mio : celle de la machine, ou la
/// limite de son groupe de contrôle si elle est plus petite.
fn memory_mb() -> Option<usize> {
    let group = app::memory_limit().map(|b| (b >> 20) as usize);
    match (machine_memory_mb(), group) {
        (Some(m), Some(g)) => Some(m.min(g)),
        (m, g) => m.or(g),
    }
}

/// Mémoire de la machine, en Mio (`MemTotal` de `/proc/meminfo`).
fn machine_memory_mb() -> Option<usize> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = info.lines().find_map(|l| l.strip_prefix("MemTotal:"))?;
    let kb: usize = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    Some(kb / 1024)
}

/// Vérifie la source d'une application. En cas d'erreur, rend leur texte.
/// Le port donné à la ligne de commande (`lingot serve <app> --port N`, 15
/// décembre 2026) : il remplace `[server] port` pour ce processus, à chaque
/// chargement de la source, et pour celui qui prend sa suite.
static PORT: std::sync::OnceLock<u16> = std::sync::OnceLock::new();

/// Fait écouter ce processus sur `port` au lieu de `[server] port`.
pub fn listen_on(port: u16) {
    let _ = PORT.set(port);
}

/// L'adresse donnée par `--host` (30 décembre 2026) : transmise au
/// processus qui prend la suite, comme le port.
static HOST: std::sync::OnceLock<std::net::IpAddr> = std::sync::OnceLock::new();

pub fn load_program(app_dir: &Path) -> Result<Program, String> {
    let src = SourceSet::load(app_dir).map_err(|e| format!("cannot read `{}`: {e}", app_dir.display()))?;
    let res = check(&src);
    match res.program {
        Some(mut p) => {
            if let Some(port) = PORT.get() {
                p.config.port = *port;
            }
            // `today()` suit le fuseau de l'application.
            lingot_store::tz::set(lingot_store::tz::Tz::load(&p.config.timezone)?);
            lingot_exec::set_row_budget(p.config.max_rows_read);
            lingot_exec::set_budget_source(app::current_deadline);
            lingot_exec::set_visitor_source(app::current_visitor);
            resolve_origins(&mut p);
            Ok(p)
        }
        None => Err(lingot_syntax::diag::errors_text(&res.errors)),
    }
}

/// `lingot serve` ne sert un module d'extension que si son empreinte est
/// celle que `lingot check` a enregistrée dans `ext/modules.lock` (E0554) :
/// un module remplacé après la vérification arrête le démarrage. `lingot
/// dev` ne contrôle pas : il recharge à chaque construction.
pub fn extension_lock(app_dir: &Path, program: &Program) -> Result<(), String> {
    if program.externs.is_empty() {
        return Ok(());
    }
    let lock = std::fs::read_to_string(app_dir.join(lingot_check::ext::LOCK_FILE)).ok();
    let errors = lingot_check::ext::lock_errors(program, lock.as_deref());
    if errors.is_empty() {
        return Ok(());
    }
    let mut out = String::new();
    for e in &errors {
        out.push_str(&e.to_text());
        out.push_str("\n\n");
    }
    out.push_str(&format!("{} error(s)", errors.len()));
    Err(out)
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
    open_store_as(program, false)
}

/// `open_store` pour lire la base seulement (`lingot storage <app>`, l'usage
/// du magasin) : un seau dont les clés ne sont pas dans l'environnement
/// n'empêche pas d'ouvrir (rapport n° 59, m8). Le magasin rendu ne peut
/// alors rien lire ni écrire dans le seau : chaque appel serait refusé.
pub fn open_store_unkeyed(program: &Program) -> Result<Store, String> {
    open_store_as(program, true)
}

fn open_store_as(program: &Program, unkeyed: bool) -> Result<Store, String> {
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
    let objects = match (object_store(program), &program.config.storage.s3) {
        (Ok(o), _) => o,
        (Err(_), Some(s3)) if unkeyed => Arc::new(s3::S3Objects::new(
            s3.clone(),
            String::new(),
            String::new(),
            lingot_store::objects::spool_of(&path),
        )),
        (Err(e), _) => return Err(e),
    };
    let store = Store::open_reporting(&path, &program.schema.trees, cache_setting()?, on_repair).map_err(|e| {
        if lingot_store::backup::already_open(&e) {
            format!(
                "error[{}]: `{}` is open in another process (a running `lingot serve` or `lingot dev`, or a `lingot restore` in progress)\n  fix: stop that process, or wait for the restore to finish, then retry",
                lingot_store::backup::IN_USE,
                path.display()
            )
        } else {
            format!("cannot open `{}`: {e}", path.display())
        }
    })?;
    store.set_objects(objects, storage_quota(program));
    let replayed = store.replayed();
    if replayed > 0 {
        eprintln!("lingot: replayed {replayed} acknowledged write(s) from the write-ahead log");
    }
    // Restes d'un arrêt brutal pendant un envoi (rapport n° 59, m5).
    let swept = lingot_store::objects::sweep_spools_at_start(store.objects().spool_dir());
    if swept > 0 {
        eprintln!("lingot: removed {swept} upload file(s) left by a stopped process");
    }
    Ok(store)
}

/// Le magasin d'objets des fichiers téléversés (`[storage]`) : local, à
/// côté de la base, ou un seau S3 dont les clés sont lues dans
/// l'environnement (`LINGOT_SECRET_<NOM>`).
pub fn object_store(program: &Program) -> Result<Arc<dyn lingot_store::objects::ObjectStore>, String> {
    let path = PathBuf::from(&program.config.data_path);
    let Some(s3) = &program.config.storage.s3 else {
        return Ok(Arc::new(lingot_store::objects::LocalObjects::beside(&path)));
    };
    let read = |name: &str| {
        let var = format!("{}{name}", lingot_check::ir::SECRET_ENV_PREFIX);
        std::env::var(&var).ok().filter(|v| !v.is_empty())
    };
    match (read(&s3.access_key), read(&s3.secret_key)) {
        (Some(access), Some(secret)) => Ok(Arc::new(
            s3::S3Objects::new(s3.clone(), access, secret, lingot_store::objects::spool_of(&path))
                .with_ttl(program.config.storage.signed_url_seconds),
        )),
        _ => Err(format!(
            "error[storage_secret]: `[storage] backend = \"s3\"` needs its keys\n  fix: set `{p}{}` and `{p}{}` in the environment (one line each)",
            s3.access_key,
            s3.secret_key,
            p = lingot_check::ir::SECRET_ENV_PREFIX
        )),
    }
}

/// Les quotas de `[storage]`.
pub fn storage_quota(program: &Program) -> lingot_store::objects::Quota {
    lingot_store::objects::Quota {
        max_bytes: program.config.storage.max_bytes,
        max_account_bytes: program.config.storage.max_account_bytes,
    }
}

/// État des sources d'un dossier : le nombre de fichiers et une empreinte
/// de chacun (nom, date de modification, taille). Rapport n° 62, m10 : la
/// date la plus récente seule ne voyait pas une source remplacée par un
/// fichier plus ancien (`mv` d'une sauvegarde, `cp -p`, `rsync -t`).
pub(crate) type Stamp = Option<(u64, usize)>;

/// L'empreinte des sources : change dès qu'un fichier est ajouté, retiré,
/// renommé, ou que sa date ou sa taille change, dans un sens ou dans l'autre.
pub(crate) fn stamp(app_dir: &Path) -> Stamp {
    use std::hash::{Hash, Hasher};
    let mut print = 0u64;
    let mut count = 0;
    let mut visit = |dir: &Path| {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                if let Ok(m) = e.metadata()
                    && m.is_file()
                {
                    count += 1;
                    // Une empreinte par fichier, sommées : l'ordre de
                    // lecture du dossier n'y entre pas.
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    e.path().hash(&mut h);
                    m.modified().ok().hash(&mut h);
                    m.len().hash(&mut h);
                    print = print.wrapping_add(h.finish());
                }
            }
        }
    };
    visit(app_dir);
    visit(&app_dir.join("templates"));
    visit(&app_dir.join("static"));
    visit(&app_dir.join("messages"));
    // Modules client (10 décembre 2026) : `lingot dev` recharge à leur écriture.
    visit(&app_dir.join("client"));
    // Un module d'extension reconstruit recharge l'application en `dev`.
    visit(&app_dir.join("ext"));
    visit(&app_dir.join("public"));
    visit(&app_dir.join("public").join(".well-known"));
    Some((print, count))
}

/// Issue #12 : l'origine de chaque effet `"{origin:NOM}/chemin"`, lue dans
/// `LINGOT_ORIGIN_<NOM>`. Seul endroit où elle est lue. Absente ou refusée,
/// l'effet garde un hôte vide : `serve` ne démarre pas, `dev` prévient.
fn resolve_origins(p: &mut Program) {
    for e in &mut p.effects {
        let Some(name) = &e.origin else { continue };
        let var = format!("{}{name}", lingot_check::ir::ORIGIN_ENV_PREFIX);
        let Ok(value) = std::env::var(&var) else { continue };
        if let Err(why) = apply_origin(e, &value) {
            eprintln!("lingot: `{var}` is refused: {why}");
        }
    }
}

/// Pose l'origine `value` sur l'effet. `"{origin:MAIL}"` sans chemin (chemin
/// vide à l'analyse) vise l'origine elle-même : `http://h:8099/mail` appelle
/// `/mail`, pas `/mail/` (Fil v0.1, 30 décembre 2026).
fn apply_origin(e: &mut lingot_check::ir::Effect, value: &str) -> Result<(), String> {
    use lingot_check::ir::EffectSeg;
    let (https, host, port, prefix) = lingot_check::resolve_origin(value)?;
    e.https = https;
    e.host = host;
    e.port = port;
    if e.path.is_empty() {
        e.path = vec![EffectSeg::Lit(if prefix.is_empty() { "/".into() } else { prefix })];
    } else if !prefix.is_empty() {
        e.path.insert(0, EffectSeg::Lit(prefix));
    }
    Ok(())
}

fn missing_origins(missing: &[&str]) -> String {
    let vars: Vec<String> = missing
        .iter()
        .map(|n| format!("`{}{n}`", lingot_check::ir::ORIGIN_ENV_PREFIX))
        .collect();
    format!(
        "missing origin(s) for the effects: set the environment variable(s) {} to `https://host[:port][/prefix]` (`http://` only for `localhost`, `127.0.0.1`, `[::1]`)",
        vars.join(", ")
    )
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
        let told = |seen: Stamp| {
            *app.dev_seen.lock().unwrap_or_else(|p| p.into_inner()) = Some((app_dir.clone(), seen));
        };
        told(seen);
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
            // Après le résultat : `pending` ne retombe qu'une fois la
            // source relue, ou refusée et son erreur lisible.
            told(seen);
        }
    });
    if spawned.is_err() {
        eprintln!("lingot: reload disabled (cannot start the watcher thread)");
    }
}

/// Prépare l'application : vérification, base, schéma.
pub fn prepare(app_dir: &Path, mode: Mode) -> Result<Arc<App>, String> {
    prepare_program(load_program(app_dir)?, mode)
}

/// `prepare`, la source déjà vérifiée.
pub fn prepare_program(program: Program, mode: Mode) -> Result<Arc<App>, String> {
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
    let origins = program.missing_origins();
    if !origins.is_empty() {
        if mode == Mode::Serve {
            return Err(missing_origins(&origins));
        }
        eprintln!(
            "lingot: {}; the effects that use them will fail",
            missing_origins(&origins)
        );
    }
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
/// `LINGOT_STOP_SECONDS` (1 à 600), sinon `STOP_GRACE`. À lire une fois, au
/// démarrage.
pub fn stop_grace() -> Duration {
    env_seconds("LINGOT_STOP_SECONDS", STOP_GRACE)
}

/// Un délai en secondes entières lu dans la variable `name`, de 1 à 600
/// (rapport n° 56, m4 : une valeur énorme faisait paniquer le serveur au
/// démarrage ou à l'arrêt). Absente : `default`. Refusée (vide, `0`,
/// négative, décimale, trop grande, illisible) : `default`, et un
/// avertissement qui la nomme.
pub fn env_seconds(name: &str, default: Duration) -> Duration {
    let Some(raw) = std::env::var_os(name) else {
        return default;
    };
    match raw.to_str().and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(s) if (1..=600).contains(&s) => Duration::from_secs(s),
        _ => {
            eprintln!(
                "lingot: warning: `{name}={}` is not a whole number of seconds from 1 to 600; {} s is used",
                raw.to_string_lossy().escape_debug(),
                default.as_secs()
            );
            default
        }
    }
}

/// Où en est la requête que sert une connexion : ce que l'arrêt lui doit.
/// Le second champ est prévenu à chaque requête qui commence.
pub(crate) struct Phase(AtomicU8, tokio::sync::Notify);

/// Connexion au repos, en-têtes en cours de lecture, ou réponse précédente
/// déjà partie.
const WAITING: u8 = 0;
/// En-têtes lus, corps encore attendu.
const RECEIVING: u8 = 1;
/// Requête reçue en entier : elle est traitée, ou sa réponse part.
const SERVING: u8 = 2;
/// Connexion neuve : aucune requête n'y a encore commencé (9 décembre 2026).
const FRESH: u8 = 3;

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
    /// Avant une passation : leur corps arrivait encore au bout du délai
    /// laissé aux téléversements ; coupées sans délai de plus (rapport
    /// n° 56, m3).
    pub uploads: usize,
}

/// Sert l'application sur `listener` jusqu'à ce que `stop` aboutisse, puis
/// l'arrête comme `serve_with`. Rend les connexions coupées.
pub async fn serve_until(
    app: Arc<App>,
    listener: tokio::net::TcpListener,
    stop: impl Future<Output = ()>,
    grace: Duration,
) -> Cut {
    let ports = Ports {
        main: listener,
        redirect: None,
    };
    serve_with(app, ports, None, stop, |_| false, grace).await.0
}

/// Les ports d'écoute d'un serveur : le sien, et celui qui redirige HTTP
/// vers HTTPS (`[server] http_redirect_port`).
pub struct Ports {
    pub main: tokio::net::TcpListener,
    pub redirect: Option<tokio::net::TcpListener>,
}

impl Ports {
    /// Écoute `port` (et `redirect`) sur toutes les adresses IPv4. À appeler
    /// dans le runtime. File d'attente du noyau de 4 096 connexions (bornée
    /// par `net.core.somaxconn`) : pendant une passation (mise à jour sans
    /// coupure), les connexions y attendent le nouveau processus.
    pub fn bind(host: std::net::IpAddr, port: u16, redirect: Option<u16>) -> Result<Ports, String> {
        let main = Ports::bind_one(host, port).map_err(|e| format!("cannot listen on port {port} of {host}: {e}"))?;
        let redirect = match redirect {
            Some(p) => Some(
                Ports::bind_one(host, p)
                    .map_err(|e| format!("cannot listen on port {p} (`http_redirect_port`): {e}"))?,
            ),
            None => None,
        };
        Ok(Ports { main, redirect })
    }

    fn bind_one(host: std::net::IpAddr, port: u16) -> std::io::Result<tokio::net::TcpListener> {
        let socket = match host {
            std::net::IpAddr::V4(_) => tokio::net::TcpSocket::new_v4()?,
            std::net::IpAddr::V6(_) => tokio::net::TcpSocket::new_v6()?,
        };
        #[cfg(unix)]
        socket.set_reuseaddr(true)?;
        socket.bind(SocketAddr::new(host, port))?;
        socket.listen(4096)
    }

    /// Ouvre le port de redirection à côté d'un port reçu par passation.
    #[cfg(target_os = "linux")]
    fn bind_redirect(main: tokio::net::TcpListener, redirect: Option<u16>) -> Result<Ports, String> {
        // À côté du port reçu, sur la même adresse que lui.
        let host = main
            .local_addr()
            .map_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED), |a| a.ip());
        let redirect = match redirect {
            Some(p) => Some(
                Ports::bind_one(host, p)
                    .map_err(|e| format!("cannot listen on port {p} (`http_redirect_port`): {e}"))?,
            ),
            None => None,
        };
        Ok(Ports { main, redirect })
    }

    /// Des copies des descripteurs, à passer au processus qui prend la main.
    #[cfg(target_os = "linux")]
    fn fds(&self) -> std::io::Result<Vec<std::os::fd::OwnedFd>> {
        use std::os::fd::AsFd;
        let mut fds = vec![self.main.as_fd().try_clone_to_owned()?];
        if let Some(r) = &self.redirect {
            fds.push(r.as_fd().try_clone_to_owned()?);
        }
        Ok(fds)
    }
}

/// Attend une connexion sur un port facultatif ; sans port, jamais.
async fn accept_on(listener: Option<&tokio::net::TcpListener>) -> std::io::Result<(tokio::net::TcpStream, SocketAddr)> {
    match listener {
        Some(l) => l.accept().await,
        None => std::future::pending().await,
    }
}

/// Ce qu'une connexion doit savoir de l'arrêt et de TLS.
#[derive(Clone)]
struct Conn {
    app: Arc<App>,
    peer: SocketAddr,
    /// Connexion TLS : `X-Forwarded-Proto: https` est posé sur la requête,
    /// et `Strict-Transport-Security` sur la réponse s'il est demandé.
    secure: bool,
    hsts: Option<hyper::header::HeaderValue>,
    grace: Duration,
    unread_grace: Duration,
    /// Coupées : requête pas arrivée, requête pas finie, téléversement trop
    /// long avant une passation.
    cut: Arc<(AtomicUsize, AtomicUsize, AtomicUsize)>,
    /// Les requêtes des connexions ouvertes : avant une passation, l'ancien
    /// sert tant qu'un corps arrive (rapport n° 55, M4).
    phases: Phases,
    /// Vrai si l'arrêt vient après le délai entier laissé aux
    /// téléversements : un corps qui arrive encore est coupé aussitôt.
    overdue: Arc<AtomicBool>,
}

/// Les phases des connexions d'un serveur, relevées sans les retenir.
#[derive(Clone, Default)]
struct Phases(Arc<std::sync::Mutex<Vec<std::sync::Weak<Phase>>>>);

impl Phases {
    fn add(&self, phase: &Arc<Phase>) {
        let mut all = self.0.lock().unwrap_or_else(|p| p.into_inner());
        // Les connexions finies sont oubliées de temps en temps : le relevé
        // reste proportionnel aux connexions ouvertes.
        if all.len() >= 256 && all.len().is_power_of_two() {
            all.retain(|w| w.strong_count() > 0);
        }
        all.push(Arc::downgrade(phase));
    }

    /// Les requêtes dont le corps arrive encore (un téléversement).
    fn receiving(&self) -> usize {
        let mut all = self.0.lock().unwrap_or_else(|p| p.into_inner());
        all.retain(|w| w.strong_count() > 0);
        all.iter()
            .filter_map(std::sync::Weak::upgrade)
            .filter(|p| p.0.load(Ordering::Relaxed) == RECEIVING)
            .count()
    }
}

/// Délai d'inactivité d'écriture d'une connexion (rapport n° 59, G3) : un
/// client qui ne lit plus rien de sa réponse pendant ce temps est coupé, et
/// ce que sa réponse tenait (morceaux d'un fichier, place de téléchargement)
/// est rendu.
pub const WRITE_IDLE: Duration = Duration::from_secs(30);

/// Une connexion dont une écriture en attente depuis `idle` échoue
/// (`TimedOut`) : hyper ferme alors la connexion. Le délai ne court que
/// pendant qu'une écriture attend le client ; une connexion au repos, ou
/// qui reçoit, n'est pas concernée.
///
/// Rapport n° 60, M2 : le délai doit viser l'absence de progrès, pas la
/// lenteur. Or une écriture en attente ne reprend que lorsque le client a
/// vidé environ un tiers du tampon d'émission du noyau, que Linux laisse
/// grossir jusqu'à plusieurs Mio : un lecteur régulier à 10 Kio/s restait
/// alors plus de 30 s sans qu'aucune écriture n'aboutisse, et il était
/// coupé. Dès qu'une réponse dépasse `BULK_AFTER` octets, le tampon
/// d'émission de la connexion est borné à `BULK_SEND_BUFFER` : une écriture
/// reprend après une centaine de Kio lus. Le délai d'un envoi en volume
/// est alors `2 × idle` (60 s) : il ne touche plus qu'un client qui lit
/// moins d'environ 2 Kio/s.
pub(crate) struct IdleWrite<S> {
    io: S,
    idle: Duration,
    timer: Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
    /// Octets écrits depuis la dernière requête lue.
    written: usize,
    /// Le tampon d'émission est borné (une fois pour la connexion).
    bounded: bool,
}

/// Tampon de lecture et d'écriture d'une connexion, au plus (hyper en
/// prend environ 400 Kio par défaut). Rapport n° 60, M1 : un client qui ne
/// lit pas sa réponse tenait jusqu'à ce tampon plein en plus des morceaux
/// du fichier, soit 0,65 Mio par téléchargement muet ; la mesure de la
/// décision (256 Kio) ne valait que pour les premières secondes. Les
/// en-têtes d'une requête tiennent donc dans 128 Kio.
pub const CONN_BUFFER: usize = 128 * 1024;

/// Une réponse plus longue que ceci est un envoi en volume (fichier,
/// export) : le tampon d'émission de sa connexion est borné.
pub const BULK_AFTER: usize = 128 * 1024;
/// Tampon d'émission demandé pour un envoi en volume (Linux en réserve le
/// double, frais compris). Il borne aussi le débit sur une liaison lente à
/// répondre : environ ce tampon par aller-retour.
pub const BULK_SEND_BUFFER: usize = 128 * 1024;

/// Une connexion dont on peut borner le tampon d'émission.
pub(crate) trait SendBuffer {
    /// Borne le tampon d'émission à `BULK_SEND_BUFFER`. Sans effet là où ce
    /// n'est pas possible : le délai d'écriture reste seul juge.
    fn bound_send_buffer(&self) {}
}

impl SendBuffer for tokio::net::TcpStream {
    #[cfg(unix)]
    fn bound_send_buffer(&self) {
        let _ = rustix::net::sockopt::set_socket_send_buffer_size(self, BULK_SEND_BUFFER);
    }
}

impl SendBuffer for tokio_rustls::server::TlsStream<tokio::net::TcpStream> {
    fn bound_send_buffer(&self) {
        self.get_ref().0.bound_send_buffer();
    }
}

impl SendBuffer for tokio::io::DuplexStream {}

impl<S> IdleWrite<S> {
    pub(crate) fn new(io: S, idle: Duration) -> IdleWrite<S> {
        IdleWrite {
            io,
            idle,
            timer: None,
            written: 0,
            bounded: false,
        }
    }

    fn wrote(&mut self, r: &std::task::Poll<std::io::Result<usize>>)
    where
        S: SendBuffer,
    {
        if let std::task::Poll::Ready(Ok(n)) = r {
            self.written = self.written.saturating_add(*n);
            if !self.bounded && self.written >= BULK_AFTER {
                self.bounded = true;
                self.io.bound_send_buffer();
            }
        }
    }

    fn watch<T>(
        &mut self,
        cx: &mut std::task::Context<'_>,
        r: std::task::Poll<std::io::Result<T>>,
    ) -> std::task::Poll<std::io::Result<T>> {
        use std::future::Future;
        use std::task::Poll;
        match r {
            Poll::Ready(x) => {
                self.timer = None;
                Poll::Ready(x)
            }
            Poll::Pending => {
                // Envoi en volume : une écriture ne reprend qu'après un
                // tiers du tampon borné lu, plus un segment. Un lecteur
                // par à-coups (94 Ko toutes les 20 s, outil `g3b.py` du
                // rapport n° 60) passait juste sous ce seuil une fois sur
                // deux : le délai est doublé, ce qui lui laisse trois
                // lectures.
                let idle = if self.bounded { self.idle * 2 } else { self.idle };
                let timer = self.timer.get_or_insert_with(|| Box::pin(tokio::time::sleep(idle)));
                match timer.as_mut().poll(cx) {
                    Poll::Ready(()) => {
                        self.timer = None;
                        Poll::Ready(Err(std::io::ErrorKind::TimedOut.into()))
                    }
                    Poll::Pending => Poll::Pending,
                }
            }
        }
    }
}

impl<S: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for IdleWrite<S> {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let r = std::pin::Pin::new(&mut self.io).poll_read(cx, buf);
        // Une requête arrive : la réponse suivante se compte de zéro.
        if buf.filled().len() > before {
            self.written = 0;
        }
        r
    }
}

impl<S: tokio::io::AsyncWrite + SendBuffer + Unpin> tokio::io::AsyncWrite for IdleWrite<S> {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        let r = std::pin::Pin::new(&mut self.io).poll_write(cx, buf);
        self.wrote(&r);
        self.watch(cx, r)
    }

    fn poll_write_vectored(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        bufs: &[std::io::IoSlice<'_>],
    ) -> std::task::Poll<std::io::Result<usize>> {
        let r = std::pin::Pin::new(&mut self.io).poll_write_vectored(cx, bufs);
        self.wrote(&r);
        self.watch(cx, r)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let r = std::pin::Pin::new(&mut self.io).poll_flush(cx);
        self.watch(cx, r)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let r = std::pin::Pin::new(&mut self.io).poll_shutdown(cx);
        self.watch(cx, r)
    }
}

/// Sert une connexion (en clair ou déchiffrée) jusqu'à sa fin, ou jusqu'à
/// l'arrêt : la requête en cours reçoit sa réponse dans le délai.
async fn connection<S>(io: S, c: Conn)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + SendBuffer + Unpin + Send + 'static,
{
    let io = IdleWrite::new(io, WRITE_IDLE);
    let mut stopping = c.app.stopping.subscribe();
    let phase = Arc::new(Phase(AtomicU8::new(FRESH), tokio::sync::Notify::new()));
    c.phases.add(&phase);
    let seen = phase.clone();
    let (app, peer, secure, hsts) = (c.app.clone(), c.peer, c.secure, c.hsts.clone());
    let service = service_fn(move |mut req: hyper::Request<hyper::body::Incoming>| {
        let app = app.clone();
        let phase = seen.clone();
        let hsts = hsts.clone();
        async move {
            // Les en-têtes sont lus. Sans corps, la requête est là en
            // entier ; sinon elle le sera quand `App` aura lu le corps, et
            // le dira par cette extension.
            let whole = hyper::body::Body::is_end_stream(req.body());
            phase
                .0
                .store(if whole { SERVING } else { RECEIVING }, Ordering::Relaxed);
            phase.1.notify_one();
            req.extensions_mut().insert(phase.clone());
            // Une connexion TLS servie par Lingot : la requête est en HTTPS,
            // quoi qu'en dise le client (cookies `Secure`, supervision).
            if secure {
                req.headers_mut().insert(
                    hyper::header::HeaderName::from_static("x-forwarded-proto"),
                    hyper::header::HeaderValue::from_static("https"),
                );
            }
            let started = std::time::Instant::now();
            let method = req.method().clone();
            // L'ouverture du direct juge la page (ses vues) : dans la voie
            // lente, hors des fils du serveur (rapports n° 72, N2 ; 73, A1).
            let (routed, req) = if req.uri().path() == "/_lingot/live"
                && req.method() == hyper::Method::GET
                && tokio::runtime::Handle::current().runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread
            {
                match app.open_live(req, peer.ip()).await {
                    Ok(r) => (Some(r), None),
                    Err(req) => (None, Some(*req)),
                }
            } else {
                let r = app::with_request_deadline(&app, || live::route(&app, &req, peer.ip()));
                (r, Some(req))
            };
            let mut resp = match routed {
                Some(mut r) => {
                    live::note(&app, &mut r, &method, started);
                    r
                }
                None => match req {
                    Some(req) => live::full(app.handle(req, peer.ip()).await),
                    None => live::full(crate::app::error_why(
                        hyper::StatusCode::INTERNAL_SERVER_ERROR,
                        "internal",
                        "",
                    )),
                },
            };
            if let Some(v) = hsts {
                resp.headers_mut().insert(hyper::header::STRICT_TRANSPORT_SECURITY, v);
            }
            challenge(&mut resp);
            // Une réponse est prête, corps lu ou non (refus avant de le
            // lire) : elle part.
            phase.received();
            Ok::<_, std::convert::Infallible>(resp.map(|inner| Tracked { inner, phase }))
        }
    });
    let mut builder = http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .max_buf_size(CONN_BUFFER)
        .header_read_timeout(Duration::from_secs(30));
    let conn = builder.serve_connection(TokioIo::new(io), service);
    tokio::pin!(conn);
    let stopped = async move {
        let _ = stopping.wait_for(|s| *s).await;
    };
    // Une connexion fermée par le client n'est pas une erreur à signaler.
    tokio::select! {
        _ = conn.as_mut() => {}
        () = stopped => {
            // Avant une passation, un téléversement qui a eu le délai entier
            // est coupé sans attendre `STOP_UNREAD` de plus : les nouvelles
            // connexions attendent dans la file pendant ce temps (rapport
            // n° 56, m3).
            if c.overdue.load(Ordering::Relaxed) && phase.0.load(Ordering::Relaxed) == RECEIVING {
                c.cut.2.fetch_add(1, Ordering::Relaxed);
                return;
            }
            // La requête en cours reçoit sa réponse, puis la connexion se
            // ferme ; une connexion au repos se ferme tout de suite.
            let now = tokio::time::Instant::now();
            let (deadline, unread) = (now + c.grace, now + c.unread_grace);
            // Une connexion acceptée juste avant l'arrêt, dont la requête
            // n'est pas encore lue : hyper la fermerait sans réponse, et le
            // client, qui vient d'envoyer, verrait une erreur (une mise à
            // jour sans coupure n'en admet aucune). Sa requête a jusqu'à
            // `unread` pour commencer ; elle est alors servie.
            if phase.0.load(Ordering::Relaxed) == FRESH {
                tokio::select! {
                    _ = conn.as_mut() => return,
                    () = phase.1.notified() => {}
                    () = tokio::time::sleep_until(unread) => {}
                }
            }
            conn.as_mut().graceful_shutdown();
            // Une connexion neuve restée muette jusqu'à `unread` se ferme
            // aussitôt (hyper n'y a rien lu) : comme une connexion au repos,
            // elle n'est pas comptée parmi les coupées.
            let unread = unread.max(tokio::time::Instant::now() + Duration::from_millis(50));
            tokio::select! {
                _ = conn.as_mut() => return,
                () = tokio::time::sleep_until(unread) => {}
            }
            // Une requête qui n'est toujours pas arrivée en entier (en-têtes
            // ou corps au compte-gouttes) ne retient pas l'arrêt : la
            // connexion est lâchée. Rien n'en a été acquitté.
            if phase.0.load(Ordering::Relaxed) != SERVING {
                c.cut.0.fetch_add(1, Ordering::Relaxed);
                return;
            }
            // Une requête reçue en entier a le délai entier. Passé ce délai
            // la connexion est lâchée : pas de réponse, même si son
            // écriture, déjà remise au fil d'écriture, aboutit.
            tokio::select! {
                _ = conn.as_mut() => {}
                () = tokio::time::sleep_until(deadline) => {
                    c.cut.1.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
}

/// Un 401 porte son défi (RFC 9110, 15.5.2 ; rapport n° 55, m7) : `Bearer`
/// pour l'API JSON (jeton `Authorization: Bearer`, RFC 6750), sinon
/// `Lingot-Session` (la session est un cookie, ouvert par la page de
/// connexion). Aucun navigateur n'ouvre de boîte de dialogue pour ces deux
/// schémas.
fn challenge<B>(resp: &mut hyper::Response<B>) {
    use hyper::header::{CONTENT_TYPE, HeaderValue, WWW_AUTHENTICATE};
    if resp.status() != hyper::StatusCode::UNAUTHORIZED || resp.headers().contains_key(WWW_AUTHENTICATE) {
        return;
    }
    let json = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| t.starts_with("application/json"));
    let scheme = if json { "Bearer" } else { "Lingot-Session" };
    resp.headers_mut()
        .insert(WWW_AUTHENTICATE, HeaderValue::from_static(scheme));
}

/// Une connexion du port de redirection : chaque requête reçoit sa
/// redirection vers HTTPS (ou son fichier de défi ACME). Fermée à l'arrêt,
/// après la réponse en cours.
async fn redirect_connection(stream: tokio::net::TcpStream, app: Arc<App>, https_port: u16, webroot: Option<PathBuf>) {
    let mut stopping = app.stopping.subscribe();
    let service = service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
        let r = tls::redirect(&req, https_port, webroot.as_deref());
        async move { Ok::<_, std::convert::Infallible>(r) }
    });
    let mut builder = http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(Duration::from_secs(10));
    let conn = builder.serve_connection(TokioIo::new(stream), service);
    tokio::pin!(conn);
    let stopped = async move {
        let _ = stopping.wait_for(|s| *s).await;
    };
    tokio::select! {
        _ = conn.as_mut() => {}
        () = stopped => {
            conn.as_mut().graceful_shutdown();
            let _ = tokio::time::timeout(STOP_UNREAD, conn.as_mut()).await;
        }
    }
}

/// Instant (microsecondes Unix) où le dernier `serve_with` a cessé
/// d'accepter : ce que mesure une passation (`closed <instant>`), après le
/// service prolongé pour les téléversements.
static ACCEPT_STOPPED_AT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// Sert l'application sur `ports` jusqu'à ce que `stop` aboutisse, puis
/// arrête le serveur dans l'ordre :
/// 1. plus aucune connexion n'est acceptée ; les travaux de fond
///    (planifications, appels sortants, lots) n'entament plus rien ; les flux
///    `lingot-live` se terminent ;
/// 2. chaque connexion finit la requête qu'elle sert puis se ferme, dans la
///    limite de `grace` ; une connexion dont la requête n'est pas arrivée en
///    entier (en-têtes ou corps) n'a que `STOP_UNREAD` pour la finir ;
/// 3. le fil d'écriture valide ce qu'il a reçu, puis se termine.
///
/// Avant une passation (`keep` vrai, rapport n° 55, M4) : tant qu'une requête
/// reçoit encore son corps (un téléversement), le serveur continue de servir
/// et d'accepter, `grace` au plus ; l'arrêt ci-dessus vient ensuite. Les
/// nouvelles connexions sont servies pendant ce temps, pas mises en file.
///
/// Au retour plus aucune écriture n'est en cours ni ne commencera : la base
/// peut être fermée (`Store::close`). Rend les connexions coupées (leurs
/// requêtes n'ont pas reçu de réponse), ce qu'a rendu `stop`, et les ports
/// si `keep` le demande pour ce résultat (mise à jour sans coupure : ils
/// restent ouverts, les connexions attendent dans la file du noyau) ;
/// sinon ils sont fermés dès l'arrêt des acceptations. `tls` : connexions
/// chiffrées par Lingot (TLS natif).
pub async fn serve_with<R>(
    app: Arc<App>,
    ports: Ports,
    tls: Option<Arc<tls::Tls>>,
    stop: impl Future<Output = R>,
    keep: impl Fn(&R) -> bool,
    grace: Duration,
) -> (Cut, R, Option<Ports>) {
    let schedules = schedule::start(app.clone());
    let effects = effects::start(app.clone());
    let batches = batches::start(app.clone());
    let retention = retention::start(app.clone());
    let sampler = monitor::run::start(app.clone());
    let writeback = writeback::start(app.clone());
    // Chaque connexion tient un émetteur jusqu'à sa fin : la réception rend
    // `None` quand il n'en reste aucune.
    let (alive, mut all_closed) = tokio::sync::mpsc::channel::<()>(1);
    // Connexions coupées à l'arrêt : celles dont la requête n'arrivait pas,
    // celles dont la requête n'a pas fini, les téléversements trop longs
    // avant une passation. Chaque connexion se range elle-même dans l'un
    // d'eux, jamais deux.
    let cut = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0)));
    let overdue = Arc::new(AtomicBool::new(false));
    let unread_grace = STOP_UNREAD.min(grace);
    let (https_port, webroot) = {
        let live = app.live();
        let t = live.program.config.tls.as_ref();
        (
            live.program.config.port,
            t.and_then(|t| t.acme_webroot.as_ref()).map(PathBuf::from),
        )
    };
    let hsts = tls.as_ref().and_then(|t| t.hsts.clone());
    let phases = Phases::default();
    tokio::pin!(stop);
    // Ce qu'a rendu `stop`, et l'échéance du service prolongé pour les
    // téléversements avant une passation.
    let mut ended: Option<(R, tokio::time::Instant)> = None;
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let reason = loop {
        let (accepted, plain_http) = tokio::select! {
            a = ports.main.accept() => (a, false),
            a = accept_on(ports.redirect.as_ref()) => (a, true),
            r = &mut stop, if ended.is_none() => {
                let uploads = phases.receiving();
                if !keep(&r) || uploads == 0 || grace.is_zero() {
                    break r;
                }
                eprintln!(
                    "lingot: {uploads} request(s) still receiving their body (uploads); serving until they end, {} s at most",
                    grace.as_secs()
                );
                ended = Some((r, tokio::time::Instant::now() + grace));
                continue;
            }
            _ = tick.tick(), if ended.is_some() => {
                let due = ended.as_ref().is_some_and(|(_, at)| tokio::time::Instant::now() >= *at);
                if (due || phases.receiving() == 0)
                    && let Some((r, _)) = ended.take()
                {
                    overdue.store(due, Ordering::Relaxed);
                    break r;
                }
                continue;
            }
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
        let alive = alive.clone();
        if plain_http {
            let app = app.clone();
            let webroot = webroot.clone();
            tokio::spawn(async move {
                let _alive = alive;
                redirect_connection(stream, app, https_port, webroot).await;
            });
            continue;
        }
        let c = Conn {
            app: app.clone(),
            peer,
            secure: tls.is_some(),
            hsts: hsts.clone(),
            grace,
            unread_grace,
            cut: cut.clone(),
            phases: phases.clone(),
            overdue: overdue.clone(),
        };
        let tls = tls.clone();
        tokio::spawn(async move {
            let _alive = alive;
            match tls {
                None => connection(stream, c).await,
                Some(tls) => {
                    // La poignée de main est bornée ; à l'arrêt, une
                    // connexion qui la fait encore est lâchée (rien n'en a
                    // été reçu).
                    let mut stopping = c.app.stopping.subscribe();
                    let stopped = async move {
                        let _ = stopping.wait_for(|s| *s).await;
                    };
                    let shake = async {
                        // Du HTTP en clair sur ce port : un 400 lisible
                        // (rapport n° 55, m6), pas une alerte TLS.
                        let mut first = [0u8; 1];
                        if matches!(stream.peek(&mut first).await, Ok(1)) && tls::looks_like_plain_http(first[0]) {
                            use tokio::io::AsyncWriteExt;
                            let mut stream = stream;
                            let _ = stream.write_all(tls::PLAIN_ON_TLS).await;
                            let _ = stream.shutdown().await;
                            return None;
                        }
                        Some(tls.acceptor.accept(stream).await)
                    };
                    let shaken = tokio::select! {
                        s = tokio::time::timeout(tls::HANDSHAKE, shake) => s,
                        () = stopped => return,
                    };
                    if let Ok(Some(Ok(s))) = shaken {
                        connection(s, c).await;
                    }
                }
            }
        });
    };
    // Le port est rendu (un autre processus peut l'écouter dès maintenant),
    // ou gardé pour celui qui prend la main.
    let ports = keep(&reason).then_some(ports);
    ACCEPT_STOPPED_AT.store(lingot_store::value::now_micros(), Ordering::Relaxed);
    app.stopping.send_replace(true);
    // Ce qu'ils ont déjà remis au fil d'écriture va à son terme ; un appel
    // sortant interrompu repart au démarrage suivant.
    drop((schedules, effects, batches, retention, sampler, writeback));
    let left = alive.downgrade();
    drop(alive);
    // Chaque connexion se ferme d'elle-même au plus tard à la fin du délai ;
    // la marge couvre une tâche que le runtime n'a pas encore reprise.
    let late = match tokio::time::timeout(grace + STOP_SLACK, all_closed.recv()).await {
        Ok(_) => 0,
        Err(_) => left.strong_count(),
    };
    app.writer.stop().await;
    let cut = Cut {
        unread: cut.0.load(Ordering::Relaxed),
        busy: cut.1.load(Ordering::Relaxed) + late,
        uploads: cut.2.load(Ordering::Relaxed),
    };
    (cut, reason, ports)
}

/// Ce que l'arrêt attend au plus pour que les fichiers en cours de
/// rangement soient attachés ou retirés (rapport n° 63, G1).
const STOP_STORING: Duration = Duration::from_secs(5);

/// Guette le premier SIGTERM ou SIGINT, en l'annonçant : la valeur passe à
/// vrai. Dès lors, un second signal, ou `limit` écoulé, fait sortir le
/// processus sur-le-champ avec le code 1, sans fermer la base : l'arrêt ne
/// peut pas rester bloqué.
#[cfg(unix)]
fn stop_signal(grace: Duration, limit: Duration) -> std::io::Result<tokio::sync::watch::Receiver<bool>> {
    use tokio::signal::unix::{SignalKind, signal};
    // Inscrits avant que le serveur ne s'annonce : aucun signal n'est manqué.
    let mut term = signal(SignalKind::terminate())?;
    let mut int = signal(SignalKind::interrupt())?;
    let (first, stop) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        let name = tokio::select! {
            _ = term.recv() => "SIGTERM",
            _ = int.recv() => "SIGINT",
        };
        eprintln!(
            "lingot: {name} received, stopping (waiting up to {} s for the requests in progress)",
            grace.as_secs()
        );
        #[cfg(target_os = "linux")]
        upgrade::notify("STOPPING=1");
        first.send_replace(true);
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
    Ok(stop)
}

/// Hors Unix : Ctrl-C seulement, mêmes règles.
#[cfg(not(unix))]
fn stop_signal(grace: Duration, limit: Duration) -> std::io::Result<tokio::sync::watch::Receiver<bool>> {
    let (first, stop) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_err() {
            return std::future::pending::<()>().await;
        }
        eprintln!(
            "lingot: interrupt received, stopping (waiting up to {} s for the requests in progress)",
            grace.as_secs()
        );
        first.send_replace(true);
        tokio::select! {
            _ = tokio::signal::ctrl_c() => eprintln!("lingot: second signal, exiting without closing the data file"),
            () = tokio::time::sleep(limit) => eprintln!(
                "lingot: not stopped after {} s, exiting without closing the data file",
                limit.as_secs()
            ),
        }
        std::process::exit(1);
    });
    Ok(stop)
}

/// Aboutit quand le premier signal d'arrêt est reçu ; jamais si le guet a
/// disparu (signal illisible).
async fn stopped(term: &tokio::sync::watch::Receiver<bool>) {
    let mut term = term.clone();
    if term.wait_for(|s| *s).await.is_err() {
        std::future::pending::<()>().await;
    }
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
    run_with(app_dir, mode, false)
}

/// Pourquoi le service a cessé.
enum Ending {
    /// SIGTERM ou SIGINT.
    Stop,
    /// Un processus prend la main ; l'instant (microsecondes Unix) où les
    /// acceptations ont cessé.
    #[cfg(target_os = "linux")]
    Takeover(upgrade::Successor, i64),
}

/// Comment le serveur a fini.
enum Served {
    Stopped(Cut),
    /// Un autre processus sert désormais (son pid).
    HandedOver(Cut, u32),
}

/// La passation reçue par le processus qui prend la main : l'ancien, ses
/// ports, et l'instant où il a cessé d'accepter.
#[cfg(target_os = "linux")]
struct Handover {
    before: Option<upgrade::Predecessor>,
    received: Option<upgrade::Received>,
    at: i64,
}

#[cfg(not(target_os = "linux"))]
struct Handover;

/// Prend la main sur le serveur en marche de la même base : ses ports, puis
/// sa base une fois qu'il l'a fermée. Tout ce qui peut échouer sans lui
/// (source, certificat, secrets) a été vérifié avant.
#[cfg(target_os = "linux")]
fn take_over(program: &Program, grace: Duration) -> Result<Handover, String> {
    let c = &program.config;
    let socket = backup::socket_path(&c.data_path);
    let redirect = c.tls.as_ref().and_then(|t| t.redirect_port);
    let token = std::env::var(upgrade::TOKEN_ENV).ok();
    let (mut before, received) = upgrade::take_over(&socket, c.port, redirect, token.as_deref())?;
    eprintln!("lingot: taking over from process {}", before.pid);
    before.go()?;
    // L'ancien laisse finir les téléversements (`grace`), puis ses requêtes
    // (`grace`), puis ferme la base.
    let at = before.wait_closed(grace * 2 + STOP_CLOSE + Duration::from_secs(5))?;
    Ok(Handover {
        before: Some(before),
        received: Some(received),
        at,
    })
}

#[cfg(not(target_os = "linux"))]
fn take_over(_program: &Program, _grace: Duration) -> Result<Handover, String> {
    Err("error[takeover]: taking over a running server needs Linux\n  fix: stop the server (SIGTERM), then start the new one".into())
}

/// Ferme la base et écrit la supervision. Après cela, un autre processus
/// peut ouvrir la base.
fn finish(app: &App, event: &str, message: &str) -> Result<(), String> {
    let closed = app.store.close();
    // Les séries et le journal de la supervision, écrits à l'arrêt.
    monitor::run::save(app);
    app.monitor.journal.event(
        monitor::journal::Level::Info,
        monitor::journal::EntryKind::Server,
        "server",
        event,
        message,
    );
    app.flush_log();
    closed.map_err(|e| format!("the data file was not closed cleanly ({e}); the next start will check it"))
}

/// `run`. `takeover` (`lingot serve <app> --takeover`) : prendre la main sur
/// le serveur en marche de la même base, sans coupure (module `upgrade`).
pub fn run_with(app_dir: &Path, mode: Mode, takeover: bool) -> Result<(), String> {
    run_on(app_dir, mode, takeover, None)
}

/// `run_with`, sur l'adresse d'écoute `host`. Sans elle (rapport n° 62,
/// G1) : `lingot serve` écoute sur toutes les adresses IPv4, `lingot dev`
/// sur la boucle locale seulement (`lingot dev <app> --host=0.0.0.0`
/// l'ouvre).
pub fn run_on(app_dir: &Path, mode: Mode, takeover: bool, host: Option<std::net::IpAddr>) -> Result<(), String> {
    if let Some(h) = host {
        let _ = HOST.set(h);
    }
    let host = host.unwrap_or(match mode {
        Mode::Dev => std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
        Mode::Serve => std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED),
    });
    // Un autre processus du même compte ne lit ni l'environnement (les
    // secrets) ni la mémoire du serveur (rapport n° 45).
    if let Err(e) = images::hide_from_same_user() {
        eprintln!("lingot: warning: cannot make the server unreadable by other processes of its user: {e}");
    }
    let program = load_program(app_dir)?;
    if mode == Mode::Serve {
        extension_lock(app_dir, &program)?;
    }
    // Le certificat est lu avant d'ouvrir la base (et avant une passation).
    let tls = match &program.config.tls {
        Some(t) => Some(tls::Tls::new(t)?),
        None => None,
    };
    let grace = stop_grace();
    let mut handover = None;
    if takeover {
        if mode == Mode::Dev {
            return Err(
                "error[takeover]: `--takeover` is for `lingot serve`\n  fix: `lingot dev` reloads the source by itself"
                    .into(),
            );
        }
        // Un secret manquant ferait échouer le démarrage après la passation.
        let (_, missing) = effect_secrets(&program);
        if !missing.is_empty() {
            return Err(missing_secrets(&missing));
        }
        handover = Some(take_over(&program, grace)?);
    }
    // Le verrou de service (rapport n° 55, G1) : reçu de l'ancien processus
    // avec ses ports, ou pris ici. Tenu jusqu'à la sortie, et passé au
    // processus qui prendra la main : aucune commande n'ouvre la base entre
    // les deux.
    #[cfg(target_os = "linux")]
    let received_lock = handover
        .as_mut()
        .and_then(|h| h.received.as_mut())
        .and_then(|r| r.lock.take());
    #[cfg(not(target_os = "linux"))]
    let received_lock: Option<std::fs::File> = None;
    let mut lock = match received_lock {
        Some(f) => lingot_store::lock::ServeLock::received(f, Path::new(&program.config.data_path)),
        None => data_lock(&program)?,
    };
    // Le fichier tenu est-il celui du chemin (rapport n° 56, M2) ? Un
    // verrou reçu a pu être supprimé ou remplacé chez l'ancien.
    let lock_state = lock.check();
    report_lock(&lock_state, None);
    // Lus une fois : un avertissement au démarrage, pas à chaque passation.
    #[cfg(target_os = "linux")]
    let verdict = upgrade::verdict_limit();
    // Gardé pour reprendre si un successeur échoue.
    let kept = program.clone();
    // Échec ici après une passation : l'ancien processus le voit à la
    // fermeture de la connexion, rouvre la base et reprend.
    let app = prepare_program(program, mode)?;
    // Les images reçues (`file as image(n)`) sont réduites par ce même
    // binaire, relancé par `/proc/self/exe` en `lingot __reduce-image`, dans
    // un processus à part.
    app.images.set_worker(images::self_binary());
    let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            let _ = finish(&app, "stopped", "server stopped");
            return Err(e.to_string());
        }
    };
    let setup = Setup {
        kept,
        app_dir: app_dir.to_path_buf(),
        mode,
        host,
        tls,
        grace,
        lock: Arc::new(std::sync::Mutex::new(lock)),
        lock_lost: Arc::new(AtomicBool::new(matches!(
            lock_state,
            lingot_store::lock::LockState::Lost(_)
        ))),
        #[cfg(target_os = "linux")]
        verdict,
    };
    let (app, finished, served) = rt.block_on(serve_all(app, &setup, &mut handover));
    // Le fil d'écriture est arrêté, ou n'a jamais rien reçu (port pris) :
    // aucune écriture en cours, la fermeture est immédiate. Déjà faite après
    // une passation.
    let closed = if finished {
        Ok(())
    } else {
        // Rapport n° 63, G1 : un fichier en cours de rangement à l'arrêt
        // (requête coupée, écriture restée en file) est rendu par sa garde
        // sur un fil bloquant ; ce fil a besoin de la base ouverte et du
        // processus vivant. L'arrêt l'attend, peu : au-delà, l'objet reste
        // au ramasse-miettes (`lingot storage` le compte).
        let began = std::time::Instant::now();
        while app.store.inflight().in_flight().objects > 0 && began.elapsed() < STOP_STORING {
            std::thread::sleep(Duration::from_millis(5));
        }
        finish(&app, "stopped", "server stopped")
    };
    // La base est fermée : un ancien processus qui attend encore notre
    // verdict peut la rouvrir.
    drop(handover);
    // Sans attendre une tâche encore occupée : le processus sort.
    rt.shutdown_background();
    let served = served?;
    closed?;
    let (cut, handed) = match served {
        Served::Stopped(cut) => (cut, None),
        Served::HandedOver(cut, pid) => (cut, Some(pid)),
    };
    let how = match handed {
        Some(pid) => format!("lingot: handed over to process {pid}"),
        None => "lingot: stopped".to_string(),
    };
    match cut {
        Cut {
            unread: 0,
            busy: 0,
            uploads: 0,
        } => eprintln!("{how}"),
        cut => {
            let uploads = if cut.uploads > 0 {
                format!(
                    ", {} still receiving an upload after {} s",
                    cut.uploads,
                    grace.as_secs()
                )
            } else {
                String::new()
            };
            eprintln!(
                "{how}, the data file is closed; {} connection(s) were cut: {} had not sent a whole request {} s after the signal, {} still busy after {} s{uploads}",
                cut.unread + cut.busy + cut.uploads,
                cut.unread,
                STOP_UNREAD.min(grace).as_secs(),
                cut.busy,
                grace.as_secs()
            )
        }
    }
    Ok(())
}

/// Ce que `serve_all` garde d'un tour à l'autre.
struct Setup {
    /// Le programme servi, pour rouvrir la base si un successeur échoue.
    kept: Program,
    app_dir: PathBuf,
    mode: Mode,
    /// L'adresse d'écoute.
    host: std::net::IpAddr,
    tls: Option<Arc<tls::Tls>>,
    grace: Duration,
    /// Le verrou de service de la base.
    lock: Arc<std::sync::Mutex<lingot_store::lock::ServeLock>>,
    /// Vrai tant que le fichier de verrou du chemin n'est pas celui que ce
    /// processus tient (rapport n° 56, M2) : les passations sont refusées.
    lock_lost: Arc<AtomicBool>,
    /// Délai du verdict d'un successeur (`LINGOT_TAKEOVER_SECONDS`).
    #[cfg(target_os = "linux")]
    verdict: Duration,
}

/// Dit un changement d'état du verrou de service : à la console, et au
/// journal de la supervision si `app` est donnée.
fn report_lock(state: &lingot_store::lock::LockState, app: Option<&App>) {
    use lingot_store::lock::LockState;
    let (level, event, line) = match state {
        LockState::Held => return,
        LockState::Repaired(s) => (
            monitor::journal::Level::Warn,
            "lock_file_replaced",
            format!("lingot: warning: {s}"),
        ),
        LockState::Lost(s) => (
            monitor::journal::Level::Error,
            "lock_file_lost",
            format!(
                "lingot: error[lock_file_replaced]: {s}; updates (SIGUSR2) are refused until it is settled\n  fix: stop the process that holds the lock file, or stop this server (SIGTERM) and start it again; never remove the lock file of a running server"
            ),
        ),
    };
    eprintln!("{line}");
    if let Some(app) = app {
        app.monitor.journal.event(
            level,
            monitor::journal::EntryKind::Server,
            "server",
            event,
            line.trim_start_matches("lingot: "),
        );
    }
}

/// Relit le verrou de service (au signal SIGUSR2, à chaque demande de
/// passation, et toutes les `LOCK_CHECK`) ; vrai s'il protège la base.
fn lock_ok(setup_lock: &std::sync::Mutex<lingot_store::lock::ServeLock>, lost: &AtomicBool, app: Option<&App>) -> bool {
    use lingot_store::lock::LockState;
    let state = setup_lock.lock().unwrap_or_else(|p| p.into_inner()).check();
    let was_lost = lost.load(Ordering::Relaxed);
    let ok = !matches!(state, LockState::Lost(_));
    // Une perte est dite une fois, jusqu'à ce qu'elle soit réglée.
    if matches!(state, LockState::Repaired(_)) || (!ok && !was_lost) {
        report_lock(&state, app);
    }
    if ok && was_lost && matches!(state, LockState::Held) {
        eprintln!("lingot: the lock file is held again; updates are accepted");
    }
    lost.store(!ok, Ordering::Relaxed);
    ok
}

/// Intervalle du contrôle du fichier de verrou.
const LOCK_CHECK: Duration = Duration::from_secs(10);

/// Prend le verrou de service de la base ; tenu, un autre serveur la sert
/// ou une passation est en cours.
pub fn data_lock(program: &Program) -> Result<lingot_store::lock::ServeLock, String> {
    data_lock_within(program, Duration::ZERO)
}

/// Attente d'une commande (`import`, `storage`) devant un verrou tenu par un
/// serveur qui ne répond plus : il s'arrête (10 s au plus pour ses requêtes
/// en cours, `LINGOT_STOP_SECONDS`) ou passe la main.
pub const LOCK_PATIENCE: Duration = Duration::from_secs(12);

/// Comme [`data_lock`], pour une commande lancée juste après l'arrêt du
/// serveur (banc n° 2, 11 décembre 2026) : le verrou n'est lâché qu'à la fin
/// du processus, quelques millisecondes à quelques secondes après le signal.
/// Tant que le serveur qui le tient ne répond plus sur sa socket (il démarre,
/// s'arrête ou passe la main), la commande attend, `patience` au plus ; s'il
/// répond, il sert : refus immédiat.
pub fn data_lock_within(program: &Program, patience: Duration) -> Result<lingot_store::lock::ServeLock, String> {
    let data = PathBuf::from(&program.config.data_path);
    let until = std::time::Instant::now() + patience;
    let mut said = false;
    loop {
        match lingot_store::lock::take(&data, true) {
            Ok(Some(lock)) => return Ok(lock),
            Ok(None) => {
                let socket = backup::socket_path(&program.config.data_path);
                #[cfg(unix)]
                let answering = std::os::unix::net::UnixStream::connect(&socket).is_ok();
                #[cfg(not(unix))]
                let answering = socket.exists();
                if !answering && std::time::Instant::now() < until {
                    if !said {
                        eprintln!(
                            "lingot: `{}` is held by another `lingot` process that does not serve it (a server that is starting or stopping, or another command such as `lingot import`); waiting up to {} s",
                            data.display(),
                            patience.as_secs()
                        );
                        said = true;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
                let e = lingot_store::lock::busy(&data, answering);
                return Err(format!("error[{}]: {}\n  fix: {}", e.code, e.message, e.fix));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Avertissements du démarrage sur les droits des dossiers, et restes d'une
/// sauvegarde interrompue.
fn startup_checks(app: &App) {
    let backup_dir = app.live().program.config.backup_dir.clone();
    for name in lingot_store::backup::sweep_orphans(Path::new(&backup_dir)) {
        eprintln!("lingot: removed `{name}` from `{backup_dir}`, left by an interrupted backup");
    }
    // Comme pour une base lisible par d'autres : signalé, pas changé
    // (rapport n° 35).
    if let Some(mode) = lingot_store::backup::open_dir_mode(Path::new(&backup_dir)) {
        eprintln!(
            "lingot: warning: other users of this system can add, rename or remove files in `{backup_dir}` (mode {mode:o}); they could replace a backup the server has just written: run `chmod 700 {backup_dir}`"
        );
    }
    // Le dossier du fichier de données (rapport n° 36, BC) : un autre compte
    // qui peut y écrire renommerait la base, la socket de sauvegarde ou
    // `backups`, et mettrait les siens à la place. Signalé, pas changé.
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
}

/// Recharge le certificat au signal SIGHUP et quand ses fichiers changent.
fn watch_certificate(tls: Arc<tls::Tls>) -> std::io::Result<()> {
    #[cfg(unix)]
    let mut hup = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())?;
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(tls::WATCH);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        tick.tick().await;
        loop {
            #[cfg(unix)]
            let why = tokio::select! {
                _ = hup.recv() => "SIGHUP",
                _ = tick.tick() => "the files changed",
            };
            #[cfg(not(unix))]
            let why = {
                tick.tick().await;
                "the files changed"
            };
            // Hors des fils qui acceptent, et borné (rapport n° 55, M1).
            if why == "SIGHUP" || tls.changed() {
                tls.reload_off_thread(why).await;
            }
        }
    });
    Ok(())
}

/// SIGUSR2 : lance `<binaire> serve <app> --takeover`, qui prendra la main
/// (module `upgrade`). Un seul à la fois. En `dev`, le signal est ignoré.
#[cfg(target_os = "linux")]
fn upgrade_on_signal(
    app_dir: PathBuf,
    mode: Mode,
    expected: Arc<upgrade::Expected>,
    lock: Arc<std::sync::Mutex<lingot_store::lock::ServeLock>>,
    lost: Arc<AtomicBool>,
) -> std::io::Result<()> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut usr2 = signal(SignalKind::user_defined2())?;
    let binary = upgrade::binary();
    let busy = Arc::new(std::sync::atomic::AtomicBool::new(false));
    tokio::spawn(async move {
        while usr2.recv().await.is_some() {
            if mode == Mode::Dev {
                eprintln!("lingot: SIGUSR2 ignored: `lingot dev` reloads the source by itself");
                continue;
            }
            if busy.load(Ordering::SeqCst) {
                eprintln!("lingot: SIGUSR2 ignored: an update is already in progress");
                continue;
            }
            // Rapport n° 56, M2 : sans verrou qui protège la base, une
            // commande pourrait l'ouvrir pendant la passation.
            if !lock_ok(&lock, &lost, None) {
                eprintln!(
                    "lingot: SIGUSR2 refused: the lock file of the data file is not the one this server holds; this server goes on"
                );
                continue;
            }
            if busy.swap(true, Ordering::SeqCst) {
                eprintln!("lingot: SIGUSR2 ignored: an update is already in progress");
                continue;
            }
            eprintln!(
                "lingot: SIGUSR2 received, starting `{} serve {} --takeover`",
                binary.display(),
                app_dir.display()
            );
            // Seul cet enfant, par son jeton et son pid, recevra les ports
            // (rapport n° 55, M3). Le mutex est tenu le temps du lancement.
            let token = upgrade::new_token();
            let mut slot = expected.hold();
            let mut command = tokio::process::Command::new(&binary);
            command.arg("serve").arg(&app_dir).arg("--takeover");
            if let Some(port) = PORT.get() {
                command.arg(format!("--port={port}"));
            }
            if let Some(host) = HOST.get() {
                command.arg(format!("--host={host}"));
            }
            let started = command.env(upgrade::TOKEN_ENV, &token).spawn();
            let pid = started.as_ref().ok().and_then(tokio::process::Child::id);
            *slot = pid.map(|p| (token, p));
            drop(slot);
            if let Some(p) = pid {
                expected.started(p);
            }
            match started {
                Ok(mut child) => {
                    let busy = busy.clone();
                    let expected = expected.clone();
                    tokio::spawn(async move {
                        // Un enfant qui n'a pas demandé les ports dans
                        // `LAUNCH` (figé, bloqué) est tué : la mise à jour
                        // suivante redevient possible.
                        let launch = tokio::time::sleep(upgrade::LAUNCH);
                        tokio::pin!(launch);
                        let mut late = false;
                        let status = loop {
                            tokio::select! {
                                s = child.wait() => break s,
                                () = &mut launch, if !late => {
                                    late = true;
                                    if let Some(p) = pid.filter(|p| expected.waiting(*p)) {
                                        eprintln!(
                                            "lingot: process {p} did not ask for the ports {} s after it was started; killing it",
                                            upgrade::LAUNCH.as_secs()
                                        );
                                        upgrade::kill(p);
                                    }
                                }
                            }
                        };
                        // Ce processus sert encore : le nouveau a échoué.
                        if let Some(p) = pid {
                            expected.reaped(p);
                        }
                        busy.store(false, Ordering::SeqCst);
                        let how = match status {
                            Ok(s) => s.to_string(),
                            Err(e) => e.to_string(),
                        };
                        eprintln!("lingot: the new process ended ({how}); this server goes on");
                    });
                }
                Err(e) => {
                    busy.store(false, Ordering::SeqCst);
                    eprintln!("lingot: cannot start `{}`: {e}; this server goes on", binary.display());
                }
            }
        }
    });
    Ok(())
}

/// Attend une demande de passation sur la socket du serveur, et offre au
/// demandeur le verrou de service, relu à cet instant, puis les ports
/// `ports`. Rend la passation acceptée (`go` reçu). Un enfant admis qui ne
/// confirme pas est tué et récolté (rapport n° 56, M1).
#[cfg(target_os = "linux")]
async fn takeover_requested(
    mut requests: tokio::sync::mpsc::Receiver<(tokio::net::UnixStream, String)>,
    expected: Arc<upgrade::Expected>,
    ports: Vec<std::os::fd::OwnedFd>,
    lock: Arc<std::sync::Mutex<lingot_store::lock::ServeLock>>,
    lost: Arc<AtomicBool>,
) -> Ending {
    use std::os::fd::AsFd;
    loop {
        let Some((stream, asked)) = requests.recv().await else {
            return std::future::pending().await;
        };
        if !lock_ok(&lock, &lost, None) {
            upgrade::refuse(&stream, "lock").await;
            eprintln!(
                "lingot: takeover refused: the lock file of the data file is not the one this server holds; this server goes on"
            );
            continue;
        }
        let held = lock
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .file()
            .and_then(|f| f.as_fd().try_clone_to_owned().ok());
        let fds: Vec<std::os::fd::OwnedFd> = match held {
            Some(l) if !ports.is_empty() => std::iter::once(l)
                .chain(ports.iter().filter_map(|p| p.try_clone().ok()))
                .collect(),
            _ => Vec::new(),
        };
        if fds.len() < 2 {
            upgrade::refuse(&stream, "unsupported").await;
            continue;
        }
        match upgrade::offer(stream, &asked, &expected, &fds).await {
            Ok(next) => {
                let at = lingot_store::value::now_micros();
                eprintln!(
                    "lingot: process {} takes over; finishing the requests in progress",
                    next.pid
                );
                return Ending::Takeover(next, at);
            }
            Err(e) => {
                drop(fds);
                eprintln!("lingot: takeover refused: {e}; this server goes on");
                if let Some(pid) = e.admitted {
                    eprintln!("lingot: killing process {pid}: it received the lock and the ports");
                    if !expected.kill_and_reap(pid).await {
                        eprintln!(
                            "lingot: process {pid} is still alive {} s after SIGKILL",
                            upgrade::REAP.as_secs()
                        );
                    }
                }
            }
        }
    }
}

/// Délai pendant lequel l'ancien processus réessaie de rouvrir la base après
/// une passation ratée (rapport n° 55, G1) : le successeur la lâche en
/// sortant, ou en mourant.
#[cfg(target_os = "linux")]
const REOPEN: Duration = Duration::from_secs(30);

/// Rouvre la base après une passation ratée ; tenue encore par un autre
/// processus (le successeur qui sort), réessaie `REOPEN` au plus. Les ports
/// restent ouverts : les connexions attendent dans la file du noyau.
#[cfg(target_os = "linux")]
async fn reopen(setup: &Setup, mode: Mode) -> Result<Arc<App>, String> {
    let until = tokio::time::Instant::now() + REOPEN;
    let mut said = false;
    loop {
        match prepare_program(setup.kept.clone(), mode) {
            Ok(a) => return Ok(a),
            Err(e) if e.contains(lingot_store::backup::IN_USE) && tokio::time::Instant::now() < until => {
                if !said {
                    eprintln!(
                        "lingot: the data file is still held by the process that tried to take over; retrying for up to {} s",
                        REOPEN.as_secs()
                    );
                    said = true;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(e) => return Err(e),
        }
    }
}

/// Sert jusqu'à l'arrêt ou la passation. Rend l'application du dernier tour,
/// vrai si sa base est déjà fermée, et l'issue.
async fn serve_all(
    mut app: Arc<App>,
    setup: &Setup,
    handover: &mut Option<Handover>,
) -> (Arc<App>, bool, Result<Served, String>) {
    let grace = setup.grace;
    let term = match stop_signal(grace, grace + STOP_CLOSE) {
        Ok(t) => t,
        Err(e) => return (app, false, Err(format!("cannot watch signals: {e}"))),
    };
    let (port, redirect) = {
        let c = &app.live().program.config;
        (c.port, c.tls.as_ref().and_then(|t| t.redirect_port))
    };
    #[cfg(target_os = "linux")]
    let received = handover.as_mut().and_then(|h| h.received.take());
    #[cfg(not(target_os = "linux"))]
    let received: Option<()> = None;
    let ports = match received {
        #[cfg(target_os = "linux")]
        Some(r) => {
            let to_tokio = |l: std::net::TcpListener| {
                l.set_nonblocking(true)?;
                tokio::net::TcpListener::from_std(l)
            };
            let redirect_port = redirect;
            let ports = to_tokio(r.main).and_then(|main| {
                let redirect = r.redirect.map(to_tokio).transpose()?;
                Ok(Ports { main, redirect })
            });
            match ports {
                // Une redirection ajoutée par la nouvelle version : son port
                // était libre.
                Ok(Ports { main, redirect: None }) if redirect_port.is_some() => {
                    Ports::bind_redirect(main, redirect_port)
                }
                Ok(p) => Ok(p),
                Err(e) => Err(format!("cannot use the listening sockets passed over: {e}")),
            }
        }
        #[cfg(not(target_os = "linux"))]
        Some(()) => unreachable!(),
        None => Ports::bind(setup.host, port, redirect),
    };
    let mut ports = match ports {
        Ok(p) => p,
        Err(e) => return (app, false, Err(e)),
    };
    if let Some(t) = &setup.tls
        && let Err(e) = watch_certificate(t.clone())
    {
        eprintln!("lingot: cannot watch SIGHUP ({e}); the certificate is still reloaded when its files change");
    }
    #[cfg(target_os = "linux")]
    let expected = Arc::new(upgrade::Expected::default());
    #[cfg(target_os = "linux")]
    if let Err(e) = upgrade_on_signal(
        setup.app_dir.clone(),
        setup.mode,
        expected.clone(),
        setup.lock.clone(),
        setup.lock_lost.clone(),
    ) {
        eprintln!("lingot: cannot watch SIGUSR2 ({e}); `lingot serve <app> --takeover` still takes over");
    }
    startup_checks(&app);
    let mut first = true;
    loop {
        let (requests, asked) = tokio::sync::mpsc::channel::<(tokio::net::UnixStream, String)>(1);
        // La socket de sauvegarde, retirée à l'arrêt propre ; elle reçoit
        // aussi les demandes de passation (`lingot serve` seulement).
        let socket = match backup::listen(&app, (setup.mode == Mode::Serve).then_some(requests)) {
            Ok(s) => s,
            Err(e) => return (app, false, Err(e)),
        };
        let mode = setup.mode;
        app.monitor.journal.event(
            monitor::journal::Level::Info,
            monitor::journal::EntryKind::Server,
            "server",
            "started",
            if mode == Mode::Dev {
                "server started (dev)"
            } else {
                "server started"
            },
        );
        let scheme = if setup.tls.is_some() { "https" } else { "http" };
        eprintln!(
            "lingot: serving `{}` on {scheme}://localhost:{port} ({})",
            app.live().program.config.name,
            match (mode, setup.host.is_loopback()) {
                (Mode::Dev, true) => "dev, this machine only: `--host=0.0.0.0` opens it to the network".to_string(),
                (Mode::Dev, false) => format!("dev, listening on {}", setup.host),
                (Mode::Serve, _) => "production".to_string(),
            }
        );
        // Banc n° 1 : `[data] path` se lit depuis le dossier de lancement,
        // pas depuis celui de l'application ; le chemin entier le dit.
        if first {
            let data = PathBuf::from(&app.live().program.config.data_path);
            let full = std::path::absolute(&data).unwrap_or(data);
            eprintln!(
                "lingot: data in {} (`[data] path`, read from the folder `lingot` is started in)",
                full.display()
            );
        }
        if let Some(r) = redirect.filter(|_| first) {
            eprintln!("lingot: plain HTTP on port {r} redirects to HTTPS");
        }
        #[cfg(target_os = "linux")]
        match handover.as_mut().and_then(|h| h.before.take().map(|b| (b, h.at))) {
            Some((before, at)) => {
                // systemd suit désormais ce processus (`NotifyAccess=all`).
                upgrade::notify(&format!("MAINPID={}\nREADY=1", std::process::id()));
                let waited = (lingot_store::value::now_micros() - at).max(0) as f64 / 1000.0;
                eprintln!(
                    "lingot: took over from process {}; new connections waited {waited:.0} ms",
                    before.pid
                );
                app.monitor.journal.event(
                    monitor::journal::Level::Info,
                    monitor::journal::EntryKind::Server,
                    "server",
                    "took_over",
                    &format!("took over from the previous process; new connections waited {waited:.0} ms"),
                );
                before.ready();
            }
            None if first => upgrade::notify("READY=1"),
            None => {}
        }
        if mode == Mode::Dev && first {
            watch(app.clone(), setup.app_dir.clone());
        }
        first = false;
        // Le fichier de verrou, relu toutes les `LOCK_CHECK` (rapport n° 56,
        // M2) : supprimé ou remplacé, il est repris, ou l'écart est dit.
        let lock_watch = {
            let (lock, lost, app) = (setup.lock.clone(), setup.lock_lost.clone(), app.clone());
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(LOCK_CHECK);
                tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                tick.tick().await;
                loop {
                    tick.tick().await;
                    lock_ok(&lock, &lost, Some(&app));
                }
            })
        };
        // Les ports, que reçoit le successeur après le verrou de service.
        #[cfg(target_os = "linux")]
        let fds = ports.fds().unwrap_or_default();
        #[cfg(target_os = "linux")]
        let (expected_now, lock, lost) = (expected.clone(), setup.lock.clone(), setup.lock_lost.clone());
        let watched = term.clone();
        let stop = async move {
            #[cfg(target_os = "linux")]
            {
                tokio::select! {
                    () = stopped(&watched) => Ending::Stop,
                    e = takeover_requested(asked, expected_now, fds, lock, lost) => e,
                }
            }
            #[cfg(not(target_os = "linux"))]
            {
                drop(asked);
                stopped(&watched).await;
                Ending::Stop
            }
        };
        let (cut, ending, back) = serve_with(
            app.clone(),
            ports,
            setup.tls.clone(),
            stop,
            |e| !matches!(e, Ending::Stop),
            grace,
        )
        .await;
        lock_watch.abort();
        drop(socket);
        match ending {
            Ending::Stop => {
                // Une sauvegarde à chaud en cours finit avant la fermeture de
                // la base (rapport n° 55) : `grace` au plus.
                backup::wait_idle(grace).await;
                // Un processus lancé pour une mise à jour ne survit pas à
                // l'arrêt : il tiendrait le verrou ou les ports (rapport
                // n° 56, M1).
                #[cfg(target_os = "linux")]
                if let Some(pid) = expected.running() {
                    eprintln!("lingot: stopping process {pid}, started for an update");
                    expected.kill_and_reap(pid).await;
                }
                return (app, false, Ok(Served::Stopped(cut)));
            }
            #[cfg(target_os = "linux")]
            Ending::Takeover(next, asked_at) => {
                // Une sauvegarde à chaud en cours est interrompue sans
                // attendre (rapport n° 56, m2) : la commande `lingot backup`
                // la redemande au nouveau processus.
                backup::interrupt().await;
                let pid = next.pid;
                let at = ACCEPT_STOPPED_AT.load(Ordering::Relaxed).max(asked_at);
                if let Err(e) = finish(&app, "handed_over", "data file closed for the process that takes over") {
                    eprintln!("lingot: {e}");
                }
                let limit = setup.verdict;
                // Rapport n° 56, m9 : un signal d'arrêt pendant l'attente du
                // verdict n'attend pas le délai entier.
                let verdict = if next.closed(at).await {
                    tokio::select! {
                        v = next.verdict(limit) => Some(v),
                        () = stopped(&term) => None,
                    }
                } else {
                    Some(upgrade::Verdict::Failed)
                };
                match verdict {
                    Some(upgrade::Verdict::Ready) => return (app, true, Ok(Served::HandedOver(cut, pid))),
                    Some(upgrade::Verdict::Failed) => {
                        eprintln!("lingot: process {pid} could not take over; stopping it");
                    }
                    // Rapport n° 55, M2 : muet après `closed`, il ne retient
                    // pas le service ; il est tué, la base est rouverte.
                    Some(upgrade::Verdict::Silent) => {
                        eprintln!(
                            "lingot: process {pid} said nothing {} s after the data file was closed; killing it",
                            limit.as_secs()
                        );
                    }
                    None => eprintln!("lingot: stop signal while process {pid} was opening the data file; stopping it"),
                }
                // Rapport n° 56, M1 : quelle que soit l'issue, un successeur
                // qui n'a pas dit `ready` est tué et récolté avant de
                // reprendre : il ne garde ni le verrou ni les ports.
                // Un successeur qui a répondu `err` sort de lui-même après
                // avoir écrit pourquoi : une seconde lui est laissée.
                let grace = if matches!(verdict, Some(upgrade::Verdict::Failed)) {
                    Duration::from_secs(1)
                } else {
                    Duration::ZERO
                };
                if !expected.kill_and_reap_after(pid, grace).await {
                    eprintln!(
                        "lingot: process {pid} is still alive {} s after SIGKILL",
                        upgrade::REAP.as_secs()
                    );
                }
                // Le successeur n'a pas pu servir (schéma différent, base
                // illisible...) : la base est rouverte, les connexions en
                // attente sont servies par ce processus.
                if *term.borrow() {
                    return (app, true, Ok(Served::Stopped(cut)));
                }
                app = match reopen(setup, mode).await {
                    Ok(a) => a,
                    Err(e) => return (app, true, Err(e)),
                };
                eprintln!("lingot: process {pid} could not take over; serving again");
                app.images.set_worker(images::self_binary());
                app.monitor.journal.event(
                    monitor::journal::Level::Warn,
                    monitor::journal::EntryKind::Server,
                    "server",
                    "takeover_failed",
                    "the new process could not take over; this one serves again",
                );
                ports = match back {
                    Some(p) => p,
                    None => return (app, false, Err("the listening sockets were closed".into())),
                };
            }
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod r60_tests {
    use super::IdleWrite;
    use std::time::{Duration, Instant};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Une paire de connexions TCP locales ; le côté lecteur a un petit
    /// tampon de réception, comme un client lent sur un vrai réseau.
    async fn pair() -> (tokio::net::TcpStream, tokio::net::TcpStream) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.set_recv_buffer_size(32 * 1024).unwrap();
        let (client, served) = tokio::join!(socket.connect(addr), listener.accept());
        (served.unwrap().0, client.unwrap())
    }

    /// Rapport n° 60, M2 : un lecteur lent mais régulier n'est plus coupé
    /// par le délai d'écriture. 200 Kio/s lus par pas de 100 ms, délai de
    /// 1,5 s : sans borne du tampon d'émission, la première écriture en
    /// attente ne reprenait qu'après environ un tiers de plusieurs Mio lus,
    /// soit bien plus que le délai.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_slow_steady_reader_is_not_cut() {
        const TOTAL: usize = 6 << 20;
        let (served, mut client) = pair().await;
        let reader = tokio::spawn(async move {
            let mut buf = vec![0u8; 20 * 1024];
            let mut n = 0;
            // 200 Kio/s pendant 5 s, puis tout le reste d'un trait.
            let started = Instant::now();
            while n < TOTAL {
                if started.elapsed() < Duration::from_secs(5) {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                match client.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(k) => n += k,
                }
            }
            n
        });
        let mut w = IdleWrite::new(served, Duration::from_millis(1500));
        let chunk = vec![7u8; 64 * 1024];
        let mut sent = 0;
        while sent < TOTAL {
            w.write_all(&chunk)
                .await
                .expect("a slow reader that still reads is not cut");
            sent += chunk.len();
        }
        w.flush().await.unwrap();
        drop(w);
        assert_eq!(reader.await.unwrap(), TOTAL);
    }

    /// Et un client qui ne lit rien est toujours coupé au délai.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_reader_that_reads_nothing_is_still_cut() {
        let (served, _client) = pair().await;
        let mut w = IdleWrite::new(served, Duration::from_millis(500));
        let chunk = vec![7u8; 64 * 1024];
        let started = Instant::now();
        let err = loop {
            if let Err(e) = w.write_all(&chunk).await {
                break e;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "never cut");
        };
        assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
        // Ce qui est parti avant la coupure tient dans les tampons bornés.
        assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    }
}

#[cfg(test)]
mod r59_tests {
    use super::*;

    #[test]
    fn the_default_cache_follows_the_memory_of_the_machine() {
        assert_eq!(default_cache_mb(None), 512);
        assert_eq!(default_cache_mb(Some(256)), 64);
        assert_eq!(default_cache_mb(Some(1024)), 128);
        assert_eq!(default_cache_mb(Some(2048)), 256);
        assert_eq!(default_cache_mb(Some(4096)), 512);
        assert_eq!(default_cache_mb(Some(65536)), 512);
        // La machine des essais dit sa mémoire.
        assert!(machine_memory_mb().is_none_or(|m| m > 0));
    }

    #[test]
    fn a_cache_setting_is_a_whole_number_of_mib_within_the_memory() {
        assert_eq!(cache_mb(None, Some(16_000)), Ok(512));
        assert_eq!(cache_mb(Some("0"), Some(16_000)), Ok(0));
        assert_eq!(cache_mb(Some("64"), Some(16_000)), Ok(64));
        assert_eq!(cache_mb(Some("16000"), Some(16_000)), Ok(16_000));
        for bad in [
            "abc",
            "-1",
            "64M",
            " 64",
            "16001",
            "17592186044416",
            "18446744073709551615",
        ] {
            let e = cache_mb(Some(bad), Some(16_000)).unwrap_err();
            assert!(e.contains("fix: set LINGOT_CACHE_MB"), "{e}");
        }
        // Mémoire inconnue : 1 Tio au plus.
        assert_eq!(cache_mb(Some("1048576"), None), Ok(1 << 20));
        assert!(cache_mb(Some("1048577"), None).is_err());
    }
    use super::IdleWrite;
    use std::time::{Duration, Instant};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Rapport n° 59, G3 : une écriture que personne ne lit échoue après le
    /// délai d'inactivité ; un lecteur lent mais vivant n'est pas coupé.
    #[tokio::test]
    async fn a_write_nobody_reads_times_out() {
        let (a, mut b) = tokio::io::duplex(1024);
        let mut w = IdleWrite::new(a, Duration::from_millis(100));
        // Ce qui tient dans le tampon part sans attendre.
        w.write_all(&[1u8; 512]).await.unwrap();
        let started = Instant::now();
        let err = w.write_all(&[2u8; 4096]).await.unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
        let took = started.elapsed();
        assert!(
            took >= Duration::from_millis(100) && took < Duration::from_secs(5),
            "{took:?}"
        );
        let mut seen = [0u8; 16];
        b.read_exact(&mut seen).await.unwrap();

        let (a, mut b) = tokio::io::duplex(1024);
        let mut w = IdleWrite::new(a, Duration::from_millis(500));
        let reader = tokio::spawn(async move {
            let mut buf = [0u8; 512];
            let mut n = 0;
            while n < 8192 {
                tokio::time::sleep(Duration::from_millis(40)).await;
                n += b.read(&mut buf).await.unwrap();
            }
        });
        // 16 lectures espacées de 40 ms : plus long que le délai en tout,
        // jamais une attente plus longue que lui.
        w.write_all(&[3u8; 8192]).await.unwrap();
        reader.await.unwrap();
    }
}

#[cfg(test)]
mod origin_path_tests {
    use super::*;

    fn effect_path(url: &str, origin: &str) -> String {
        let src = lingot_check::SourceSet {
            toml: Some("name = \"o\"\n[server]\nport = 8080\n[data]\npath = \"data/o.redb\"\n".into()),
            files: vec![(
                "app.lingot".into(),
                format!(
                    "table t (id id primary key, n int not null);\neffect ping(to text) as post \"{url}\" json (to => :to);\naction go(to text) as begin perform ping(to => :to); end;\npolicy go: public;\n"
                ),
            )],
            ..Default::default()
        };
        let res = lingot_check::check(&src);
        assert!(res.errors.is_empty(), "{:#?}", res.errors);
        let mut p = res.program.unwrap();
        let e = &mut p.effects[0];
        apply_origin(e, origin).unwrap();
        e.path
            .iter()
            .map(|s| match s {
                lingot_check::ir::EffectSeg::Lit(l) => l.clone(),
                _ => "{p}".into(),
            })
            .collect()
    }

    /// Fil v0.1 (30 décembre 2026) : `MAIL_URL=http://127.0.0.1:8099/mail`
    /// devait se découper en origine et chemin ; `"{origin:MAIL}"` seul
    /// visait `/mail/`.
    #[test]
    fn an_origin_without_a_path_is_called_as_is() {
        assert_eq!(effect_path("{origin:MAIL}", "http://127.0.0.1:8099/mail"), "/mail");
        assert_eq!(effect_path("{origin:MAIL}", "http://127.0.0.1:8099/mail/"), "/mail");
        assert_eq!(effect_path("{origin:MAIL}", "http://127.0.0.1:8099"), "/");
        assert_eq!(
            effect_path("{origin:MAIL}/v1/send", "https://api.example.com/x"),
            "/x/v1/send"
        );
        assert_eq!(effect_path("{origin:MAIL}/", "http://127.0.0.1:8099/mail"), "/mail/");
    }
}

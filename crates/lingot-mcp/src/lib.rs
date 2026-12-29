//! lingot-mcp : serveur Model Context Protocol sur l'entrée et la sortie
//! standard. Un message JSON-RPC par ligne. Le serveur répond aux deux
//! générations du protocole : avec poignée de main `initialize` (jusqu'à
//! 2025-11-25) et sans état (2026-07-28, `server/discover`).

pub mod resources;
pub mod ui;

use lingot_check::{check_dir, report};
use lingot_syntax::diag::json_str;
use lingot_syntax::json::{self, Json};
use std::io::{BufRead, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

const MODERN: &[&str] = &["2026-07-28"];
const LEGACY: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const SERVER_INFO: &str = "\"io.modelcontextprotocol/serverInfo\":{\"name\":\"lingot\",\"version\":\"0.0.1\"}";
const INSTRUCTIONS: &str = "Lingot compiles a declarative source into a full web application. Read lingot://spec first: it is the short core, and its index names the resource to read for each topic (lingot://ref/<topic>, lingot://recettes/<topic>) when you reach it. lingot://exemples/notes is a complete application. Run lingot_check after every change and follow each error's `fix`; lingot://erreurs/<code> explains an error code. For the interface, read lingot://ui, then ui_component for each component you use and ui_class for your classes.";
/// `lingot_check` rend au plus ce nombre d'erreurs, et le total.
const MAX_ERRORS: usize = 20;
/// Une URI plus longue n'est pas cherchée (la plus longue fait 40 octets).
const MAX_URI: usize = 256;

/// Le type d'une valeur JSON, pour un message.
fn json_type(j: &Json) -> &'static str {
    match j {
        Json::Null => "null",
        Json::Bool(_) => "a boolean",
        Json::Num(_) => "a number",
        Json::Str(_) => "a string",
        Json::Arr(_) => "an array",
        Json::Obj(_) => "an object",
    }
}

fn to_string(j: &Json) -> String {
    match j {
        Json::Null => "null".into(),
        Json::Bool(b) => b.to_string(),
        Json::Num(n) => n.clone(),
        Json::Str(s) => json_str(s),
        Json::Arr(a) => format!("[{}]", a.iter().map(to_string).collect::<Vec<_>>().join(",")),
        Json::Obj(o) => format!(
            "{{{}}}",
            o.iter()
                .map(|(k, v)| format!("{}:{}", json_str(k), to_string(v)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

/// Serveur de développement lancé par `lingot_dev`.
struct Dev {
    child: Child,
    /// Dossier de l'application servie, tel que demandé et canonique.
    path: String,
    canonical: std::path::PathBuf,
    /// Fichier de données, chemin absolu.
    data: String,
    url: String,
    /// Sortie d'erreur depuis le dernier rechargement réussi.
    pending: Arc<Mutex<String>>,
    /// Erreurs du dernier rechargement refusé.
    last_error: Arc<Mutex<Option<String>>>,
}

#[derive(Default)]
pub struct Server {
    dev: Option<Dev>,
    /// Dossier du journal d'usage ; `None` : pas de journal.
    log_dir: Option<std::path::PathBuf>,
    /// Langue des ressources servies (issue #16).
    lang: resources::Lang,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

/// Réponse d'un outil : le JSON en texte et en contenu structuré.
fn tool_result(body: &str, is_error: bool) -> String {
    let structured = if body.starts_with('{') {
        format!(",\"structuredContent\":{body}")
    } else {
        String::new()
    };
    format!(
        "{{\"resultType\":\"complete\",\"content\":[{{\"type\":\"text\",\"text\":{}}}]{structured},\"isError\":{is_error}}}",
        json_str(body)
    )
}

fn tool_error(message: &str) -> String {
    tool_result(&format!("{{\"error\":{}}}", json_str(message)), true)
}

const TOOLS: &str = r#"[{"name":"lingot_check","description":"Check a Lingot application. Returns {ok, total, errors}; each error has code, file, line, column, message and fix. At most 20 errors are returned; total counts them all. `notes` (absent when none) names each view that reads a table without the predicate other views apply to it (a view that does so on purpose says it in its policy: `policy v: <rule> unguarded (table);`), and each stylesheet of `static/` that redefines a class of Lingot: not an error, read it before serving. Run it after every change.","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"Application directory (contains lingot.toml)"}},"required":["path"]}},{"name":"lingot_explain","description":"Execution plan of a view (not of an action): steps, indexes used, worst-case rows read (null when it depends on the data).","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"Application directory (contains lingot.toml)"},"view":{"type":"string","description":"Name of a declared view"}},"required":["path","view"]}},{"name":"lingot_access","description":"Security review of an application. `entries` holds, for every view and action (`kind`): its policy, the tables it reads and writes, the tables an action exempts from the write check (`unscoped`), `scope` (views: the `where` equality with `session.user_id` that bounds the rows, or `none`), `guessable` (an `authenticated` view where a parameter compared to an `id` or `references` column picks rows not tied to the caller: any signed-in user reads them by guessing the id; each item has param, column, designates and fix; absent when none), `routes` (how it is reached; empty: no route), `form` and `api`. Then the entries of kind `predicate` (body), `route` (method, path, targets and their policies: pages, forms, `expose`, `download`, `schedule`) and `setting` (security settings of lingot.toml away from their default).","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"Application directory (contains lingot.toml)"}},"required":["path"]}},{"name":"lingot_dev","description":"Start, stop or query the development server. One server per session: `start` replaces the application served. It listens on 127.0.0.1 only. It reloads on every source change; `GET <url>/_lingot/dev/status` returns {stale, pending, reloads, errors}: after a change, wait until `pending` is false (the source on disk is the one served, or was refused: `errors`); `reloads` counts the reloads since the start. Returns {running, url, path, data, last_error}; `data` is the absolute path of the data file.","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"Application directory (contains lingot.toml)"},"command":{"type":"string","enum":["start","stop","status"]}},"required":["path","command"]}},{"name":"ui_component","description":"Sheet of one or more interface components (`ui=\"...\"`): element, options, attributes Lingot sets, JavaScript module and weight, what is required, rules with their error codes, and a minimal example that passes lingot_check. Accepts the usual names of other libraries (`modal` gives `dialog`).","inputSchema":{"type":"object","properties":{"name":{"type":"string","description":"Component name, or up to 8 separated by spaces: `datatable sort paginator`"}},"required":["name"]}},{"name":"ui_class","description":"Judge Tailwind classes as lingot_check does (E0519). Returns {ok:true}, or {ok:false, refused:[{class, message, fix}]} with the closest allowed class in `fix`. A class of the application is not judged here: lingot_check accepts it once a stylesheet of `static/*.css` declares it (`.chart { ... }`).","inputSchema":{"type":"object","properties":{"class":{"type":"string","description":"One class or a whole `class` attribute: `flex gap-4 md:grid-cols-2`"},"dark":{"type":"boolean","description":"`[ui] dark = \"auto\"` (the default): `dark:` allowed. Default true."}},"required":["class"]}},{"name":"ui_icon","description":"Check icon names (`<svg ui=\"icon heart\">`) as lingot_check does (E0517). Returns {ok:true}, or {ok:false, unknown:[{icon, fix}]} with the closest name in `fix`.","inputSchema":{"type":"object","properties":{"name":{"type":"string","description":"One name or several separated by spaces: `heart trash comment`"}},"required":["name"]}}]"#;

impl Server {
    pub fn new(log_dir: Option<std::path::PathBuf>) -> Server {
        Server {
            dev: None,
            log_dir,
            lang: resources::Lang::Fr,
        }
    }

    /// Le même serveur, ses ressources dans la langue `lang`.
    pub fn with_lang(mut self, lang: resources::Lang) -> Server {
        self.lang = lang;
        self
    }

    /// Ajoute une ligne au journal d'usage.
    fn log(&self, kind: &str, name: &str, extra: &str) {
        let Some(dir) = &self.log_dir else { return };
        let mut ts = String::new();
        lingot_store::value::write_text(
            &lingot_store::value::Value::Ts(lingot_store::value::now_micros()),
            lingot_store::value::ColType::Timestamp,
            &[],
            &mut ts,
        );
        let line = format!("{{\"ts\":{},\"{kind}\":{}{extra}}}\n", json_str(&ts), json_str(name));
        let _ = std::fs::create_dir_all(dir);
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("mcp-log.jsonl"))
        {
            let _ = f.write_all(line.as_bytes());
        }
    }

    fn check(&self, path: &str) -> String {
        let res = match check_dir(Path::new(path)) {
            Ok(r) => r,
            Err(e) => {
                self.log("tool", "lingot_check", ",\"codes\":[\"unreadable\"]");
                return tool_error(&format!("cannot read `{path}`: {e}"));
            }
        };
        // Modules d'extension : même enregistrement que `lingot check`, que
        // `lingot serve` contrôle (E0554).
        if let Some(p) = &res.program
            && let Err(e) = lingot_check::ext::record_lock(Path::new(path), p)
        {
            return tool_error(&format!(
                "cannot record the extension modules in `{}`: {e}",
                lingot_check::ext::LOCK_FILE
            ));
        }
        let codes: Vec<String> = res.errors.iter().map(|e| json_str(e.code)).collect();
        self.log("tool", "lingot_check", &format!(",\"codes\":[{}]", codes.join(",")));
        let mut out = lingot_syntax::diag::errors_json(&res.errors, MAX_ERRORS);
        // Banc n° 2 : une vue sans le prédicat des autres, en une ligne.
        // Rapport n° 62, m7 : une feuille de l'application qui redéfinit une
        // classe de Lingot.
        // Rapport n° 63, m7 : bornes `[extensions]` incohérentes.
        let ext_notes: Vec<String> = res.program.as_ref().map_or_else(Vec::new, |p| {
            let mut notes = report::extension_notes(p);
            notes.extend(report::unneeded_unguarded_notes(p));
            notes.extend(report::view_call_lines(p));
            notes.extend(report::unlimited_public_notes(p));
            notes.extend(report::declared_notes(p));
            notes
        });
        if let Some(p) = &res.program
            && !(p.unguarded.is_empty() && p.app_css.notes.is_empty() && ext_notes.is_empty())
            && out.ends_with('}')
        {
            let notes: Vec<String> = p
                .unguarded
                .iter()
                .map(|u| json_str(&report::unguarded_note(u)))
                .chain(p.app_css.notes.iter().map(|n| json_str(n)))
                .chain(ext_notes.iter().map(|n| json_str(n)))
                .collect();
            out.pop();
            out.push_str(&format!(",\"notes\":[{}]}}", notes.join(",")));
        }
        // Rapport n° 66 : les rôles globaux prouvés et le nombre d'actions
        // que chacun couvre.
        if let Some(p) = &res.program
            && !p.global_roles.is_empty()
            && out.ends_with('}')
        {
            let each: Vec<String> = p
                .global_roles
                .iter()
                .map(|(role, actions)| format!("{{\"role\":{},\"actions\":{}}}", json_str(role), actions.len()))
                .collect();
            out.pop();
            out.push_str(&format!(",\"global_roles\":[{}]}}", each.join(",")));
        }
        tool_result(&out, false)
    }

    /// Vérifie l'application pour un outil qui a besoin du programme.
    fn program(&self, path: &str) -> Result<lingot_check::ir::Program, String> {
        let res = check_dir(Path::new(path)).map_err(|e| tool_error(&format!("cannot read `{path}`: {e}")))?;
        let total = res.errors.len();
        res.program.ok_or_else(|| {
            tool_error(&format!(
                "the application has {total} error(s); run lingot_check and fix them first"
            ))
        })
    }

    fn dev_status(&mut self) -> String {
        let Some(dev) = &mut self.dev else {
            return "{\"running\":false,\"url\":null,\"path\":null,\"data\":null,\"last_error\":null}".into();
        };
        let exited = !matches!(dev.child.try_wait(), Ok(None));
        let last = if exited {
            // Le serveur s'est arrêté : tout ce qu'il a dit est l'erreur.
            Some(lock(&dev.pending).clone()).filter(|s| !s.trim().is_empty())
        } else {
            lock(&dev.last_error).clone()
        };
        let out = format!(
            "{{\"running\":{},\"url\":{},\"path\":{},\"data\":{},\"last_error\":{}}}",
            !exited,
            json_str(&dev.url),
            json_str(&dev.path),
            json_str(&dev.data),
            last.map_or("null".to_string(), |e| json_str(e.trim()))
        );
        if exited {
            self.dev = None;
        }
        out
    }

    fn dev_stop(&mut self) {
        if let Some(mut dev) = self.dev.take() {
            let _ = dev.child.kill();
            let _ = dev.child.wait();
        }
    }

    fn dev(&mut self, path: &str, command: &str) -> String {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| Path::new(path).to_path_buf());
        // Un seul serveur par session : `status` et `stop` sur une autre
        // application que celle servie le disent au lieu de répondre pour elle.
        if matches!(command, "status" | "stop")
            && let Some(dev) = &self.dev
            && dev.canonical != canonical
        {
            return tool_error(&format!(
                "`{path}` is not served by this session; the application served is `{}` ({}). `start` replaces it.",
                dev.path, dev.url
            ));
        }
        match command {
            "status" => tool_result(&self.dev_status(), false),
            "stop" => {
                self.dev_stop();
                tool_result(&self.dev_status(), false)
            }
            "start" => {
                self.dev_stop();
                let port = match check_dir(Path::new(path)) {
                    Ok(r) => r.program.map(|p| (p.config.port, p.config.data_path)),
                    Err(e) => return tool_error(&format!("cannot read `{path}`: {e}")),
                };
                let Some((port, data)) = port else {
                    return tool_error("the application does not pass lingot_check; fix its errors before starting it");
                };
                let exe = match std::env::current_exe() {
                    Ok(e) => e,
                    Err(e) => return tool_error(&format!("cannot find the lingot binary: {e}")),
                };
                let spawned = Command::new(exe)
                    .args(["dev", path])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .spawn();
                let mut child = match spawned {
                    Ok(c) => c,
                    Err(e) => return tool_error(&format!("cannot start `lingot dev`: {e}")),
                };
                let pending = Arc::new(Mutex::new(String::new()));
                let last_error = Arc::new(Mutex::new(None));
                if let Some(stderr) = child.stderr.take() {
                    let (pending, last_error) = (pending.clone(), last_error.clone());
                    std::thread::spawn(move || {
                        for line in std::io::BufReader::new(stderr).lines().map_while(Result::ok) {
                            if line.starts_with("lingot: reloaded") || line.starts_with("lingot: serving") {
                                lock(&pending).clear();
                                *lock(&last_error) = None;
                            } else if line.starts_with("lingot: keeping the previous version") {
                                let text = std::mem::take(&mut *lock(&pending));
                                *lock(&last_error) = Some(text);
                            } else {
                                let mut p = lock(&pending);
                                p.push_str(&line);
                                p.push('\n');
                            }
                        }
                    });
                }
                self.dev = Some(Dev {
                    child,
                    path: path.to_string(),
                    canonical,
                    data: std::path::absolute(&data)
                        .map(|p| p.display().to_string())
                        .unwrap_or(data),
                    url: format!("http://localhost:{port}"),
                    pending,
                    last_error,
                });
                // Un échec de démarrage (port pris, base incompatible) se voit aussitôt.
                std::thread::sleep(std::time::Duration::from_millis(400));
                tool_result(&self.dev_status(), false)
            }
            other => tool_error(&format!("unknown command `{other}`; use start, stop or status")),
        }
    }

    fn call_tool(&mut self, name: &str, args: Option<&Json>) -> Result<String, (i64, String)> {
        // Rapport n° 50, B8 : un argument absent et un argument du mauvais
        // type se disent différemment.
        let arg = |key: &str| -> Result<&str, (i64, String)> {
            match args.and_then(|a| a.get(key)) {
                None => Err((-32602, format!("missing argument `{key}` (a string)"))),
                Some(Json::Str(s)) => Ok(s.as_str()),
                Some(other) => Err((
                    -32602,
                    format!("argument `{key}` must be a string, not {}", json_type(other)),
                )),
            }
        };
        if let Some(a) = args
            && !matches!(a, Json::Obj(_))
        {
            return Err((-32602, format!("`arguments` must be an object, not {}", json_type(a))));
        }
        Ok(match name {
            "lingot_check" => self.check(arg("path")?),
            "lingot_explain" => {
                let (path, view) = (arg("path")?, arg("view")?);
                self.log("tool", name, "");
                match self.program(path) {
                    Err(e) => e,
                    Ok(p) => match report::explain(&p, view) {
                        Some(e) => tool_result(&report::explain_json(&e), false),
                        None => {
                            let names: Vec<&str> = p.views.iter().map(|v| v.name.as_str()).collect();
                            tool_error(&format!("unknown view `{view}`; views: {}", names.join(", ")))
                        }
                    },
                }
            }
            "lingot_access" => {
                let path = arg("path")?;
                self.log("tool", name, "");
                match self.program(path) {
                    Err(e) => e,
                    Ok(p) => tool_result(&format!("{{\"entries\":{}}}", report::access_json(&p)), false),
                }
            }
            "lingot_dev" => {
                let (path, command) = (arg("path")?, arg("command")?);
                self.log("tool", name, &format!(",\"command\":{}", json_str(command)));
                self.dev(path, command)
            }
            "ui_component" => {
                let names = arg("name")?;
                self.log(
                    "tool",
                    name,
                    &format!(",\"name\":{}", json_str(&lingot_ui::shown(names))),
                );
                match ui::component_tool_in(self.lang, names) {
                    Ok(text) => tool_result(&text, false),
                    Err(e) => tool_error(&e),
                }
            }
            "ui_class" => {
                let class = arg("class")?;
                // Rapport n° 50, B8 : `"false"`, `0` ou `null` ne valent pas
                // `false` ; ils étaient lus comme `true`.
                let dark = match args.and_then(|a| a.get("dark")) {
                    None => true,
                    Some(Json::Bool(b)) => *b,
                    Some(other) => {
                        return Err((
                            -32602,
                            format!(
                                "argument `dark` must be a boolean (true or false), not {}",
                                json_type(other)
                            ),
                        ));
                    }
                };
                self.log("tool", name, "");
                match ui::class_tool(class, dark) {
                    Ok(text) => tool_result(&text, false),
                    Err(e) => tool_error(&e),
                }
            }
            "ui_icon" => {
                let names = arg("name")?;
                self.log("tool", name, "");
                match ui::icon_tool(names) {
                    Ok(text) => tool_result(&text, false),
                    Err(e) => tool_error(&e),
                }
            }
            other => return Err((-32602, format!("Unknown tool: {}", lingot_ui::shown(other)))),
        })
    }

    /// Traite un message. `None` : rien à répondre (notification).
    pub fn handle(&mut self, line: &str) -> Option<String> {
        let Some(msg) = json::parse(line.as_bytes()) else {
            return Some(
                "{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32700,\"message\":\"Parse error\"}}".into(),
            );
        };
        // Les lots ne font pas partie de MCP : un tableau est refusé, pas ignoré.
        if line.trim_start().starts_with('[') {
            return Some(
                "{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32600,\"message\":\"Invalid Request: batches are not supported, send one request per line\"}}".into(),
            );
        }
        let invalid = |why: &str| {
            Some(format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{{\"code\":-32600,\"message\":{}}}}}",
                json_str(&format!("Invalid Request: {why}"))
            ))
        };
        if !matches!(msg, Json::Obj(_)) {
            return invalid("a request is a JSON object");
        }
        // Rapport n° 50, B13 : JSON-RPC limite `id` à une chaîne, un nombre
        // ou `null`.
        if let Some(Json::Obj(_) | Json::Arr(_) | Json::Bool(_)) = msg.get("id") {
            return invalid("`id` must be a string, a number or null");
        }
        let id = msg.get("id").map(to_string);
        let method = msg.get("method").and_then(Json::as_str).unwrap_or("");
        let params = msg.get("params");
        // Une notification n'attend pas de réponse.
        let id = id?;
        let error = |code: i64, message: &str, data: &str| {
            Some(format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"error\":{{\"code\":{code},\"message\":{}{data}}}}}",
                json_str(message)
            ))
        };
        // Version demandée par une requête sans état.
        let requested = params
            .and_then(|p| p.get("_meta"))
            .and_then(|m| m.get(VERSION_KEY))
            .and_then(Json::as_str);
        if let Some(v) = requested
            && !MODERN.contains(&v)
            && !LEGACY.contains(&v)
        {
            let supported: Vec<String> = MODERN.iter().chain(LEGACY).map(|s| json_str(s)).collect();
            return error(
                -32022,
                "Unsupported protocol version",
                &format!(
                    ",\"data\":{{\"supported\":[{}],\"requested\":{}}}",
                    supported.join(","),
                    json_str(v)
                ),
            );
        }
        let cache = "\"ttlMs\":3600000,\"cacheScope\":\"public\"";
        let result = match method {
            "initialize" => {
                let asked = params
                    .and_then(|p| p.get("protocolVersion"))
                    .and_then(Json::as_str)
                    .unwrap_or("");
                let version = if LEGACY.contains(&asked) { asked } else { LEGACY[0] };
                format!(
                    "{{\"protocolVersion\":{},\"capabilities\":{{\"resources\":{{}},\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"lingot\",\"version\":\"0.0.1\"}},\"instructions\":{}}}",
                    json_str(version),
                    json_str(INSTRUCTIONS)
                )
            }
            "server/discover" => {
                let versions: Vec<String> = MODERN.iter().chain(LEGACY).map(|s| json_str(s)).collect();
                format!(
                    "{{\"resultType\":\"complete\",\"supportedVersions\":[{}],\"capabilities\":{{\"resources\":{{}},\"tools\":{{}}}},\"_meta\":{{{SERVER_INFO}}},\"instructions\":{},{cache}}}",
                    versions.join(","),
                    json_str(INSTRUCTIONS)
                )
            }
            "ping" => "{}".to_string(),
            "resources/list" => {
                let items: Vec<String> = resources::fixed_in(self.lang)
                    .iter()
                    .map(|r| {
                        format!(
                            "{{\"uri\":{},\"name\":{},\"description\":{},\"mimeType\":\"text/markdown\"}}",
                            json_str(&r.uri),
                            json_str(r.name),
                            json_str(r.description)
                        )
                    })
                    .collect();
                format!(
                    "{{\"resultType\":\"complete\",\"resources\":[{}],{cache}}}",
                    items.join(",")
                )
            }
            "resources/templates/list" => {
                let items: Vec<String> = resources::templates_in(self.lang)
                    .iter()
                    .map(|(uri, name, description)| {
                        format!(
                            "{{\"uriTemplate\":{},\"name\":{},\"description\":{},\"mimeType\":\"text/markdown\"}}",
                            json_str(uri),
                            json_str(name),
                            json_str(description)
                        )
                    })
                    .collect();
                format!(
                    "{{\"resultType\":\"complete\",\"resourceTemplates\":[{}],{cache}}}",
                    items.join(",")
                )
            }
            "resources/read" => {
                let uri = match params.and_then(|p| p.get("uri")) {
                    Some(Json::Str(s)) => s.as_str(),
                    None => return error(-32602, "missing `uri`: the resource to read, a string", ""),
                    Some(other) => {
                        return error(-32602, &format!("`uri` must be a string, not {}", json_type(other)), "");
                    }
                };
                // Rapport n° 50, B3 : l'URI renvoyée en écho est tronquée, et
                // une URI démesurée n'est pas cherchée.
                self.log("resource", &lingot_ui::shown(uri), "");
                let found = if uri.len() > MAX_URI {
                    None
                } else {
                    resources::read_in(self.lang, uri)
                };
                match found {
                    Some(text) => format!(
                        "{{\"resultType\":\"complete\",\"contents\":[{{\"uri\":{},\"mimeType\":\"text/markdown\",\"text\":{}}}],{cache}}}",
                        json_str(uri),
                        json_str(&text)
                    ),
                    None => {
                        return error(
                            -32602,
                            "Resource not found",
                            &format!(",\"data\":{{\"uri\":{}}}", json_str(&lingot_ui::shown(uri))),
                        );
                    }
                }
            }
            "tools/list" => format!("{{\"resultType\":\"complete\",\"tools\":{TOOLS},{cache}}}"),
            "tools/call" => {
                let name = match params.and_then(|p| p.get("name")) {
                    Some(Json::Str(s)) => s.as_str(),
                    None => return error(-32602, "missing `name`: the tool to call, a string", ""),
                    Some(other) => {
                        return error(
                            -32602,
                            &format!("`name` must be a string, not {}", json_type(other)),
                            "",
                        );
                    }
                };
                match self.call_tool(name, params.and_then(|p| p.get("arguments"))) {
                    Ok(r) => r,
                    Err((code, message)) => return error(code, &message, ""),
                }
            }
            other => {
                return error(-32601, &format!("Method not found: {}", lingot_ui::shown(other)), "");
            }
        };
        Some(format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{result}}}"))
    }

    /// Boucle du serveur : jusqu'à la fermeture de l'entrée.
    ///
    /// Rapport n° 50, B1 : la boucle lit des octets, non des lignes UTF-8
    /// (`lines()` s'arrêtait sans rien dire au premier octet invalide). Une
    /// ligne qui n'est pas de l'UTF-8 valide reçoit `-32700` et la session
    /// continue ; une ligne de plus de `MAX_LINE` octets est lue jusqu'à sa
    /// fin sans être gardée et reçoit `-32700` ; un `\r` final (CRLF) et une
    /// dernière ligne sans `\n` sont acceptés. Seules la fin de l'entrée et
    /// une erreur de lecture ou d'écriture arrêtent la boucle.
    pub fn serve(&mut self, input: impl Read, mut output: impl Write) {
        let mut reader = std::io::BufReader::new(input);
        let mut buf: Vec<u8> = Vec::new();
        while let Ok(Some(line)) = read_line(&mut reader, &mut buf) {
            let reply = match line {
                Line::TooLong => Some(parse_error(&format!("the line is longer than {MAX_LINE} bytes"))),
                Line::Read => {
                    let bytes = buf.strip_suffix(b"\r").unwrap_or(&buf);
                    match std::str::from_utf8(bytes) {
                        Ok(text) if text.trim().is_empty() => None,
                        Ok(text) => self.handle(text),
                        Err(e) => Some(parse_error(&format!(
                            "the line is not valid UTF-8 (byte {})",
                            e.valid_up_to() + 1
                        ))),
                    }
                }
            };
            if let Some(reply) = reply
                && writeln!(output, "{reply}").and_then(|_| output.flush()).is_err()
            {
                break;
            }
        }
        self.dev_stop();
    }
}

/// Taille maximale d'un message, en octets : aucun outil ne prend plus
/// qu'un chemin ou quelques noms.
pub const MAX_LINE: usize = 1 << 20;

/// Erreur JSON-RPC de lecture, sans `id` (il n'a pas pu être lu).
fn parse_error(detail: &str) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{{\"code\":-32700,\"message\":{}}}}}",
        json_str(&format!("Parse error: {detail}"))
    )
}

enum Line {
    /// La ligne est dans le tampon, sans son `\n`.
    Read,
    /// Ligne trop longue, lue jusqu'à sa fin et jetée.
    TooLong,
}

/// Lit une ligne d'octets dans `buf`, sans son `\n`, en gardant au plus
/// `MAX_LINE` octets. `Ok(None)` : fin de l'entrée sans octet lu.
fn read_line(reader: &mut impl BufRead, buf: &mut Vec<u8>) -> std::io::Result<Option<Line>> {
    buf.clear();
    let mut too_long = false;
    let mut any = false;
    loop {
        let chunk = match reader.fill_buf() {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let kind = |too_long| if too_long { Line::TooLong } else { Line::Read };
        if chunk.is_empty() {
            // Fin de l'entrée : une dernière ligne sans `\n` compte.
            return Ok(any.then(|| kind(too_long)));
        }
        any = true;
        let newline = chunk.iter().position(|&b| b == b'\n');
        let take = newline.unwrap_or(chunk.len());
        if !too_long {
            if buf.len() + take > MAX_LINE {
                too_long = true;
                buf.clear();
                buf.shrink_to(4096);
            } else {
                buf.extend_from_slice(&chunk[..take]);
            }
        }
        reader.consume(newline.map_or(take, |i| i + 1));
        if newline.is_some() {
            return Ok(Some(kind(too_long)));
        }
    }
}

/// Commande `lingot mcp`. Le journal d'usage va dans `.lingot/` du
/// répertoire courant.
pub fn run(lang: resources::Lang) {
    let mut server = Server::new(Some(".lingot".into())).with_lang(lang);
    server.serve(std::io::stdin().lock(), std::io::stdout().lock());
}

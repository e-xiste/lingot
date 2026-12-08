//! Lecture de `lingot.toml` : un sous-ensemble de TOML suffit (sections,
//! chaînes, entiers), lu à la main.

use crate::ir::{API_ERROR_CODES, Config, Operator};
use lingot_syntax::{Diagnostic, Span};

const FILE: &str = "lingot.toml";

pub fn parse(src: Option<&str>, file: u32, errs: &mut Vec<Diagnostic>) -> Option<Config> {
    let example = "create `lingot.toml` with: name = \"app\", [server] port = 8080, [auth] login_page = \"/login\" and password_min_length = 8, [data] path = \"data/app.redb\"";
    let Some(src) = src else {
        errs.push(Diagnostic::new(
            "E0130",
            FILE,
            Span::new(file, 1, 1),
            "`lingot.toml` is missing",
            example,
        ));
        return None;
    };
    let mut cfg = Config {
        name: String::new(),
        port: 8080,
        login_page: "/login".into(),
        password_min_length: crate::ir::DEFAULT_PASSWORD_MIN_LENGTH,
        data_path: String::new(),
        backup_dir: String::new(),
        timezone: "UTC".into(),
        proxies: 0,
        login_attempts_per_minute: crate::ir::DEFAULT_LOGIN_ATTEMPTS_PER_MINUTE,
        signups_per_minute: crate::ir::DEFAULT_SIGNUPS_PER_MINUTE,
        operator: None,
        max_file_bytes: crate::ir::UPLOAD_DEFAULT_BYTES,
        max_request_bytes: crate::ir::REQUEST_DEFAULT_BYTES,
        max_rows_read: crate::ir::DEFAULT_MAX_ROWS_READ,
        api_errors: Vec::new(),
        effects_concurrency: crate::ir::EFFECTS_CONCURRENCY_DEFAULT,
        effects_timeout_seconds: crate::ir::EFFECTS_TIMEOUT_DEFAULT,
        monitor_alerts: None,
    };
    // `[monitor.alerts]` : (ligne de la section, webhook, secret, seuils).
    let mut alerts_line: Option<usize> = None;
    let mut alerts = AlertKeys::default();
    // `[operator]` : les deux clés ou aucune. (valeur, ligne)
    let mut token_env: Option<String> = None;
    let mut op_header: Option<String> = None;
    let mut op_line: Option<usize> = None;
    // Ligne de `[data] backup_dir`, contrôlé contre `path` à la fin.
    let mut backup_line: Option<usize> = None;
    let mut section = String::new();
    let mut ok = true;
    let mut fail = |line: usize, msg: String, fix: &str| {
        errs.push(Diagnostic::new(
            "E0130",
            FILE,
            Span::new(file, line as u32 + 1, 1),
            msg,
            fix,
        ));
    };
    for (ln, raw) in src.lines().enumerate() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(sec) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = sec.trim().to_string();
            if section == "operator" {
                op_line.get_or_insert(ln);
            }
            if section == "monitor.alerts" {
                alerts_line.get_or_insert(ln);
            }
            if !matches!(
                section.as_str(),
                "server" | "auth" | "data" | "operator" | "uploads" | "effects" | "api.errors" | "monitor.alerts"
            ) {
                fail(
                    ln,
                    format!("unknown section `[{section}]`"),
                    if section == "api" {
                        "the only section of the API is `[api.errors]`, with one `server_code = \"new_name\"` per line"
                    } else if section == "monitor" {
                        "the monitor needs no configuration; its only section is `[monitor.alerts]`, with `webhook = \"https://...\"` and at least one threshold"
                    } else {
                        "sections are `[server]`, `[auth]`, `[data]`, `[operator]`, `[uploads]`, `[effects]`, `[api.errors]` and `[monitor.alerts]`"
                    },
                );
                ok = false;
            }
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            fail(ln, format!("cannot read line `{line}`"), "write `key = value`");
            ok = false;
            continue;
        };
        let (key, val) = (key.trim(), val.trim());
        let as_str = |v: &str| {
            v.strip_prefix('"')
                .and_then(|x| x.strip_suffix('"'))
                .map(|x| x.to_string())
        };
        // `[api.errors]` : chaque clé est un code du serveur, sa valeur le
        // nom rendu à sa place dans les réponses JSON.
        if section == "api.errors" {
            let name = as_str(val).filter(|s| {
                (1..=40).contains(&s.len())
                    && s.starts_with(|c: char| c.is_ascii_lowercase())
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            });
            if !API_ERROR_CODES.contains(&key) {
                fail(
                    ln,
                    format!("`{key}` is not an error code of the server"),
                    &format!(
                        "`[api.errors]` renames only the codes that Lingot produces: {}; the code of a `check` is renamed in the source",
                        API_ERROR_CODES.join(", ")
                    ),
                );
                ok = false;
            } else if cfg.api_errors.iter().any(|(k, _)| k == key) {
                fail(
                    ln,
                    format!("error code `{key}` is renamed twice"),
                    &format!("keep one line `{key} = \"...\"` in `[api.errors]`"),
                );
                ok = false;
            } else if let Some(name) = name {
                cfg.api_errors.push((key.to_string(), name));
            } else {
                fail(
                    ln,
                    format!("the new name of error code `{key}` must be a quoted lowercase identifier"),
                    &format!(
                        "write `{key} = \"invalid\"`: a lowercase letter, then lowercase letters, digits or `_`, 40 characters at most"
                    ),
                );
                ok = false;
            }
            continue;
        }
        let full = if section.is_empty() {
            key.to_string()
        } else {
            format!("{section}.{key}")
        };
        match full.as_str() {
            "name" => match as_str(val) {
                Some(s)
                    if !s.is_empty()
                        && s.bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-') =>
                {
                    cfg.name = s
                }
                _ => {
                    fail(
                        ln,
                        "`name` must be a quoted lowercase identifier".into(),
                        "write `name = \"my-app\"`",
                    );
                    ok = false;
                }
            },
            "server.port" => match val.parse::<u16>() {
                Ok(p) if p > 0 => cfg.port = p,
                _ => {
                    fail(
                        ln,
                        "`port` must be a number between 1 and 65535".into(),
                        "write `port = 8080`",
                    );
                    ok = false;
                }
            },
            "server.timezone" => match as_str(val).map(|s| lingot_store::tz::Tz::load(&s).map(|_| s)) {
                Some(Ok(s)) => cfg.timezone = s,
                Some(Err(e)) => {
                    fail(
                        ln,
                        e,
                        "write an IANA name such as `timezone = \"Europe/Paris\"`, or remove the key for UTC",
                    );
                    ok = false;
                }
                None => {
                    fail(
                        ln,
                        "`timezone` must be a quoted IANA name".into(),
                        "write `timezone = \"Europe/Paris\"`",
                    );
                    ok = false;
                }
            },
            "server.proxies" => match val.parse::<usize>() {
                Ok(n) if n <= 4 => cfg.proxies = n,
                _ => {
                    fail(
                        ln,
                        "`proxies` must be a number between 0 and 4".into(),
                        "write `proxies = 1` when one reverse proxy sits in front of Lingot, or remove the key",
                    );
                    ok = false;
                }
            },
            "server.max_rows_read" => match val.parse::<u64>() {
                Ok(n) if (1_000..=100_000_000).contains(&n) => cfg.max_rows_read = n,
                _ => {
                    fail(
                        ln,
                        "`max_rows_read` must be a number of rows between 1000 and 100000000".into(),
                        "write `max_rows_read = 200000` (the default): a view or an action that reads more rows stops with the code `too_costly`",
                    );
                    ok = false;
                }
            },
            "auth.login_attempts_per_minute" => match val.parse::<u32>() {
                Ok(n) if (1..=1000).contains(&n) => cfg.login_attempts_per_minute = n,
                _ => {
                    fail(
                        ln,
                        "`login_attempts_per_minute` must be a number between 1 and 1000".into(),
                        "write `login_attempts_per_minute = 10`",
                    );
                    ok = false;
                }
            },
            "auth.signups_per_minute" => match val.parse::<u32>() {
                Ok(n) if (1..=1000).contains(&n) => cfg.signups_per_minute = n,
                _ => {
                    fail(
                        ln,
                        "`signups_per_minute` must be a number between 1 and 1000".into(),
                        "write `signups_per_minute = 10`",
                    );
                    ok = false;
                }
            },
            "auth.login_page" => match as_str(val) {
                Some(s) if s.starts_with('/') => cfg.login_page = s,
                _ => {
                    fail(
                        ln,
                        "`login_page` must be a quoted path".into(),
                        "write `login_page = \"/login\"`",
                    );
                    ok = false;
                }
            },
            "auth.password_min_length" => match val.parse::<usize>() {
                Ok(n) if (1..=128).contains(&n) => cfg.password_min_length = n,
                _ => {
                    fail(
                        ln,
                        "`password_min_length` must be a number between 1 and 128".into(),
                        "write `password_min_length = 8`",
                    );
                    ok = false;
                }
            },
            "data.path" => match as_str(val) {
                Some(s) if !s.is_empty() => cfg.data_path = s,
                _ => {
                    fail(
                        ln,
                        "`path` must be a quoted file path".into(),
                        "write `path = \"data/app.redb\"`",
                    );
                    ok = false;
                }
            },
            // Un chemin choisi par l'opérateur dans la configuration, jamais
            // par une requête.
            "data.backup_dir" => match as_str(val) {
                Some(s) if !s.is_empty() && !s.contains('\0') => {
                    cfg.backup_dir = s;
                    backup_line = Some(ln);
                }
                _ => {
                    fail(
                        ln,
                        "`backup_dir` must be a quoted folder path".into(),
                        "write `backup_dir = \"data/backups\"`: the folder where the server writes the backups the operator asks for, relative to the folder the server runs from",
                    );
                    ok = false;
                }
            },
            "uploads.max_file_bytes" => match val.parse::<usize>() {
                Ok(n) if (1..=crate::ir::UPLOAD_LIMIT_BYTES).contains(&n) => cfg.max_file_bytes = n,
                _ => {
                    fail(
                        ln,
                        format!(
                            "`max_file_bytes` must be a number of bytes between 1 and {}",
                            crate::ir::UPLOAD_LIMIT_BYTES
                        ),
                        "write `max_file_bytes = 2097152` (2 MiB, the default), without quotes or unit",
                    );
                    ok = false;
                }
            },
            "uploads.max_request_bytes" => match val.parse::<usize>() {
                Ok(n) if (crate::ir::REQUEST_MIN_BYTES..=crate::ir::REQUEST_LIMIT_BYTES).contains(&n) => {
                    cfg.max_request_bytes = n
                }
                _ => {
                    fail(
                        ln,
                        format!(
                            "`max_request_bytes` must be a number of bytes between {} and {}",
                            crate::ir::REQUEST_MIN_BYTES,
                            crate::ir::REQUEST_LIMIT_BYTES
                        ),
                        "write `max_request_bytes = 33554432` (32 MiB, the default), without quotes or unit: the largest body of a form with a file that is read, then dropped, to answer `file_too_large`; above it, 413",
                    );
                    ok = false;
                }
            },
            "effects.concurrency" => match val.parse::<usize>() {
                Ok(n) if (1..=crate::ir::EFFECTS_CONCURRENCY_MAX).contains(&n) => cfg.effects_concurrency = n,
                _ => {
                    fail(
                        ln,
                        format!(
                            "`concurrency` must be a number between 1 and {}",
                            crate::ir::EFFECTS_CONCURRENCY_MAX
                        ),
                        "write `concurrency = 8` (the default): the number of outgoing calls in flight at once",
                    );
                    ok = false;
                }
            },
            "effects.timeout_seconds" => match val.parse::<u64>() {
                Ok(n) if (1..=crate::ir::EFFECTS_TIMEOUT_MAX).contains(&n) => cfg.effects_timeout_seconds = n,
                _ => {
                    fail(
                        ln,
                        format!(
                            "`timeout_seconds` must be a number of seconds between 1 and {}",
                            crate::ir::EFFECTS_TIMEOUT_MAX
                        ),
                        "write `timeout_seconds = 10` (the default): the time one outgoing call may take, connection and answer included",
                    );
                    ok = false;
                }
            },
            "operator.token_env" => match as_str(val) {
                Some(s)
                    if s.starts_with(|c: char| c.is_ascii_uppercase())
                        && s.bytes()
                            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') =>
                {
                    token_env = Some(s)
                }
                _ => {
                    fail(
                        ln,
                        "`token_env` must be the quoted name of an environment variable: uppercase letters, digits and `_`, starting with a letter".into(),
                        "write `token_env = \"OPERATOR_TOKEN\"`: the name of the variable, never the secret itself",
                    );
                    ok = false;
                }
            },
            "operator.header" => match as_str(val) {
                Some(s)
                    if s.len() > 2
                        && s.len() <= 64
                        && s[..2].eq_ignore_ascii_case("x-")
                        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') =>
                {
                    op_header = Some(s.to_ascii_lowercase())
                }
                _ => {
                    fail(
                        ln,
                        "`header` must be a quoted HTTP header name starting with `X-` (letters, digits and `-`)"
                            .into(),
                        "write `header = \"X-Operator-Token\"`",
                    );
                    ok = false;
                }
            },
            "monitor.alerts.webhook" => match as_str(val).map(|u| (crate::effects::parse_url(&u, &[]), u)) {
                Some((Ok(url), raw)) => {
                    let path: String = url
                        .path
                        .iter()
                        .map(|s| match s {
                            crate::ir::EffectSeg::Lit(l) => l.as_str(),
                            crate::ir::EffectSeg::Param(_) => "",
                        })
                        .collect();
                    alerts.webhook = Some((raw, url.https, url.host, url.port, path));
                }
                Some((Err((msg, _)), _)) => {
                    fail(
                        ln,
                        format!("`webhook`: {}", msg.replace("effect URL", "URL")),
                        "write `webhook = \"https://hooks.example.com/lingot\"`: `https://`, a host, an optional port and a fixed path, without `{param}`, query string or fragment (`http://` only for `localhost`)",
                    );
                    ok = false;
                }
                None => {
                    fail(
                        ln,
                        "`webhook` must be a quoted URL".into(),
                        "write `webhook = \"https://hooks.example.com/lingot\"`",
                    );
                    ok = false;
                }
            },
            "monitor.alerts.secret" => match as_str(val) {
                Some(s)
                    if s.starts_with(|c: char| c.is_ascii_uppercase())
                        && s.len() <= 64
                        && s.bytes()
                            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') =>
                {
                    alerts.secret = Some(s)
                }
                _ => {
                    fail(
                        ln,
                        "`secret` must be the quoted name of a secret: uppercase letters, digits and `_`, starting with a letter".into(),
                        "write `secret = \"ALERTS\"` and set `LINGOT_SECRET_ALERTS` in the environment: it is sent as `Authorization: Bearer <value>`",
                    );
                    ok = false;
                }
            },
            "monitor.alerts.error_rate_percent" => match val.parse::<u32>() {
                Ok(n) if (1..=100).contains(&n) => alerts.error_rate = Some(n),
                _ => {
                    fail(
                        ln,
                        "`error_rate_percent` must be a number between 1 and 100".into(),
                        "write `error_rate_percent = 5`: alert when more than 5 % of the requests of the last 5 minutes answered 5xx",
                    );
                    ok = false;
                }
            },
            "monitor.alerts.p95_ms" => match val.parse::<u64>() {
                Ok(n) if (1..=600_000).contains(&n) => alerts.p95_ms = Some(n),
                _ => {
                    fail(
                        ln,
                        "`p95_ms` must be a number of milliseconds between 1 and 600000".into(),
                        "write `p95_ms = 500`: alert when a route's p95 latency stays above 500 ms for 3 minutes",
                    );
                    ok = false;
                }
            },
            "monitor.alerts.jobs_pending" => match val.parse::<u64>() {
                Ok(n) if (1..=10_000_000).contains(&n) => alerts.jobs_pending = Some(n),
                _ => {
                    fail(
                        ln,
                        "`jobs_pending` must be a number between 1 and 10000000".into(),
                        "write `jobs_pending = 1000`: alert when more than 1000 outgoing calls and batch jobs wait",
                    );
                    ok = false;
                }
            },
            _ => {
                fail(
                    ln,
                    format!("unknown key `{full}`"),
                    "keys are `name`, `[server] port`, `[server] timezone`, `[server] proxies`, `[server] max_rows_read`, `[auth] login_page`, `[auth] password_min_length`, `[auth] login_attempts_per_minute`, `[auth] signups_per_minute`, `[data] path`, `[data] backup_dir`, `[operator] token_env`, `[operator] header`, `[uploads] max_file_bytes`, `[uploads] max_request_bytes`, `[effects] concurrency`, `[effects] timeout_seconds`, `[monitor.alerts] webhook`, `secret`, `error_rate_percent`, `p95_ms`, `jobs_pending`, and the section `[api.errors]`",
                );
                ok = false;
            }
        }
    }
    if cfg.name.is_empty() && ok {
        errs.push(Diagnostic::new(
            "E0130",
            FILE,
            Span::new(file, 1, 1),
            "`name` is missing",
            "add `name = \"my-app\"` at the top of lingot.toml",
        ));
        ok = false;
    }
    match (token_env, op_header) {
        (Some(token_env), Some(header)) => cfg.operator = Some(Operator { token_env, header }),
        (None, None) if op_line.is_none() => {}
        // Une clé fautive a déjà son erreur.
        _ if !ok => {}
        (env, _) => {
            let missing = if env.is_none() { "token_env" } else { "header" };
            errs.push(Diagnostic::new(
                "E0130",
                FILE,
                Span::new(file, op_line.unwrap_or(0) as u32 + 1, 1),
                format!("section `[operator]` has no `{missing}`"),
                "give both keys or remove the section: `[operator]`, `token_env = \"OPERATOR_TOKEN\"`, `header = \"X-Operator-Token\"`",
            ));
            ok = false;
        }
    }
    if let Some(ln) = alerts_line {
        let thresholds = alerts.error_rate.is_some() || alerts.p95_ms.is_some() || alerts.jobs_pending.is_some();
        match alerts.webhook.take() {
            Some((webhook, https, host, port, path)) if thresholds => {
                cfg.monitor_alerts = Some(crate::ir::MonitorAlerts {
                    webhook,
                    https,
                    host,
                    port,
                    path,
                    secret: alerts.secret.take(),
                    error_rate_percent: alerts.error_rate,
                    p95_ms: alerts.p95_ms,
                    jobs_pending: alerts.jobs_pending,
                })
            }
            // Une clé fautive a déjà son erreur.
            _ if !ok => {}
            webhook => {
                errs.push(Diagnostic::new(
                    "E0130",
                    FILE,
                    Span::new(file, ln as u32 + 1, 1),
                    if webhook.is_none() {
                        "section `[monitor.alerts]` has no `webhook`".to_string()
                    } else {
                        "section `[monitor.alerts]` has no threshold".to_string()
                    },
                    "give `webhook = \"https://...\"` and at least one of `error_rate_percent`, `p95_ms`, `jobs_pending`, or remove the section (the monitor itself needs no configuration)",
                ));
                ok = false;
            }
        }
    }
    if cfg.data_path.is_empty() {
        cfg.data_path = format!("data/{}.redb", cfg.name);
    }
    if cfg.backup_dir.is_empty() {
        cfg.backup_dir = match std::path::Path::new(&cfg.data_path).parent() {
            Some(dir) if !dir.as_os_str().is_empty() => format!("{}/backups", dir.display()),
            _ => "backups".into(),
        };
    }
    if let Some(ln) = backup_line
        && let Some(why) = misplaced_backups(&cfg.backup_dir, &cfg.data_path)
    {
        errs.push(Diagnostic::new(
            "E0130",
            FILE,
            Span::new(file, ln as u32 + 1, 1),
            format!("`backup_dir` is {why}"),
            "give a folder of its own, next to the data file: `backup_dir = \"data/backups\"`",
        ));
        ok = false;
    }
    ok.then_some(cfg)
}

/// Clés lues de `[monitor.alerts]`, contrôlées ensemble à la fin.
#[derive(Default)]
struct AlertKeys {
    /// (URL écrite, https, hôte, port, chemin).
    webhook: Option<(String, bool, String, u16, String)>,
    secret: Option<String>,
    error_rate: Option<u32>,
    p95_ms: Option<u64>,
    jobs_pending: Option<u64>,
}

/// Forme lexicale d'un chemin : sans `.`, sans `/` final, `..` résolus
/// quand ils le peuvent ; vide pour le dossier courant.
fn lexical(path: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let root = path.starts_with('/');
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if out.last().is_some_and(|p| p != "..") => {
                out.pop();
            }
            ".." if root => {}
            p => out.push(p.to_string()),
        }
    }
    if root {
        out.insert(0, "/".into());
    }
    out
}

/// `backup_dir` à une place qui n'est pas la sienne : la racine, le dossier
/// du fichier de données (les sauvegardes s'y mêleraient à la base et à sa
/// socket), le fichier de données lui-même. Rend ce qu'il est alors.
fn misplaced_backups(backup_dir: &str, data_path: &str) -> Option<&'static str> {
    let dir = lexical(backup_dir);
    let data = lexical(data_path);
    if dir == ["/"] {
        Some("the root folder `/`")
    } else if dir == data {
        Some("the data file itself")
    } else if !data.is_empty() && dir == data[..data.len() - 1] {
        Some("the folder of the data file")
    } else {
        None
    }
}

fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    for (i, ch) in line.char_indices() {
        match ch {
            '"' => in_str = !in_str,
            '#' if !in_str => return &line[..i],
            _ => {}
        }
    }
    line
}

//! Lecture de `lingot.toml` : un sous-ensemble de TOML suffit (sections,
//! chaînes, entiers), lu à la main.

use crate::ir::{API_ERROR_CODES, Config, OIDC_PROVIDERS_MAX, OidcProvider, Operator, UiConfig, parse_http_url};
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
        language: crate::language::UNDECLARED,
        name: String::new(),
        port: 8080,
        login_page: "/login".into(),
        login_page_set: false,
        password_min_length: crate::ir::DEFAULT_PASSWORD_MIN_LENGTH,
        import_reduced_cost: false,
        data_path: String::new(),
        backup_dir: String::new(),
        timezone: "UTC".into(),
        proxies: 0,
        login_attempts_per_minute: crate::ir::DEFAULT_LOGIN_ATTEMPTS_PER_MINUTE,
        signups_per_minute: crate::ir::DEFAULT_SIGNUPS_PER_MINUTE,
        session_days: crate::ir::DEFAULT_SESSION_DAYS,
        ext_budgets_per_minute: crate::ir::DEFAULT_EXT_BUDGETS_PER_MINUTE,
        ext: crate::ir::ExtBounds::default(),
        operator: None,
        max_file_bytes: crate::ir::UPLOAD_DEFAULT_BYTES,
        max_request_bytes: crate::ir::REQUEST_DEFAULT_BYTES,
        max_image_input_bytes: crate::ir::IMAGE_INPUT_DEFAULT_BYTES,
        max_rows_read: crate::ir::DEFAULT_MAX_ROWS_READ,
        max_view_rows: crate::ir::DEFAULT_MAX_VIEW_ROWS,
        max_exec_ms: crate::ir::DEFAULT_MAX_EXEC_MS,
        max_action_ms: crate::ir::DEFAULT_MAX_ACTION_MS,
        max_export_rows: crate::ir::DEFAULT_MAX_EXPORT_ROWS,
        max_exports: crate::ir::DEFAULT_MAX_EXPORTS,
        max_exports_per_client: crate::ir::DEFAULT_MAX_EXPORTS_PER_CLIENT,
        api_errors: Vec::new(),
        effects_concurrency: crate::ir::EFFECTS_CONCURRENCY_DEFAULT,
        effects_timeout_seconds: crate::ir::EFFECTS_TIMEOUT_DEFAULT,
        monitor_alerts: None,
        oidc: Vec::new(),
        languages: Vec::new(),
        lang_path: false,
        ui: None,
        client: None,
        map: None,
        seo: None,
        tls: None,
        storage: crate::ir::StorageConfig::default(),
    };
    // `[client]` et `[map]` (10 décembre 2026) : lignes des sections et
    // clés lues, contrôlées à la fin.
    let mut client_line: Option<usize> = None;
    let mut client = crate::ir::ClientConfig::default();
    let mut map_line: Option<usize> = None;
    let mut map_tiles: Option<(String, String)> = None;
    let mut map_attribution: Option<String> = None;
    // `[storage]` (10 décembre 2026) : les clés et leur ligne, contrôlées
    // ensemble à la fin.
    let mut storage = StorageKeys::default();
    // `[monitor.alerts]` : (ligne de la section, webhook, secret, seuils).
    let mut alerts_line: Option<usize> = None;
    let mut alerts = AlertKeys::default();
    // Sections `[oidc.<nom>]`, contrôlées à la fin : (fournisseur, ligne).
    let mut oidc: Vec<(OidcProvider, usize)> = Vec::new();
    // `[operator]` : les deux clés ou aucune. (valeur, ligne)
    let mut token_env: Option<String> = None;
    let mut op_header: Option<String> = None;
    let mut op_line: Option<usize> = None;
    // Ligne de `[data] backup_dir`, contrôlé contre `path` à la fin.
    let mut backup_line: Option<usize> = None;
    // `[seo]` et `[i18n]` (9 décembre 2026) : lignes des sections, et
    // `origin`, `sitemap`, contrôlés à la fin.
    let mut seo_line: Option<usize> = None;
    let mut i18n_line: Option<usize> = None;
    let mut seo_origin: Option<String> = None;
    let mut seo_sitemap = false;
    // TLS natif (9 décembre 2026) : les clés et leur ligne, contrôlées
    // ensemble à la fin.
    let mut tls = TlsKeys::default();
    let mut section = String::new();
    // Sections et clés déjà lues : TOML interdit de les répéter (rapport
    // n° 46, B9).
    let mut sections_seen: Vec<String> = Vec::new();
    let mut keys_seen: Vec<(String, String)> = Vec::new();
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
            if !section.starts_with("oidc.") {
                if sections_seen.contains(&section) {
                    fail(
                        ln,
                        format!("section `[{section}]` appears twice"),
                        "write each section once, with all its keys: TOML forbids a second `[...]` of the same name",
                    );
                    ok = false;
                }
                sections_seen.push(section.clone());
            }
            if section == "ui" && cfg.ui.is_none() {
                cfg.ui = Some(UiConfig {
                    line: ln as u32 + 1,
                    ..UiConfig::default()
                });
            }
            if section == "operator" {
                op_line.get_or_insert(ln);
            }
            if section == "seo" {
                seo_line.get_or_insert(ln);
            }
            if section == "client" {
                client_line.get_or_insert(ln);
            }
            if section == "map" {
                map_line.get_or_insert(ln);
            }
            if section == "i18n" {
                i18n_line.get_or_insert(ln);
            }
            if section == "monitor.alerts" {
                alerts_line.get_or_insert(ln);
            }
            if section == "storage" {
                storage.line.get_or_insert(ln);
            }
            if let Some(name) = section.strip_prefix("oidc.") {
                let valid = (1..=32).contains(&name.len())
                    && name.starts_with(|c: char| c.is_ascii_lowercase())
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
                if !valid {
                    fail(
                        ln,
                        format!("`[{section}]`: the name of an identity provider is a lowercase identifier"),
                        "write `[oidc.google]`: a lowercase letter, then lowercase letters, digits or `_`, 32 characters at most; it names the routes `/_lingot/oidc/google/start` and `/_lingot/oidc/google/callback`",
                    );
                    ok = false;
                } else if oidc.iter().any(|(o, _)| o.name == name) {
                    fail(
                        ln,
                        format!("section `[{section}]` appears twice"),
                        "keep one section per identity provider",
                    );
                    ok = false;
                } else if oidc.len() >= OIDC_PROVIDERS_MAX {
                    fail(
                        ln,
                        format!("more than {OIDC_PROVIDERS_MAX} identity providers"),
                        "keep the providers the application offers; eight at most",
                    );
                    ok = false;
                } else {
                    oidc.push((
                        OidcProvider {
                            name: name.to_string(),
                            issuer: String::new(),
                            client_id: String::new(),
                            secret: String::new(),
                            scopes: vec!["openid".into(), "email".into()],
                            redirect_uri: String::new(),
                            allow_http: false,
                        },
                        ln,
                    ));
                }
                continue;
            }
            if !matches!(
                section.as_str(),
                "server"
                    | "auth"
                    | "data"
                    | "operator"
                    | "uploads"
                    | "effects"
                    | "extensions"
                    | "api.errors"
                    | "monitor.alerts"
                    | "i18n"
                    | "ui"
                    | "seo"
                    | "storage"
                    | "client"
                    | "map"
            ) {
                fail(
                    ln,
                    format!("unknown section `[{section}]`"),
                    if section == "api" {
                        "the only section of the API is `[api.errors]`, with one `server_code = \"new_name\"` per line"
                    } else if section == "monitor" {
                        "the monitor needs no configuration; its only section is `[monitor.alerts]`, with `webhook = \"https://...\"` and at least one threshold"
                    } else {
                        "sections are `[server]`, `[auth]`, `[data]`, `[operator]`, `[uploads]`, `[storage]`, `[effects]`, `[api.errors]`, `[monitor.alerts]`, `[i18n]`, `[ui]`, `[client]`, `[map]`, `[seo]` and `[oidc.<name>]`"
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
        if section != "api.errors" {
            let id = (section.clone(), key.to_string());
            if keys_seen.contains(&id) {
                let place = if section.is_empty() {
                    String::new()
                } else {
                    format!(" in `[{section}]`")
                };
                fail(
                    ln,
                    format!("key `{key}` is written twice{place}"),
                    "keep one line per key: TOML forbids a key twice, and the second would silently win",
                );
                ok = false;
                continue;
            }
            keys_seen.push(id);
        }
        // Rapport n° 60, m8 : une chaîne entre apostrophes est du TOML
        // valide que Lingot ne lit pas ; le dire, plutôt que le message de
        // la clé.
        if val.len() >= 2 && val.starts_with('\'') && val.ends_with('\'') {
            fail(
                ln,
                format!("`{key}` is written between apostrophes"),
                &format!(
                    "write the value between double quotes, the only string form Lingot reads: `{key} = \"{}\"`",
                    &val[1..val.len() - 1]
                ),
            );
            ok = false;
            continue;
        }
        // Rapport n° 63, m7 : `1_000_000` est un entier TOML valide ; il
        // était refusé comme « not a number ».
        let plain;
        let val = if underscored_int(val) {
            plain = val.replace('_', "");
            plain.as_str()
        } else {
            val
        };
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
        if let Some(name) = section.strip_prefix("oidc.") {
            // Section fautive : déjà signalée.
            let Some((o, _)) = oidc.last_mut().filter(|(o, _)| o.name == name) else {
                continue;
            };
            if let Err((msg, fix)) = oidc_key(o, key, val, as_str(val)) {
                fail(ln, msg, &fix);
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
            "lingot" => {
                use crate::language::{CURRENT, OLDEST, Version};
                match as_str(val).as_deref().and_then(Version::parse) {
                    None => {
                        fail(
                            ln,
                            "`lingot` must be a quoted language version".into(),
                            &format!("write `lingot = \"{CURRENT}\"`"),
                        );
                        ok = false;
                    }
                    Some(v) if v > CURRENT => {
                        fail(
                            ln,
                            format!(
                                "the app is written in Lingot language {v}; this binary reads {OLDEST} to {CURRENT}"
                            ),
                            &format!(
                                "use a binary that reads {v} (`lingot version` prints the versions a binary reads)"
                            ),
                        );
                        ok = false;
                    }
                    Some(v) if v < OLDEST => {
                        fail(
                            ln,
                            format!("Lingot language {v} is no longer read by this binary ({OLDEST} to {CURRENT})"),
                            "run `lingot upgrade <app>`: it rewrites the app to the current version, then checks it",
                        );
                        ok = false;
                    }
                    Some(v) => cfg.language = v,
                }
            }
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
            "i18n.languages" => {
                let codes: Option<Vec<String>> = as_str(val)
                    .map(|s| s.split(' ').map(String::from).collect::<Vec<_>>())
                    .filter(|v| v.iter().all(|c| !c.is_empty()));
                let known = crate::i18n::known_codes();
                match codes {
                    None => {
                        fail(
                            ln,
                            "`languages` must be quoted language codes separated by one space".into(),
                            &format!(
                                "write `languages = \"en fr\"`: the first language is the default one; known codes: {known}"
                            ),
                        );
                        ok = false;
                    }
                    Some(codes) => {
                        if let Some(bad) = codes.iter().find(|c| crate::i18n::locale(c).is_none()) {
                            fail(
                                ln,
                                format!("`{bad}` is not a language that Lingot knows"),
                                &format!(
                                    "use lowercase two-letter codes among {known}; regional variants (`en-GB`, `pt-PT`) and languages with other plural forms are not in v0"
                                ),
                            );
                            ok = false;
                        } else if let Some(twice) = codes.iter().enumerate().find(|(i, c)| codes[..*i].contains(c)) {
                            fail(
                                ln,
                                format!("language `{}` is listed twice", twice.1),
                                "list each language once; the first is the default one",
                            );
                            ok = false;
                        } else {
                            cfg.languages = codes;
                        }
                    }
                }
            }
            "i18n.path" => match val {
                "true" => cfg.lang_path = true,
                "false" => cfg.lang_path = false,
                _ => {
                    fail(
                        ln,
                        "`[i18n] path` must be `true` or `false`".into(),
                        "write `path = true` to put the language in the address (`/en/docs`), the first language at the root",
                    );
                    ok = false;
                }
            },
            "seo.sitemap" => match val {
                "true" => seo_sitemap = true,
                "false" => seo_sitemap = false,
                _ => {
                    fail(
                        ln,
                        "`[seo] sitemap` must be `true` or `false`".into(),
                        "write `sitemap = true`: Lingot serves `/sitemap.xml`, built from the cached pages without path parameter",
                    );
                    ok = false;
                }
            },
            "seo.origin" => match as_str(val).as_deref().and_then(site_origin) {
                Some(o) => seo_origin = Some(o),
                None => {
                    fail(
                        ln,
                        "`[seo] origin` must be the quoted public address of the site, scheme and host only".into(),
                        "write `origin = \"https://example.com\"`: `https://`, the host, perhaps a port, no path, no query",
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
            "server.tls_cert" | "server.tls_key" | "server.acme_webroot" => match as_str(val) {
                Some(s) if !s.is_empty() && !s.contains('\0') => *tls.path(key) = Some((s, ln)),
                _ => {
                    // Notée quand même : pas d'erreur de plus sur la paire.
                    *tls.path(key) = Some((String::new(), ln));
                    fail(
                        ln,
                        format!("`{key}` must be a quoted file path"),
                        match key {
                            "tls_cert" => {
                                "write `tls_cert = \"/etc/lingot/fullchain.pem\"`: the certificate chain in PEM, the site's certificate first"
                            }
                            "tls_key" => "write `tls_key = \"/etc/lingot/privkey.pem\"`: the private key in PEM",
                            _ => {
                                "write `acme_webroot = \"/var/lib/lingot/acme\"`, the folder given to `certbot certonly --webroot -w`"
                            }
                        },
                    );
                    ok = false;
                }
            },
            "server.http_redirect_port" => match val.parse::<u16>() {
                Ok(p) if p > 0 => tls.redirect = Some((p, ln)),
                _ => {
                    fail(
                        ln,
                        "`http_redirect_port` must be a number between 1 and 65535".into(),
                        "write `http_redirect_port = 80`: plain HTTP on that port answers with a redirect to HTTPS",
                    );
                    ok = false;
                }
            },
            "server.hsts_max_age" => match val.parse::<u64>() {
                Ok(n) if n <= 63_072_000 => tls.hsts = Some((n, ln)),
                _ => {
                    fail(
                        ln,
                        "`hsts_max_age` must be a number of seconds between 0 and 63072000 (two years)".into(),
                        "write `hsts_max_age = 31536000` (one year, the default), or `hsts_max_age = 0` to send no `Strict-Transport-Security` header",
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
            "server.max_view_rows" => match val.parse::<u64>() {
                Ok(n) if (crate::ir::DEFAULT_MAX_VIEW_ROWS..=crate::ir::MAX_VIEW_ROWS_CEILING).contains(&n) => {
                    cfg.max_view_rows = n
                }
                _ => {
                    fail(
                        ln,
                        "`max_view_rows` must be a number of rows between 1000 and 100000".into(),
                        "write `max_view_rows = 1000` (the default): the largest `limit n` or `page n max m` a view may declare; each read of such a view sends that many rows, so raise it only for a list that must come whole (an export goes through `download ... as csv`)",
                    );
                    ok = false;
                }
            },
            "server.max_exec_ms" => match val.parse::<u64>() {
                Ok(n) if (100..=600_000).contains(&n) => cfg.max_exec_ms = n,
                _ => {
                    fail(
                        ln,
                        "`max_exec_ms` must be a number of milliseconds between 100 and 600000".into(),
                        "write `max_exec_ms = 10000` (the default): a request whose views, rules and action use more CPU time stops with the code `too_costly`",
                    );
                    ok = false;
                }
            },
            "server.max_action_ms" => match val.parse::<u64>() {
                Ok(n) if (10..=600_000).contains(&n) => cfg.max_action_ms = n,
                _ => {
                    fail(
                        ln,
                        "`max_action_ms` must be a number of milliseconds between 10 and 600000".into(),
                        "write `max_action_ms = 1000` (the default): an action that uses more CPU time in the writer thread, which every write waits for, stops with the code `too_costly` and writes nothing",
                    );
                    ok = false;
                }
            },
            "server.max_export_rows" => match val.parse::<u64>() {
                Ok(n) if (1_000..=10_000_000).contains(&n) => cfg.max_export_rows = n,
                _ => {
                    fail(
                        ln,
                        "`max_export_rows` must be a number of rows between 1000 and 10000000".into(),
                        "write `max_export_rows = 1000000` (the default): a CSV export (`download ... as csv`) that would send more rows is cut off and fails in the browser",
                    );
                    ok = false;
                }
            },
            "server.max_exports" | "server.max_exports_per_client" => {
                let all = key.trim_start_matches("server.") == "max_exports";
                match val.parse::<usize>() {
                    Ok(n) if (1..=crate::ir::MAX_EXPORTS_CEILING).contains(&n) => {
                        if all {
                            cfg.max_exports = n;
                        } else {
                            cfg.max_exports_per_client = n;
                        }
                    }
                    _ => {
                        let name = if all { "max_exports" } else { "max_exports_per_client" };
                        fail(
                            ln,
                            format!(
                                "`{name}` must be a number of exports between 1 and {}",
                                crate::ir::MAX_EXPORTS_CEILING
                            ),
                            if all {
                                "write `max_exports = 8` (the default): the CSV exports in progress in the whole server; one more gets 503 `busy`"
                            } else {
                                "write `max_exports_per_client = 2` (the default): the CSV exports in progress of one account (one address without a session); one more gets 503 `busy`"
                            },
                        );
                        ok = false;
                    }
                }
            }
            "auth.import_password_cost" => match as_str(val).as_deref() {
                Some("full") => cfg.import_reduced_cost = false,
                Some("reduced") => cfg.import_reduced_cost = true,
                _ => {
                    fail(
                        ln,
                        "`import_password_cost` must be \"full\" or \"reduced\"".into(),
                        "write `import_password_cost = \"reduced\"` so that `lingot import` hashes each password at a reduced cost, replaced by a full-cost hash at the first successful login of the account; `\"full\"` (the default) hashes at full cost, about 30 ms of processor per account",
                    );
                    ok = false;
                }
            },
            "auth.login_attempts_per_minute" => match val.parse::<u32>() {
                Ok(n) if (1..=100_000).contains(&n) => cfg.login_attempts_per_minute = n,
                _ => {
                    fail(
                        ln,
                        "`login_attempts_per_minute` must be a number between 1 and 100000".into(),
                        "write `login_attempts_per_minute = 10` (the default): failed sign-ins allowed per minute for one address from one client; raise it, up to 100000, when many accounts sign in from one address (a company behind one NAT, a load test)",
                    );
                    ok = false;
                }
            },
            "auth.session_days" => match val.parse::<u32>() {
                Ok(n) if (1..=400).contains(&n) => cfg.session_days = n,
                _ => {
                    fail(
                        ln,
                        "`session_days` must be a whole number of days between 1 and 400".into(),
                        "write `session_days = 30` (the default), or up to `session_days = 400` (the most a browser keeps a cookie): how long a session and its cookie last after sign-in",
                    );
                    ok = false;
                }
            },
            "auth.signups_per_minute" => match val.parse::<u32>() {
                Ok(n) if (1..=100_000).contains(&n) => cfg.signups_per_minute = n,
                _ => {
                    fail(
                        ln,
                        "`signups_per_minute` must be a number between 1 and 100000".into(),
                        "write `signups_per_minute = 300` (the default): sign-up attempts allowed per minute from one client; raise it, up to 100000, when many people sign up from one address (a company behind one NAT, a load test)",
                    );
                    ok = false;
                }
            },
            "extensions.budgets_per_minute" => match val.parse::<u32>() {
                Ok(n) if (1..=100_000).contains(&n) => cfg.ext_budgets_per_minute = n,
                _ => {
                    fail(
                        ln,
                        "`budgets_per_minute` must be a number between 1 and 100000".into(),
                        "write `budgets_per_minute = 30` (the default): full fuel budgets of extension calls one caller may spend per minute, before `429 extension_rate_limited`",
                    );
                    ok = false;
                }
            },
            "extensions.fuel"
            | "extensions.transaction_fuel"
            | "extensions.memory_bytes"
            | "extensions.text_bytes"
            | "extensions.json_bytes"
            | "extensions.file_bytes"
            | "extensions.view_fuel"
            | "extensions.caller_share_percent"
            | "extensions.view_share_percent"
            | "extensions.address_budgets_per_minute"
            | "extensions.caller_waiting" => {
                use lingot_ext::caps;
                let short = &full["extensions.".len()..];
                let d = crate::ir::ExtBounds::default();
                let (min, max, default, what) = match short {
                    "fuel" => (
                        caps::FUEL.0,
                        caps::FUEL.1,
                        d.fuel,
                        "fuel of one action for its extension calls made before the transaction, and of one `download ... through` call",
                    ),
                    "transaction_fuel" => (
                        caps::TRANSACTION_FUEL.0,
                        caps::TRANSACTION_FUEL.1,
                        d.transaction_fuel,
                        "fuel of one action for its extension calls made in the transaction, while the write thread is held",
                    ),
                    "memory_bytes" => (
                        caps::MEMORY_BYTES.0,
                        caps::MEMORY_BYTES.1,
                        d.memory_bytes as u64,
                        "linear memory of one extension call",
                    ),
                    "text_bytes" => (
                        caps::TEXT_BYTES.0,
                        caps::TEXT_BYTES.1,
                        d.text_bytes as u64,
                        "size of a `text` result",
                    ),
                    "json_bytes" => (
                        caps::JSON_BYTES.0,
                        caps::JSON_BYTES.1,
                        d.json_bytes as u64,
                        "size of a `json` result; a document over 65536 bytes feeds `json_each` and `json_*`, and is refused by a `json` column",
                    ),
                    "file_bytes" => (
                        caps::FILE_BYTES.0,
                        caps::FILE_BYTES.1,
                        d.file_bytes as u64,
                        "size of a file passed to an extension function or returned by it",
                    ),
                    "view_fuel" => (
                        caps::VIEW_FUEL.0,
                        caps::VIEW_FUEL.1,
                        d.view_fuel,
                        "fuel of one read of a view for its extension calls, one per rendered row",
                    ),
                    "caller_share_percent" => (
                        1,
                        100,
                        u64::from(d.caller_share_percent),
                        "share of the computing threads one caller may hold at once, in percent",
                    ),
                    "view_share_percent" => (
                        1,
                        100,
                        u64::from(d.view_share_percent),
                        "share of the server threads that reads of views calling a module may hold at once, in percent (at least one thread); the others wait, then get 429 `extension_busy`",
                    ),
                    "address_budgets_per_minute" => (
                        1,
                        100_000,
                        u64::from(d.address_budgets_per_minute),
                        "full fuel budgets that the reads of all the accounts of one client address may spend per minute, before `429 extension_rate_limited`",
                    ),
                    _ => (
                        1,
                        1024,
                        u64::from(d.caller_waiting),
                        "requests with an extension call one caller may have running or waiting",
                    ),
                };
                match val.parse::<u64>() {
                    Ok(n) if (min..=max).contains(&n) => match short {
                        "fuel" => cfg.ext.fuel = n,
                        "transaction_fuel" => cfg.ext.transaction_fuel = n,
                        "memory_bytes" => cfg.ext.memory_bytes = n as usize,
                        "text_bytes" => cfg.ext.text_bytes = n as usize,
                        "json_bytes" => cfg.ext.json_bytes = n as usize,
                        "file_bytes" => cfg.ext.file_bytes = n as usize,
                        "view_fuel" => cfg.ext.view_fuel = n,
                        "caller_share_percent" => cfg.ext.caller_share_percent = n as u32,
                        "view_share_percent" => cfg.ext.view_share_percent = n as u32,
                        "address_budgets_per_minute" => cfg.ext.address_budgets_per_minute = n as u32,
                        _ => cfg.ext.caller_waiting = n as u32,
                    },
                    _ => {
                        fail(
                            ln,
                            format!("`{short}` must be a number between {min} and {max}"),
                            &format!(
                                "write `{short} = {default}` (the default), or a value up to {max} (the hard cap): {what}"
                            ),
                        );
                        ok = false;
                    }
                }
            }
            "auth.login_page" => match as_str(val) {
                Some(s) if s.starts_with('/') => {
                    cfg.login_page = s;
                    cfg.login_page_set = true;
                }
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
            "uploads.max_image_input_bytes" => match val.parse::<usize>() {
                Ok(n) if (1..=crate::ir::IMAGE_INPUT_LIMIT_BYTES).contains(&n) => cfg.max_image_input_bytes = n,
                _ => {
                    fail(
                        ln,
                        format!(
                            "`max_image_input_bytes` must be a number of bytes between 1 and {}",
                            crate::ir::IMAGE_INPUT_LIMIT_BYTES
                        ),
                        "write `max_image_input_bytes = 16777216` (16 MiB, the default), without quotes or unit: the largest image a `file as image(n)` parameter receives before it is reduced",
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
            "ui.theme"
            | "ui.themes"
            | "ui.primary"
            | "ui.dark"
            | "ui.max_css_bytes"
            | "ui.max_css_gzip_bytes"
            | "ui.max_js_bytes"
            | "ui.max_js_gzip_bytes" => {
                if let Some(ui) = cfg.ui.as_mut()
                    && let Err((msg, fix)) = ui_key(ui, key, val, as_str(val))
                {
                    fail(ln, msg, &fix);
                    ok = false;
                }
            }
            "client.hosts" => {
                let hosts: Option<Vec<String>> = as_str(val).and_then(|v| {
                    let list: Vec<&str> = v.split_whitespace().collect();
                    (!list.is_empty() && list.len() <= 16)
                        .then_some(list)?
                        .into_iter()
                        .map(third_party_origin)
                        .collect()
                });
                match hosts {
                    Some(mut h) => {
                        h.dedup();
                        client.hosts = h;
                    }
                    None => {
                        fail(
                            ln,
                            "`[client] hosts` must be a quoted list of `https://` origins".into(),
                            "write `hosts = \"https://api.example.org https://cdn.example.org\"`: `https://` and a host each (no path, no wildcard), separated by spaces, sixteen at most; the modules of `client/` may then reach them (`connect-src` and `img-src` of the page policy)",
                        );
                        ok = false;
                    }
                }
            }
            "client.max_js_bytes" | "client.max_js_gzip_bytes" => match val.replace('_', "").parse::<usize>() {
                Ok(n) if (1_000..=1_000_000).contains(&n) => {
                    if key == "max_js_bytes" {
                        client.max_js_bytes = Some(n);
                    } else {
                        client.max_js_gzip_bytes = Some(n);
                    }
                }
                _ => {
                    fail(
                        ln,
                        format!("`{key}` must be a number of bytes between 1000 and 1000000"),
                        &format!("write `{key} = 60000`, or remove the line to keep the default"),
                    );
                    ok = false;
                }
            },
            "map.tiles" => match as_str(val).as_deref().and_then(tile_source) {
                Some(t) => map_tiles = Some(t),
                None => {
                    fail(
                        ln,
                        "`[map] tiles` must be the quoted address of a tile source".into(),
                        "write `tiles = \"https://tiles.example.org/{z}/{x}/{y}.png\"`: `https://`, one host (no `{s}`), and `{z}`, `{x}`, `{y}` in the path (`{r}` allowed); use a tile provider whose terms allow your application: `tile.openstreetmap.org` does not serve production applications",
                    );
                    ok = false;
                }
            },
            "map.attribution" => match as_str(val).filter(|a| !a.trim().is_empty() && a.len() <= 200) {
                Some(a) => map_attribution = Some(a),
                None => {
                    fail(
                        ln,
                        "`[map] attribution` must be a quoted text".into(),
                        "write the credit the tile provider asks for, shown on the map as plain text: `attribution = \"© OpenStreetMap contributors\"` (200 bytes at most)",
                    );
                    ok = false;
                }
            },
            "storage.backend"
            | "storage.max_bytes"
            | "storage.max_account_bytes"
            | "storage.signed_url_seconds"
            | "storage.endpoint"
            | "storage.region"
            | "storage.bucket"
            | "storage.prefix"
            | "storage.access_key"
            | "storage.secret_key" => {
                if let Err((msg, fix)) = storage_key(&mut storage, &full, val, as_str(val), ln) {
                    fail(ln, msg, &fix);
                    ok = false;
                }
            }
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
                // Une clé voisine de la même section (rapport n° 46, B9).
                let prefix = if section.is_empty() {
                    String::new()
                } else {
                    format!("{section}.")
                };
                let same: Vec<&str> = KEYS
                    .iter()
                    .filter_map(|k| k.strip_prefix(prefix.as_str()))
                    .filter(|k| !k.contains('.') || !prefix.is_empty())
                    .collect();
                let near = lingot_ui::components::closest(key, same.iter().copied());
                let all = "keys are `name`, `[server] port`, `[server] timezone`, `[server] proxies`, `[server] max_rows_read`, `[server] max_view_rows`, `[server] max_exec_ms`, `[server] max_action_ms`, `[server] max_export_rows`, `[server] max_exports`, `[server] max_exports_per_client`, `[server] tls_cert`, `tls_key`, `http_redirect_port`, `hsts_max_age`, `acme_webroot`, `[auth] login_page`, `[auth] password_min_length`, `[auth] login_attempts_per_minute`, `[auth] signups_per_minute`, `[auth] session_days`, `[auth] import_password_cost`, `[data] path`, `[data] backup_dir`, `[operator] token_env`, `[operator] header`, `[uploads] max_file_bytes`, `[uploads] max_request_bytes`, `[uploads] max_image_input_bytes`, `[storage] backend`, `max_bytes`, `max_account_bytes`, `endpoint`, `region`, `bucket`, `prefix`, `access_key`, `secret_key`, `signed_url_seconds`, `[effects] concurrency`, `[effects] timeout_seconds`, `[extensions] budgets_per_minute`, `fuel`, `transaction_fuel`, `memory_bytes`, `text_bytes`, `json_bytes`, `file_bytes`, `view_fuel`, `caller_share_percent`, `caller_waiting`, `view_share_percent`, `address_budgets_per_minute`, `[monitor.alerts] webhook`, `secret`, `error_rate_percent`, `p95_ms`, `jobs_pending`, `[ui] theme`, `primary`, `dark`, `max_css_bytes`, `max_css_gzip_bytes`, `max_js_bytes`, `max_js_gzip_bytes`, `[client] hosts`, `max_js_bytes`, `max_js_gzip_bytes`, `[map] tiles`, `attribution`, `[i18n] languages`, `path`, `[seo] origin`, `sitemap`, and the sections `[api.errors]` and `[oidc.<name>]`";
                let fix = match near {
                    Some(n) => format!("did you mean `{n}`? {all}"),
                    None => all.to_string(),
                };
                fail(ln, format!("unknown key `{full}`"), &fix);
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
    if let Some(ln) = storage.line
        && ok
    {
        match storage_complete(&mut storage) {
            Ok(s) => cfg.storage = s,
            Err((msg, fix)) => {
                errs.push(Diagnostic::new(
                    "E0130",
                    FILE,
                    Span::new(file, ln as u32 + 1, 1),
                    msg,
                    &fix,
                ));
                ok = false;
            }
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
    for (o, ln) in oidc {
        match oidc_complete(&o) {
            Ok(()) => cfg.oidc.push(o),
            Err((msg, fix)) => {
                errs.push(Diagnostic::new(
                    "E0130",
                    FILE,
                    Span::new(file, ln as u32 + 1, 1),
                    msg,
                    fix,
                ));
                ok = false;
            }
        }
    }
    // `[map]` (10 décembre 2026) : la source de tuiles et son attribution,
    // toutes deux obligatoires. Rien n'est appelé par défaut.
    if let Some(ln) = map_line {
        match (map_tiles.take(), map_attribution.take()) {
            (Some((tiles, origin)), Some(attribution)) => {
                cfg.map = Some(crate::ir::MapConfig {
                    tiles,
                    origin,
                    attribution,
                    line: ln as u32 + 1,
                })
            }
            _ if !ok => {}
            _ => {
                errs.push(Diagnostic::new(
                    "E0130",
                    FILE,
                    Span::new(file, ln as u32 + 1, 1),
                    "section `[map]` needs `tiles` and `attribution`",
                    "write both: `tiles = \"https://tiles.example.org/{z}/{x}/{y}.png\"` (the tile source of a provider whose terms allow your application) and `attribution = \"© OpenStreetMap contributors\"` (the credit it asks for)",
                ));
                ok = false;
            }
        }
    }
    // `[client]` : le budget de JavaScript d'une page s'écrit une fois, dans
    // `[ui]` quand l'application a cette section.
    if let Some(ln) = client_line {
        if cfg.ui.is_some() && (client.max_js_bytes.is_some() || client.max_js_gzip_bytes.is_some()) && ok {
            errs.push(Diagnostic::new(
                "E0130",
                FILE,
                Span::new(file, ln as u32 + 1, 1),
                "`[client]` sets the JavaScript budget of an application that has `[ui]`",
                "write `max_js_bytes` and `max_js_gzip_bytes` in `[ui]`: a page has one JavaScript budget, for the modules of Lingot and those of the application; `[client]` carries it only without `[ui]`",
            ));
            ok = false;
        }
        client.line = ln as u32 + 1;
        cfg.client = Some(client);
    }
    // `[seo]` a son `origin` ; la langue dans le chemin a deux langues et
    // une origine, pour écrire des liens `hreflang` absolus.
    if let Some(ln) = seo_line {
        match seo_origin.take() {
            Some(origin) => {
                cfg.seo = Some(crate::ir::SeoConfig {
                    origin,
                    sitemap: seo_sitemap,
                })
            }
            None if !ok => {}
            None => {
                errs.push(Diagnostic::new(
                    "E0130",
                    FILE,
                    Span::new(file, ln as u32 + 1, 1),
                    "section `[seo]` has no `origin`",
                    "give the public address of the site: `[seo]`, `origin = \"https://example.com\"`; the canonical links, the `hreflang` links and the sitemap are written with it",
                ));
                ok = false;
            }
        }
    }
    if cfg.lang_path && ok {
        let ln = i18n_line.unwrap_or(0) as u32 + 1;
        if cfg.languages.len() < 2 {
            errs.push(Diagnostic::new(
                "E0130",
                FILE,
                Span::new(file, ln, 1),
                "`[i18n] path = true` needs two languages or more",
                "list the languages, `languages = \"en fr\"` (the first one at the root, `/fr/...` for the second), or remove `path`",
            ));
            ok = false;
        } else if cfg.seo.is_none() {
            errs.push(Diagnostic::new(
                "E0130",
                FILE,
                Span::new(file, ln, 1),
                "`[i18n] path = true` needs `[seo] origin`",
                "add `[seo]` with `origin = \"https://example.com\"`: the `hreflang` links that tie the languages of a page are absolute addresses",
            ));
            ok = false;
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
    match tls.check(cfg.port) {
        Ok(t) => cfg.tls = t,
        Err((ln, msg, fix)) => {
            errs.push(Diagnostic::new(
                "E0130",
                FILE,
                Span::new(file, ln as u32 + 1, 1),
                msg,
                fix,
            ));
            ok = false;
        }
    }
    ok.then_some(cfg)
}

/// Les clés TLS de `[server]` lues, chacune avec sa ligne.
#[derive(Default)]
struct TlsKeys {
    cert: Option<(String, usize)>,
    key: Option<(String, usize)>,
    webroot: Option<(String, usize)>,
    redirect: Option<(u16, usize)>,
    hsts: Option<(u64, usize)>,
}

impl TlsKeys {
    /// La place d'une clé de chemin.
    fn path(&mut self, key: &str) -> &mut Option<(String, usize)> {
        match key {
            "tls_cert" => &mut self.cert,
            "tls_key" => &mut self.key,
            _ => &mut self.webroot,
        }
    }

    /// Les deux fichiers ou aucun ; les autres clés n'ont de sens qu'avec
    /// eux. Rend (ligne, message, correction) si elles sont refusées.
    fn check(self, port: u16) -> Result<Option<crate::ir::TlsConfig>, (usize, String, &'static str)> {
        let (cert, key) = match (self.cert, self.key) {
            (Some(c), Some(k)) => (c, k),
            (Some((_, ln)), None) | (None, Some((_, ln))) => {
                return Err((
                    ln,
                    "`tls_cert` and `tls_key` go together".into(),
                    "write both `tls_cert = \"/etc/lingot/fullchain.pem\"` and `tls_key = \"/etc/lingot/privkey.pem\"`, or neither: behind a TLS proxy (Caddy, a CDN), Lingot serves plain HTTP",
                ));
            }
            (None, None) => {
                let alone = [
                    self.redirect.map(|r| ("http_redirect_port", r.1)),
                    self.hsts.map(|h| ("hsts_max_age", h.1)),
                    self.webroot.map(|w| ("acme_webroot", w.1)),
                ];
                if let Some((name, ln)) = alone.into_iter().flatten().min_by_key(|a| a.1) {
                    return Err((
                        ln,
                        format!("`{name}` needs `tls_cert` and `tls_key`"),
                        "add `tls_cert` and `tls_key` to serve HTTPS yourself, or remove the key: behind a TLS proxy (Caddy, a CDN), the proxy redirects to HTTPS and sends `Strict-Transport-Security`",
                    ));
                }
                return Ok(None);
            }
        };
        if let Some((p, ln)) = self.redirect
            && p == port
        {
            return Err((
                ln,
                "`http_redirect_port` is the HTTPS `port`".into(),
                "write `port = 443` and `http_redirect_port = 80`: two different ports",
            ));
        }
        if let Some((_, ln)) = &self.webroot
            && self.redirect.is_none()
        {
            return Err((
                *ln,
                "`acme_webroot` needs `http_redirect_port`".into(),
                "add `http_redirect_port = 80`: the certificate authority reads its challenge in plain HTTP on port 80",
            ));
        }
        Ok(Some(crate::ir::TlsConfig {
            cert: cert.0,
            key: key.0,
            redirect_port: self.redirect.map(|r| r.0),
            hsts_max_age: self.hsts.map_or(crate::ir::DEFAULT_HSTS_MAX_AGE, |h| h.0),
            acme_webroot: self.webroot.map(|w| w.0),
        }))
    }
}

/// L'origine publique d'un site : `https://hôte[:port]` (ou `http://`),
/// minuscules, sans chemin ni requête ; une barre finale est retirée.
fn site_origin(v: &str) -> Option<String> {
    let v = v.strip_suffix('/').unwrap_or(v);
    let rest = v.strip_prefix("https://").or_else(|| v.strip_prefix("http://"))?;
    let (host, port) = match rest.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (rest, None),
    };
    let host_ok = !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|l| {
            !l.is_empty()
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        });
    let port_ok = port.is_none_or(|p| p.parse::<u16>().is_ok_and(|n| n > 0) && !p.starts_with('0'));
    (host_ok && port_ok).then(|| v.to_string())
}

/// Une origine tierce d'une politique de contenu : `https://hôte[:port]`,
/// sans chemin ni joker. `http://` seulement pour `localhost` et
/// `127.0.0.1` (essais).
fn third_party_origin(v: &str) -> Option<String> {
    let o = site_origin(v).filter(|o| o == v)?;
    let local = ["http://localhost", "http://127.0.0.1"]
        .iter()
        .any(|l| o == *l || o.starts_with(&format!("{l}:")));
    (o.starts_with("https://") || local).then_some(o)
}

/// `[map] tiles` : (adresse, origine). L'adresse porte `{z}`, `{x}` et
/// `{y}` dans son chemin, et aucune autre accolade que `{r}`.
fn tile_source(v: &str) -> Option<(String, String)> {
    let scheme_end = v.find("://")? + 3;
    let path_at = v[scheme_end..].find('/')? + scheme_end;
    let origin = third_party_origin(&v[..path_at])?;
    let path = &v[path_at..];
    let mut rest = path;
    let mut seen = [false; 3];
    while let Some(i) = rest.find('{') {
        let end = rest[i..].find('}')? + i;
        match &rest[i + 1..end] {
            "z" => seen[0] = true,
            "x" => seen[1] = true,
            "y" => seen[2] = true,
            "r" => {}
            _ => return None,
        }
        rest = &rest[end + 1..];
    }
    let clean = path
        .bytes()
        .all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\'' | b'<' | b'>' | b'\\' | b';' | b','));
    (seen == [true; 3] && clean && v.len() <= 300).then(|| (v.to_string(), origin))
}

/// Clés connues, préfixées par leur section (hors `[api.errors]` et
/// `[oidc.<nom>]`) : le voisin d'une clé inconnue s'y cherche.
const KEYS: &[&str] = &[
    "name",
    "i18n.languages",
    "i18n.path",
    "seo.origin",
    "seo.sitemap",
    "server.port",
    "server.timezone",
    "server.proxies",
    "server.max_rows_read",
    "server.max_view_rows",
    "server.max_exec_ms",
    "server.max_action_ms",
    "server.max_export_rows",
    "server.max_exports",
    "server.max_exports_per_client",
    "server.tls_cert",
    "server.tls_key",
    "server.http_redirect_port",
    "server.hsts_max_age",
    "server.acme_webroot",
    "auth.login_attempts_per_minute",
    "auth.signups_per_minute",
    "auth.session_days",
    "auth.import_password_cost",
    "auth.login_page",
    "auth.password_min_length",
    "data.path",
    "data.backup_dir",
    "uploads.max_file_bytes",
    "uploads.max_request_bytes",
    "uploads.max_image_input_bytes",
    "storage.backend",
    "storage.max_bytes",
    "storage.max_account_bytes",
    "storage.signed_url_seconds",
    "storage.endpoint",
    "storage.region",
    "storage.bucket",
    "storage.prefix",
    "storage.access_key",
    "storage.secret_key",
    "effects.concurrency",
    "effects.timeout_seconds",
    "extensions.budgets_per_minute",
    "extensions.fuel",
    "extensions.transaction_fuel",
    "extensions.memory_bytes",
    "extensions.text_bytes",
    "extensions.json_bytes",
    "extensions.file_bytes",
    "extensions.view_fuel",
    "extensions.caller_share_percent",
    "extensions.caller_waiting",
    "extensions.view_share_percent",
    "extensions.address_budgets_per_minute",
    "operator.token_env",
    "operator.header",
    "monitor.alerts.webhook",
    "monitor.alerts.secret",
    "monitor.alerts.error_rate_percent",
    "monitor.alerts.p95_ms",
    "monitor.alerts.jobs_pending",
    "ui.theme",
    "ui.themes",
    "ui.primary",
    "ui.dark",
    "ui.max_css_bytes",
    "ui.max_css_gzip_bytes",
    "ui.max_js_bytes",
    "ui.max_js_gzip_bytes",
    "client.hosts",
    "client.max_js_bytes",
    "client.max_js_gzip_bytes",
    "map.tiles",
    "map.attribution",
];

/// Clés lues de `[storage]`, contrôlées ensemble à la fin.
#[derive(Default)]
struct StorageKeys {
    line: Option<usize>,
    s3: Option<bool>,
    max_bytes: Option<u64>,
    max_account_bytes: Option<u64>,
    endpoint: Option<(String, bool, String, u16)>,
    region: Option<String>,
    bucket: Option<String>,
    prefix: Option<String>,
    access_key: Option<String>,
    secret_key: Option<String>,
    signed_url_seconds: Option<u64>,
}

/// Rapport n° 59, m6 : la valeur ressemble à une clé d'accès elle-même
/// (AWS `AKIA`/`ASIA` et seize caractères, Scaleway `SCW` et dix-sept, ou
/// trente-deux chiffres hexadécimaux : R2, MinIO), pas au nom d'un secret.
fn looks_like_access_key(s: &str) -> bool {
    let alnum = |t: &str| t.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    let hex = |t: &str| t.bytes().all(|b| b.is_ascii_hexdigit());
    ((s.starts_with("AKIA") || s.starts_with("ASIA")) && s.len() == 20 && alnum(s))
        || (s.starts_with("SCW") && s.len() == 20 && alnum(s))
        || (s.len() == 32 && hex(s))
        || (s.len() == 40 && hex(s))
}

const STORAGE_FORM: &str = "a local store needs no key; an S3 store is `[storage]`, `backend = \"s3\"`, `endpoint = \"https://s3.fr-par.scw.cloud\"`, `region = \"fr-par\"`, `bucket = \"my-app-files\"`, `access_key = \"S3_ACCESS\"`, `secret_key = \"S3_SECRET\"` (names of secrets, read from `LINGOT_SECRET_S3_ACCESS` and `LINGOT_SECRET_S3_SECRET`)";

/// Le nom d'un secret : majuscules, chiffres et `_`, une lettre d'abord.
fn secret_name(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_uppercase())
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// Une clé de `[storage]`. Rend (message, correction) si elle est refusée.
fn storage_key(
    st: &mut StorageKeys,
    full: &str,
    val: &str,
    text: Option<String>,
    _ln: usize,
) -> Result<(), (String, String)> {
    let key = full.strip_prefix("storage.").unwrap_or(full);
    let bytes = |what: &str| -> Result<u64, (String, String)> {
        match val.parse::<u64>() {
            Ok(n) if n >= 1 => Ok(n),
            _ => Err((
                format!("`{what}` must be a number of bytes, at least 1"),
                format!("write `{what} = 10737418240` (10 GiB), without quotes or unit"),
            )),
        }
    };
    match key {
        "backend" => match text.as_deref() {
            Some("local") => st.s3 = Some(false),
            Some("s3") => st.s3 = Some(true),
            _ => {
                return Err((
                    "`backend` must be `\"local\"` or `\"s3\"`".into(),
                    "write `backend = \"local\"` (the default: a folder beside the data file) or `backend = \"s3\"` (an S3-compatible bucket: Scaleway Object Storage, Cloudflare R2, MinIO)".into(),
                ));
            }
        },
        "max_bytes" => st.max_bytes = Some(bytes("max_bytes")?),
        "max_account_bytes" => st.max_account_bytes = Some(bytes("max_account_bytes")?),
        "signed_url_seconds" => match val.parse::<u64>() {
            Ok(n) if (crate::ir::SIGNED_URL_MIN..=crate::ir::SIGNED_URL_MAX).contains(&n) => {
                st.signed_url_seconds = Some(n)
            }
            _ => {
                return Err((
                    format!(
                        "`signed_url_seconds` must be a number of seconds from {} to {}",
                        crate::ir::SIGNED_URL_MIN,
                        crate::ir::SIGNED_URL_MAX
                    ),
                    "write `signed_url_seconds = 60` (the default), without quotes: how long a signed address of the bucket stays valid after the access rule was judged; shorter closes a revoked access sooner, longer lets the browser keep an image".into(),
                ));
            }
        },
        "endpoint" => {
            let fix = "write `endpoint = \"https://s3.fr-par.scw.cloud\"`: `https://`, a host and an optional port, no path, no bucket (`http://` only for `localhost`, a local MinIO)";
            let Some(raw) = text else {
                return Err(("`endpoint` must be a quoted URL".into(), fix.into()));
            };
            match crate::effects::parse_url(&raw, &[]) {
                Ok(url)
                    if url.path.is_empty()
                        || matches!(url.path.as_slice(), [crate::ir::EffectSeg::Lit(l)] if l == "/") =>
                {
                    st.endpoint = Some((raw, url.https, url.host, url.port));
                }
                Ok(_) => return Err((format!("`endpoint` `{raw}` has a path"), fix.into())),
                Err((msg, _)) => return Err((format!("`endpoint`: {}", msg.replace("effect URL", "URL")), fix.into())),
            }
        }
        "region" => match text {
            Some(r)
                if (1..=32).contains(&r.len())
                    && r.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') =>
            {
                st.region = Some(r)
            }
            _ => {
                return Err((
                    "`region` must be a quoted region name: lowercase letters, digits and `-`".into(),
                    "write `region = \"fr-par\"` (Scaleway), `region = \"auto\"` (R2) or `region = \"us-east-1\"` (MinIO)".into(),
                ));
            }
        },
        "bucket" => match text {
            Some(b)
                if (3..=63).contains(&b.len())
                    && b.bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'.')
                    && !b.starts_with(['.', '-'])
                    && !b.ends_with(['.', '-'])
                    && !b.contains("..") =>
            {
                st.bucket = Some(b)
            }
            _ => {
                return Err((
                    "`bucket` must be a quoted bucket name: 3 to 63 lowercase letters, digits, `.` and `-`".into(),
                    "write `bucket = \"my-app-files\"`: a private bucket; Lingot never gives its address to a browser"
                        .into(),
                ));
            }
        },
        "prefix" => match text {
            Some(p)
                if p.len() <= 200
                    && !p.starts_with('/')
                    && !p.split('/').any(|s| s == "." || s == "..")
                    && p.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.')) =>
            {
                st.prefix = Some(p)
            }
            _ => {
                return Err((
                    "`prefix` must be a quoted key prefix: letters, digits, `/`, `-`, `_` and `.`, no leading `/`, no `.` or `..` segment".into(),
                    "write `prefix = \"my-app/\"`: the objects are stored under `my-app/<2 hex digits>/<SHA-256>`".into(),
                ));
            }
        },
        "access_key" | "secret_key" => match text {
            Some(s) if looks_like_access_key(&s) => {
                let name = if key == "access_key" { "S3_ACCESS" } else { "S3_SECRET" };
                return Err((
                    format!(
                        "`{key}` looks like a key itself, not the name of a secret: a key written in lingot.toml ends up in the repository"
                    ),
                    format!(
                        "revoke that key at the provider if it was real, then write `{key} = \"{name}\"` and set `LINGOT_SECRET_{name}` in the environment: lingot.toml never holds a key"
                    ),
                ));
            }
            Some(s) if secret_name(&s) => {
                if key == "access_key" {
                    st.access_key = Some(s)
                } else {
                    st.secret_key = Some(s)
                }
            }
            _ => {
                return Err((
                    format!(
                        "`{key}` must be the quoted name of a secret: uppercase letters, digits and `_`, starting with a letter"
                    ),
                    format!(
                        "write `{key} = \"{}\"` and set `LINGOT_SECRET_{}` in the environment: lingot.toml never holds a key",
                        if key == "access_key" { "S3_ACCESS" } else { "S3_SECRET" },
                        if key == "access_key" { "S3_ACCESS" } else { "S3_SECRET" }
                    ),
                ));
            }
        },
        _ => {}
    }
    Ok(())
}

/// `[storage]` entier : un magasin S3 a ses cinq clés, un magasin local n'en
/// a aucune.
fn storage_complete(st: &mut StorageKeys) -> Result<crate::ir::StorageConfig, (String, String)> {
    let s3_keys: Vec<&str> = [
        ("endpoint", st.endpoint.is_some()),
        ("region", st.region.is_some()),
        ("bucket", st.bucket.is_some()),
        ("prefix", st.prefix.is_some()),
        ("access_key", st.access_key.is_some()),
        ("secret_key", st.secret_key.is_some()),
        ("signed_url_seconds", st.signed_url_seconds.is_some()),
    ]
    .iter()
    .filter(|(_, set)| *set)
    .map(|(k, _)| *k)
    .collect();
    let s3 = if st.s3 == Some(true) {
        let missing: Vec<&str> = [
            ("endpoint", st.endpoint.is_none()),
            ("region", st.region.is_none()),
            ("bucket", st.bucket.is_none()),
            ("access_key", st.access_key.is_none()),
            ("secret_key", st.secret_key.is_none()),
        ]
        .iter()
        .filter(|(_, m)| *m)
        .map(|(k, _)| *k)
        .collect();
        if !missing.is_empty() {
            return Err((
                format!("`[storage]` with `backend = \"s3\"` has no `{}`", missing.join("`, `")),
                STORAGE_FORM.into(),
            ));
        }
        let (endpoint, https, host, port) = st.endpoint.take().unwrap_or_default();
        Some(crate::ir::S3Config {
            endpoint,
            https,
            host,
            port,
            region: st.region.take().unwrap_or_default(),
            bucket: st.bucket.take().unwrap_or_default(),
            prefix: st.prefix.take().unwrap_or_default(),
            access_key: st.access_key.take().unwrap_or_default(),
            secret_key: st.secret_key.take().unwrap_or_default(),
        })
    } else {
        if !s3_keys.is_empty() {
            return Err((
                format!(
                    "`[storage]` gives `{}` without `backend = \"s3\"`",
                    s3_keys.join("`, `")
                ),
                "add `backend = \"s3\"` to store the files in that bucket, or remove these keys to keep the local store".into(),
            ));
        }
        None
    };
    Ok(crate::ir::StorageConfig {
        s3,
        max_bytes: st.max_bytes,
        max_account_bytes: st.max_account_bytes,
        signed_url_seconds: st.signed_url_seconds.unwrap_or(crate::ir::SIGNED_URL_DEFAULT),
    })
}

/// Une clé de `[ui]`. Rend (message, correction) si elle est refusée.
fn ui_key(ui: &mut UiConfig, key: &str, val: &str, text: Option<String>) -> Result<(), (String, String)> {
    let one_of = |what: &str, v: &str, known: &[&str]| -> (String, String) {
        let list: Vec<String> = known.iter().map(|k| format!("`{k}`")).collect();
        let near = lingot_ui::components::closest(v, known.iter().copied());
        (
            format!("`{v}` is not a known {what}"),
            match near {
                Some(n) => format!(
                    "did you mean `{n}`? write `{key} = \"{n}\"`; known: {}",
                    list.join(", ")
                ),
                None => format!("write `{key} = \"{}\"`; known: {}", known[0], list.join(", ")),
            },
        )
    };
    let quoted = || {
        (
            format!("`{key}` must be a quoted word"),
            format!("write `{key} = \"...\"`"),
        )
    };
    match key {
        "theme" => {
            let v = text.ok_or_else(quoted)?;
            if !lingot_ui::theme::THEMES.contains(&v.as_str()) {
                let (msg, fix) = one_of("theme", &v, lingot_ui::theme::THEMES);
                return Err((msg, format!("{fix} (the ExhaustiveUI presets)")));
            }
            ui.theme = v;
        }
        "themes" => {
            let v = text.ok_or_else(quoted)?;
            let mut names: Vec<String> = Vec::new();
            for name in v.split_whitespace() {
                if lingot_ui::theme::offered(name).is_none() {
                    let (msg, fix) = one_of("theme", name, lingot_ui::theme::THEMES);
                    return Err((
                        msg,
                        format!(
                            "{fix}; `themes` lists the other themes a visitor may choose, separated by spaces, each alone or fixed in light or dark (`aura-light aura-dark`)"
                        ),
                    ));
                }
                if names.iter().any(|n| n == name) {
                    return Err((
                        format!("theme `{name}` is offered twice"),
                        "name each theme once: `themes = \"lara material\"`".into(),
                    ));
                }
                names.push(name.to_string());
            }
            if names.is_empty() {
                return Err((
                    "`themes` is empty".into(),
                    "list the other themes a visitor may choose, `themes = \"lara material nora\"`, or remove the line"
                        .into(),
                ));
            }
            ui.themes = names;
        }
        "primary" => {
            let v = text.ok_or_else(quoted)?;
            if !lingot_ui::theme::PALETTES.contains(&v.as_str()) {
                return Err(one_of("color palette", &v, lingot_ui::theme::PALETTES));
            }
            ui.primary = v;
        }
        "dark" => {
            let v = text.ok_or_else(quoted)?;
            match lingot_ui::theme::Mode::parse(&v) {
                Some(_) => ui.dark = v,
                None => {
                    let (msg, fix) = one_of("color scheme", &v, &["auto", "light", "dark"]);
                    return Err((
                        msg,
                        format!("{fix}: `auto` follows the visitor's `prefers-color-scheme`"),
                    ));
                }
            }
        }
        _ => {
            let (lo, hi) = (1_000usize, 1_000_000usize);
            match val.replace('_', "").parse::<usize>() {
                Ok(n) if (lo..=hi).contains(&n) => match key {
                    "max_css_bytes" => ui.max_css_bytes = n,
                    "max_css_gzip_bytes" => ui.max_css_gzip_bytes = n,
                    "max_js_bytes" => ui.max_js_bytes = n,
                    _ => ui.max_js_gzip_bytes = n,
                },
                _ => {
                    return Err((
                        format!("`{key}` must be a number of bytes between {lo} and {hi}"),
                        format!("write `{key} = 20000`, or remove the line to keep the default"),
                    ));
                }
            }
        }
    }
    Ok(())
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

/// Une clé d'une section `[oidc.<nom>]`. `text` : la valeur entre
/// guillemets. Rend (message, correction) si elle est refusée.
fn oidc_key(o: &mut OidcProvider, key: &str, val: &str, text: Option<String>) -> Result<(), (String, String)> {
    let name = o.name.clone();
    let quoted = |what: &str, example: &str| {
        (
            format!("`[oidc.{name}] {key}` must be {what}"),
            format!("write `{key} = {example}`"),
        )
    };
    match key {
        "issuer" => match text {
            Some(s) if parse_http_url(&s).is_some_and(|u| !u.target.contains('?')) => o.issuer = s,
            _ => {
                return Err(quoted(
                    "the quoted URL of the provider, without query string",
                    "\"https://accounts.example.com\"",
                ));
            }
        },
        "client_id" => match text {
            Some(s) if (1..=255).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic()) => o.client_id = s,
            _ => {
                return Err(quoted(
                    "the quoted client identifier given by the provider",
                    "\"my-app-id\"",
                ));
            }
        },
        "client_secret" => match text {
            Some(s)
                if s.starts_with(|c: char| c.is_ascii_uppercase())
                    && s.len() <= 64
                    && s.bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') =>
            {
                o.secret = s
            }
            _ => {
                let upper = name.to_ascii_uppercase();
                return Err((
                    format!("`[oidc.{name}] client_secret` must name a secret, never hold it"),
                    format!(
                        "write `client_secret = \"{upper}_CLIENT\"`: uppercase letters, digits and `_`; Lingot reads the value in the environment variable `LINGOT_SECRET_{upper}_CLIENT`"
                    ),
                ));
            }
        },
        "scopes" => {
            let words: Vec<&str> = text.as_deref().map(|s| s.split(' ').collect()).unwrap_or_default();
            let valid = text.as_ref().is_some_and(|s| s.len() <= 512)
                && words.iter().all(|w| {
                    !w.is_empty()
                        && w.len() <= 64
                        && w.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.:/".contains(&b))
                })
                && words.contains(&"openid")
                && words.contains(&"email");
            if !valid {
                return Err((
                    format!(
                        "`[oidc.{name}] scopes` must be quoted scopes separated by one space, `openid` and `email` among them"
                    ),
                    "write `scopes = \"openid email\"` (the default): Lingot needs the identity token and a verified e-mail address".to_string(),
                ));
            }
            let mut scopes: Vec<String> = Vec::new();
            for w in words {
                if !scopes.iter().any(|x| x == w) {
                    scopes.push(w.to_string());
                }
            }
            o.scopes = scopes;
        }
        "redirect_uri" => match text {
            Some(s) => o.redirect_uri = s,
            None => {
                return Err(quoted(
                    "the quoted URL of the callback, as registered at the provider",
                    &format!("\"https://app.example.com/_lingot/oidc/{name}/callback\""),
                ));
            }
        },
        "allow_http" => match val {
            "true" => o.allow_http = true,
            "false" => o.allow_http = false,
            _ => {
                return Err((
                    format!("`[oidc.{name}] allow_http` must be `true` or `false`"),
                    "remove the key: `allow_http = true` is only for a test provider on the local machine".to_string(),
                ));
            }
        },
        _ => {
            return Err((
                format!("unknown key `{key}` in `[oidc.{name}]`"),
                "keys are `issuer`, `client_id`, `client_secret`, `redirect_uri`, `scopes` and `allow_http`"
                    .to_string(),
            ));
        }
    }
    Ok(())
}

/// Une section `[oidc.<nom>]` complète et cohérente.
fn oidc_complete(o: &OidcProvider) -> Result<(), (String, String)> {
    let name = &o.name;
    let upper = name.to_ascii_uppercase();
    for (key, empty, example) in [
        (
            "issuer",
            o.issuer.is_empty(),
            "issuer = \"https://accounts.example.com\"".to_string(),
        ),
        (
            "client_id",
            o.client_id.is_empty(),
            "client_id = \"my-app-id\"".to_string(),
        ),
        (
            "client_secret",
            o.secret.is_empty(),
            format!("client_secret = \"{upper}_CLIENT\""),
        ),
        (
            "redirect_uri",
            o.redirect_uri.is_empty(),
            format!("redirect_uri = \"https://app.example.com/_lingot/oidc/{name}/callback\""),
        ),
    ] {
        if empty {
            return Err((
                format!("section `[oidc.{name}]` has no `{key}`"),
                format!("add `{example}`; a provider needs `issuer`, `client_id`, `client_secret` and `redirect_uri`"),
            ));
        }
    }
    let callback = format!("/_lingot/oidc/{name}/callback");
    let Some(redirect) = parse_http_url(&o.redirect_uri).filter(|u| u.target == callback) else {
        return Err((
            format!("`[oidc.{name}] redirect_uri` must be an absolute URL whose path is `{callback}`"),
            format!(
                "write `redirect_uri = \"https://app.example.com{callback}\"`, the public address of the application, and register the same URL at the provider"
            ),
        ));
    };
    let Some(issuer) = parse_http_url(&o.issuer) else {
        return Err((
            format!("`[oidc.{name}] issuer` is not a URL"),
            "write `issuer = \"https://accounts.example.com\"`".to_string(),
        ));
    };
    for (what, url) in [("issuer", &issuer), ("redirect_uri", &redirect)] {
        if url.https {
            continue;
        }
        if !url.loopback() {
            return Err((
                format!("`[oidc.{name}] {what}` uses `http://` outside the local machine"),
                "write `https://`: the sign-in travels over TLS; `http://` is only for a test provider on `localhost`, `127.0.0.1` or `[::1]`, with `allow_http = true`".to_string(),
            ));
        }
        if !o.allow_http {
            return Err((
                format!("`[oidc.{name}] {what}` uses `http://`"),
                "write `https://`, or add `allow_http = true` for a test provider on the local machine".to_string(),
            ));
        }
    }
    if o.allow_http && issuer.https {
        return Err((
            format!("`[oidc.{name}] allow_http = true` with an `https://` issuer"),
            "remove `allow_http`: it only admits a test provider on the local machine".to_string(),
        ));
    }
    Ok(())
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

/// Un entier TOML écrit avec des `_` entre ses chiffres (`1_000_000`).
fn underscored_int(v: &str) -> bool {
    v.contains('_')
        && !v.contains("__")
        && v.starts_with(|c: char| c.is_ascii_digit())
        && v.ends_with(|c: char| c.is_ascii_digit())
        && v.bytes().all(|b| b.is_ascii_digit() || b == b'_')
}

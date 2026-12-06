//! Lecture de `lingot.toml` : un sous-ensemble de TOML suffit (sections,
//! chaînes, entiers), lu à la main.

use crate::ir::{Config, Operator};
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
        password_min_length: 8,
        data_path: String::new(),
        timezone: "UTC".into(),
        proxies: 0,
        login_attempts_per_minute: 10,
        operator: None,
        max_file_bytes: crate::ir::UPLOAD_DEFAULT_BYTES,
    };
    // `[operator]` : les deux clés ou aucune. (valeur, ligne)
    let mut token_env: Option<String> = None;
    let mut op_header: Option<String> = None;
    let mut op_line: Option<usize> = None;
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
            if !matches!(section.as_str(), "server" | "auth" | "data" | "operator" | "uploads") {
                fail(
                    ln,
                    format!("unknown section `[{section}]`"),
                    "sections are `[server]`, `[auth]`, `[data]`, `[operator]` and `[uploads]`",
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
            _ => {
                fail(
                    ln,
                    format!("unknown key `{full}`"),
                    "keys are `name`, `[server] port`, `[server] timezone`, `[server] proxies`, `[auth] login_page`, `[auth] password_min_length`, `[auth] login_attempts_per_minute`, `[data] path`, `[operator] token_env`, `[operator] header`, `[uploads] max_file_bytes`",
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
    if cfg.data_path.is_empty() {
        cfg.data_path = format!("data/{}.redb", cfg.name);
    }
    ok.then_some(cfg)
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

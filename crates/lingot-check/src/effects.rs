//! Vérification des déclarations `effect` : un appel HTTP sortant dont le
//! schéma, l'hôte et le port sont fixés par la source, jamais par une donnée.
//!
//! Tout ce qui se décide avant l'exécution l'est ici : forme de l'URL,
//! en-têtes admis, place des secrets, types des arguments de `then` et de
//! `else`, et absence de boucle entre effets et actions.

use crate::compile::{Compiler, type_name};
use crate::ir::*;
use crate::{Unattended, unattended_action};
use lingot_syntax::Span;
use lingot_syntax::ast::{self, Expr, ExprKind};

/// Ce qu'un `perform` doit savoir d'un effet, connu avant la compilation des
/// actions : son nom et ses paramètres (`None` si leur déclaration est
/// fautive, déjà signalée).
#[derive(Clone, Debug)]
pub struct Sig {
    pub name: String,
    pub params: Option<Vec<ParamDef>>,
}

/// En-têtes que la source ne pose pas : ceux de la connexion, que le client
/// calcule, et ceux que Lingot écrit lui-même.
const FORBIDDEN_HEADERS: [&str; 13] = [
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
    "keep-alive",
    "proxy-connection",
    "te",
    "trailer",
    "upgrade",
    "expect",
    "content-type",
    "idempotency-key",
    "user-agent",
];

const SECRET_FORM: &str = "write `header \"Authorization\" = 'Bearer ' || secret('API_KEY')` in an `effect`: the value comes from the environment variable `LINGOT_SECRET_API_KEY` and never enters the database, a page or a log";

/// E0803 : `secret(...)` ailleurs que dans la valeur d'un en-tête d'effet.
pub(crate) fn misplaced_secret(c: &mut Compiler, span: Span) {
    c.err(
        "E0803",
        span,
        "`secret(...)` is only read by a `header` of an `effect`",
        SECRET_FORM,
    );
}

/// Relève les signatures des effets et vérifie leurs noms et paramètres.
pub(crate) fn signatures(c: &mut Compiler, decls: &[&ast::EffectDecl]) -> Vec<Sig> {
    let mut out: Vec<Sig> = Vec::new();
    for e in decls {
        crate::reserved_prefix(c, &e.name, "effect");
        if out.iter().any(|s| s.name == e.name.name) {
            c.err(
                "E0207",
                e.name.span,
                format!("effect `{}` is declared twice", e.name.name),
                "keep one, or choose another effect name",
            );
            continue;
        }
        let mut ok = true;
        for p in &e.params {
            if p.ty.name == "file" {
                c.err(
                    "E0801",
                    p.ty.span,
                    format!("parameter `{}` of effect `{}` cannot be a `file`", p.name.name, e.name.name),
                    "an effect sends text, numbers, booleans, dates and identifiers; pass the `id` of the row or a text instead",
                );
                ok = false;
            }
            if let Some((_, span)) = &p.else_code {
                c.err(
                    "E0510",
                    *span,
                    format!("parameter `{}` of an effect cannot have `else '<code>'`", p.name.name),
                    "remove `else '...'`: only a page parameter read from the query string takes it",
                );
                ok = false;
            }
        }
        let params = crate::params(c, &e.params, &[]).filter(|_| ok);
        out.push(Sig {
            name: e.name.name.clone(),
            params,
        });
    }
    out
}

pub(crate) struct Url {
    pub(crate) https: bool,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) path: Vec<EffectSeg>,
    /// Issue #12 : le nom de l'origine lue dans l'environnement.
    pub(crate) origin: Option<String>,
}

/// L'URL d'un effet : littérale, ou `{origin:NOM}` suivi d'un chemin
/// littéral. L'origine se lit au démarrage (`resolve_origin`).
pub(crate) fn parse_effect_url(url: &str, params: &[ParamDef]) -> Result<Url, (String, String)> {
    let Some(rest) = url.strip_prefix("{origin:") else {
        return parse_url(url, params);
    };
    let form = "write `\"{origin:MAIL}/v1/messages\"`: an upper-case name, then a literal path; set `LINGOT_ORIGIN_MAIL=https://mail.example.com` (scheme, host, optional port and path prefix) where the server runs";
    let Some((name, path)) = rest.split_once('}') else {
        return Err((
            format!("effect URL `{url}` has a malformed `{{origin:NAME}}`"),
            form.to_string(),
        ));
    };
    let name_ok = !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    if !name_ok || !(path.is_empty() || path.starts_with('/')) {
        return Err((
            format!("effect URL `{url}` has a malformed `{{origin:NAME}}`"),
            form.to_string(),
        ));
    }
    let mut u = parse_url(&format!("https://origin.invalid{path}"), params)?;
    if path.is_empty() {
        // `"{origin:MAIL}"` seul : l'origine elle-même, posée au démarrage
        // (`lingot_web::apply_origin`), sans `/` ajouté.
        u.path.clear();
    }
    u.host = String::new();
    u.port = 0;
    u.origin = Some(name.to_string());
    Ok(u)
}

/// Issue #12 : l'origine lue dans l'environnement, `https://hôte[:port][/préfixe]`
/// (ou `http://` vers la boucle locale), sans paramètre, requête ni
/// fragment. Rend (https, hôte, port, préfixe sans `/` final).
pub fn resolve_origin(value: &str) -> Result<(bool, String, u16, String), String> {
    let u = parse_url(value.trim_end_matches('/'), &[]).map_err(|(m, _)| m)?;
    let mut prefix = String::new();
    for seg in &u.path {
        match seg {
            EffectSeg::Lit(l) => prefix.push_str(l),
            EffectSeg::Param(_) => return Err(format!("origin `{value}` has a `{{param}}`")),
        }
    }
    Ok((u.https, u.host, u.port, prefix.trim_end_matches('/').to_string()))
}

const URL_FORM: &str = "write a literal URL such as `\"https://api.example.com/v1/items/{id}\"`: `https://`, a host name, an optional port, then a path whose `{name}` segments are parameters of the effect";

/// Découpe l'URL littérale. Rend (message, correction) si elle est refusée.
pub(crate) fn parse_url(url: &str, params: &[ParamDef]) -> Result<Url, (String, String)> {
    let bad = |msg: String| Err((msg, URL_FORM.to_string()));
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return bad(format!("effect URL `{url}` must start with `https://`"));
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if authority.contains(['@', '{', '}', '?', '#']) || authority.is_empty() {
        return Err((
            format!("effect URL `{url}` has no fixed host"),
            "the host is written in full in the source and never comes from a parameter: `\"https://api.example.com/users/{id}\"`; no `user:password@`, no `{param}` before the first `/` of the path; for a host set where the server runs, write `\"{origin:MAIL}/v1/messages\"` and `LINGOT_ORIGIN_MAIL`".to_string(),
        ));
    }
    let (host, port_text) = if let Some(r) = authority.strip_prefix("[::1]") {
        ("::1".to_string(), r.strip_prefix(':'))
    } else if authority.starts_with('[') {
        return bad(format!("effect URL `{url}` names an IPv6 address other than `[::1]`"));
    } else {
        match authority.split_once(':') {
            Some((h, p)) => (h.to_ascii_lowercase(), Some(p)),
            None => (authority.to_ascii_lowercase(), None),
        }
    };
    if authority.starts_with("[::1]") && authority.len() > 5 && port_text.is_none() {
        return bad(format!("effect URL `{url}` has a malformed host"));
    }
    let host_ok = host == "::1"
        || (host.len() <= 253
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }));
    if !host_ok {
        return bad(format!("effect URL `{url}` has a malformed host"));
    }
    let port = match port_text {
        None => {
            if https {
                443
            } else {
                80
            }
        }
        Some(p) => match p.parse::<u16>() {
            Ok(n) if n > 0 && p.bytes().all(|b| b.is_ascii_digit()) => n,
            _ => return bad(format!("effect URL `{url}` has a malformed port")),
        },
    };
    if !https && !matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1") {
        return Err((
            format!("effect URL `{url}` uses `http://` outside the local machine"),
            format!(
                "write `https://{}`: an effect speaks TLS; plain `http://` is only for `localhost`, `127.0.0.1` and `[::1]`",
                &url["http://".len()..]
            ),
        ));
    }
    if path.contains(['?', '#']) {
        return Err((
            format!("effect URL `{url}` carries a query string or a fragment"),
            "end the URL at its path and give the query separately, each value encoded: `query (page => :page, \"api-version\" => '2')`".to_string(),
        ));
    }
    let mut segs: Vec<EffectSeg> = Vec::new();
    let mut lit = String::new();
    let bytes = path.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'{' => {
                let Some(len) = path[i + 1..].find('}') else {
                    return bad(format!("effect URL `{url}` has a `{{` without `}}`"));
                };
                let name = &path[i + 1..i + 1 + len];
                let Some(pi) = params.iter().position(|p| p.name == name) else {
                    let known: Vec<String> = params.iter().map(|p| format!("`{{{}}}`", p.name)).collect();
                    return Err((
                        format!("effect URL `{url}` names `{{{name}}}`, which is not a parameter of the effect"),
                        if known.is_empty() {
                            format!("declare the parameter: `effect name({name} text) as ...`")
                        } else {
                            format!("use one of {}, or declare `{name}` as a parameter", known.join(", "))
                        },
                    ));
                };
                if params[pi].nullable {
                    return Err((
                        format!("parameter `{name}` of the effect URL `{url}` may be null"),
                        format!("declare `{name}` without the default `null`: a path segment always has a value"),
                    ));
                }
                if !lit.is_empty() {
                    segs.push(EffectSeg::Lit(std::mem::take(&mut lit)));
                }
                segs.push(EffectSeg::Param(pi));
                i += len + 2;
                continue;
            }
            b'%' => {
                let hex = bytes.get(i + 1..i + 3);
                if !hex.is_some_and(|h| h.iter().all(|x| x.is_ascii_hexdigit())) {
                    return bad(format!("effect URL `{url}` has a `%` that is not a percent-encoding"));
                }
            }
            _ if b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&b) => {}
            _ => {
                return Err((
                    format!("effect URL `{url}` has a character that a path cannot carry"),
                    "percent-encode it in the literal (a space is `%20`), or pass the value as a `{param}`, which Lingot encodes".to_string(),
                ));
            }
        }
        lit.push(b as char);
        i += 1;
    }
    if !lit.is_empty() {
        segs.push(EffectSeg::Lit(lit));
    }
    Ok(Url {
        https,
        host,
        port,
        path: segs,
        origin: None,
    })
}

/// Refuse (E0223) un paramètre `json` là où l'effet écrit du texte : en-tête,
/// segment du chemin, valeur de `query` (rapport n° 29, M1). Seul le corps
/// `json (...)` reçoit un document, inséré tel quel. Rend `true` si refusé.
fn json_as_text(c: &mut Compiler, params: &[ParamDef], pi: usize, span: Span, place: &str) -> bool {
    if params[pi].ty != ColType::Json {
        return false;
    }
    let name = &params[pi].name;
    c.err(
        "E0223",
        span,
        format!("parameter `:{name}` is a `json` and cannot be {place} of an effect"),
        format!(
            "read a field with `json_text(...)` in the action and pass it as a `text` parameter of the effect: `perform e(r => json_text(:{name}, '/ref'))`; only the body takes the whole document: `json (doc => :{name})`"
        ),
    );
    true
}

fn param_index(c: &mut Compiler, e: &ast::EffectDecl, params: &[ParamDef], name: &str, span: Span) -> Option<usize> {
    let found = params.iter().position(|p| p.name == name);
    if found.is_none() {
        let known: Vec<String> = params.iter().map(|p| format!("`:{}`", p.name)).collect();
        c.err(
            "E0801",
            span,
            format!("effect `{}` has no parameter `:{name}`", e.name.name),
            if known.is_empty() {
                format!("declare it: `effect {}({name} text) as ...`", e.name.name)
            } else {
                format!("its parameters are {}", known.join(", "))
            },
        );
    }
    found
}

/// Valeur d'une paire de `query` ou de `json` : un paramètre ou un littéral.
fn pair_value(
    c: &mut Compiler,
    e: &ast::EffectDecl,
    params: &[ParamDef],
    value: &Expr,
    what: &str,
) -> Option<EffectValue> {
    match &value.kind {
        ExprKind::Param(name) => param_index(c, e, params, name, value.span).map(EffectValue::Param),
        ExprKind::Null => Some(EffectValue::Const(Value::Null)),
        ExprKind::Bool(b) => Some(EffectValue::Const(Value::Bool(*b))),
        ExprKind::Int(n) => Some(EffectValue::Const(Value::Int(*n))),
        ExprKind::Str(s) => Some(EffectValue::Const(Value::text(s))),
        ExprKind::Call { name, .. } if name == "secret" => {
            misplaced_secret(c, value.span);
            None
        }
        _ => {
            c.err(
                "E0801",
                value.span,
                format!("a `{what}` value of an effect is a parameter or a literal"),
                format!("write `{what} (key => :param, other => 'literal')`; compute the value in the action and pass it to `perform`"),
            );
            None
        }
    }
}

fn pairs(
    c: &mut Compiler,
    e: &ast::EffectDecl,
    params: &[ParamDef],
    list: &[ast::EffectPair],
    what: &str,
) -> Option<Vec<(String, EffectValue)>> {
    let mut out: Vec<(String, EffectValue)> = Vec::new();
    let mut ok = true;
    for p in list {
        if p.key.is_empty() || p.key.chars().any(|ch| ch.is_control()) {
            c.err(
                "E0801",
                p.span,
                format!("a `{what}` key cannot be empty or hold a control character"),
                format!("write `{what} (name => :param)` or `{what} (\"quoted-name\" => :param)`"),
            );
            ok = false;
            continue;
        }
        if out.iter().any(|x| x.0 == p.key) {
            c.err(
                "E0801",
                p.span,
                format!("`{what}` gives the key `{}` twice", p.key),
                "keep one value per key",
            );
            ok = false;
            continue;
        }
        match pair_value(c, e, params, &p.value, what) {
            Some(EffectValue::Param(pi))
                if what == "query" && json_as_text(c, params, pi, p.value.span, "a `query` value") =>
            {
                ok = false
            }
            Some(v) => out.push((p.key.clone(), v)),
            None => ok = false,
        }
    }
    ok.then_some(out)
}

const HEADER_FORM: &str = "a header value joins text literals, parameters and `secret('NAME')` with `||`: `header \"Authorization\" = 'Bearer ' || secret('API_KEY')`";

/// Aplatit la valeur d'un en-tête en morceaux.
fn header_parts(
    c: &mut Compiler,
    e: &ast::EffectDecl,
    params: &[ParamDef],
    value: &Expr,
    secrets: &mut Vec<String>,
    out: &mut Vec<EffectText>,
) -> bool {
    match &value.kind {
        ExprKind::Concat(a, b) => {
            // Les deux côtés sont vérifiés, même si le premier est fautif.
            let left = header_parts(c, e, params, a, secrets, out);
            header_parts(c, e, params, b, secrets, out) && left
        }
        ExprKind::Str(s) => {
            if s.chars().any(|ch| ch.is_control()) {
                c.err(
                    "E0801",
                    value.span,
                    "a header value cannot hold a line break or a control character",
                    "remove it: one header, one line",
                );
                return false;
            }
            out.push(EffectText::Lit(s.clone()));
            true
        }
        ExprKind::Param(name) => {
            let Some(pi) = param_index(c, e, params, name, value.span) else {
                return false;
            };
            if params[pi].nullable {
                c.err(
                    "E0801",
                    value.span,
                    format!("parameter `:{name}` may be null and cannot build a header"),
                    format!("declare `{name}` without the default `null`"),
                );
                return false;
            }
            if json_as_text(c, params, pi, value.span, "a header value") {
                return false;
            }
            out.push(EffectText::Param(pi));
            true
        }
        ExprKind::Call {
            name,
            args,
            star: false,
            filter: None,
        } if name == "secret" => {
            let secret = match args.as_slice() {
                [
                    Expr {
                        kind: ExprKind::Str(s), ..
                    },
                ] if s.len() <= 64
                    && s.starts_with(|ch: char| ch.is_ascii_uppercase())
                    && s.bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') =>
                {
                    s
                }
                _ => {
                    c.err(
                        "E0801",
                        value.span,
                        "`secret` takes one literal name: uppercase letters, digits and `_`, starting with a letter",
                        "write `secret('API_KEY')`: the name of the secret, never its value; Lingot reads the environment variable `LINGOT_SECRET_API_KEY`",
                    );
                    return false;
                }
            };
            let si = secrets.iter().position(|x| x == secret).unwrap_or_else(|| {
                secrets.push(secret.clone());
                secrets.len() - 1
            });
            out.push(EffectText::Secret(si));
            true
        }
        _ => {
            c.err(
                "E0801",
                value.span,
                "this expression cannot build a header value",
                HEADER_FORM,
            );
            false
        }
    }
}

/// Les arguments d'un `then` ou d'un `else`, un par paramètre de l'action.
fn call_args(
    c: &mut Compiler,
    e: &ast::EffectDecl,
    params: &[ParamDef],
    call: &ast::EffectCall,
    action: &Action,
) -> Option<Vec<EffectArg>> {
    let mut given: Vec<Option<EffectArg>> = vec![None; action.params.len()];
    // Arguments fautifs : déjà signalés, pas « manquants » en plus.
    let mut faulty = vec![false; action.params.len()];
    let mut ok = true;
    for (name, value) in &call.args {
        let Some(ai) = action.params.iter().position(|p| p.name == name.name) else {
            let known: Vec<String> = action.params.iter().map(|p| format!("`{}`", p.name)).collect();
            c.err(
                "E0801",
                name.span,
                format!("action `{}` has no parameter `{}`", action.name, name.name),
                if known.is_empty() {
                    format!("call it without argument: `{}()`", action.name)
                } else {
                    format!("its parameters are {}", known.join(", "))
                },
            );
            ok = false;
            continue;
        };
        if given[ai].is_some() {
            c.err(
                "E0801",
                name.span,
                format!("argument `{}` is given twice", name.name),
                "keep one",
            );
            ok = false;
            continue;
        }
        faulty[ai] = true;
        let want = &action.params[ai];
        let wn = type_name(&c.schema, want.ty);
        // (argument, type, peut être nul)
        let arg: Option<(EffectArg, Option<ColType>, bool)> = match &value.kind {
            ExprKind::Column {
                table: Some(t),
                name: field,
            } if t == "response" => match field.as_str() {
                "status" => Some((EffectArg::Status, Some(ColType::Int), false)),
                "body" => Some((EffectArg::Body, Some(ColType::Text), false)),
                // Le corps analysé : nul s'il n'est pas un document `json` valide.
                "json" => Some((EffectArg::Json, Some(ColType::Json), true)),
                other => {
                    c.err(
                        "E0801",
                        value.span,
                        format!("`response.{other}` does not exist"),
                        "an answer gives `response.status` (an `int`, 0 without answer), `response.body` (a `text`, at most 65536 bytes) and `response.json` (the body as a `json` value, null when it is not valid JSON or longer than 65536 bytes; pass it to a parameter declared `<name> json = null`)",
                    );
                    None
                }
            },
            ExprKind::Param(p) => param_index(c, e, params, p, value.span)
                .map(|pi| (EffectArg::Param(pi), Some(params[pi].ty), params[pi].nullable)),
            ExprKind::Null | ExprKind::Bool(_) | ExprKind::Int(_) | ExprKind::Dec(..) | ExprKind::Str(_) => {
                c.literal(value, Some(want.ty)).and_then(|t| match t.e {
                    CExpr::Const(v) => Some((EffectArg::Const(v), t.ty, t.nullable)),
                    _ => None,
                })
            }
            ExprKind::Call { name, .. } if name == "secret" => {
                misplaced_secret(c, value.span);
                None
            }
            _ => {
                c.err(
                    "E0801",
                    value.span,
                    "an argument of `then` or `else` is a parameter of the effect, a literal, `response.status`, `response.body` or `response.json`",
                    "write `then action_name(id => :id, status => response.status, body => response.body)`; the action computes the rest",
                );
                None
            }
        };
        let Some((arg, ty, nullable)) = arg else {
            ok = false;
            continue;
        };
        if let Some(ty) = ty
            && ty != want.ty
        {
            let gn = type_name(&c.schema, ty);
            c.err(
                "E0801",
                value.span,
                format!(
                    "argument `{}` of `{}`: expected `{wn}`, found `{gn}`",
                    name.name, action.name
                ),
                format!("pass a value of type `{wn}`; types never convert implicitly"),
            );
            ok = false;
            continue;
        }
        if nullable && !want.nullable {
            c.err(
                "E0801",
                value.span,
                format!(
                    "argument `{}` of `{}` may be null, but the parameter is not",
                    name.name, action.name
                ),
                format!(
                    "declare it `{} {wn} = null` in the action, or pass a value that is never null",
                    name.name
                ),
            );
            ok = false;
            continue;
        }
        given[ai] = Some(arg);
    }
    // Rapport n° 84, m14 : un paramètre `= absent` que l'appel ne nomme pas
    // est absent ; son drapeau suit les paramètres déclarés.
    let flags: Vec<EffectArg> = action
        .absent
        .iter()
        .map(|&i| EffectArg::Const(Value::Bool(given[i].is_none())))
        .collect();
    let mut out = Vec::with_capacity(given.len() + flags.len());
    for ((p, g), faulty) in action.params.iter().zip(given).zip(faulty) {
        match g {
            Some(a) => out.push(a),
            None if faulty => {}
            None if p.required => {
                c.err(
                    "E0801",
                    call.action.span,
                    format!("action `{}` needs the argument `{}`", action.name, p.name),
                    format!("add `{} => <value>` to the call", p.name),
                );
                ok = false;
            }
            None => out.push(EffectArg::Const(p.default.clone())),
        }
    }
    out.extend(flags);
    ok.then_some(out)
}

const THEN_RULES: Unattended = Unattended {
    code: "E0801",
    subject: "effect target",
    runner: "an effect",
    verb: "call",
    done: "called by an effect",
};

/// Vérifie les déclarations `effect`. `sigs` vient de `signatures`, dans le
/// même ordre : l'indice d'un effet est celui que ses `perform` désignent.
pub(crate) fn compile(
    c: &mut Compiler,
    decls: &[&ast::EffectDecl],
    sigs: &[Sig],
    views: &[Option<View>],
    actions: &[Option<Action>],
) -> Vec<Effect> {
    let mut out: Vec<Effect> = Vec::new();
    for sig in sigs {
        let Some(e) = decls.iter().find(|d| d.name.name == sig.name) else {
            continue;
        };
        let Some(params) = &sig.params else { continue };
        let mut ok = true;
        let url = match parse_effect_url(&e.url.0, params) {
            Ok(u) => {
                let mut fit = true;
                for seg in &u.path {
                    if let EffectSeg::Param(pi) = seg {
                        fit &= !json_as_text(c, params, *pi, e.url.1, "a path segment");
                    }
                }
                fit.then_some(u)
            }
            Err((msg, fix)) => {
                c.err("E0801", e.url.1, msg, fix);
                None
            }
        };
        let query = pairs(c, e, params, &e.query, "query");
        let mut secrets: Vec<String> = Vec::new();
        let mut headers: Vec<(String, Vec<EffectText>)> = Vec::new();
        for h in &e.headers {
            let lower = h.name.to_ascii_lowercase();
            let token = !h.name.is_empty() && h.name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
            if !token {
                c.err(
                    "E0801",
                    h.span,
                    format!("`{}` is not a header name", h.name),
                    "a header name holds letters, digits and `-`: `header \"X-Api-Key\" = ...`",
                );
                ok = false;
            } else if FORBIDDEN_HEADERS.contains(&lower.as_str()) {
                c.err(
                    "E0801",
                    h.span,
                    format!("header `{}` is written by Lingot, not by the source", h.name),
                    "remove it: Lingot sets `Host`, `Content-Length`, `Connection`, `User-Agent: lingot`, `Idempotency-Key: <job id>` and, with `json (...)`, `Content-Type: application/json`",
                );
                ok = false;
            } else if headers.iter().any(|x| x.0.eq_ignore_ascii_case(&h.name)) {
                c.err(
                    "E0801",
                    h.span,
                    format!("header `{}` is given twice", h.name),
                    "keep one `header` per name",
                );
                ok = false;
            }
            let mut parts = Vec::new();
            if header_parts(c, e, params, &h.value, &mut secrets, &mut parts) {
                headers.push((h.name.clone(), parts));
            } else {
                ok = false;
            }
        }
        let json = match &e.json {
            None => Some(None),
            Some((_, span)) if matches!(e.method, Method::Get | Method::Delete) => {
                c.err(
                    "E0801",
                    *span,
                    format!("a `{}` effect has no body", e.method.word()),
                    "remove `json (...)`, pass the values with `query (...)`, or use `post`, `put` or `patch`",
                );
                None
            }
            Some((list, _)) => pairs(c, e, params, list, "json").map(Some),
        };
        let retry = match e.retry {
            None => EFFECT_RETRY_DEFAULT,
            Some((n, _)) if (1..=u64::from(EFFECT_RETRY_MAX)).contains(&n) => n as u32,
            Some((n, span)) => {
                c.err(
                    "E0801",
                    span,
                    format!("`retry {n}` is out of range"),
                    format!(
                        "give the total number of attempts, from 1 to {EFFECT_RETRY_MAX}: `retry 5` (the default); `retry 1` never retries"
                    ),
                );
                ok = false;
                EFFECT_RETRY_DEFAULT
            }
        };
        let target = |c: &mut Compiler, call: &Option<ast::EffectCall>| -> Option<Option<EffectCall>> {
            let Some(call) = call else { return Some(None) };
            let (ai, fit) = unattended_action(c, &THEN_RULES, &call.action, views, actions)?;
            let action = actions[ai].as_ref()?;
            let args = call_args(c, e, params, call, action)?;
            fit.then_some(Some(EffectCall { action: ai, args }))
        };
        let then = target(c, &e.then);
        let els = target(c, &e.els);
        let (Some(url), Some(query), Some(json), Some(then), Some(els), true) = (url, query, json, then, els, ok)
        else {
            continue;
        };
        out.push(Effect {
            name: sig.name.clone(),
            params: params.clone(),
            method: e.method,
            https: url.https,
            host: url.host,
            port: url.port,
            path: url.path,
            query,
            headers,
            json,
            retry,
            retry_every: e.retry_every.map(|(m, _)| (m / 1_000_000) as u64),
            then,
            els,
            secrets,
            origin: url.origin,
        });
    }
    // Les indices des `perform` suivent `sigs` : un effet écarté rend le
    // programme invalide de toute façon (son erreur est émise).
    if out.len() == sigs.len() {
        cycles(c, decls, &out, actions);
    }
    out
}

/// Refuse une boucle : un effet dont l'action `then` ou `else` relance,
/// directement ou non, le même effet tournerait sans fin.
fn cycles(c: &mut Compiler, decls: &[&ast::EffectDecl], effects: &[Effect], actions: &[Option<Action>]) {
    // Effets qu'une action lance.
    let performed = |ai: usize| -> Vec<usize> {
        actions[ai].as_ref().map_or(Vec::new(), |a| {
            a.stmts
                .iter()
                .filter_map(|s| match s {
                    CStmt::Perform { effect, .. } => Some(*effect),
                    _ => None,
                })
                .collect()
        })
    };
    let next = |ei: usize| -> Vec<usize> {
        let e = &effects[ei];
        e.then
            .iter()
            .chain(&e.els)
            .flat_map(|call| performed(call.action))
            .collect()
    };
    for start in 0..effects.len() {
        let mut seen = vec![false; effects.len()];
        let mut stack = next(start);
        let mut looped = false;
        while let Some(ei) = stack.pop() {
            if ei == start {
                looped = true;
                break;
            }
            if !std::mem::replace(&mut seen[ei], true) {
                stack.extend(next(ei));
            }
        }
        if looped && let Some(d) = decls.iter().find(|d| d.name.name == effects[start].name) {
            c.err(
                "E0801",
                d.name.span,
                format!(
                    "effect `{}` starts itself again through its `then` or `else` action",
                    d.name.name
                ),
                "break the loop: an action reached by `then` or `else` must not `perform` an effect that leads back to it; to try again later, rely on `retry n`, or on a `schedule` that reads what is left to send",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(name: &str, nullable: bool) -> ParamDef {
        ParamDef {
            name: name.into(),
            ty: ColType::Text,
            required: !nullable,
            nullable,
            default: Value::Null,
        }
    }

    #[test]
    fn url_is_split_into_fixed_host_and_path_segments() {
        let params = [text("id", false), text("opt", true)];
        let u = parse_url("https://API.example.com/v1/items/{id}/x%20y", &params).unwrap();
        assert!(u.https);
        assert_eq!((u.host.as_str(), u.port), ("api.example.com", 443));
        assert_eq!(
            u.path,
            [
                EffectSeg::Lit("/v1/items/".into()),
                EffectSeg::Param(0),
                EffectSeg::Lit("/x%20y".into())
            ]
        );
        let u = parse_url("https://api.example.com:8443", &params).unwrap();
        assert_eq!((u.port, &u.path), (8443, &vec![EffectSeg::Lit("/".into())]));
        for (url, host, port) in [
            ("http://localhost:9000/a", "localhost", 9000),
            ("http://127.0.0.1/a", "127.0.0.1", 80),
            ("http://[::1]:81/a", "::1", 81),
            ("https://[::1]/a", "::1", 443),
        ] {
            let u = parse_url(url, &params).unwrap();
            assert_eq!(
                (u.host.as_str(), u.port, u.https),
                (host, port, url.starts_with("https"))
            );
        }
    }

    #[test]
    fn urls_that_could_move_the_call_elsewhere_are_refused() {
        let params = [text("id", false), text("opt", true)];
        for url in [
            "ftp://example.com/",
            "example.com/a",
            "http://example.com/a",
            "http://localhost.example.com/a",
            "http://127.0.0.1.example.com/a",
            "https://{id}/a",
            "https://{id}.example.com/a",
            "https://user:pw@example.com/a",
            "https://example.com@evil.example/a",
            "https:///a",
            "https://exa mple.com/a",
            "https://example..com/a",
            "https://-example.com/a",
            "https://example.com:0/a",
            "https://example.com:99999/a",
            "https://example.com:80x/a",
            "https://[2001:db8::1]/a",
            "https://[::1]x/a",
            "https://example.com/a?b=1",
            "https://example.com/a#b",
            "https://example.com/a b",
            "https://example.com/a%zz",
            "https://example.com/a%2",
            "https://example.com/{nope}",
            "https://example.com/{opt}",
            "https://example.com/{id",
            "https://example.com/a\\b",
            "https://example.com/é",
        ] {
            let got = parse_url(url, &params);
            assert!(got.is_err(), "{url} must be refused");
            let (msg, fix) = got.err().unwrap();
            assert!(!msg.is_empty() && !fix.is_empty(), "{url}");
        }
    }
}

#[cfg(test)]
mod origin_tests {
    use super::*;

    #[test]
    fn an_origin_url_is_read_from_its_name_then_a_literal_path() {
        let u = parse_effect_url("{origin:MAIL_1}/v1/send", &[]).unwrap();
        assert_eq!((u.origin.as_deref(), u.host.as_str()), (Some("MAIL_1"), ""));
        for bad in ["{origin:mail}/x", "{origin:}/x", "{origin:A}x", "{origin:A"] {
            assert!(parse_effect_url(bad, &[]).is_err(), "{bad}");
        }
        assert_eq!(
            resolve_origin("http://127.0.0.1:8099/mail/").unwrap(),
            (false, "127.0.0.1".into(), 8099, "/mail".into())
        );
        assert_eq!(resolve_origin("https://api.example.com").unwrap().3, "");
        for bad in ["http://example.com", "https://a.b/x?y", "ftp://a", "https://a.b/{p}"] {
            assert!(resolve_origin(bad).is_err(), "{bad}");
        }
    }
}

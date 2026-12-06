//! Pages, gabarits, formulaires et exposition JSON.

use crate::compile::{Compiler, type_name};
use crate::ir::*;
use lingot_syntax::Span;
use lingot_syntax::ast::{self, ExprKind};
use lingot_syntax::template::{TExpr, TNode, Template};
use std::collections::HashMap;

enum RawSeg {
    Lit(String),
    Param(String),
}

fn parse_path(c: &mut Compiler, path: &str, span: Span, code: &'static str) -> Option<Vec<RawSeg>> {
    let fix = "write a path such as \"/lists/{list_id}/items\": segments of letters, digits, `-`, `_`, `.`, or a whole-segment `{param}`";
    if !path.starts_with('/') {
        c.err(code, span, format!("path \"{path}\" must start with `/`"), fix);
        return None;
    }
    if path == "/" {
        return Some(Vec::new());
    }
    let mut segs = Vec::new();
    for s in path[1..].split('/') {
        if let Some(inner) = s.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
            if inner.is_empty()
                || !inner
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            {
                c.err(code, span, format!("invalid path parameter `{s}` in \"{path}\""), fix);
                return None;
            }
            segs.push(RawSeg::Param(inner.to_string()));
        } else if s.is_empty()
            || s == "."
            || s == ".."
            || !s
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~'))
        {
            c.err(code, span, format!("invalid segment `{s}` in path \"{path}\""), fix);
            return None;
        } else {
            segs.push(RawSeg::Lit(s.to_string()));
        }
    }
    Some(segs)
}

fn shape(segs: &[RawSeg]) -> String {
    segs.iter()
        .map(|s| match s {
            RawSeg::Lit(l) => format!("/{l}"),
            RawSeg::Param(_) => "/{}".to_string(),
        })
        .collect()
}

#[derive(Clone)]
enum LoadTy {
    One(Vec<Field>),
    Rows(Vec<Field>, bool),
}

struct TEnv<'a> {
    loads: Vec<(String, LoadTy)>,
    params: &'a [ParamDef],
    /// Variables de boucle visibles : (nom, champs, emplacement).
    vars: Vec<(String, Vec<Field>, usize)>,
    nvars: usize,
    templates: &'a HashMap<String, (Template, u32)>,
    actions: &'a [Option<Action>],
    include_stack: Vec<String>,
    /// Compilation de la valeur d'un `lingot-then`.
    in_then: bool,
}

enum Resolved {
    Scalar(Src, ColType),
    List(Src, Vec<Field>),
}

#[allow(clippy::too_many_arguments)]
pub fn compile_pages(
    c: &mut Compiler,
    pages: &[&ast::PageDecl],
    downloads: &[&ast::DownloadDecl],
    exposes: &[&ast::ExposeDecl],
    views: &[Option<View>],
    actions: &[Option<Action>],
    templates: &HashMap<String, (Template, u32)>,
    config: Option<&Config>,
) -> (Vec<Page>, Vec<Api>, Vec<Download>) {
    let mut out = Vec::new();
    let mut shapes: HashMap<String, String> = HashMap::new();
    for p in pages {
        let Some(raw) = parse_path(c, &p.path, p.span, "E0508") else {
            continue;
        };
        if let Some(RawSeg::Lit(first)) = raw.first()
            && matches!(first.as_str(), "api" | "_action" | "_lingot" | "static")
        {
            c.err(
                "E0508",
                p.span,
                format!("page path \"{}\" uses the reserved prefix `/{first}`", p.path),
                "choose another path; `/api/` is for `expose`, `/static/` serves the files of `static/`, `/_action/` and `/_lingot/` belong to Lingot",
            );
            continue;
        }
        let sh = shape(&raw);
        if let Some(prev) = shapes.get(&sh) {
            c.err(
                "E0508",
                p.span,
                format!("page \"{}\" conflicts with page \"{prev}\"", p.path),
                "give each page a distinct path",
            );
            continue;
        }
        shapes.insert(sh, p.path.clone());
        let Some(params) = crate::params(c, &p.params, &[]) else {
            continue;
        };
        let mut ok = crate::no_file_params(c, &p.params, "page");
        let mut segs = Vec::new();
        for s in raw {
            match s {
                RawSeg::Lit(l) => segs.push(Seg::Lit(l)),
                RawSeg::Param(name) => match params.iter().position(|x| x.name == name) {
                    Some(i) if segs.contains(&Seg::Param(i)) => {
                        c.err(
                            "E0508",
                            p.span,
                            format!("path parameter `{{{name}}}` appears twice"),
                            "use each parameter once in the path",
                        );
                        ok = false;
                    }
                    Some(i) => {
                        if !params[i].required {
                            c.err(
                                "E0508",
                                p.span,
                                format!("path parameter `{name}` has a default"),
                                format!("a path segment is always present: declare `{name} <type>` without a default"),
                            );
                            ok = false;
                        }
                        segs.push(Seg::Param(i));
                    }
                    None => {
                        c.err(
                            "E0508",
                            p.span,
                            format!("path parameter `{{{name}}}` is not declared"),
                            format!("add `{name} <type>` to the page's parameter list"),
                        );
                        ok = false;
                    }
                },
            }
        }
        // Chargements.
        let mut loads: Vec<Load> = Vec::new();
        let mut load_tys: Vec<(String, LoadTy)> = Vec::new();
        // Un chargement en erreur : les chemins du gabarit qui en dépendent
        // ne sont pas signalés en plus.
        let mut load_failed = false;
        for l in &p.loads {
            if loads.iter().any(|x| x.name == l.name.name)
                || matches!(l.name.name.as_str(), "params" | "session" | "request")
            {
                c.err(
                    "E0207",
                    l.name.span,
                    format!("load name `{}` is already used or reserved", l.name.name),
                    "choose a distinct name (`params`, `session` and `request` are reserved)",
                );
                ok = false;
                continue;
            }
            let Some(vi) = views
                .iter()
                .position(|v| v.as_ref().is_some_and(|v| v.name == l.view.name))
            else {
                if !views.iter().any(|v| v.is_none()) {
                    let mut names: Vec<&str> = views.iter().flatten().map(|v| v.name.as_str()).collect();
                    names.sort();
                    c.err(
                        "E0211",
                        l.view.span,
                        format!("unknown view `{}`", l.view.name),
                        format!("declared views: {}", names.join(", ")),
                    );
                }
                ok = false;
                load_failed = true;
                continue;
            };
            let Some(view) = views[vi].as_ref() else {
                load_failed = true;
                continue;
            };
            if view.policy == Policy::Operator {
                c.err(
                    "E0306",
                    l.view.span,
                    format!("page \"{}\" loads view `{}`, whose policy is `operator`", p.path, view.name),
                    format!(
                        "an `operator` view is reached by `expose` only: write `expose view {} as get \"/_ops/{}\";`, or give the view another policy",
                        view.name, view.name
                    ),
                );
                ok = false;
                load_failed = true;
                continue;
            }
            if view.is_file() {
                c.err(
                    "E0219",
                    l.view.span,
                    format!("page \"{}\" loads view `{}`, which returns a `file`", p.path, view.name),
                    format!(
                        "a file is served by `download \"/files/{{id}}\" (id id) from {}(id => :id);` and linked from the page with `<a href=\"/files/{{{{x.id}}}}\">`; to show its name or size, load a view that selects `file_name(x.doc)` and `file_size(x.doc)`",
                        view.name
                    ),
                );
                ok = false;
                load_failed = true;
                continue;
            }
            let (args, cursor, args_ok) = view_args(c, view, &l.args, &params, l.view.span, "page");
            ok &= args_ok;
            load_tys.push((
                l.name.name.clone(),
                if view.returns_one {
                    LoadTy::One(view.out.clone())
                } else {
                    LoadTy::Rows(view.out.clone(), view.paged())
                },
            ));
            loads.push(Load {
                name: l.name.name.clone(),
                view: vi,
                args,
                cursor,
            });
        }
        // Gabarit.
        let mut env = TEnv {
            loads: load_tys,
            params: &params,
            vars: Vec::new(),
            nvars: 0,
            templates,
            actions,
            include_stack: Vec::new(),
            in_then: false,
        };
        let Some((page_tpl, _)) = find_template(c, templates, &p.render.0, p.render.1) else {
            continue;
        };
        let before_template = c.errs.len();
        let ops = match &p.layout {
            Some((lname, lspan)) => {
                let Some((layout, _)) = find_template(c, templates, lname, *lspan) else {
                    continue;
                };
                if !contains_content(&layout.nodes) {
                    c.err(
                        "E0506",
                        *lspan,
                        format!("layout \"{lname}\" never places the page content"),
                        "add `{{> content}}` where the page goes",
                    );
                    ok = false;
                }
                compile_nodes(c, &mut env, layout, &layout.nodes, Some(page_tpl))
            }
            None => compile_nodes(c, &mut env, page_tpl, &page_tpl.nodes, None),
        };
        let nvars = env.nvars;
        if load_failed {
            c.errs.truncate(before_template);
        }
        let Some(ops) = ops else { continue };
        if !ok {
            continue;
        }
        out.push(Page {
            path: p.path.clone(),
            segs,
            params,
            authenticated: p.authenticated,
            loads,
            template: merge_text(ops),
            nvars,
        });
    }
    if let Some(cfg) = config
        && !pages.is_empty()
        && !pages.iter().any(|p| p.path == cfg.login_page)
    {
        c.err(
            "E0508",
            pages[0].span,
            format!("no page is declared for the login path \"{}\"", cfg.login_page),
            format!(
                "declare `page \"{}\" () render \"login.html\";` or change `login_page` in lingot.toml",
                cfg.login_page
            ),
        );
    }

    // Téléchargements : des routes `GET`, dans l'espace des pages.
    let mut dls = Vec::new();
    for d in downloads {
        let Some(raw) = parse_path(c, &d.path, d.span, "E0605") else {
            continue;
        };
        if let Some(RawSeg::Lit(first)) = raw.first()
            && matches!(first.as_str(), "api" | "_action" | "_lingot" | "static")
        {
            c.err(
                "E0605",
                d.span,
                format!("download path \"{}\" uses the reserved prefix `/{first}`", d.path),
                "choose another path, for example \"/files/{id}\": `/api/` is for `expose`, `/static/` serves the files of `static/`, `/_action/` and `/_lingot/` belong to Lingot",
            );
            continue;
        }
        let sh = shape(&raw);
        if let Some(prev) = shapes.get(&sh) {
            c.err(
                "E0602",
                d.span,
                format!("download \"{}\" conflicts with \"{prev}\"", d.path),
                "give each page and each download a distinct path",
            );
            continue;
        }
        shapes.insert(sh, d.path.clone());
        let Some(params) = crate::params(c, &d.params, &[]) else {
            continue;
        };
        let mut ok = crate::no_file_params(c, &d.params, "download");
        let mut segs = Vec::new();
        for s in raw {
            match s {
                RawSeg::Lit(l) => segs.push(Seg::Lit(l)),
                RawSeg::Param(name) => match params.iter().position(|x| x.name == name) {
                    Some(i) if segs.contains(&Seg::Param(i)) || !params[i].required => {
                        c.err(
                            "E0605",
                            d.span,
                            format!("path parameter `{{{name}}}` appears twice or has a default"),
                            format!("use `{{{name}}}` once in the path and declare `{name} <type>` without a default"),
                        );
                        ok = false;
                    }
                    Some(i) => segs.push(Seg::Param(i)),
                    None => {
                        c.err(
                            "E0605",
                            d.span,
                            format!("path parameter `{{{name}}}` is not declared"),
                            format!("add `{name} <type>` to the download's parameter list"),
                        );
                        ok = false;
                    }
                },
            }
        }
        let Some(vi) = views
            .iter()
            .position(|v| v.as_ref().is_some_and(|v| v.name == d.view.name))
        else {
            if !views.iter().any(|v| v.is_none()) {
                let mut names: Vec<&str> = views
                    .iter()
                    .flatten()
                    .filter(|v| v.is_file())
                    .map(|v| v.name.as_str())
                    .collect();
                names.sort();
                c.err(
                    "E0211",
                    d.view.span,
                    format!("unknown view `{}`", d.view.name),
                    if names.is_empty() {
                        "declare a view that returns the file: `view v(id id) returns one as select x.doc from t x where x.id = :id;`".to_string()
                    } else {
                        format!("views that return a file: {}", names.join(", "))
                    },
                );
            }
            continue;
        };
        let Some(view) = views[vi].as_ref() else { continue };
        if !view.is_file() {
            c.err(
                "E0605",
                d.view.span,
                format!("download \"{}\" reads view `{}`, which does not return a `file`", d.path, view.name),
                format!(
                    "a download reads a `returns one` view that selects one `file` column alone: `view {}(id id) returns one as select x.doc from t x where x.id = :id;`",
                    view.name
                ),
            );
            continue;
        }
        if view.policy == Policy::Operator {
            c.err(
                "E0306",
                d.view.span,
                format!("download \"{}\" reads view `{}`, whose policy is `operator`", d.path, view.name),
                "a download is reached by a browser, with the session of a user: give the view a policy that tests `session.user_id`",
            );
            continue;
        }
        let (args, _, args_ok) = view_args(c, view, &d.args, &params, d.view.span, "download");
        if ok && args_ok {
            dls.push(Download {
                path: d.path.clone(),
                segs,
                params,
                view: vi,
                args,
            });
        }
    }

    // Exposition JSON.
    let mut apis = Vec::new();
    let mut api_shapes: HashMap<String, String> = HashMap::new();
    for e in exposes {
        // Une unité `operator` s'expose où elle veut, hors des préfixes de
        // Lingot ; toute autre route vit sous `/api/`.
        let operator = if e.is_view {
            views
                .iter()
                .flatten()
                .any(|v| v.name == e.name.name && v.policy == Policy::Operator)
        } else {
            actions
                .iter()
                .flatten()
                .any(|a| a.name == e.name.name && a.policy == Policy::Operator)
        };
        let clock = !e.is_view && CLOCK_ACTIONS.contains(&e.name.name.as_str());
        if operator || clock {
            let first = e.path.strip_prefix('/').and_then(|p| p.split('/').next()).unwrap_or("");
            if matches!(first, "_action" | "_lingot" | "static") {
                c.err(
                    "E0601",
                    e.path_span,
                    format!("exposed path \"{}\" uses the reserved prefix `/{first}`", e.path),
                    "choose another path, for example \"/_ops/...\": `/_action/`, `/_lingot/` and `/static/` belong to Lingot",
                );
                continue;
            }
        } else if !e.path.starts_with("/api/") {
            // La cible ne compile pas : sa règle est inconnue, on ne lui
            // reproche pas en plus son chemin.
            let broken = if e.is_view {
                views.iter().any(|v| v.is_none()) && !views.iter().flatten().any(|v| v.name == e.name.name)
            } else {
                actions.iter().any(|a| a.is_none()) && !actions.iter().flatten().any(|a| a.name == e.name.name)
            };
            if broken {
                continue;
            }
            c.err(
                "E0601",
                e.path_span,
                format!("exposed path \"{}\" is outside `/api/`", e.path),
                format!(
                    "write \"/api{}\"; only a view or an action whose policy is `operator` is exposed elsewhere",
                    if e.path.starts_with('/') {
                        e.path.clone()
                    } else {
                        format!("/{}", e.path)
                    }
                ),
            );
            continue;
        }
        let Some(raw) = parse_path(c, &e.path, e.path_span, "E0601") else {
            continue;
        };
        let (target, tparams, kind): (usize, &[ParamDef], &str) = if e.is_view {
            match views
                .iter()
                .position(|v| v.as_ref().is_some_and(|v| v.name == e.name.name))
            {
                Some(i) => (i, views[i].as_ref().map(|v| v.params.as_slice()).unwrap_or(&[]), "view"),
                None => {
                    if !views.iter().any(|v| v.is_none()) {
                        let hint = if actions.iter().flatten().any(|a| a.name == e.name.name) {
                            format!(
                                "`{}` is an action: write `expose action {} as post ...`",
                                e.name.name, e.name.name
                            )
                        } else {
                            "declare the view first".to_string()
                        };
                        c.err("E0211", e.name.span, format!("unknown view `{}`", e.name.name), hint);
                    }
                    continue;
                }
            }
        } else {
            match actions
                .iter()
                .position(|a| a.as_ref().is_some_and(|a| a.name == e.name.name))
            {
                Some(i) => (
                    i,
                    actions[i].as_ref().map(|a| a.params.as_slice()).unwrap_or(&[]),
                    "action",
                ),
                None if clock => {
                    // Les actions de l'horloge n'existent qu'avec `[operator]`.
                    c.err(
                        "E0306",
                        e.name.span,
                        format!(
                            "built-in action `{}` needs an `[operator]` section in lingot.toml",
                            e.name.name
                        ),
                        crate::OPERATOR_SECTION_FIX,
                    );
                    continue;
                }
                None => {
                    if !actions.iter().any(|a| a.is_none()) {
                        let hint = if views.iter().flatten().any(|v| v.name == e.name.name) {
                            format!(
                                "`{}` is a view: write `expose view {} as get ...`",
                                e.name.name, e.name.name
                            )
                        } else {
                            "declare the action first".to_string()
                        };
                        c.err("E0211", e.name.span, format!("unknown action `{}`", e.name.name), hint);
                    }
                    continue;
                }
            }
        };
        let builtin = if e.is_view {
            None
        } else {
            actions[target].as_ref().and_then(|a| a.builtin)
        };
        // Méthodes admises : `get` pour une vue et pour `clock_read` ;
        // `post`, `put` ou `delete` pour une action ; `put` ou `post` pour
        // `clock_set`.
        let (allowed, rule): (&[Method], &str) = match (e.is_view, builtin) {
            (true, _) => (
                &[Method::Get],
                "views are exposed with `get`, actions with `post`, `put` or `delete`",
            ),
            (false, Some(Builtin::ClockRead)) => (&[Method::Get], "`clock_read` is exposed with `get`"),
            (false, Some(Builtin::ClockSet)) => (
                &[Method::Put, Method::Post],
                "`clock_set` is exposed with `put` or `post`",
            ),
            (false, _) => (
                &[Method::Post, Method::Put, Method::Delete],
                "views are exposed with `get`, actions with `post`, `put` or `delete`",
            ),
        };
        if !allowed.contains(&e.method) {
            c.err(
                "E0603",
                e.name.span,
                format!("{kind} `{}` cannot be exposed with `{}`", e.name.name, e.method.word()),
                rule,
            );
            continue;
        }
        if builtin.is_some_and(|b| !b.is_clock()) {
            c.err(
                "E0603",
                e.name.span,
                "built-in `auth_*` actions cannot be exposed",
                "the API authenticates with tokens created by `auth_create_token` on a page",
            );
            continue;
        }
        // Une session s'ouvre par un formulaire, jamais par l'API (qui ne lit
        // ni ne pose de cookie).
        if !e.is_view
            && let Some(a) = actions[target].as_ref()
            && (a.auth.signup.is_some() || a.auth.login.is_some())
        {
            c.err(
                "E0603",
                e.name.span,
                format!(
                    "action `{}` opens a session (`auth_signup` or `auth_login`) and cannot be exposed",
                    e.name.name
                ),
                "call it from a form (`<form lingot-action=\"...\">`): a session lives in a browser cookie; the API authenticates with tokens created by `auth_create_token`",
            );
            continue;
        }
        // Un fichier ne passe pas par l'API JSON, ni dans un sens ni dans l'autre.
        if e.is_view && views[target].as_ref().is_some_and(|v| v.is_file()) {
            c.err(
                "E0603",
                e.name.span,
                format!("view `{}` returns a `file` and cannot be exposed", e.name.name),
                format!(
                    "serve it with `download \"/files/{{id}}\" (id id) from {}(id => :id);`; the JSON API carries no file, expose a view that selects `file_name(x.doc)` and `file_size(x.doc)`",
                    e.name.name
                ),
            );
            continue;
        }
        if !e.is_view && actions[target].as_ref().is_some_and(|a| a.file_params() > 0) {
            c.err(
                "E0603",
                e.name.span,
                format!("action `{}` takes a `file` and cannot be exposed", e.name.name),
                "call it from a form: `<form lingot-action=\"...\">` with `<input type=\"file\" name=\"...\">`; the JSON API carries no file",
            );
            continue;
        }
        if e.is_view && e.status.is_some() {
            c.err(
                "E0603",
                e.name.span,
                "`status` applies to actions only",
                "remove `status`: a view answers 200",
            );
            continue;
        }
        // Hors de `/api/`, une route ne doit pas prendre la place d'une page,
        // quelle que soit la méthode.
        if let Some(page) = shapes.get(&shape(&raw)) {
            c.err(
                "E0602",
                e.path_span,
                format!("route \"{}\" conflicts with page \"{page}\"", e.path),
                "give the exposed route a path that no page uses",
            );
            continue;
        }
        let key = format!("{} {}", e.method.word(), shape(&raw));
        if let Some(prev) = api_shapes.get(&key) {
            c.err(
                "E0602",
                e.path_span,
                format!("route \"{}\" conflicts with \"{prev}\"", e.path),
                "give each exposed route a distinct method and path",
            );
            continue;
        }
        api_shapes.insert(key, e.path.clone());
        let mut segs = Vec::new();
        let mut ok = true;
        for s in raw {
            match s {
                RawSeg::Lit(l) => segs.push(ApiSeg::Lit(l)),
                RawSeg::Param(name) => match tparams.iter().position(|x| x.name == name) {
                    Some(i) if !tparams[i].required => {
                        c.err(
                            "E0603",
                            e.path_span,
                            format!("path parameter `{{{name}}}` is optional in {kind} `{}`", e.name.name),
                            format!("a path segment is always present: declare `{name}` without a default, or pass it in the query string"),
                        );
                        ok = false;
                    }
                    Some(i) => segs.push(ApiSeg::Param(i)),
                    None => {
                        let list = tparams.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
                        c.err(
                            "E0603",
                            e.path_span,
                            format!(
                                "path parameter `{{{name}}}` is not a parameter of {kind} `{}`",
                                e.name.name
                            ),
                            format!(
                                "parameters of `{}`: {}",
                                e.name.name,
                                if list.is_empty() { "none" } else { &list }
                            ),
                        );
                        ok = false;
                    }
                },
            }
        }
        if ok {
            apis.push(Api {
                is_view: e.is_view,
                method: e.method,
                operator: operator || clock,
                target,
                path: e.path.clone(),
                segs,
                status: e.status.unwrap_or(200),
            });
        }
    }
    (out, apis, dls)
}

/// Arguments nommés d'une vue, donnés par une page (`load`) ou par un
/// `download`. `owner` : `page` ou `download`, pour les messages. Rend un
/// argument par paramètre de la vue, la source du curseur, et faux si une
/// erreur a été signalée.
fn view_args(
    c: &mut Compiler,
    view: &View,
    call: &[(ast::Ident, ast::Expr)],
    params: &[ParamDef],
    view_span: Span,
    owner: &str,
) -> (Vec<ArgSrc>, Option<usize>, bool) {
    let what = if owner == "page" { "load" } else { "download" };
    let mut ok = true;
    let mut args = vec![ArgSrc::Default; view.params.len()];
    let mut given = vec![false; view.params.len()];
    let mut cursor = None;
    for (an, ae) in call {
        if an.name == "cursor" && view.paged() {
            match &ae.kind {
                ExprKind::Param(pn) => match params.iter().position(|x| x.name == *pn) {
                    Some(pi) if params[pi].ty == ColType::Text => cursor = Some(pi),
                    _ => {
                        c.err(
                            "E0212",
                            ae.span,
                            format!("`cursor` must come from a {owner} parameter of type `text`"),
                            format!("declare `cursor text = null` on the {owner} and pass `cursor => :cursor`"),
                        );
                        ok = false;
                    }
                },
                _ => {
                    c.err(
                        "E0212",
                        ae.span,
                        format!("`cursor` must be a {owner} parameter"),
                        format!("declare `cursor text = null` on the {owner} and pass `cursor => :cursor`"),
                    );
                    ok = false;
                }
            }
            continue;
        }
        let Some(pi) = view.params.iter().position(|x| x.name == an.name) else {
            let list = view
                .params
                .iter()
                .map(|x| x.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            c.err(
                "E0212",
                an.span,
                format!("view `{}` has no parameter `{}`", view.name, an.name),
                format!(
                    "parameters of `{}`: {}{}",
                    view.name,
                    if list.is_empty() { "none" } else { &list },
                    if view.paged() { ", cursor" } else { "" }
                ),
            );
            ok = false;
            continue;
        };
        if given[pi] {
            c.err(
                "E0207",
                an.span,
                format!("argument `{}` is given twice", an.name),
                "pass each argument once",
            );
            ok = false;
            continue;
        }
        given[pi] = true;
        let vp = &view.params[pi];
        match &ae.kind {
            ExprKind::Param(pn) => match params.iter().position(|x| x.name == *pn) {
                Some(ppi) => {
                    let pp = &params[ppi];
                    if pp.ty != vp.ty {
                        let (w, g) = (type_name(&c.schema, vp.ty), type_name(&c.schema, pp.ty));
                        c.err(
                            "E0205",
                            ae.span,
                            format!(
                                "argument `{}` expects `{w}`, but {owner} parameter `{pn}` is `{g}`",
                                an.name
                            ),
                            format!("declare the {owner} parameter as `{pn} {w}`"),
                        );
                        ok = false;
                    } else if pp.nullable && !vp.nullable {
                        c.err(
                            "E0205",
                            ae.span,
                            format!(
                                "{owner} parameter `{pn}` may be null, but `{}` of view `{}` is required",
                                an.name, view.name
                            ),
                            format!(
                                "remove the default of `{pn}` on the {owner}, or give `{}` a default in the view",
                                an.name
                            ),
                        );
                        ok = false;
                    } else {
                        args[pi] = ArgSrc::Param(ppi);
                    }
                }
                None => {
                    let list = params
                        .iter()
                        .map(|x| format!("`:{}`", x.name))
                        .collect::<Vec<_>>()
                        .join(", ");
                    c.err(
                        "E0203",
                        ae.span,
                        format!("unknown {owner} parameter `:{pn}`"),
                        format!("declare `{pn} <type>` on the {owner}; known: {list}"),
                    );
                    ok = false;
                }
            },
            ExprKind::SessionUserId => {
                if vp.ty != ColType::Id {
                    c.err(
                        "E0205",
                        ae.span,
                        "`session.user_id` is an `id`",
                        "pass it to an `id` parameter",
                    );
                    ok = false;
                } else {
                    args[pi] = ArgSrc::SessionUser;
                }
            }
            ExprKind::Null | ExprKind::Bool(_) | ExprKind::Int(_) | ExprKind::Str(_) => {
                match c.literal(ae, Some(vp.ty)) {
                    Some(t) if t.ty == Some(vp.ty) => {
                        if let CExpr::Const(v) = t.e {
                            if v.is_null() && !vp.nullable {
                                c.err(
                                    "E0205",
                                    ae.span,
                                    format!("`null` for parameter `{}`, which cannot be null", an.name),
                                    "pass a value or omit the argument",
                                );
                                ok = false;
                            } else {
                                args[pi] = ArgSrc::Const(v);
                            }
                        }
                    }
                    Some(_) => {
                        let w = type_name(&c.schema, vp.ty);
                        c.err(
                            "E0205",
                            ae.span,
                            format!("argument `{}` expects `{w}`", an.name),
                            format!("pass a `{w}` value"),
                        );
                        ok = false;
                    }
                    None => ok = false,
                }
            }
            _ => {
                c.err(
                    "E0212",
                    ae.span,
                    format!("a {what} argument is a {owner} parameter, a literal or `session.user_id`"),
                    format!("write `param => :{owner}_param`"),
                );
                ok = false;
            }
        }
    }
    for (pi, vp) in view.params.iter().enumerate() {
        if vp.required && !given[pi] {
            c.err(
                "E0212",
                view_span,
                format!("{what} of `{}` misses required argument `{}`", view.name, vp.name),
                format!("add `{} => :{}`", vp.name, vp.name),
            );
            ok = false;
        }
    }
    (args, cursor, ok)
}

fn find_template<'t>(
    c: &mut Compiler,
    templates: &'t HashMap<String, (Template, u32)>,
    name: &str,
    span: Span,
) -> Option<&'t (Template, u32)> {
    match templates.get(name) {
        Some(t) => Some(t),
        None => {
            let mut names: Vec<&str> = templates.keys().map(|k| k.as_str()).collect();
            names.sort();
            c.err(
                "E0506",
                span,
                format!("template \"{name}\" does not exist"),
                format!(
                    "create `templates/{name}`; existing templates: {}",
                    if names.is_empty() {
                        "none".to_string()
                    } else {
                        names.join(", ")
                    }
                ),
            );
            None
        }
    }
}

fn contains_content(nodes: &[TNode]) -> bool {
    nodes.iter().any(|n| match n {
        TNode::Include { name, .. } => name == "content",
        TNode::If { then, els, .. } => contains_content(then) || contains_content(els),
        TNode::Each { body, els, .. } => contains_content(body) || contains_content(els),
        _ => false,
    })
}

fn merge_text(ops: Vec<Op>) -> Vec<Op> {
    let mut out: Vec<Op> = Vec::new();
    for op in ops {
        match (out.last_mut(), op) {
            (Some(Op::Text(a)), Op::Text(b)) => a.push_str(&b),
            (_, op) => out.push(op),
        }
    }
    out
}

fn resolve(c: &mut Compiler, env: &TEnv, path: &[String], span: Span) -> Option<Resolved> {
    let field = |fields: &[Field], name: &str| fields.iter().position(|f| f.name == name);
    let from_field = |f: &Field, src: Src| match &f.ty {
        Ty::Scalar(t) => Resolved::Scalar(src, *t),
        Ty::List(fs) => Resolved::List(src, fs.clone()),
    };
    let head = path[0].as_str();
    let names = |fields: &[Field]| fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ");
    if let Some((vname, fields, slot)) = env.vars.iter().rev().find(|v| v.0 == head) {
        return match path {
            [_, f] => match field(fields, f) {
                Some(i) => Some(from_field(&fields[i], Src::VarField { var: *slot, field: i })),
                None => {
                    c.err(
                        "E0505",
                        span,
                        format!("`{vname}` has no field `{f}`"),
                        format!("fields of `{vname}`: {}", names(fields)),
                    );
                    None
                }
            },
            _ => {
                c.err(
                    "E0505",
                    span,
                    format!("`{}` is not a value", path.join(".")),
                    format!("write `{vname}.<field>`; fields: {}", names(fields)),
                );
                None
            }
        };
    }
    if let Some((lname, lty)) = env.loads.iter().find(|l| l.0 == head) {
        return match (lty, path) {
            (LoadTy::One(fields), [_, f]) => match field(fields, f) {
                Some(i) => Some(from_field(
                    &fields[i],
                    Src::LoadField {
                        load: env.loads.iter().position(|l| l.0 == head)?,
                        field: i,
                    },
                )),
                None => {
                    c.err(
                        "E0505",
                        span,
                        format!("`{lname}` has no field `{f}`"),
                        format!("fields of `{lname}`: {}", names(fields)),
                    );
                    None
                }
            },
            (LoadTy::One(fields), _) => {
                c.err(
                    "E0505",
                    span,
                    format!("`{}` is not a value", path.join(".")),
                    format!("write `{lname}.<field>`; fields: {}", names(fields)),
                );
                None
            }
            (LoadTy::Rows(fields, _), [_, f]) if f == "rows" => Some(Resolved::List(
                Src::LoadRows {
                    load: env.loads.iter().position(|l| l.0 == head)?,
                },
                fields.clone(),
            )),
            (LoadTy::Rows(_, true), [_, f]) if f == "next_cursor" => Some(Resolved::Scalar(
                Src::LoadCursor {
                    load: env.loads.iter().position(|l| l.0 == head)?,
                },
                ColType::Text,
            )),
            (LoadTy::Rows(fields, paged), _) => {
                c.err(
                    "E0505",
                    span,
                    format!("`{}` is not a value: `{lname}` is a list view", path.join(".")),
                    format!(
                        "iterate with `{{{{#each {lname}.rows as item}}}}` and read `item.<field>` ({}){}",
                        names(fields),
                        if *paged {
                            format!("; the next page cursor is `{lname}.next_cursor`")
                        } else {
                            String::new()
                        }
                    ),
                );
                None
            }
        };
    }
    match (head, path) {
        ("params", [_, p]) => match env.params.iter().position(|x| x.name == *p) {
            Some(i) => Some(Resolved::Scalar(Src::Param(i), env.params[i].ty)),
            None => {
                let list = env
                    .params
                    .iter()
                    .map(|x| x.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                c.err(
                    "E0505",
                    span,
                    format!("the page has no parameter `{p}`"),
                    format!("page parameters: {}", if list.is_empty() { "none" } else { &list }),
                );
                None
            }
        },
        ("session", [_, f]) if f == "user_id" => Some(Resolved::Scalar(Src::SessionUser, ColType::Id)),
        ("request", [_, f]) if f == "path" => Some(Resolved::Scalar(Src::RequestPath, ColType::Text)),
        ("request", [_, f]) if f == "error" => Some(Resolved::Scalar(Src::RequestError, ColType::Text)),
        ("request", [_, r, _]) if r == "result" && env.in_then => {
            c.err(
                "E0507",
                span,
                "`request.result` cannot be read in `lingot-then`: the address is computed when the form is displayed, before the action runs",
                "redirect to a fixed page and read `{{request.result.<name>}}` there, for example to link to the created row",
            );
            None
        }
        ("request", [_, r, name]) if r == "result" => {
            Some(Resolved::Scalar(Src::RequestResult(name.clone()), ColType::Text))
        }
        _ => {
            let mut roots: Vec<String> = env.vars.iter().map(|v| v.0.clone()).collect();
            roots.extend(env.loads.iter().map(|l| l.0.clone()));
            roots.extend(
                [
                    "params.<name>",
                    "session.user_id",
                    "request.path",
                    "request.error",
                    "request.result.<name>",
                ]
                .map(String::from),
            );
            c.err(
                "E0505",
                span,
                format!("unknown template path `{}`", path.join(".")),
                format!("available: {}", roots.join(", ")),
            );
            None
        }
    }
}

fn cond(c: &mut Compiler, env: &TEnv, e: &TExpr) -> Option<Cond> {
    Some(match e {
        TExpr::Path(p, sp) => match resolve(c, env, p, *sp)? {
            Resolved::Scalar(src, _) | Resolved::List(src, _) => Cond::Truthy(src),
        },
        TExpr::Bool(b) => Cond::Const(*b),
        TExpr::Null => Cond::Const(false),
        TExpr::Str(s) => Cond::Const(!s.is_empty()),
        TExpr::Int(_) => Cond::Const(true),
        TExpr::Not(a) => Cond::Not(Box::new(cond(c, env, a)?)),
        TExpr::And(a, b) => {
            let (x, y) = (cond(c, env, a), cond(c, env, b));
            Cond::And(Box::new(x?), Box::new(y?))
        }
        TExpr::Or(a, b) => {
            let (x, y) = (cond(c, env, a), cond(c, env, b));
            Cond::Or(Box::new(x?), Box::new(y?))
        }
        TExpr::Eq(a, b) | TExpr::Ne(a, b) => {
            let eq = match (&**a, &**b) {
                (TExpr::Path(p, sp), TExpr::Path(q, sq)) => {
                    let (x, y) = (resolve(c, env, p, *sp), resolve(c, env, q, *sq));
                    match (x?, y?) {
                        (Resolved::Scalar(s1, t1), Resolved::Scalar(s2, t2)) if t1 == t2 => Cond::EqSrc(s1, s2),
                        _ => {
                            c.err(
                                "E0505",
                                *sp,
                                "compared paths have different types",
                                "compare two values of the same type, or a value with a literal",
                            );
                            return None;
                        }
                    }
                }
                (TExpr::Path(p, sp), lit) | (lit, TExpr::Path(p, sp)) => {
                    let Resolved::Scalar(src, ty) = resolve(c, env, p, *sp)? else {
                        c.err(
                            "E0505",
                            *sp,
                            "a list cannot be compared",
                            "test it with `{{#if list}}` (true when not empty)",
                        );
                        return None;
                    };
                    let v = match (lit, ty) {
                        (TExpr::Str(s), ColType::Text) => Value::text(s),
                        (TExpr::Str(s), ColType::Enum(en)) => {
                            match c.enum_vals[en as usize].iter().position(|v| v == s) {
                                Some(r) => Value::Enum(r as u8),
                                None => {
                                    let list = c.enum_vals[en as usize]
                                        .iter()
                                        .map(|v| format!("'{v}'"))
                                        .collect::<Vec<_>>()
                                        .join(", ");
                                    c.err(
                                        "E0505",
                                        *sp,
                                        format!("'{s}' is not a value of the enum of `{}`", p.join(".")),
                                        format!("use one of {list}"),
                                    );
                                    return None;
                                }
                            }
                        }
                        (TExpr::Str(s), ColType::Date) => {
                            Value::Date(lingot_store::value::parse_date(s).or_else(|| {
                                c.err("E0505", *sp, format!("'{s}' is not a date"), "write 'YYYY-MM-DD'");
                                None
                            })?)
                        }
                        (TExpr::Int(n), ColType::Int) => Value::Int(*n),
                        (TExpr::Int(n), ColType::Id) if *n >= 0 => Value::Id(*n as u64),
                        (TExpr::Bool(b), ColType::Bool) => Value::Bool(*b),
                        (TExpr::Null, _) => {
                            c.err(
                                "E0505",
                                *sp,
                                "comparison with `null`",
                                format!(
                                    "write `{{{{#if {}}}}}` or `{{{{#if not {}}}}}`",
                                    p.join("."),
                                    p.join(".")
                                ),
                            );
                            return None;
                        }
                        _ => {
                            let t = type_name(&c.schema, ty);
                            c.err(
                                "E0505",
                                *sp,
                                format!("`{}` has type `{t}`; the literal has another type", p.join(".")),
                                format!("compare with a `{t}` literal"),
                            );
                            return None;
                        }
                    };
                    Cond::Eq(src, v)
                }
                (x, y) => Cond::Const(x == y),
            };
            if matches!(e, TExpr::Ne(..)) {
                Cond::Not(Box::new(eq))
            } else {
                eq
            }
        }
    })
}

/// Compile des nœuds de gabarit. `content` : la page à placer dans une mise
/// en page.
fn compile_nodes(
    c: &mut Compiler,
    env: &mut TEnv,
    tpl: &Template,
    nodes: &[TNode],
    content: Option<&Template>,
) -> Option<Vec<Op>> {
    let mut out = Vec::new();
    let mut ok = true;
    for n in nodes {
        match n {
            TNode::Text(t) => out.push(Op::Text(t.clone())),
            TNode::Out { path, ctx, span } => match resolve(c, env, path, *span) {
                Some(Resolved::Scalar(src, ty)) => out.push(Op::Out { src, ty, ctx: *ctx }),
                Some(Resolved::List(..)) => {
                    c.err(
                        "E0505",
                        *span,
                        format!("`{}` is a list and cannot be printed", path.join(".")),
                        format!("iterate: `{{{{#each {} as item}}}} ... {{{{/each}}}}`", path.join(".")),
                    );
                    ok = false;
                }
                None => ok = false,
            },
            TNode::If { cond: e, then, els, .. } => {
                let cd = cond(c, env, e);
                let t = compile_nodes(c, env, tpl, then, content);
                let f = compile_nodes(c, env, tpl, els, content);
                match (cd, t, f) {
                    (Some(cond), Some(then), Some(els)) => out.push(Op::If {
                        cond,
                        then: merge_text(then),
                        els: merge_text(els),
                    }),
                    _ => ok = false,
                }
            }
            TNode::Each {
                list,
                var,
                body,
                els,
                span,
            } => {
                if matches!(var.as_str(), "params" | "session" | "request") {
                    c.err(
                        "E0505",
                        *span,
                        format!("loop variable `{var}` is a reserved name"),
                        "choose another name",
                    );
                    ok = false;
                    continue;
                }
                match resolve(c, env, list, *span) {
                    Some(Resolved::List(src, fields)) => {
                        let slot = env.nvars;
                        env.nvars += 1;
                        env.vars.push((var.clone(), fields, slot));
                        let b = compile_nodes(c, env, tpl, body, content);
                        env.vars.pop();
                        let e = compile_nodes(c, env, tpl, els, content);
                        match (b, e) {
                            (Some(body), Some(els)) => out.push(Op::Each {
                                src,
                                var: slot,
                                body: merge_text(body),
                                els: merge_text(els),
                            }),
                            _ => ok = false,
                        }
                    }
                    Some(Resolved::Scalar(..)) => {
                        let p = list.join(".");
                        let hint = if env.loads.iter().any(|l| l.0 == p) {
                            format!("write `{{{{#each {p}.rows as {var}}}}}`")
                        } else {
                            "iterate over `<view>.rows` or an `array(...)` column".to_string()
                        };
                        c.err("E0505", *span, format!("`{p}` is not a list"), hint);
                        ok = false;
                    }
                    None => ok = false,
                }
            }
            TNode::Include { name, span } => {
                if name == "content" {
                    match content {
                        Some(page) => match compile_nodes(c, env, page, &page.nodes, None) {
                            Some(ops) => out.extend(ops),
                            None => ok = false,
                        },
                        None => {
                            c.err(
                                "E0506",
                                *span,
                                "`{{> content}}` outside a layout",
                                "use `{{> content}}` only in a template named by `layout`",
                            );
                            ok = false;
                        }
                    }
                    continue;
                }
                let file = format!("_{name}.html");
                if env.include_stack.contains(&file) {
                    c.err(
                        "E0506",
                        *span,
                        format!("template `{file}` includes itself"),
                        "remove the recursive inclusion",
                    );
                    ok = false;
                    continue;
                }
                let templates = env.templates;
                match find_template(c, templates, &file, *span) {
                    Some((inc, _)) => {
                        env.include_stack.push(file);
                        match compile_nodes(c, env, inc, &inc.nodes, content) {
                            Some(ops) => out.extend(ops),
                            None => ok = false,
                        }
                        env.include_stack.pop();
                    }
                    None => ok = false,
                }
            }
            TNode::Form { form, attrs, then } => {
                let info = &tpl.forms[*form];
                let actions = env.actions;
                let Some(ai) = actions
                    .iter()
                    .position(|a| a.as_ref().is_some_and(|a| a.name == info.action))
                else {
                    if !actions.iter().any(|a| a.is_none()) {
                        let mut names: Vec<&str> = actions.iter().flatten().map(|a| a.name.as_str()).collect();
                        names.sort();
                        c.err(
                            "E0507",
                            info.span,
                            format!("unknown action `{}`", info.action),
                            format!("declared actions: {}", names.join(", ")),
                        );
                    }
                    ok = false;
                    continue;
                };
                let Some(action) = actions[ai].as_ref() else {
                    continue;
                };
                if action.policy == Policy::Operator {
                    c.err(
                        "E0306",
                        info.span,
                        format!("form for action `{}`, whose policy is `operator`", action.name),
                        format!(
                            "an `operator` action is reached by `expose` or `schedule` only: remove the form and write `expose action {} as post \"/_ops/{}\";`, or give the action another policy",
                            action.name, action.name
                        ),
                    );
                    ok = false;
                    continue;
                }
                for f in &info.fields {
                    if let Some(p) = action.params.iter().find(|p| p.name == f.name) {
                        // Un paramètre `file` a un champ fichier, et lui seul.
                        let is_file = p.ty == ColType::File;
                        let twice = is_file && info.fields.iter().filter(|x| x.name == f.name).count() > 1;
                        if is_file != f.file || twice {
                            c.err(
                                "E0507",
                                f.span,
                                if twice {
                                    format!("parameter `{}` of action `{}` has several fields: a `file` parameter receives one file", p.name, action.name)
                                } else if is_file {
                                    format!("parameter `{}` of action `{}` is a `file`, but its field is not a file input", p.name, action.name)
                                } else {
                                    format!("field `{}` is a file input, but parameter `{}` of action `{}` is not a `file`", f.name, p.name, action.name)
                                },
                                if is_file {
                                    format!("write exactly one `<input type=\"file\" name=\"{}\">` in the form, with a literal `type`", p.name)
                                } else {
                                    format!("declare the parameter as `{} file`, or change the field's `type`", p.name)
                                },
                            );
                            ok = false;
                        }
                    } else {
                        let list = action
                            .params
                            .iter()
                            .map(|p| p.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ");
                        c.err(
                            "E0503",
                            f.span,
                            format!("field `{}` is not a parameter of action `{}`", f.name, action.name),
                            format!(
                                "parameters of `{}`: {}; remove the `name` attribute if the field is not sent",
                                action.name,
                                if list.is_empty() { "none" } else { &list }
                            ),
                        );
                        ok = false;
                    }
                }
                for p in &action.params {
                    // Une case à cocher absente vaut `false` : un booléen n'exige pas de champ.
                    if p.required && p.ty != ColType::Bool && !info.fields.iter().any(|f| f.name == p.name) {
                        c.err(
                            "E0504",
                            info.span,
                            format!(
                                "form for action `{}` has no field for required parameter `{}`",
                                action.name, p.name
                            ),
                            if p.ty == ColType::File {
                                format!("add `<input type=\"file\" name=\"{}\">` inside the form", p.name)
                            } else {
                                format!("add `<input name=\"{}\">` (or a hidden input) inside the form", p.name)
                            },
                        );
                        ok = false;
                    }
                }
                let a = compile_nodes(c, env, tpl, attrs, content);
                let t = match then {
                    Some(t) => {
                        env.in_then = true;
                        let t = compile_nodes(c, env, tpl, t, content).map(Some);
                        env.in_then = false;
                        t
                    }
                    None => Some(None),
                };
                // Une action qui reçoit un fichier se poste en
                // `multipart/form-data` : l'attribut est écrit ici, une fois.
                let a = a.map(|mut attrs| {
                    if action.file_params() > 0 {
                        attrs.insert(0, Op::Text(" enctype=\"multipart/form-data\"".into()));
                    }
                    attrs
                });
                match (a, t) {
                    (Some(attrs), Some(then)) => out.push(Op::Form {
                        action: ai,
                        attrs: merge_text(attrs),
                        then: then.map(merge_text),
                    }),
                    _ => ok = false,
                }
            }
        }
    }
    ok.then_some(out)
}

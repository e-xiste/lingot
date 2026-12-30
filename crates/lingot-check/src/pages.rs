//! Pages, gabarits, formulaires et exposition JSON.

use crate::compile::{Compiler, type_name};
use crate::ir::*;
use lingot_syntax::Span;
use lingot_syntax::ast::{self, ExprKind};
use lingot_syntax::template::{ListLink, ListTest, TExpr, TNode, Template};
use std::collections::HashMap;

enum RawSeg {
    Lit(String),
    Param(String),
}

fn parse_path(c: &mut Compiler, path: &str, span: Span, code: &'static str, page: bool) -> Option<Vec<RawSeg>> {
    let fix = "write a path such as \"/lists/{list_id}/items\": segments of letters, digits, `-`, `_`, `.`, or a whole-segment `{param}`";
    if !path.starts_with('/') {
        c.err(code, span, format!("path \"{path}\" must start with `/`"), fix);
        return None;
    }
    if path == "/" {
        return Some(Vec::new());
    }
    let mut segs = Vec::new();
    let parts: Vec<&str> = path[1..].split('/').collect();
    for (k, s) in parts.iter().copied().enumerate() {
        // Barre finale (9 décembre 2026) : `/docs/` est une autre adresse
        // que `/docs`, un dernier segment vide ; `/docs` y est redirigé.
        if page && s.is_empty() && k + 1 == parts.len() && k > 0 {
            segs.push(RawSeg::Lit(String::new()));
            continue;
        }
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

/// Tranche 3 : ce qu'un tableau triable ou une pagination lit d'un
/// chargement de la page.
#[derive(Clone)]
struct LoadList {
    load: usize,
    view: String,
    paged: bool,
    /// Paramètres de la page qui portent le curseur et le tri.
    cursor: Option<usize>,
    sort: Option<usize>,
    /// Clés de tri de la vue (`name`, `-name`...) et celle de son ordre écrit.
    keys: Vec<String>,
    default_sort: Option<String>,
    /// Chaque vue du chargement (et de ses `or`), chaque tri compris, se
    /// lit à rebours : la page précédente est possible (tranche 4).
    backward: bool,
    /// La borne écrite de la vue (`limit n`), pour qu'un agenda dise quand
    /// elle est atteinte (rapport n° 64, m2).
    limit: Option<usize>,
    /// Le plus de lignes qu'une page de la vue rend (`page n max m` : `m` ;
    /// `page n` : `n`), pour la borne d'un graphique (rapport n° 69, A-m1).
    page_most: Option<usize>,
    /// Paramètre de la page qui porte le numéro de page d'une vue `page n
    /// numbered k` (issue #4) : chaque lien du composant le retire, car un
    /// curseur et une page > 1 ensemble sont refusés.
    number: Option<usize>,
    /// Le plus grand numéro d'une liste `numbered`.
    number_max: Option<u64>,
}

fn load_lists(loads: &[Load], views: &[Option<View>]) -> Vec<Option<LoadList>> {
    loads
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let v = views.get(l.view)?.as_ref()?;
            let backward = std::iter::once(l.view)
                .chain(l.alts.iter().map(|a| a.view))
                .filter_map(|vi| views.get(vi)?.as_ref())
                .all(|v| v.query.reads_backward() && v.sorts.iter().all(|s| s.1.query.reads_backward()));
            Some(LoadList {
                load: i,
                view: v.name.clone(),
                paged: v.paged(),
                cursor: l.cursor,
                sort: l.sort,
                keys: v.sorts.iter().map(|s| s.0.clone()).collect(),
                default_sort: v.default_sort.clone(),
                backward,
                limit: v.query.limit.and_then(|n| usize::try_from(n).ok()),
                page_most: v.query.page_max.or(v.query.page).and_then(|n| usize::try_from(n).ok()),
                number: v.query.numbered.and_then(|nb| match l.args.get(nb.param) {
                    Some(ArgSrc::Param(pi)) => Some(*pi),
                    _ => None,
                }),
                number_max: v.query.numbered.map(|nb| nb.max),
            })
        })
        .collect()
}

struct TEnv<'a> {
    loads: Vec<(String, LoadTy)>,
    /// Tranche 3 : un élément par chargement, dans l'ordre de `loads`.
    lists: Vec<Option<LoadList>>,
    /// Listes de gabarit déjà jugées (position de leur composant) : le
    /// chargement retenu, ou `None` après une erreur.
    lists_done: Vec<(Span, Option<LoadList>)>,
    params: &'a [ParamDef],
    /// Variables de boucle visibles : (nom, champs, emplacement, liste de
    /// valeurs). Pour une liste de valeurs (`array(select <expr> ...)`), la
    /// variable est la valeur elle-même : un seul champ, sans nom.
    vars: Vec<(String, Vec<Field>, usize, bool)>,
    /// Noms donnés par `{{> nom var=source}}` à un chargement `returns one`
    /// (banc n° 1) : (nom, rang du chargement, nombre de variables de
    /// boucle visibles à l'inclusion). Une boucle ouverte ensuite sous le
    /// même nom le masque.
    ones: Vec<(String, usize, usize)>,
    nvars: usize,
    templates: &'a HashMap<String, (Template, u32)>,
    actions: &'a [Option<Action>],
    include_stack: Vec<String>,
    /// Compilation de la valeur d'un `lingot-then`.
    in_then: bool,
    /// Blocs `{{#if}}` et `{{#each}}` ouverts au point compilé.
    blocks: usize,
    /// L'inclusion la plus extérieure écrite dans un bloc ou dans une zone
    /// `lingot-live`, quand le point compilé est sous elle : aucun gabarit
    /// inclus à partir de là ne peut porter de zone (E0512).
    no_live: Option<(Span, NoLive)>,
    /// Le gabarit de la page (`render`), pour le nommer quand il arrive par
    /// `{{> content}}`.
    page_file: &'a str,
    /// Mise en page d'erreur : `{{> content}}` devient [`Op::Slot`].
    error_slot: bool,
    /// Le gabarit de la page se compile à la place de `{{> content}}` :
    /// son `{{#head}}` a été placé dans celui de la mise en page.
    under_layout: bool,
    /// Noms cités par `request.input.<nom>` (vrai) et comparés à
    /// `request.error_field` (faux), jugés à la fin de la page contre ses
    /// formulaires.
    field_refs: std::cell::RefCell<Vec<(String, Span, bool)>>,
    /// Champs des formulaires de la page : (nom, réécrit dans la page).
    form_fields: Vec<(String, bool)>,
    /// Un gabarit compilé porte une zone `lingot-live` (refusée sous
    /// `cache`).
    live_seen: bool,
}

/// Pourquoi ce qu'une inclusion apporte ne peut pas porter de zone
/// `lingot-live`.
#[derive(Clone, Copy)]
enum NoLive {
    /// L'inclusion est dans un `{{#if}}` ou un `{{#each}}`.
    Block,
    /// L'inclusion est dans une zone.
    Zone,
}

/// Une zone `lingot-live` ne traverse pas une inclusion pour entrer dans un
/// bloc ou dans une autre zone : `inc` (le gabarit `file`) est inclus sous
/// l'inclusion gardée `env.no_live`, et porte une zone. Même refus que dans
/// un seul gabarit (E0512), dit à l'endroit de l'inclusion. Faux : refusé.
fn live_through_include(c: &mut Compiler, env: &TEnv, inc: &Template, file: &str) -> bool {
    let (Some((at, why)), Some(zone)) = (env.no_live, inc.live) else {
        return true;
    };
    let (msg, fix) = match why {
        NoLive::Block => (
            format!(
                "template `{file}` has a `lingot-live` zone (line {}, column {}) and is included here inside `{{{{#if}}}}` or `{{{{#each}}}}`",
                zone.line, zone.col
            ),
            format!(
                "a page has the same live zones whatever its data: remove `lingot-live` from `{file}` and put it on an element outside the block, around it; or move the inclusion out of the block"
            ),
        ),
        NoLive::Zone => (
            format!(
                "template `{file}` has a `lingot-live` zone (line {}, column {}) and is included here inside another live zone",
                zone.line, zone.col
            ),
            format!(
                "keep the outer zone only, it already refreshes everything it contains: remove `lingot-live` from `{file}`; or move the inclusion out of the zone"
            ),
        ),
    };
    // Un gabarit partagé par plusieurs pages ne le dit qu'une fois.
    let at_file = c.files.get(at.file as usize).map_or("", |f| f.as_str());
    let seen = c
        .errs
        .iter()
        .any(|e| e.code == "E0512" && e.file == at_file && e.line == at.line && e.column == at.col && e.message == msg);
    if !seen {
        c.err("E0512", at, msg, fix);
    }
    false
}

enum Resolved {
    Scalar(Src, ColType),
    List(Src, Vec<Field>),
    /// Liste de valeurs nues : chaque élément s'écrit `{{x}}`.
    Values(Src, ColType),
}

#[allow(clippy::too_many_arguments)]
pub fn compile_pages(
    c: &mut Compiler,
    pages: &[&ast::PageDecl],
    layouts: &[&ast::LayoutDecl],
    downloads: &[&ast::DownloadDecl],
    exposes: &[&ast::ExposeDecl],
    views: &[Option<View>],
    actions: &[Option<Action>],
    templates: &HashMap<String, (Template, u32)>,
    config: Option<&Config>,
) -> (Vec<Page>, Vec<Api>, Vec<Download>, Vec<ErrorLayout>) {
    let mut out = Vec::new();
    let mut shapes: HashMap<String, String> = HashMap::new();
    let mut error_layouts: Vec<ErrorLayout> = Vec::new();
    let mut error_cache: HashMap<String, Option<usize>> = HashMap::new();
    // Ce que chaque gabarit commun charge pour ses pages.
    let mut layout_loads: HashMap<&str, &ast::LayoutDecl> = HashMap::new();
    for l in layouts {
        if find_template(c, templates, &l.file.0, l.file.1).is_none() {
            continue;
        }
        if layout_loads.contains_key(l.file.0.as_str()) {
            c.err(
                "E0511",
                l.file.1,
                format!("layout \"{}\" is declared twice", l.file.0),
                "keep one `layout` declaration per file, with all its `load`",
            );
            continue;
        }
        layout_loads.insert(l.file.0.as_str(), l);
        // Un gabarit commun sert tout visiteur : ses vues sont `public`.
        for load in &l.loads {
            let view = views.iter().flatten().find(|v| v.name == load.view.name);
            if let Some(view) = view.filter(|v| v.declared_scan()) {
                c.err(
                    "E0511",
                    load.view.span,
                    format!("layout loads view `{}`, which declares a `scan`", view.name),
                    "a layout view runs on every page: bound it by `session.user_id` or by a literal argument, and load a scanned list in the pages that show it",
                );
            }
            if let Some(view) = view.filter(|v| v.policy != Policy::Public) {
                c.err(
                    "E0511",
                    load.view.span,
                    format!("layout loads view `{}`, whose policy is not `public`", view.name),
                    format!(
                        "a layout is rendered for every visitor: write `policy {}: public;` and filter the view by `session.user_id` (no row for an anonymous visitor)",
                        view.name
                    ),
                );
            }
        }
    }
    for p in pages {
        let Some(raw) = parse_path(c, &p.path, p.span, "E0508", true) else {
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
        // Langue dans le chemin : `/<code>/...` est l'adresse d'une page
        // dans une autre langue, jamais une page déclarée.
        if let Some(cfg) = config.filter(|c| c.lang_path)
            && let Some(RawSeg::Lit(first)) = raw.first()
            && cfg.languages.contains(first)
        {
            c.err(
                "E0508",
                p.span,
                format!(
                    "page path \"{}\" starts with the language code `{first}`, and the language is in the path",
                    p.path
                ),
                format!(
                    "declare the page once, without the code: `page \"/{}\"`; Lingot serves it at the root in the first language and under `/{{code}}/` in the others",
                    p.path.trim_start_matches('/').split_once('/').map_or("", |x| x.1)
                ),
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
        let in_path = |name: &str| raw.iter().any(|s| matches!(s, RawSeg::Param(n) if n == name));
        // Un `text` passé comme tri (`sort => :sort`) peut nommer un tri
        // inconnu : son `else` s'applique (26 décembre 2026).
        let sorts = |name: &str| {
            p.loads.iter().any(|l| {
                std::iter::once(&l.args).chain(l.alts.iter().map(|a| &a.1)).any(|args| {
                    args.iter()
                        .any(|(an, e)| an.name == "sort" && matches!(&e.kind, ExprKind::Param(pn) if pn == name))
                })
            })
        };
        let else_codes = page_else_codes(c, &p.params, &params, &in_path, &sorts);
        ok &= else_codes.is_some();
        let else_codes = else_codes.unwrap_or_default();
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
        // Issue #10 : notes d'un `or` fermé aux visiteurs, gardées jusqu'à ce
        // que tous les chargements soient connus (rapport n° 80, m3).
        let mut closed_ors: Vec<(usize, String)> = Vec::new();
        let mut load_tys: Vec<(String, LoadTy)> = Vec::new();
        // Un chargement en erreur : les chemins du gabarit qui en dépendent
        // ne sont pas signalés en plus.
        let mut load_failed = false;
        let from_layout = p
            .layout
            .as_ref()
            .and_then(|(name, _)| layout_loads.get(name.as_str()))
            .map_or(&[][..], |l| l.loads.as_slice());
        for (l, optional) in p
            .loads
            .iter()
            .map(|l| (l, false))
            .chain(from_layout.iter().map(|l| (l, true)))
        {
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
                        "a file is served by `download \"/files/{{id}}\" (id id) from {}(id => :id);` and linked from the page with `<a href=\"/files/{{{{x.id}}}}\">`; an image is shown with `<img src=\"/files/{{{{x.id}}}}\">` when the download ends with `as image`; to show its name or size, load a view that selects `file_name(x.doc)` and `file_size(x.doc)`",
                        view.name
                    ),
                );
                ok = false;
                load_failed = true;
                continue;
            }
            if optional && (view.policy != Policy::Public || view.declared_scan()) {
                // Déjà signalé à la déclaration du `layout`.
                ok = false;
                load_failed = true;
                continue;
            }
            // Un gabarit commun ne connaît pas les paramètres de la page.
            if optional && let Some((_, arg)) = l.args.iter().find(|(_, e)| matches!(e.kind, ast::ExprKind::Param(_))) {
                c.err(
                    "E0511",
                    arg.span,
                    "a layout load reads no page parameter",
                    "pass a literal or `session.user_id`; what depends on a page parameter is a `load` of that page",
                );
                ok = false;
                load_failed = true;
                continue;
            }
            let none: &[ParamDef] = &[];
            let taken = loads.iter().any(|x: &Load| {
                x.cursor
                    .is_some_and(|i| params.get(i).is_some_and(|d| d.name == "cursor"))
            });
            let cn = if taken {
                format!("{}_cursor", l.name.name)
            } else {
                "cursor".to_string()
            };
            let first_params = narrowed(&params, l.whens.first().and_then(Option::as_ref));
            let (args, (cursor, limit, sort), args_ok) = view_args(
                c,
                view,
                &l.args,
                if optional { none } else { &first_params },
                l.view.span,
                "page",
                &cn,
            );
            ok &= args_ok;
            // `or` : les vues suivantes, de mêmes colonnes et de même forme.
            let mut alts = Vec::new();
            let mut names = vec![view.name.as_str()];
            let first_nb = page_number_arg(view, &args);
            for (k, (an, aargs)) in l.alts.iter().enumerate() {
                let alt_params = narrowed(&params, l.whens.get(k + 1).and_then(Option::as_ref));
                // Une vue qui a un `when` ne répond pas à tout le monde,
                // même `public` : ce qui la suit reste essayé.
                let conditioned: Vec<&str> = std::iter::once(&l.view)
                    .chain(l.alts.iter().map(|a| &a.0))
                    .zip(l.whens.iter())
                    .filter(|(_, w)| w.is_some())
                    .map(|(v, _)| v.name.as_str())
                    .collect();
                let Some(alt) = or_view(c, views, an, &names, view, false, &conditioned) else {
                    ok = false;
                    continue;
                };
                let Some(av) = views[alt].as_ref() else { continue };
                names.push(av.name.as_str());
                let (args, (alt_cursor, alt_limit, alt_sort), args_ok) =
                    view_args(c, av, aargs, &alt_params, an.span, "page", &cn);
                ok &= args_ok;
                // Rapport n° 48 : le tri et le curseur vont à toutes les vues
                // de l'`or`, ou à aucune. Sinon la vue qui répond ignore le
                // tri que l'en-tête annonce (`aria-sort`), ou relit sa
                // première page à chaque « suivant ». Rapport n° 49 : la
                // taille de page aussi (`?limit=50` ignoré sans erreur).
                for (what, here, first) in [
                    ("sort", alt_sort, sort),
                    ("cursor", alt_cursor, cursor),
                    ("limit", alt_limit, limit),
                ] {
                    if ok && here.is_some() != first.is_some() {
                        c.err(
                            "E0607",
                            an.span,
                            format!(
                                "`{what}` is passed to `{}` but not to `{}` in this `or`",
                                if first.is_some() { &view.name } else { &av.name },
                                if first.is_some() { &av.name } else { &view.name },
                            ),
                            format!(
                                "pass `{what} => :{what}` to every view of the `or`, or to none: the view that answers must read the same `{what}`"
                            ),
                        );
                        ok = false;
                    }
                }
                // Rapport n° 83, M5 : le numéro de page aussi, et sous la
                // même borne : sinon il est ignoré par une vue, ou un N
                // admis par l'une est refusé par l'autre selon l'appelant.
                let here_nb = page_number_arg(av, &args);
                let first_given = first_nb.is_some_and(|n| n.1);
                let here_given = here_nb.is_some_and(|n| n.1);
                if ok && (first_given != here_given || (first_given && first_nb.map(|n| n.0) != here_nb.map(|n| n.0))) {
                    c.err(
                        "E0607",
                        an.span,
                        format!(
                            "`page` is not passed alike to `{}` and `{}` in this `or`",
                            view.name, av.name
                        ),
                        "end every view of the `or` with the same `numbered k` and pass `page => :page` to each, or to none: the view that answers must read the same page number under the same bound",
                    );
                    ok = false;
                }
                alts.push(LoadAlt {
                    view: alt,
                    args,
                    cursor: alt_cursor,
                    limit: alt_limit,
                    sort: alt_sort,
                });
            }
            // Issue #10 : une règle écrite comme condition implique
            // `authenticated`. Quand toutes les vues d'un `or` en ont une,
            // aucune ne répond à un visiteur sans compte, qui est renvoyé à la
            // connexion : l'agent d'Atlas aiguillait ainsi sur un paramètre
            // et l'a appris par l'essai. Une note, pas une erreur : une page
            // réservée aux comptes peut le vouloir.
            if !alts.is_empty()
                && matches!(view.policy, Policy::Expr(_))
                && alts.iter().all(|a| {
                    views[a.view]
                        .as_ref()
                        .is_some_and(|v| matches!(v.policy, Policy::Expr(_)))
                })
            {
                let mut chain = vec![format!("`{}`", view.name)];
                chain.extend(
                    alts.iter()
                        .filter_map(|a| views[a.view].as_ref().map(|v| format!("`{}`", v.name))),
                );
                // Rapport n° 80, M1 : deux vues `public` ne se suivent pas dans
                // un `or` (E0607), et la première répondrait toujours. La
                // correction sort donc de l'`or`, ou le termine par une seule
                // vue `public`.
                // Rapport n° 82, m6 : une règle sur le navigateur ne
                // ferme rien à un navigateur qui a des lignes, mais un
                // navigateur neuf n'en a aucune.
                let rules: Vec<&Policy> = std::iter::once(&view.policy)
                    .chain(alts.iter().filter_map(|a| views[a.view].as_ref().map(|v| &v.policy)))
                    .collect();
                closed_ors.push((
                    loads.len(),
                    closed_or_note(
                        &format!(
                            "page \"{}\" loads `{}` from {}",
                            p.path,
                            l.name.name,
                            chain.join(" or ")
                        ),
                        &rules,
                        OrSite::Page,
                    ),
                ));
            }
            // Banc n° 4 : deux listes paginées d'une page ne partagent pas
            // leur curseur (« suivant » de l'une rendrait 400 pour l'autre).
            if let Some(other) = loads.iter().find(|x: &&Load| cursor.is_some() && x.cursor == cursor) {
                let own = format!("{}_cursor", l.name.name);
                c.err(
                    "E0212",
                    l.view.span,
                    format!(
                        "loads `{}` and `{}` of page \"{}\" read the same cursor parameter: the next page of one is not a position in the other",
                        other.name, l.name.name, p.path
                    ),
                    format!(
                        "give `{}` its own cursor: declare `{own} text = null` on the page and pass `cursor => :{own}`; `<nav ui=\"paginator {}\">` then writes its links into `{own}`",
                        l.name.name, l.name.name
                    ),
                );
                ok = false;
            }
            load_tys.push((
                l.name.name.clone(),
                if view.returns_one {
                    LoadTy::One(view.out.clone())
                } else {
                    LoadTy::Rows(view.out.clone(), view.paged())
                },
            ));
            let whens = load_whens(c, l, &params, &p.path);
            if whens.is_none() {
                ok = false;
            }
            loads.push(Load {
                name: l.name.name.clone(),
                view: vi,
                args,
                cursor,
                limit,
                sort,
                alts,
                optional,
                whens: whens.unwrap_or_default(),
            });
        }
        // Une page qui exige déjà un compte (`authenticated`, ou un autre
        // chargement dont aucune vue n'est `public`) ne perd rien de plus.
        if !p.authenticated {
            let open = |v: usize| views[v].as_ref().is_some_and(|v| v.policy == Policy::Public);
            for (at, note) in closed_ors {
                let gated = loads
                    .iter()
                    .enumerate()
                    .any(|(j, ld)| j != at && !ld.optional && !open(ld.view) && ld.alts.iter().all(|a| !open(a.view)));
                if !gated {
                    c.role_notes.push(note);
                }
            }
        }
        // Gabarit.
        let mut env = TEnv {
            loads: load_tys,
            lists: load_lists(&loads, views),
            lists_done: Vec::new(),
            params: &params,
            vars: Vec::new(),
            ones: Vec::new(),
            nvars: 0,
            templates,
            actions,
            include_stack: Vec::new(),
            in_then: false,
            blocks: 0,
            no_live: None,
            page_file: &p.render.0,
            error_slot: false,
            under_layout: false,
            field_refs: Default::default(),
            form_fields: Vec::new(),
            live_seen: false,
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
                if !layout.broken && !contains_content(&layout.nodes) {
                    c.err(
                        "E0506",
                        *lspan,
                        format!("layout \"{lname}\" never places the page content"),
                        "add `{{> content}}` where the page goes",
                    );
                    ok = false;
                }
                // Rapport n° 52, m1 : le bloc d'une mise en page est dans
                // son `<head>`, où le navigateur lit titre et description.
                if let Some(at) = layout.head_outside.filter(|_| !layout.broken) {
                    c.err(
                        "E0506",
                        at,
                        format!("the `{{{{#head}}}}` of layout \"{lname}\" is outside `<head>`"),
                        "move the block directly inside the `<head>` of the layout: `<head><meta charset=\"utf-8\">{{#head}}<title>{{t 'site.name'}}</title>{{/head}}</head>`",
                    );
                    ok = false;
                }
                let has_head = |t: &Template| t.nodes.iter().any(|n| matches!(n, TNode::Head { .. }));
                if !layout.broken && has_head(page_tpl) && !has_head(layout) {
                    c.err(
                        "E0506",
                        *lspan,
                        format!(
                            "template \"{}\" has a `{{{{#head}}}}` block, but layout \"{lname}\" has none to replace",
                            p.render.0
                        ),
                        "in the `<head>` of the layout, wrap the default title: `{{#head}}<title>{{t 'site.name'}}</title>{{/head}}`; a page's `{{#head}}` replaces it",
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
        if !field_refs_known(c, &env) || !ok {
            continue;
        }
        // Mise en page des erreurs : une par fichier, préparée une fois.
        let error_layout = match &p.layout {
            Some((lname, _)) => *error_cache.entry(lname.clone()).or_insert_with(|| {
                let tpl = &templates.get(lname)?.0;
                let el = error_layout(c, lname, tpl, &loads, views, actions, templates)?;
                error_layouts.push(el);
                Some(error_layouts.len() - 1)
            }),
            None => None,
        };
        let cache = match p.cache {
            Some((secs, span)) => match cache_refusal(p, secs, &loads, views, &ops, env.live_seen, config) {
                Some((msg, fix)) => {
                    c.err("E0523", span, msg, fix);
                    continue;
                }
                None => Some(secs as u32),
            },
            None => None,
        };
        let sitemap = match &p.sitemap {
            Some(v) => match sitemap_source(c, p, v, &segs, &params, views, config) {
                Some(s) => Some(s),
                None => continue,
            },
            None => None,
        };
        // Le numéro d'une liste numérotée, que garde le `canonical`.
        let canonical_page = loads.iter().find_map(|l| {
            let nb = views.get(l.view)?.as_ref()?.query.numbered?;
            match l.args.get(nb.param) {
                Some(ArgSrc::Param(pi)) => Some(*pi),
                _ => None,
            }
        });
        out.push(Page {
            cache,
            sitemap,
            canonical_page,
            path: p.path.clone(),
            segs,
            params,
            else_codes,
            authenticated: p.authenticated,
            loads,
            template: merge_text(ops),
            nvars,
            error_layout,
        });
    }
    // #39 (26 décembre 2026) : une application sans comptes (aucune page
    // `authenticated`, aucune vue ni action refusée à l'anonyme) n'a pas de
    // page de connexion à déclarer, sauf si `lingot.toml` la nomme.
    let accounts = pages.iter().any(|p| p.authenticated)
        || views.iter().flatten().any(|v| !v.policy.admits_anonymous())
        || actions
            .iter()
            .flatten()
            .any(|a| a.builtin.is_none() && !a.policy.admits_anonymous());
    if let Some(cfg) = config
        && !pages.is_empty()
        && (accounts || cfg.login_page_set)
        && !pages.iter().any(|p| p.path == cfg.login_page)
    {
        c.err(
            "E0508",
            pages[0].span,
            format!("no page is declared for the login path \"{}\"", cfg.login_page),
            // Rapport n° 69 : la correction menait à E0506 quand le gabarit
            // manquait. Elle dit les deux choses à écrire.
            if templates.contains_key("login.html") {
                format!(
                    "declare `page \"{}\" () render \"login.html\";` or change `login_page` in lingot.toml",
                    cfg.login_page
                )
            } else {
                format!(
                    "write two things: the declaration `page \"{}\" () render \"login.html\";`, and the file `templates/login.html`: `<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Sign in</title></head><body><h1>Sign in</h1><form lingot-action=\"auth_login\" lingot-then=\"/\"><label>Email <input type=\"email\" name=\"email\"></label><label>Password <input type=\"password\" name=\"password\"></label><button>Sign in</button></form></body></html>`; or change `login_page` in lingot.toml",
                    cfg.login_page
                )
            },
        );
    }

    // Rapport n° 52, B1 : `404.html` se rend dans la mise en page de la page
    // de connexion (celle d'une route inconnue) ; sans elle, il ne servirait
    // jamais.
    // Rapport n° 53, m3 : la réponse 404 ne pose aucun cookie ; un
    // formulaire d'action y sortirait sans jeton CSRF, et son envoi serait
    // refusé à coup sûr. Il est refusé ici, plutôt que mort à l'usage.
    if let Some((t, _)) = templates.get(NOT_FOUND) {
        let mut seen: Vec<&str> = Vec::new();
        let mut todo: Vec<&Template> = vec![t];
        while let Some(t) = todo.pop() {
            if let Some(f) = t.forms.first() {
                c.err(
                    "E0506",
                    f.span,
                    format!(
                        "form `lingot-action=\"{}\"` in `templates/{NOT_FOUND}`, which is never able to send it",
                        f.action
                    ),
                    "the 404 response sets no cookie, so a form there has no CSRF token and is always refused: link to a page that holds the form (`<a href=\"/contact\">`), or use a `<form method=\"get\" action=\"/search\">`, which needs no token",
                );
                break;
            }
            let mut names = Vec::new();
            includes_of(&t.nodes, &mut names);
            for n in names {
                let file = format!("_{n}.html");
                if let Some((k, (inc, _))) = templates.get_key_value(&file)
                    && !seen.contains(&k.as_str())
                {
                    seen.push(k.as_str());
                    todo.push(inc);
                }
            }
        }
    }
    if let (Some(cfg), Some((t, file))) = (config, templates.get(NOT_FOUND))
        && !t.broken
        && c.errs.is_empty()
    {
        // Sans page de connexion (#39) : la première page dont la mise en
        // page sert aux erreurs, comme à l'exécution.
        let host = out
            .iter()
            .find(|p| p.path == cfg.login_page)
            .map(|p| p.error_layout)
            .unwrap_or_else(|| out.iter().find_map(|p| p.error_layout))
            .and_then(|i| error_layouts.get(i));
        if host.is_none_or(|el| el.not_found.is_none()) {
            let login = out.iter().any(|p| p.path == cfg.login_page);
            let (what, fix) = if login {
                (
                    format!("the login page \"{}\" has no layout that error pages can use", cfg.login_page),
                    "give the login page a `layout` whose `load`s are declared by `layout` (no page parameter, no load of the page): Lingot renders `404.html` in it, in place of `{{> content}}`".to_string(),
                )
            } else {
                (
                    "no page has a layout that error pages can use".to_string(),
                    "give a page a `layout` whose `load`s are declared by `layout` (no page parameter, no load of the page): without a login page, Lingot renders `404.html` in the layout of the first such page, in place of `{{> content}}`".to_string(),
                )
            };
            c.err(
                "E0506",
                Span::new(*file, 1, 1),
                format!("`templates/{NOT_FOUND}` is never shown: {what}"),
                fix,
            );
        }
    }
    // Téléchargements : des routes `GET`, dans l'espace des pages.
    let mut dls: Vec<Download> = Vec::new();
    // `from a(...) or b(...)` (12 décembre 2026) : chaque vue suivante est
    // un téléchargement entier (mêmes contrôles), sans route à lui.
    let expanded: Vec<(ast::DownloadDecl, bool)> = downloads
        .iter()
        .flat_map(|d| {
            let mut first = (*d).clone();
            let alts = std::mem::take(&mut first.alts);
            std::iter::once((first.clone(), false)).chain(alts.into_iter().map(move |(view, args)| {
                (
                    ast::DownloadDecl {
                        view,
                        args,
                        ..first.clone()
                    },
                    true,
                )
            }))
        })
        .collect();
    // Deux à quatre vues, chacune une fois : comme `load ... or` (E0607).
    for d in downloads.iter() {
        if d.alts.len() > 3 {
            c.err(
                "E0607",
                d.alts[3].0.span,
                format!(
                    "more than four views joined by `or` (`{}` ... `{}`)",
                    d.view.name,
                    d.alts[d.alts.len() - 1].0.name
                ),
                "keep two to four views; beyond that, give each audience its own route",
            );
        }
        let mut seen = vec![d.view.name.as_str()];
        for (v, _) in &d.alts {
            if seen.contains(&v.name.as_str()) {
                c.err(
                    "E0607",
                    v.span,
                    format!("view `{}` is named twice in this `or`", v.name),
                    "name each view once: the first one whose policy admits the caller answers, a second mention never does",
                );
            }
            seen.push(v.name.as_str());
        }
        // Rapport n° 66 : des vues de colonnes différentes donnent un
        // fichier dont l'en-tête change selon l'appelant. Une note : ce
        // peut être voulu (l'administrateur voit une colonne de plus).
        if (d.csv || d.json || d.through.is_some()) && !d.alts.is_empty() {
            let cols = |name: &str| {
                views
                    .iter()
                    .flatten()
                    .find(|v| v.name == name)
                    .map(|v| v.out.iter().map(|f| f.name.clone()).collect::<Vec<_>>())
            };
            if let Some(first) = cols(&d.view.name) {
                for (v, _) in &d.alts {
                    if let Some(other) = cols(&v.name).filter(|o| *o != first) {
                        c.role_notes.push(format!(
                            "download \"{}\" joins views `{}` ({}) and `{}` ({}) by `or`: their columns differ, so the file changes shape with the caller; give them the same columns in the same order, or keep it if each audience has its own file",
                            d.path,
                            d.view.name,
                            first.join(", "),
                            v.name,
                            other.join(", ")
                        ));
                        break;
                    }
                }
            }
        }
    }
    // Issue #34 : la note de l'issue #10 vaut pour un `download … or`.
    for d in downloads.iter().filter(|d| !d.alts.is_empty()) {
        let found: Vec<&View> = std::iter::once(&d.view)
            .chain(d.alts.iter().map(|(v, _)| v))
            .filter_map(|n| views.iter().flatten().find(|v| v.name == n.name))
            .collect();
        if found.len() == d.alts.len() + 1 && found.iter().all(|v| matches!(v.policy, Policy::Expr(_))) {
            let chain: Vec<String> = found.iter().map(|v| format!("`{}`", v.name)).collect();
            let rules: Vec<&Policy> = found.iter().map(|v| &v.policy).collect();
            c.role_notes.push(closed_or_note(
                &format!("download \"{}\" reads {}", d.path, chain.join(" or ")),
                &rules,
                OrSite::Download,
            ));
        }
    }
    // Rang du téléchargement de la première vue du `or` en cours.
    let mut primary: Option<usize> = None;
    for (d, is_alt) in &expanded {
        let (d, is_alt) = (d, *is_alt);
        if !is_alt {
            primary = None;
        }
        let before = dls.len();
        compile_download(c, d, is_alt, views, &mut shapes, &mut dls);
        if dls.len() > before {
            if is_alt {
                dls[before].alt = true;
                if let Some(p) = primary {
                    dls[p].alts.push(before);
                }
            } else {
                primary = Some(before);
            }
        }
    }

    // Exposition JSON.
    let mut apis = Vec::new();
    let mut api_shapes: HashMap<String, String> = HashMap::new();
    for e in exposes {
        // Une unité `operator` s'expose où elle veut, hors des préfixes de
        // Lingot ; toute autre route vit sous `/api/`.
        if !e.is_view
            && let Some(alt) = e.alts.first()
        {
            c.err(
                "E0607",
                alt.span,
                format!("`or` after exposed action `{}`", e.name.name),
                "only views are joined by `or`: `expose view a or b as get \"/api/...\";`; an action has one policy, write the cases in it",
            );
            continue;
        }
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
        let Some(raw) = parse_path(c, &e.path, e.path_span, "E0601", false) else {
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
                "views are exposed with `get`, actions with `post`, `put`, `patch` or `delete`",
            ),
            (false, Some(Builtin::ClockRead)) => (&[Method::Get], "`clock_read` is exposed with `get`"),
            (false, Some(Builtin::ClockSet)) => (
                &[Method::Put, Method::Post],
                "`clock_set` is exposed with `put` or `post`",
            ),
            (false, _) => (
                &[Method::Post, Method::Put, Method::Patch, Method::Delete],
                "views are exposed with `get`, actions with `post`, `put`, `patch` or `delete`",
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
        // `auth_revoke_tokens` s'expose : un jeton sert à se révoquer.
        if builtin.is_some_and(|b| !b.is_clock() && b != Builtin::RevokeTokens) {
            c.err(
                "E0603",
                e.name.span,
                format!("built-in action `{}` cannot be exposed", e.name.name),
                "the API authenticates with tokens created by `auth_create_token` on a page; the only built-in `auth_*` action a route can carry is `auth_revoke_tokens`",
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
        // Une action à fichier s'expose si chaque paramètre `file` est
        // facultatif (`= null`) : l'API ne le fournit jamais, il vaut `null`.
        if !e.is_view
            && let Some(a) = actions[target].as_ref()
            && let Some(p) = a.params.iter().find(|p| p.ty == ColType::File && p.required)
        {
            c.err(
                "E0603",
                e.name.span,
                format!(
                    "action `{}` requires the file `{}` and cannot be exposed",
                    e.name.name, p.name
                ),
                format!(
                    "the JSON API never carries a file: declare `{} file = null` (the API then calls the action without it, and the form of a page still sends it), or call the action from a form only",
                    p.name
                ),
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
        // `when (...)` (#43) : sur les paramètres des vues, communs à toutes.
        if !e.is_view && !e.whens.is_empty() {
            c.err(
                "E0607",
                e.name.span,
                format!("`when` on action `{}`", e.name.name),
                "`when (...)` chooses between the views of an `expose view a when (...) or b`; an action decides with `check` or `case`",
            );
            continue;
        }
        let named: Vec<&ast::Ident> = std::iter::once(&e.name).chain(e.alts.iter()).collect();
        let site = WhenSite {
            kind: "route",
            path: &e.path,
            what: format!("exposed path \"{}\"", e.path),
            example: format!("expose view a when (:p is not null) or b as get \"{}\"", e.path),
        };
        let Some(whens) = whens_of(c, &e.whens, &named, tparams, &site) else {
            continue;
        };
        let conditioned: Vec<&str> = named
            .iter()
            .zip(e.whens.iter())
            .filter(|(_, w)| w.is_some())
            .map(|(n, _)| n.name.as_str())
            .collect();
        // `or` : les vues suivantes, de mêmes paramètres, colonnes et forme.
        let mut alts = Vec::new();
        if e.is_view
            && !e.alts.is_empty()
            && let Some(first) = views[target].as_ref()
        {
            let mut names = vec![first.name.as_str()];
            for an in &e.alts {
                match or_view(c, views, an, &names, first, true, &conditioned) {
                    Some(alt) => {
                        names.push(views[alt].as_ref().map_or("", |v| v.name.as_str()));
                        alts.push(alt);
                    }
                    None => ok = false,
                }
            }
        }
        let returns = match &e.returns {
            None => None,
            Some(r) => {
                let action = if e.is_view { None } else { actions[target].as_ref() };
                match expose_returns(c, e, r, action, views) {
                    Some(r) => Some(r),
                    None => continue,
                }
            }
        };
        // `rows only` : une liste sans curseur. Refusé là où le curseur dit
        // quelque chose (`page`) et là où il n'y a pas de liste.
        if let Some(span) = e.rows_only {
            let listed = e.is_view
                && std::iter::once(target)
                    .chain(alts.iter().copied())
                    .all(|v| views[v].as_ref().is_some_and(|v| !v.returns_one && !v.paged()));
            if !listed {
                c.err(
                    "E0608",
                    span,
                    format!("`rows only` does not apply to {kind} `{}`", e.name.name),
                    "remove `rows only`: it drops `next_cursor` from the answer of a view with `limit`; a `page` view needs its cursor, a `returns one` view and an action answer with an object",
                );
                continue;
            }
        }
        // Issue #34 : la note de l'issue #10 vaut pour un `expose view … or`.
        if ok && !alts.is_empty() && !operator {
            let found: Vec<&View> = std::iter::once(target)
                .chain(alts.iter().copied())
                .filter_map(|v| views[v].as_ref())
                .collect();
            if found.iter().all(|v| matches!(v.policy, Policy::Expr(_))) {
                let chain: Vec<String> = found.iter().map(|v| format!("`{}`", v.name)).collect();
                let rules: Vec<&Policy> = found.iter().map(|v| &v.policy).collect();
                c.role_notes.push(closed_or_note(
                    &format!("exposed path \"{}\" reads {}", e.path, chain.join(" or ")),
                    &rules,
                    OrSite::Api,
                ));
            }
        }
        // Rapport n° 84, m2 : une vue seule exposée dont la règle lit
        // `session.visitor` n'admet personne sur l'API.
        if ok
            && alts.is_empty()
            && !operator
            && e.is_view
            && let Some(v) = views[target].as_ref()
            && matches!(v.policy, Policy::Expr(_))
            && v.policy.admits_anonymous()
        {
            c.role_notes.push(format!(
                "exposed path \"{}\" reads `{}`, whose rule is a condition on `session.visitor`: `session.visitor` is null under `/api/`, so the route admits no caller, with or without a token (403). Expose a view whose rule reads `session.user_id`, or serve these rows on a page",
                e.path, v.name
            ));
        }
        if ok {
            apis.push(Api {
                rows_only: e.rows_only.is_some(),
                is_view: e.is_view,
                method: e.method,
                operator: operator || clock,
                target,
                alts,
                whens,
                path: e.path.clone(),
                segs,
                status: e.status.unwrap_or(200),
                returns,
            });
        }
    }
    (out, apis, dls, error_layouts)
}

/// Codes `else` des paramètres d'une page. Un paramètre qui en porte un a
/// un défaut, vient de la chaîne de requête et peut être mal formé. Rend
/// `None` après avoir signalé une erreur.
fn page_else_codes(
    c: &mut Compiler,
    decls: &[ast::Param],
    params: &[ParamDef],
    in_path: &dyn Fn(&str) -> bool,
    sorts: &dyn Fn(&str) -> bool,
) -> Option<Vec<Option<String>>> {
    let mut ok = true;
    let mut out = vec![None; params.len()];
    for d in decls {
        let Some((code, span)) = &d.else_code else { continue };
        let name = &d.name.name;
        let Some(pi) = params.iter().position(|p| p.name == *name) else {
            continue;
        };
        let def = &params[pi];
        if in_path(name) {
            c.err(
                "E0510",
                *span,
                format!("path parameter `{name}` cannot have `else '{code}'`"),
                "remove `else '...'`: a malformed path segment names no page (400); `else` is for a parameter of the query string",
            );
            ok = false;
        } else if def.required {
            c.err(
                "E0510",
                *span,
                format!("parameter `{name}` has `else '{code}'` but no default"),
                format!(
                    "give it the value it takes when the query string is malformed: `{name} {} = null else '{code}'`",
                    d.ty.name
                ),
            );
            ok = false;
        } else if def.ty == ColType::Text && !sorts(name) {
            c.err(
                "E0510",
                *span,
                format!("parameter `{name}` is a `text`: no value is malformed, `else '{code}'` never applies"),
                "remove `else '...'`; to refuse a text (too long, unknown), test it with a `check ... else 'code'` in the view, or select a boolean the template reads (a `sort text = null` passed by `sort => :sort` may keep it: an unknown sort takes the order of the view)",
            );
            ok = false;
        } else if !crate::compile::check_code_ok(code) {
            c.err(
                "E0510",
                *span,
                format!("error code '{code}' is not an identifier"),
                format!("use lowercase letters, digits and `_`, for example 'bad_{name}'"),
            );
            ok = false;
        } else {
            out[pi] = Some(code.clone());
        }
    }
    ok.then_some(out)
}

/// Une vue de plus dans un `or` (`load x = a(...) or b(...)`, `expose view a
/// or b`). Contrôle qu'elle existe, qu'elle n'est pas déjà nommée, et
/// qu'elle a les colonnes et la forme de la première ; pour `expose`
/// (`same_params`), les mêmes paramètres aussi. Rend son rang, ou `None`
/// après avoir signalé une erreur (ou si la vue n'a pas compilé).
/// Les paramètres de la page vus par une vue d'un `or` : un paramètre que
/// son `when (...)` exige non nul au premier niveau (`:p is not null`, `:p =
/// <littéral>`, `:p in (...)`, sous des `and`) n'est plus nullable pour elle.
fn narrowed(params: &[ParamDef], when: Option<&ast::Expr>) -> Vec<ParamDef> {
    fn walk(e: &ast::Expr, out: &mut Vec<String>) {
        let name = |x: &ast::Expr| match &x.kind {
            ExprKind::Param(n) => Some(n.clone()),
            _ => None,
        };
        match &e.kind {
            ExprKind::And(a, b) => {
                walk(a, out);
                walk(b, out);
            }
            ExprKind::IsNull { expr, negated: true } => out.extend(name(expr)),
            ExprKind::Cmp(ast::CmpOp::Eq, a, b) => out.extend(name(a).or_else(|| name(b))),
            ExprKind::InList(x, _) => out.extend(name(x)),
            _ => {}
        }
    }
    let mut set = Vec::new();
    if let Some(w) = when {
        walk(w, &mut set);
    }
    params
        .iter()
        .map(|d| {
            let mut d = d.clone();
            if set.contains(&d.name) {
                d.nullable = false;
            }
            d
        })
        .collect()
}

/// Les `when (...)` d'un `load` (29 décembre 2026, retours d'Atlas v0.3) :
/// une condition sur les paramètres de la page par vue de l'`or`. Refusés
/// (E0607) : un `when` sans `or`, sur la dernière vue (elle répond quand
/// aucune condition ne tient), une forme autre que `:p is [not] null`, `:p =
/// <littéral>`, `:p <> <littéral>`, `:p [not] in (<littéraux>)`, `and`, `or`,
/// `not`, un paramètre que la page ne déclare pas, un littéral d'un autre type.
fn load_whens(c: &mut Compiler, l: &ast::Load, params: &[ParamDef], path: &str) -> Option<Vec<Option<When>>> {
    let named: Vec<&ast::Ident> = std::iter::once(&l.view).chain(l.alts.iter().map(|a| &a.0)).collect();
    let site = WhenSite {
        kind: "page",
        path,
        what: format!("load `{}`", l.name.name),
        example: format!("load {} = a(...) when (:p is not null) or b(...)", l.name.name),
    };
    whens_of(c, &l.whens, &named, params, &site)
}

/// Où se lit un `when (...)` : un `load` de page, ou une route `expose`
/// (#43, 30 décembre 2026).
struct WhenSite<'a> {
    /// `page` ou `route`.
    kind: &'a str,
    path: &'a str,
    /// `load \`x\`` ou `exposed path "/api/..."`.
    what: String,
    /// La forme juste, pour les corrections.
    example: String,
}

fn whens_of(
    c: &mut Compiler,
    whens: &[Option<ast::Expr>],
    named: &[&ast::Ident],
    params: &[ParamDef],
    site: &WhenSite,
) -> Option<Vec<Option<When>>> {
    if whens.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    let mut ok = true;
    for (i, w) in whens.iter().enumerate() {
        let Some(e) = w else {
            out.push(None);
            continue;
        };
        if named.len() < 2 {
            c.err(
                "E0607",
                e.span,
                format!("`when` on {}, which names one view", site.what),
                format!(
                    "`when (...)` chooses between the views of an `or`: `{}`; for one view, filter in its `where`",
                    site.example
                ),
            );
            return None;
        }
        if i + 1 == named.len() {
            c.err(
                "E0607",
                e.span,
                format!("the last view of the `or` of {}, `{}`, has a `when`", site.what, named[i].name),
                format!(
                    "remove it: the last view answers when no condition before it holds, so the {} always has a view to read",
                    site.kind
                ),
            );
            return None;
        }
        match when_of(c, e, params, site) {
            Some(x) => out.push(Some(x)),
            None => ok = false,
        }
    }
    ok.then_some(out)
}

fn when_of(c: &mut Compiler, e: &ast::Expr, params: &[ParamDef], site: &WhenSite) -> Option<When> {
    let (kind, path) = (site.kind, site.path);
    let forms = "`:p is null`, `:p is not null`, `:p = 'literal'`, `:p <> 'literal'`, `:p in ('a', 'b')`, joined by `and`, `or`, `not` and parentheses";
    let param = |c: &mut Compiler, x: &ast::Expr| -> Option<(usize, ColType)> {
        let ExprKind::Param(n) = &x.kind else {
            c.err(
                "E0607",
                x.span,
                format!("a `when` compares a {kind} parameter"),
                format!("write one of {forms}"),
            );
            return None;
        };
        match params.iter().position(|d| d.name == *n) {
            Some(i) => Some((i, params[i].ty)),
            None => {
                let names: Vec<String> = params.iter().map(|d| format!("`:{}`", d.name)).collect();
                c.err(
                    "E0607",
                    x.span,
                    format!("{kind} \"{path}\" has no parameter `{n}`"),
                    if names.is_empty() && kind == "page" {
                        "declare it in the page's parameters: `page \"/path\" (p text = null)`".to_string()
                    } else if names.is_empty() {
                        "declare it in the parameters of the route's views: `view v(p text = null)`".to_string()
                    } else {
                        format!("a `when` reads the {kind}'s parameters: {}", names.join(", "))
                    },
                );
                None
            }
        }
    };
    let literal = |c: &mut Compiler, x: &ast::Expr, ty: &ColType| -> Option<Value> {
        let v = match (&x.kind, ty) {
            (ExprKind::Str(s), ColType::Text) => Some(Value::Text(s.as_str().into())),
            (ExprKind::Int(n), ColType::Int) => Some(Value::Int(*n)),
            (ExprKind::Int(n), ColType::Id) if *n > 0 => Some(Value::Id(*n as u64)),
            (ExprKind::Bool(b), ColType::Bool) => Some(Value::Bool(*b)),
            _ => None,
        };
        if v.is_none() {
            c.err(
                "E0607",
                x.span,
                format!(
                    "a `when` compares a `{}` parameter to something else than a literal of that type",
                    type_name(&c.schema, *ty)
                ),
                "compare to a literal of the parameter's type: `'text'`, `12`, `true`",
            );
        }
        v
    };
    match &e.kind {
        ExprKind::IsNull { expr, negated } => {
            let (i, _) = param(c, expr)?;
            let w = When::Null(i);
            Some(if *negated { When::Not(Box::new(w)) } else { w })
        }
        ExprKind::Cmp(op @ (ast::CmpOp::Eq | ast::CmpOp::Ne), a, b) => {
            let (p, lit) = if matches!(a.kind, ExprKind::Param(_)) {
                (a, b)
            } else {
                (b, a)
            };
            let (i, ty) = param(c, p)?;
            let v = literal(c, lit, &ty)?;
            let w = When::Eq(i, v);
            Some(if matches!(op, ast::CmpOp::Ne) {
                When::Not(Box::new(w))
            } else {
                w
            })
        }
        ExprKind::InList(x, items) => {
            let (i, ty) = param(c, x)?;
            let vs: Option<Vec<Value>> = items.iter().map(|it| literal(c, it, &ty)).collect();
            Some(When::In(i, vs?))
        }
        ExprKind::Not(x) => Some(When::Not(Box::new(when_of(c, x, params, site)?))),
        ExprKind::And(a, b) => {
            let (x, y) = (when_of(c, a, params, site), when_of(c, b, params, site));
            Some(When::And(Box::new(x?), Box::new(y?)))
        }
        ExprKind::Or(a, b) => {
            let (x, y) = (when_of(c, a, params, site), when_of(c, b, params, site));
            Some(When::Or(Box::new(x?), Box::new(y?)))
        }
        _ => {
            c.err(
                "E0607",
                e.span,
                "unsupported condition in a `when`",
                format!("a `when` reads only the {kind}'s parameters: {forms}"),
            );
            None
        }
    }
}

fn or_view(
    c: &mut Compiler,
    views: &[Option<View>],
    name: &ast::Ident,
    before: &[&str],
    first: &View,
    same_params: bool,
    conditioned: &[&str],
) -> Option<usize> {
    let form = if same_params {
        "expose view a or b as get \"/api/...\";"
    } else {
        "load x = a(...) or b(...)"
    };
    let Some(vi) = views
        .iter()
        .position(|v| v.as_ref().is_some_and(|v| v.name == name.name))
    else {
        if !views.iter().any(|v| v.is_none()) {
            let mut names: Vec<&str> = views.iter().flatten().map(|v| v.name.as_str()).collect();
            names.sort();
            c.err(
                "E0211",
                name.span,
                format!("unknown view `{}`", name.name),
                format!("declared views: {}", names.join(", ")),
            );
        }
        return None;
    };
    let view = views[vi].as_ref()?;
    let n = &view.name;
    let f = &first.name;
    if before.len() >= 4 {
        c.err(
            "E0607",
            name.span,
            format!("more than four views joined by `or` (`{f}` ... `{n}`)"),
            "keep two to four views; beyond that, give each audience its own route or page",
        );
        return None;
    }
    if before.contains(&n.as_str()) {
        c.err(
            "E0607",
            name.span,
            format!("view `{n}` is named twice in this `or`"),
            format!("name each view once: `{form}`"),
        );
        return None;
    }
    if view.policy == Policy::Operator || first.policy == Policy::Operator {
        c.err(
            "E0607",
            name.span,
            format!("an `operator` view cannot be joined by `or` (`{f}` or `{n}`)"),
            "an `operator` view is reached with the secret header only: expose it alone, on its own path",
        );
        return None;
    }
    // Une vue `public` admet tout le monde : ce qui la suit n'est jamais
    // essayé. Elle ne se place qu'en dernier.
    if let Some(public) = before.iter().filter(|b| !conditioned.contains(b)).find(|b| {
        views
            .iter()
            .flatten()
            .any(|v| v.name == **b && v.policy == Policy::Public)
    }) {
        c.err(
            "E0607",
            name.span,
            format!("view `{public}` is `public`: it admits every caller, so `{n}` after it is never tried"),
            format!("put the most restricted view first and `{public}` last, or remove `or {n}`"),
        );
        return None;
    }
    // Colonnes : noms, types, objets imbriqués, dans l'ordre.
    if view.out != first.out {
        let show = |v: &View| {
            v.out
                .iter()
                .map(|x| match &x.object {
                    Some(o) => format!("{}.{}", o.name, x.name),
                    None => x.name.clone(),
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let at = first
            .out
            .iter()
            .zip(&view.out)
            .position(|(a, b)| a != b)
            .unwrap_or(first.out.len().min(view.out.len()));
        let full = |x: &Field| match &x.object {
            Some(o) => format!("{}.{}", o.name, x.name),
            None => x.name.clone(),
        };
        let what = match (first.out.get(at), view.out.get(at)) {
            (Some(a), Some(b)) if full(a) == full(b) && a.ty != b.ty => {
                format!("column `{}` has not the same type in both", full(a))
            }
            (Some(a), Some(b)) if full(a) != full(b) => {
                format!("column {} is `{}` in `{f}` and `{}` in `{n}`", at + 1, full(a), full(b))
            }
            (Some(a), Some(_)) => format!(
                "the keys of object `{}` are not the same, or not in the same order",
                a.object.as_ref().map_or(a.name.as_str(), |o| o.name.as_str())
            ),
            _ => "one selects more columns than the other".to_string(),
        };
        c.err(
            "E0607",
            name.span,
            format!("views `{f}` and `{n}` joined by `or` do not select the same columns: {what}"),
            format!(
                "select the same columns in both, same names (`as`), same types, same order; `{f}` selects: {}; `{n}` selects: {}",
                show(first),
                show(view)
            ),
        );
        return None;
    }
    // Forme : `returns one`, `page n [max m]`, `limit n`.
    let shape = |v: &View| (v.returns_one, v.query.page, v.query.page_max, v.query.limit);
    if shape(view) != shape(first) {
        let show = |v: &View| match shape(v) {
            (true, ..) => "`returns one`".to_string(),
            (_, Some(p), Some(m), _) => format!("`page {p} max {m}`"),
            (_, Some(p), None, _) => format!("`page {p}`"),
            (_, _, _, Some(l)) => format!("`limit {l}`"),
            _ => "no bound".to_string(),
        };
        c.err(
            "E0607",
            name.span,
            format!(
                "views `{f}` and `{n}` joined by `or` do not have the same form: {} and {}",
                show(first),
                show(view)
            ),
            format!(
                "end both views the same way ({}): the caller reads one answer, whichever view gives it",
                show(first)
            ),
        );
        return None;
    }
    // Tranche 3 : mêmes tris (`sort (...)`), que l'appelant choisit par le
    // même paramètre quelle que soit la vue qui répond.
    let keys = |v: &View| {
        let mut k: Vec<String> = v.sorts.iter().map(|s| s.0.clone()).collect();
        k.sort();
        k
    };
    if keys(view) != keys(first) {
        let show = |v: &View| {
            let k: Vec<&str> = v
                .sorts
                .iter()
                .filter(|s| !s.0.starts_with('-'))
                .map(|s| s.0.as_str())
                .collect();
            if k.is_empty() {
                "no `sort (...)`".to_string()
            } else {
                format!("`sort ({})`", k.join(", "))
            }
        };
        c.err(
            "E0607",
            name.span,
            format!(
                "views `{f}` and `{n}` joined by `or` do not sort the same way: {} and {}",
                show(first),
                show(view)
            ),
            format!("end both views with the same `sort (...)` ({})", show(first)),
        );
        return None;
    }
    if same_params && view.params != first.params {
        let show = |v: &View| {
            let list = v
                .params
                .iter()
                .map(|p| format!("{} {}", p.name, type_name(&c.schema, p.ty)))
                .collect::<Vec<_>>()
                .join(", ");
            if list.is_empty() { "none".to_string() } else { list }
        };
        let (a, b) = (show(first), show(view));
        c.err(
            "E0607",
            name.span,
            format!("views `{f}` and `{n}` exposed on one route do not declare the same parameters"),
            format!(
                "declare the same parameters in both, same names, types, defaults and order, even one a view does not use; `{f}`: {a}; `{n}`: {b}"
            ),
        );
        return None;
    }
    Some(vi)
}

/// `returns <vue>(<param> => <nom>, ...)` d'un `expose action` : la vue
/// `returns one` dont l'objet forme la réponse. Chaque `nom` est une valeur
/// du `return` de l'action ou l'un de ses paramètres, jamais les deux. Rend
/// `None` après avoir signalé une erreur (ou si la vue visée n'a pas
/// compilé : elle a déjà la sienne).
fn expose_returns(
    c: &mut Compiler,
    e: &ast::ExposeDecl,
    r: &ast::ExposeReturns,
    action: Option<&Action>,
    views: &[Option<View>],
) -> Option<ApiReturns> {
    let vname = &r.view.name;
    let Some(action) = action else {
        c.err(
            "E0606",
            r.view.span,
            format!("`returns` on exposed view `{}`", e.name.name),
            format!(
                "remove `returns {vname}(...)`: an exposed view answers with its own rows; `returns` gives the answer of an `expose action`"
            ),
        );
        return None;
    };
    if action.builtin.is_some() {
        c.err(
            "E0606",
            r.view.span,
            format!("built-in action `{}` cannot answer with a view", action.name),
            format!("remove `returns {vname}(...)`: a built-in action answers with its own values"),
        );
        return None;
    }
    let Some(vi) = views.iter().position(|v| v.as_ref().is_some_and(|v| v.name == *vname)) else {
        if !views.iter().any(|v| v.is_none()) {
            c.err(
                "E0211",
                r.view.span,
                format!("unknown view `{vname}`"),
                format!(
                    "`returns` names a `returns one` view: declare `view {vname}(id id) returns one as select ...;` and its policy first"
                ),
            );
        }
        return None;
    };
    let view = views[vi].as_ref()?;
    if view.is_file() {
        c.err(
            "E0606",
            r.view.span,
            format!("view `{vname}` returns a `file` and cannot be the answer of an action"),
            "the JSON API carries no file: name a `returns one` view that selects `file_name(x.doc)` and `file_size(x.doc)`",
        );
        return None;
    }
    if !view.returns_one {
        c.err(
            "E0606",
            r.view.span,
            format!("view `{vname}` is not `returns one`"),
            format!(
                "the answer of an action is one object: name a `returns one` view, for example `view {vname}_detail(id id) returns one as select ... where x.id = :id;`"
            ),
        );
        return None;
    }
    // Une unité `operator` ne répond que par une vue `operator`, lue comme
    // opérateur ; toute autre action, par une vue soumise à l'appelant.
    match (action.policy == Policy::Operator, view.policy == Policy::Operator) {
        (true, false) => {
            c.err(
                "E0306",
                r.view.span,
                format!(
                    "action `{}` is `operator`, but view `{vname}` is not: the operator has no `session.user_id` to read it",
                    action.name
                ),
                format!("answer with a view whose policy is `operator`: `policy {vname}: operator;`, or remove `returns`"),
            );
            return None;
        }
        (false, true) => {
            c.err(
                "E0306",
                r.view.span,
                format!(
                    "view `{vname}` is `operator`, but action `{}` is not: its caller is a user",
                    action.name
                ),
                "answer with a view that the caller may read (a policy that tests `session.user_id`), or remove `returns`",
            );
            return None;
        }
        _ => {}
    }
    let mut ok = true;
    let mut args = vec![RetSrc::Default; view.params.len()];
    let mut given = vec![false; view.params.len()];
    let known = |action: &Action| {
        let list = |names: Vec<&str>| {
            if names.is_empty() {
                "none".to_string()
            } else {
                names.join(", ")
            }
        };
        format!(
            "returned values of `{}`: {}; parameters: {}",
            action.name,
            list(action.returns.iter().map(|x| x.0.as_str()).collect()),
            list(action.params.iter().map(|x| x.name.as_str()).collect())
        )
    };
    for (an, src) in &r.args {
        let Some(pi) = view.params.iter().position(|x| x.name == an.name) else {
            let list = view
                .params
                .iter()
                .map(|x| x.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            c.err(
                "E0606",
                an.span,
                format!("view `{vname}` has no parameter `{}`", an.name),
                format!(
                    "parameters of `{vname}`: {}",
                    if list.is_empty() { "none" } else { &list }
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
        let value = action.returns.iter().position(|x| x.0 == src.name);
        let param = action.params.iter().position(|x| x.name == src.name);
        // (source, type, peut être nul à coup sûr connu)
        let (from, ty, nullable) = match (value, param) {
            (Some(_), Some(_)) => {
                c.err(
                    "E0606",
                    src.span,
                    format!(
                        "`{}` names both a returned value and a parameter of action `{}`",
                        src.name, action.name
                    ),
                    format!(
                        "rename the returned value in the action (`return ... as new_{};`), then pass `{} => new_{}`",
                        src.name, an.name, src.name
                    ),
                );
                ok = false;
                continue;
            }
            (Some(i), None) => (RetSrc::Value(i), action.returns[i].1, false),
            (None, Some(i)) => {
                let p = &action.params[i];
                if p.ty == ColType::File || action.secrets.contains(&i) {
                    c.err(
                        "E0606",
                        src.span,
                        format!(
                            "parameter `{}` of action `{}` is a {} and is not passed to a view",
                            src.name,
                            action.name,
                            if p.ty == ColType::File { "`file`" } else { "password" }
                        ),
                        format!(
                            "pass an identifier instead: return it from the action (`return :new_id as id;`) and write `{} => id`",
                            an.name
                        ),
                    );
                    ok = false;
                    continue;
                }
                (RetSrc::Param(i), p.ty, p.nullable)
            }
            (None, None) => {
                c.err(
                    "E0606",
                    src.span,
                    format!(
                        "`{}` is neither a value returned by action `{}` nor one of its parameters",
                        src.name, action.name
                    ),
                    format!(
                        "{}; a literal, `:{}` and `session.user_id` are not accepted",
                        known(action),
                        src.name
                    ),
                );
                ok = false;
                continue;
            }
        };
        if ty != vp.ty {
            let (w, g) = (type_name(&c.schema, vp.ty), type_name(&c.schema, ty));
            c.err(
                "E0205",
                src.span,
                format!(
                    "argument `{}` expects `{w}`, but `{}` of action `{}` is `{g}`",
                    an.name, src.name, action.name
                ),
                format!("pass a `{w}`; {}", known(action)),
            );
            ok = false;
        } else if nullable && !vp.nullable {
            c.err(
                "E0205",
                src.span,
                format!(
                    "action parameter `{}` may be null, but `{}` of view `{vname}` is required",
                    src.name, an.name
                ),
                format!(
                    "remove the default of `{}` on the action, or give `{}` a default in the view",
                    src.name, an.name
                ),
            );
            ok = false;
        } else {
            args[pi] = from;
        }
    }
    for (pi, vp) in view.params.iter().enumerate() {
        if vp.required && !given[pi] {
            c.err(
                "E0606",
                r.view.span,
                format!("`returns {vname}(...)` misses required argument `{}`", vp.name),
                format!("add `{} => <name>`; {}", vp.name, known(action)),
            );
            ok = false;
        }
    }
    ok.then_some(ApiReturns { view: vi, args })
}

/// Dernier segment d'un chemin, s'il est littéral.
fn file_name_of(path: &str) -> Option<&str> {
    path.rsplit('/').next().filter(|s| !s.is_empty() && !s.starts_with('{'))
}

/// Nom de fichier d'un export : minuscules, chiffres, `.`, `_`, `-`, fini
/// par `ext`, sans point en tête, 100 caractères au plus.
fn file_name_ok(name: &str, ext: &str) -> bool {
    name.len() > ext.len()
        && name.len() <= 100
        && name.ends_with(ext)
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'))
}

/// `download "<chemin>" (...) from <vue>(...) through <fonction>` (11
/// décembre 2026) : le résultat de la vue, écrit en JSON, passe par une
/// fonction d'extension `(doc json) returns file`. La vue rend des valeurs
/// (une ligne, ou une liste à `limit` ou `page`, lue en entier) ; sa règle
/// n'est pas `operator` ; ni `cursor`, ni `limit`, ni `sort`.
#[allow(clippy::too_many_arguments)]
fn through_download(
    c: &mut Compiler,
    d: &ast::DownloadDecl,
    f: &lingot_syntax::ast::Ident,
    view: &View,
    vi: usize,
    segs: Vec<Seg>,
    params: Vec<ParamDef>,
    mut ok: bool,
) -> Option<Download> {
    let fits = |x: &ExtFn| x.params.len() == 1 && x.params[0].1 == ColType::Json && x.ret == ColType::File;
    let shape = format!(
        "declare `extern function {}(doc json) returns file from \"<module>.wasm\";`: the function receives the answer of the view as one JSON document (`{{\"rows\": [...]}}`, or one object for a `returns one` view) and returns the file",
        f.name
    );
    let func = match c.externs.get(&f.name).cloned() {
        Some(x) if fits(&x) => Some(x),
        Some(x) => {
            c.err(
                "E0605",
                f.span,
                format!(
                    "download \"{}\" goes through `{}`, which is not declared `(doc json) returns file`",
                    d.path, x.name
                ),
                shape,
            );
            None
        }
        // Déclarée, refusée à sa déclaration : l'erreur est déjà dite.
        None if c.broken_externs.contains_key(&f.name) => None,
        None => {
            let mut names: Vec<String> = c
                .externs
                .values()
                .filter(|x| fits(x))
                .map(|x| format!("`{}`", x.name))
                .collect();
            names.sort();
            c.err(
                "E0605",
                f.span,
                format!(
                    "download \"{}\" goes through `{}`, which is not an extension function",
                    d.path, f.name
                ),
                if names.is_empty() {
                    shape
                } else {
                    format!("name one of {}, or {shape}", names.join(", "))
                },
            );
            None
        }
    };
    if view.is_file() {
        c.err(
            "E0605",
            d.view.span,
            format!(
                "download \"{}\" passes view `{}` through `{}`, but the view returns a file",
                d.path, view.name, f.name
            ),
            "a `through` route passes the values of a view, as JSON, to the function; a stored file is served as is: remove `through ...`",
        );
        return None;
    }
    // 13 décembre 2026 : une vue qui appelle un module par ligne ne passe
    // pas ensuite par un autre appel. Les lignes seraient calculées deux
    // fois par des bornes différentes (`view_fuel` par paquet, puis `fuel`).
    if let Some((col, g)) = view.row_calls().first() {
        c.err(
            "E0605",
            d.view.span,
            format!(
                "download \"{}\" passes view `{}` through `{}`, but the view already calls `{}` for each row (column `{col}`)",
                d.path, view.name, f.name, g.name
            ),
            format!(
                "`{}` receives every row of the view: compute the value there, and read a view that selects plain columns; or export the view as it is, `download \"{}.csv\" () from {}() as csv;`",
                f.name,
                d.path.trim_end_matches(".csv"),
                view.name
            ),
        );
        return None;
    }
    if view.policy == Policy::Operator {
        c.err(
            "E0306",
            d.view.span,
            format!("download \"{}\" reads view `{}`, whose policy is `operator`", d.path, view.name),
            "a download is reached by a browser, with the session of a user: give the view a policy that tests `session.user_id`",
        );
        return None;
    }
    let (args, (cursor, limit, sort), args_ok) =
        view_args(c, view, &d.args, &params, d.view.span, "download", "cursor");
    if cursor.is_some() || limit.is_some() || sort.is_some() {
        c.err(
            "E0605",
            d.view.span,
            format!(
                "download \"{}\" passes `{}` to view `{}`",
                d.path,
                if cursor.is_some() {
                    "cursor"
                } else if limit.is_some() {
                    "limit"
                } else {
                    "sort"
                },
                view.name
            ),
            "remove `cursor => ...`, `limit => ...` and `sort => ...`: a `through` route reads every page of the view itself, in the order of the view, up to `[extensions] file_bytes` of JSON; narrow it with the parameters of the route",
        );
        ok = false;
    }
    let func = func?;
    // Issue #7 : le type servi se déclare, dans une liste fermée.
    let through_type = match &d.through_type {
        None => None,
        Some((t, span)) => match through_served(t) {
            Some(served) => Some(served),
            None => {
                let list: Vec<String> = crate::ir::THROUGH_TYPES
                    .iter()
                    .map(|(n, _)| format!("\"{n}\""))
                    .collect();
                c.err(
                    "E0605",
                    *span,
                    format!("download \"{}\" declares the type \"{t}\", which Lingot does not serve from a module", d.path),
                    format!(
                        "write one of {}: a data format, served as an attachment; a `text/...` type may name its character set (`text/csv; charset=windows-1252`, among {}); leave `type` out to keep the type read from the content (an image, a PDF) or `application/octet-stream`",
                        list.join(", "),
                        crate::ir::THROUGH_CHARSETS.join(", ")
                    ),
                );
                ok = false;
                None
            }
        },
    };
    (ok && args_ok).then(|| Download {
        path: d.path.clone(),
        segs,
        params,
        view: vi,
        args,
        alts: Vec::new(),
        alt: false,
        image: false,
        shared: false,
        csv: None,
        through: Some(func),
        through_type,
        sort: None,
    })
}

/// `download "<chemin>" (...) from <vue>(...) as csv` : la vue est une vue
/// de liste (`page n` ou `limit n`) dont chaque colonne est une valeur ; le
/// dernier segment du chemin est le nom du fichier ; aucun `cursor` ni
/// `limit` (l'export lit toutes les pages lui-même). Dans une application
/// traduite, l'en-tête de chaque colonne est le message
/// `csv.<vue>.<colonne>`, sans paramètre.
#[allow(clippy::too_many_arguments)]
fn csv_download(
    c: &mut Compiler,
    d: &ast::DownloadDecl,
    view: &View,
    vi: usize,
    segs: Vec<Seg>,
    params: Vec<ParamDef>,
    mut ok: bool,
    file_name: Option<&str>,
) -> Option<Download> {
    let (ext, kind) = if d.json { (".json", "JSON") } else { (".csv", "CSV") };
    let example = if d.json {
        "`download \"/exports/posts.json\" () from my_posts() as json;`"
    } else {
        "`download \"/exports/posts.csv\" () from my_posts() as csv;`"
    };
    if view.returns_one {
        c.err(
            "E0605",
            d.view.span,
            format!(
                "download \"{}\" exports view `{}` as CSV, but the view returns {}",
                d.path,
                view.name,
                if view.is_file() { "a file" } else { "one row" }
            ),
            format!(
                "a CSV export reads a list view, ended by `page n` (every page is read) or `limit n`: `view {}(...) as select ... order by ... page 500;`; a file is served by a download without `as csv`",
                view.name
            ),
        );
        return None;
    }
    // Une liste tient dans un objet JSON, pas dans une cellule.
    if let Some(f) = view.out.iter().find(|f| !d.json && !matches!(f.ty, Ty::Scalar(_))) {
        c.err(
            "E0605",
            d.view.span,
            format!(
                "column `{}` of view `{}` is a list (`array(select ...)`): a CSV cell holds one value",
                f.name, view.name
            ),
            "export the list from its own view, one row per element, or project one value from it: `(select count(*) from ... where ...) as n`",
        );
        ok = false;
    }
    if view.policy == Policy::Operator {
        c.err(
            "E0306",
            d.view.span,
            format!("download \"{}\" reads view `{}`, whose policy is `operator`", d.path, view.name),
            "a download is reached by a browser, with the session of a user: give the view a policy that tests `session.user_id`",
        );
        return None;
    }
    let file_name = match file_name {
        Some(n) if file_name_ok(n, ext) => n.to_string(),
        _ => {
            c.err(
                "E0605",
                d.span,
                format!(
                    "the last segment of {kind} export \"{}\" must be its file name: a literal name ending in `{ext}`",
                    d.path
                ),
                format!(
                    "end the path with a file name of lowercase letters, digits, `.`, `_` or `-`, ending in `{ext}`, as in {example}; parameters go before it (\"/lists/{{list_id}}/items{ext}\") or in the query string"
                ),
            );
            return None;
        }
    };
    let (args, (cursor, limit, sort), args_ok) =
        view_args(c, view, &d.args, &params, d.view.span, "download", "cursor");
    if cursor.is_some() || limit.is_some() {
        c.err(
            "E0605",
            d.view.span,
            format!(
                "{kind} export \"{}\" passes `{}` to view `{}`",
                d.path,
                if cursor.is_some() { "cursor" } else { "limit" },
                view.name
            ),
            "remove `cursor => ...` and `limit => ...`: an export reads every page of the view itself, in the order of the view (or the one `sort => :sort` chooses), up to `max n` or `[server] max_export_rows`",
        );
        ok = false;
    }
    // Issue #38 : `sort => :sort` choisit un tri que la vue déclare, comme
    // pour un `load` (view_args a vérifié `sort (...)`).
    if let Some((n, sp)) = d.max_rows
        && n > c.max_export_rows
    {
        c.err(
            "E0605",
            sp,
            format!(
                "{kind} export \"{}\" keeps {n} rows, more than `[server] max_export_rows` ({})",
                d.path, c.max_export_rows
            ),
            format!(
                "write `max n` with n at most {}, or raise `[server] max_export_rows` in `lingot.toml` to {n}",
                c.max_export_rows
            ),
        );
        ok = false;
    }
    // En-têtes : le nom de la colonne, ou son message.
    let names: Vec<String> = view
        .out
        .iter()
        .map(|f| match &f.object {
            Some(o) => format!("{}.{}", o.name, f.name),
            None => f.name.clone(),
        })
        .collect();
    // Rapport n° 80, m2 : sans traduction, la forme de la langue est celle
    // de l'anglais, la même que `as csv`.
    if d.csv_local && !matches!(c.messages, crate::i18n::Keys::Ready(_)) {
        c.role_notes.push(format!(
            "download \"{}\" is written `as csv local`, but the application declares no `[i18n]` languages: the file is written with commas and a decimal point, as `as csv` writes it. Write `as csv`, or declare the languages whose form the file should follow",
            d.path
        ));
    }
    let mut headers = Vec::with_capacity(names.len());
    match &c.messages {
        crate::i18n::Keys::Ready(i18n) => {
            let prefix = format!("csv.{}.", view.name);
            let mut missing = Vec::new();
            let mut bad = Vec::new();
            for n in &names {
                let key = format!("{prefix}{n}");
                match i18n.key(&key) {
                    Some(k) if i18n.keys[k].params.is_empty() => headers.push(CsvHeader::Message(k)),
                    Some(_) => bad.push(key),
                    None => missing.push(key),
                }
            }
            let extra: Vec<String> = i18n
                .keys
                .iter()
                .filter_map(|k| k.name.strip_prefix(&prefix).map(|rest| (k, rest)))
                .filter(|(_, rest)| !names.iter().any(|n| n == rest))
                .map(|(k, _)| k.name.clone())
                .collect();
            let langs = i18n
                .langs
                .iter()
                .map(|l| format!("`messages/{}.toml`", l.code))
                .collect::<Vec<_>>()
                .join(" and ");
            if !missing.is_empty() {
                c.err(
                    "E0605",
                    d.span,
                    format!(
                        "CSV export \"{}\" has no header message for {} of view `{}`",
                        d.path,
                        missing.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", "),
                        view.name
                    ),
                    format!(
                        "the application is translated: add to {langs} one message per column, without parameter: {}",
                        missing
                            .iter()
                            .map(|k| format!("`{k} = \"...\"`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                );
                ok = false;
            }
            if !bad.is_empty() {
                c.err(
                    "E0605",
                    d.span,
                    format!(
                        "header message {} of CSV export \"{}\" takes parameters or is plural",
                        bad.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", "),
                        d.path
                    ),
                    "a column header is plain text: write `key = \"...\"` without `{name}`, `.one` or `.other`",
                );
                ok = false;
            }
            if !extra.is_empty() {
                c.err(
                    "E0605",
                    d.span,
                    format!(
                        "message {} names no column of view `{}`",
                        extra.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", "),
                        view.name
                    ),
                    format!(
                        "remove it from {langs}; the columns of `{}` are {}",
                        view.name,
                        names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")
                    ),
                );
                ok = false;
            }
        }
        crate::i18n::Keys::Broken => ok = false,
        crate::i18n::Keys::Absent => headers = names.into_iter().map(CsvHeader::Name).collect(),
    }
    let types = view
        .out
        .iter()
        .map(|f| match f.ty {
            Ty::Scalar(t) => t,
            _ => ColType::Text,
        })
        .collect();
    (ok && args_ok).then(|| Download {
        path: d.path.clone(),
        segs,
        params,
        view: vi,
        args,
        alts: Vec::new(),
        alt: false,
        image: false,
        shared: false,
        csv: Some(Csv {
            file_name,
            headers,
            types,
            local: d.csv_local,
            json: d.json,
            plain: d.csv_plain,
            max: d.max_rows.map(|m| m.0),
        }),
        through: None,
        through_type: None,
        sort,
    })
}

/// Sources du curseur, de la taille de page et du tri d'un chargement.
type LoadParams = (Option<usize>, Option<usize>, Option<usize>);

/// Arguments nommés d'une vue, donnés par une page (`load`) ou par un
/// `download`. `owner` : `page` ou `download`, pour les messages. Rend un
/// argument par paramètre de la vue, les sources du curseur et de la taille
/// de page, et faux si une erreur a été signalée.
/// Rapport n° 83, M5 : la borne `numbered k` d'une vue, et si l'appel lui
/// passe `page`.
fn page_number_arg(v: &View, args: &[ArgSrc]) -> Option<(u64, bool)> {
    v.query
        .numbered
        .map(|nb| (nb.max, matches!(args.get(nb.param), Some(ArgSrc::Param(_)))))
}

fn view_args(
    c: &mut Compiler,
    view: &View,
    call: &[(ast::Ident, ast::Expr)],
    params: &[ParamDef],
    view_span: Span,
    owner: &str,
    // Le nom à proposer pour le paramètre du curseur : `cursor`, ou
    // `<chargement>_cursor` quand une autre liste de la page tient déjà
    // `cursor` (rapport n° 70, A-m8).
    cn: &str,
) -> (Vec<ArgSrc>, LoadParams, bool) {
    let what = if owner == "page" { "load" } else { "download" };
    let mut ok = true;
    let mut args = vec![ArgSrc::Default; view.params.len()];
    let mut given = vec![false; view.params.len()];
    let mut cursor = None;
    let mut limit = None;
    let mut sort = None;
    for (an, ae) in call {
        // `sort` : le tri choisi par l'appelant, d'une vue `sort (...)`
        // (tranche 3, 9 décembre 2026).
        if an.name == "sort" && !view.sorts.is_empty() {
            let fix = format!(
                "declare `sort text = null` on the {owner} and pass `sort => :sort`: `null` gives the order of the view, `{}` the others",
                view.sorts.iter().map(|s| s.0.as_str()).collect::<Vec<_>>().join("`, `")
            );
            match &ae.kind {
                _ if sort.is_some() => {
                    c.err(
                        "E0207",
                        an.span,
                        "argument `sort` is given twice",
                        "pass each argument once",
                    );
                    ok = false;
                }
                ExprKind::Param(pn) => match params.iter().position(|x| x.name == *pn) {
                    // Rapport n° 48 : le paramètre s'appelle `sort` et vaut
                    // `null` par défaut. Un autre nom (`:q`) ferait de la
                    // recherche un tri ; un défaut non nul empêcherait le lien
                    // d'en-tête de revenir à l'ordre écrit de la vue.
                    Some(pi)
                        if params[pi].ty == ColType::Text
                            && params[pi].name == "sort"
                            && params[pi].nullable
                            && params[pi].default == Value::Null =>
                    {
                        sort = Some(pi)
                    }
                    Some(pi) if params[pi].ty == ColType::Text => {
                        c.err(
                            "E0212",
                            ae.span,
                            if params[pi].name == "sort" {
                                format!("`sort` must come from a {owner} parameter `sort text = null`, without another default")
                            } else {
                                format!(
                                    "`sort` must come from the {owner} parameter named `sort`, not `{}`",
                                    params[pi].name
                                )
                            },
                            fix,
                        );
                        ok = false;
                    }
                    _ => {
                        c.err(
                            "E0212",
                            ae.span,
                            format!("`sort` must come from a {owner} parameter of type `text`"),
                            fix,
                        );
                        ok = false;
                    }
                },
                _ => {
                    c.err("E0212", ae.span, format!("`sort` must be a {owner} parameter"), fix);
                    ok = false;
                }
            }
            continue;
        }
        // `page` d'une vue `page n numbered k` (rapport n° 83, M4) : un
        // paramètre de requête `int` de la page, avec un défaut. Un segment
        // de chemin ou un littéral ne se retirerait pas des liens du
        // composant, et chaque « suivant » rendrait 400. Un export lit la
        // liste entière : le numéro n'y a pas de sens (m4).
        if an.name == "page" && view.query.numbered.is_some() {
            let fix = "declare `page int = 1` on the page and pass `page => :page`: the paginator drops that parameter from its links; a path segment or a literal cannot be dropped, and every next link would answer 400";
            let fine = owner == "page"
                && matches!(&ae.kind, ExprKind::Param(pn) if params.iter().any(|x| {
                    // Nommé `page`, comme `cursor` (rapport n° 49) : le
                    // composant et `lingot.read` le retirent par son nom.
                    x.name == *pn && x.name == "page" && x.ty == ColType::Int && !x.required && !x.nullable
                }));
            if owner != "page" {
                c.err(
                    "E0212",
                    an.span,
                    format!(
                        "a download reads the whole of view `{}`: it takes no page number",
                        view.name
                    ),
                    "remove `page => ...`: an export runs from the first row to the last",
                );
                ok = false;
                continue;
            }
            if !fine {
                c.err(
                    "E0212",
                    ae.span,
                    format!(
                        "`page` of view `{}` must come from a query parameter `page int = 1` of the page",
                        view.name
                    ),
                    fix,
                );
                ok = false;
                continue;
            }
        }
        // `limit` : la taille de page, sauf si la vue (qui n'est alors pas
        // `page n max m`) déclare elle-même un paramètre de ce nom.
        if an.name == "limit" && !view.params.iter().any(|p| p.name == "limit") {
            let Some(max) = view.page_max() else {
                c.err(
                    "E0212",
                    an.span,
                    format!("view `{}` takes no `limit`: its page size is fixed", view.name),
                    if view.paged() {
                        format!(
                            "remove `limit => ...`, or let the caller choose the page size: end view `{}` with `page n max m`",
                            view.name
                        )
                    } else {
                        format!(
                            "remove `limit => ...`: only a view that ends with `page n max m` receives `limit`; view `{}` is not paged",
                            view.name
                        )
                    },
                );
                ok = false;
                continue;
            };
            let fix = format!(
                "declare `limit int = null` on the {owner} and pass `limit => :limit`: `null` gives the default page size, a value from 1 to {max} is accepted"
            );
            match &ae.kind {
                _ if limit.is_some() => {
                    c.err(
                        "E0207",
                        an.span,
                        "argument `limit` is given twice",
                        "pass each argument once",
                    );
                    ok = false;
                }
                ExprKind::Param(pn) => match params.iter().position(|x| x.name == *pn) {
                    Some(pi) if params[pi].ty == ColType::Int => limit = Some(pi),
                    _ => {
                        c.err(
                            "E0212",
                            ae.span,
                            format!("`limit` must come from a {owner} parameter of type `int`"),
                            fix,
                        );
                        ok = false;
                    }
                },
                // Retour de Notes v0.4 : `limit => 50` écrit en dur. La
                // taille voulue devient le défaut d'un paramètre : la page
                // montre 50 lignes, `?limit=` reste borné par `max`.
                ExprKind::Int(n) => {
                    c.err(
                        "E0212",
                        ae.span,
                        format!("`limit` must be a {owner} parameter, not a literal"),
                        format!(
                            "declare `limit int = {n}` on the {owner} and pass `limit => :limit`: the {owner} shows {n} rows by default, and `?limit=` may ask for 1 to {max}"
                        ),
                    );
                    ok = false;
                }
                _ => {
                    c.err("E0212", ae.span, format!("`limit` must be a {owner} parameter"), fix);
                    ok = false;
                }
            }
            continue;
        }
        if an.name == "cursor" && view.paged() {
            match &ae.kind {
                ExprKind::Param(pn) => match params.iter().position(|x| x.name == *pn) {
                    // Rapport n° 49 : comme `sort`, le paramètre s'appelle
                    // `cursor` et vaut `null` par défaut. Un autre nom
                    // (`:sort`, `:q`) écrivait le curseur dans un paramètre
                    // qui sert à autre chose : « suivant » rendait toujours
                    // 400.
                    // Banc n° 4 (14 décembre 2026) : ou un nom qui finit
                    // par `_cursor`, pour qu'une page porte deux listes
                    // paginées, chacune avec son curseur.
                    Some(pi)
                        if params[pi].ty == ColType::Text
                            && cursor_name(&params[pi].name)
                            && params[pi].nullable
                            && params[pi].default == Value::Null =>
                    {
                        cursor = Some(pi)
                    }
                    Some(pi) if params[pi].ty == ColType::Text => {
                        c.err(
                            "E0212",
                            ae.span,
                            if cursor_name(&params[pi].name) {
                                format!(
                                    "`cursor` must come from a {owner} parameter `{} text = null`, without another default",
                                    params[pi].name
                                )
                            } else {
                                format!(
                                    "`cursor` must come from the {owner} parameter named `cursor`, not `{}`",
                                    params[pi].name
                                )
                            },
                            if cn == "cursor" {
                                format!("declare `cursor text = null` on the {owner} and pass `cursor => :cursor`: Lingot writes the next page into that parameter; a second paged list of the same page takes its own, named `<list>_cursor`")
                            } else {
                                format!("declare `{cn} text = null` on the {owner} and pass `cursor => :{cn}`: another list of this page already reads `:cursor`, and each paged list has its own cursor parameter, `cursor` or `<list>_cursor`")
                            },
                        );
                        ok = false;
                    }
                    _ => {
                        c.err(
                            "E0212",
                            ae.span,
                            format!("`cursor` must come from a {owner} parameter of type `text`"),
                            format!("declare `{cn} text = null` on the {owner} and pass `cursor => :{cn}`"),
                        );
                        ok = false;
                    }
                },
                _ => {
                    c.err(
                        "E0212",
                        ae.span,
                        format!("`cursor` must be a {owner} parameter"),
                        format!("declare `{cn} text = null` on the {owner} and pass `cursor => :{cn}`"),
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
                    "parameters of `{}`: {}{}{}",
                    view.name,
                    if list.is_empty() { "none" } else { &list },
                    match (view.paged(), view.page_max()) {
                        (true, Some(_)) => ", cursor, limit",
                        (true, None) => ", cursor",
                        _ => "",
                    },
                    if !view.sorts.is_empty() {
                        ", sort"
                    } else if an.name == "sort" {
                        "; to let the caller sort, end the view with `sort (<column>, ...)`"
                    } else {
                        ""
                    }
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
                    // Un `int` est promu vers un décimal, comme partout.
                    let promoted = match (pp.ty, vp.ty) {
                        (ColType::Int, ColType::Decimal(s)) => Some(s),
                        _ => None,
                    };
                    if pp.ty != vp.ty && promoted.is_none() {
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
                        args[pi] = match promoted {
                            Some(s) => ArgSrc::Scaled(ppi, s),
                            None => ArgSrc::Param(ppi),
                        };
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
            ExprKind::Null | ExprKind::Bool(_) | ExprKind::Int(_) | ExprKind::Dec(..) | ExprKind::Str(_) => {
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
            ExprKind::SessionVisitor => {
                c.err(
                    "E0212",
                    ae.span,
                    format!("a {what} argument is a {owner} parameter, a literal or `session.user_id`"),
                    format!(
                        "in view `{v}`, write `session.visitor` where it reads `:{p}`, then drop its parameter `{p}` and this argument: a view reads the browser itself",
                        v = view.name,
                        p = an.name
                    ),
                );
                ok = false;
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
    // Rapport n° 49 : le paramètre du curseur ou du tri ne sert pas aussi de
    // filtre dans le même appel. Le curseur est signé avec les filtres : un
    // filtre qui reçoit le curseur change à chaque page, et « suivant »
    // rendait toujours 400.
    for (what, src) in [("cursor", cursor), ("sort", sort)] {
        let Some(pi) = src else { continue };
        for (an, ae) in call {
            if an.name != what
                && let ExprKind::Param(pn) = &ae.kind
                && *pn == params[pi].name
            {
                c.err(
                    "E0212",
                    ae.span,
                    format!(
                        "`:{}` is passed to `{}` as well as to `{what}`",
                        params[pi].name, an.name
                    ),
                    format!(
                        "give `{}` its own {owner} parameter: `:{}` carries only the {}",
                        an.name,
                        params[pi].name,
                        if what == "cursor" {
                            "position Lingot writes in the next link"
                        } else {
                            "sort key"
                        }
                    ),
                );
                ok = false;
            }
        }
    }
    (args, (cursor, limit, sort), ok)
}

/// `request.input.<nom>` nomme un champ d'un formulaire de la page, ni mot
/// de passe ni fichier ; `request.error_field == '<nom>'` compare à un champ
/// d'un formulaire de la page. Faux après une erreur E0505.
fn field_refs_known(c: &mut Compiler, env: &TEnv) -> bool {
    let mut ok = true;
    let mut names: Vec<&str> = env.form_fields.iter().map(|f| f.0.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    let list = if names.is_empty() {
        "none".to_string()
    } else {
        names.join(", ")
    };
    for (name, span, input) in env.field_refs.borrow().iter() {
        let field = env.form_fields.iter().filter(|f| f.0 == *name);
        let (known, echoed) = field.fold((false, false), |(_, e), f| (true, e || f.1));
        if *input && known && !echoed {
            c.err(
                "E0505",
                *span,
                format!("`request.input.{name}` is a password or a file: Lingot never writes it back into a page"),
                format!("remove `request.input.{name}`: after an error this field comes back empty; test `{{{{#if request.error_field == '{name}'}}}}` to say which field to fill in again"),
            );
            ok = false;
        } else if !known {
            let what = if *input {
                format!("`request.input.{name}`")
            } else {
                format!("`request.error_field` compared with '{name}'")
            };
            c.err(
                "E0505",
                *span,
                format!("{what}: no form of this page has a field `{name}`"),
                format!(
                    "name a field of a `<form lingot-action>` of this page (layout and includes count); fields: {list}"
                ),
            );
            ok = false;
        }
    }
    ok
}

/// La mise en page `lname` préparée pour les pages d'erreur : ses seuls
/// chargements (ceux de la déclaration `layout`, sans paramètre de page) et
/// `{{> content}}` à la place de l'erreur. `None` si le gabarit lit autre
/// chose que ces chargements (un chargement ou un paramètre de la page) :
/// ses pages d'erreur restent nues. Aucune erreur n'est signalée ici, la
/// compilation de la page l'a déjà fait.
fn error_layout(
    c: &mut Compiler,
    lname: &str,
    tpl: &Template,
    page_loads: &[Load],
    views: &[Option<View>],
    actions: &[Option<Action>],
    templates: &HashMap<String, (Template, u32)>,
) -> Option<ErrorLayout> {
    let loads: Vec<Load> = page_loads.iter().filter(|l| l.optional).cloned().collect();
    let mut load_tys = Vec::with_capacity(loads.len());
    for l in &loads {
        let view = views.get(l.view)?.as_ref()?;
        load_tys.push((
            l.name.clone(),
            if view.returns_one {
                LoadTy::One(view.out.clone())
            } else {
                LoadTy::Rows(view.out.clone(), view.paged())
            },
        ));
    }
    let mut env = TEnv {
        loads: load_tys,
        lists: load_lists(&loads, views),
        lists_done: Vec::new(),
        params: &[],
        vars: Vec::new(),
        ones: Vec::new(),
        nvars: 0,
        templates,
        actions,
        include_stack: Vec::new(),
        in_then: false,
        blocks: 0,
        no_live: None,
        page_file: lname,
        error_slot: true,
        under_layout: false,
        field_refs: Default::default(),
        form_fields: Vec::new(),
        live_seen: false,
    };
    let before = c.errs.len();
    let ops = compile_nodes(c, &mut env, tpl, &tpl.nodes, None);
    let clean = c.errs.len() == before;
    c.errs.truncate(before);
    let ops = ops.filter(|_| clean)?;
    let nvars = env.nvars;
    // Rapport n° 52, B1 : `templates/404.html`, la page « introuvable » de
    // l'application, compilée à la place de `{{> content}}` avec les seuls
    // chargements de la mise en page. Ses erreurs sont les siennes : elles
    // sont signalées (une fois par mise en page, les doublons tombent).
    let not_found = match templates.get(NOT_FOUND) {
        Some((page, _)) if !page.broken => {
            env.nvars = 0;
            env.error_slot = false;
            env.page_file = NOT_FOUND;
            compile_nodes(c, &mut env, tpl, &tpl.nodes, Some(page)).map(|ops| (merge_text(ops), env.nvars))
        }
        _ => None,
    };
    Some(ErrorLayout {
        file: lname.to_string(),
        loads,
        template: merge_text(ops),
        nvars,
        not_found,
    })
}

/// Rapport n° 52, B1 : le gabarit de la page « introuvable » (404).
pub const NOT_FOUND: &str = "404.html";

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
            // Rapport n° 53, m8 : `templates/` se lit sans ses sous-dossiers,
            // versions par langue comprises.
            let file = name.rsplit('/').next().unwrap_or(name);
            let fix = if name.contains('/') {
                format!(
                    "Lingot reads the files of `templates/` only, not its subfolders (versions per language included): move the file to `templates/{file}` and write `render \"{file}\"`"
                )
            } else {
                format!(
                    "create `templates/{name}`; existing templates: {}",
                    if names.is_empty() {
                        "none".to_string()
                    } else {
                        names.join(", ")
                    }
                )
            };
            c.err("E0506", span, format!("template \"{name}\" does not exist"), fix);
            None
        }
    }
}

/// Noms des inclusions (`{{> nom}}`) d'un gabarit, hors `content`.
fn includes_of(nodes: &[TNode], out: &mut Vec<String>) {
    for n in nodes {
        match n {
            TNode::Include { name, .. } if name != "content" => out.push(name.clone()),
            TNode::If { then, els, .. } | TNode::ListIf { then, els, .. } => {
                includes_of(then, out);
                includes_of(els, out);
            }
            TNode::Each { body, els, .. } => {
                includes_of(body, out);
                includes_of(els, out);
            }
            TNode::Form { attrs, then, .. } => {
                includes_of(attrs, out);
                if let Some(then) = then {
                    includes_of(then, out);
                }
            }
            _ => {}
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

/// Tranche 6 : un agenda. Sa liste est celle d'un `{{#each}}` ; `data-start`
/// et `data-end` sont des `timestamp` ou des `date`, `data-category` un
/// texte ou une énumération ; le jour montré est un paramètre `date` de la
/// page, la vue un paramètre `text` (E0548).
fn scheduler(
    c: &mut Compiler,
    env: &mut TEnv,
    tpl: &Template,
    s: &lingot_syntax::template::Scheduler,
    content: Option<&Template>,
) -> Option<Op> {
    const CATEGORY_FIX: &str = "give `data-category` a `text` or an `enum` of the event, `data-category=\"{{m.kind}}\"`: Lingot draws one color per value; without it, every event has the color of the theme";
    const TYPES_FIX: &str = "give `data-start` and `data-end` a `timestamp` (an event with hours) or a `date` (a whole day), and `data-category` a `text` or an `enum`: `data-start=\"{{m.starts_at}}\" data-end=\"{{m.ends_at}}\" data-category=\"{{m.kind}}\"`";
    let mut ok = true;
    if matches!(s.var.as_str(), "params" | "session" | "request") {
        c.err(
            "E0505",
            s.span,
            format!("loop variable `{}` is a reserved name", s.var),
            "choose another name",
        );
        return None;
    }
    let open = compile_nodes(c, env, tpl, &s.open, content);
    let rest = compile_nodes(c, env, tpl, &s.rest, content);
    let labels = compile_nodes(c, env, tpl, &s.labels, content);
    let param = |c: &mut Compiler, p: &Option<(Vec<String>, lingot_syntax::Span)>, want: ColType, what: &str| {
        let (path, span) = p.as_ref()?;
        match resolve(c, env, path, *span) {
            Some(Resolved::Scalar(Src::Param(i), ty)) if ty == want => Some(Some((i, path[1].clone()))),
            Some(_) => {
                c.err(
                    "E0548",
                    *span,
                    format!(
                        "`{}` of an agenda is not a `{}` parameter of the page",
                        path.join("."),
                        if want == ColType::Date { "date" } else { "text" }
                    ),
                    format!(
                        "declare it on the page, `page \"/agenda\" ({}) ...`: {what}",
                        if want == ColType::Date {
                            "day date = null"
                        } else {
                            "view text = 'week'"
                        }
                    ),
                );
                Some(None)
            }
            None => Some(None),
        }
    };
    let date = param(
        c,
        &s.date,
        ColType::Date,
        "the day the agenda shows, today when it is null; the links of the agenda change it",
    );
    let view = param(
        c,
        &s.view,
        ColType::Text,
        "`day`, `week` or `month`; the links of the agenda change it",
    );
    ok &= !matches!(date, Some(None)) && !matches!(view, Some(None));
    let codes = || {
        crate::i18n::LOCALES
            .iter()
            .map(|l| format!("'{}'", l.code))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let locale = match s.lang.as_deref().map(str::trim) {
        Some(code) => match crate::i18n::LOCALES.iter().position(|l| l.code == code) {
            Some(i) => Some(i),
            None => {
                c.err(
                    "E0548",
                    s.span,
                    format!("`lang=\"{code}\"` on an agenda names an unknown language"),
                    format!(
                        "name one of {}: the agenda writes its days, months and hours in it",
                        codes()
                    ),
                );
                ok = false;
                None
            }
        },
        None if matches!(c.messages, crate::i18n::Keys::Absent) => {
            c.err(
                "E0548",
                s.span,
                "a `ui=\"scheduler\"` has no language: the application declares no `[i18n]`",
                format!(
                    "write the language of its days, months and hours on it, `lang=\"en\"` (one of {}); with `[i18n]` in `lingot.toml`, the agenda follows the language of the request",
                    codes()
                ),
            );
            ok = false;
            None
        }
        None => None,
    };
    let (src, fields) = match resolve(c, env, &s.list, s.span) {
        Some(Resolved::List(src, fields)) => (src, fields),
        Some(_) => {
            let p = s.list.join(".");
            c.err(
                "E0505",
                s.span,
                format!("`{p}` is not a list of rows"),
                "iterate over the rows of a view: `{{#each meetings.rows as m}}`",
            );
            return None;
        }
        None => return None,
    };
    let src_load = match &src {
        Src::LoadRows { load } => Some(*load),
        _ => None,
    };
    let slot = env.nvars;
    env.nvars += 1;
    env.vars.push((s.var.clone(), fields, slot, false));
    env.blocks += 1;
    let body = compile_nodes(c, env, tpl, &s.body, content);
    let value = |c: &mut Compiler, p: &(Vec<String>, lingot_syntax::Span), attr: &str, time: bool| match resolve(
        c, env, &p.0, p.1,
    ) {
        Some(Resolved::Scalar(src, ty))
            if if time {
                matches!(ty, ColType::Timestamp | ColType::Date)
            } else {
                matches!(ty, ColType::Text | ColType::Enum(_))
            } =>
        {
            Some((src, ty == ColType::Date))
        }
        Some(_) => {
            c.err(
                "E0548",
                p.1,
                format!(
                    "`{attr}` reads `{}`, which is not {}",
                    p.0.join("."),
                    if time {
                        "a `timestamp` nor a `date`"
                    } else {
                        "a `text` nor an `enum`"
                    }
                ),
                if time { TYPES_FIX } else { CATEGORY_FIX },
            );
            None
        }
        None => None,
    };
    let start = value(c, &s.start, "data-start", true);
    let end = s.end.as_ref().map(|p| value(c, p, "data-end", true));
    let category = s.category.as_ref().map(|p| value(c, p, "data-category", false));
    env.vars.pop();
    env.blocks -= 1;
    ok &= !matches!(end, Some(None)) && !matches!(category, Some(None));
    let (Some(open), Some(rest), Some(labels), Some(body), Some(start), true) = (open, rest, labels, body, start, ok)
    else {
        return None;
    };
    Some(Op::Scheduler(Box::new(SchedulerOp {
        open: merge_text(open),
        rest: merge_text(rest),
        src,
        var: slot,
        body: merge_text(body),
        start,
        end: end.flatten(),
        category: category.flatten().map(|c| c.0),
        date: date.flatten(),
        view: view.flatten(),
        labels,
        default_view: match s.default_view {
            "day" => 0,
            "month" => 2,
            _ => 1,
        },
        sunday: s.sunday,
        locale,
        limit: match &src_load {
            Some(load) => env.lists.get(*load).and_then(|l| l.as_ref()).and_then(|l| l.limit),
            None => None,
        },
    })))
}

/// Un graphique (14 décembre 2026). Sa liste est celle d'un `{{#each}}` ;
/// `data-y` est un `int` ou un `decimal`, `data-x` un texte, une
/// énumération, une date, un instant ou un nombre, `data-series` un texte ou
/// une énumération ; la vue ne rend pas plus de lignes que le graphique n'en
/// dessine (E0549).
fn chart(
    c: &mut Compiler,
    env: &mut TEnv,
    tpl: &Template,
    s: &lingot_syntax::template::Chart,
    content: Option<&Template>,
) -> Option<Op> {
    use lingot_syntax::template::ChartKind as K;
    let mut ok = true;
    if matches!(s.var.as_str(), "params" | "session" | "request") {
        c.err(
            "E0505",
            s.span,
            format!("loop variable `{}` is a reserved name", s.var),
            "choose another name",
        );
        return None;
    }
    let open = compile_nodes(c, env, tpl, &s.open, content);
    let labels = compile_nodes(c, env, tpl, &s.labels, content);
    let codes = || {
        crate::i18n::LOCALES
            .iter()
            .map(|l| format!("'{}'", l.code))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let locale = match s.lang.as_deref().map(str::trim) {
        Some(code) => match crate::i18n::LOCALES.iter().position(|l| l.code == code) {
            Some(i) => Some(i),
            None => {
                c.err(
                    "E0549",
                    s.span,
                    format!("`lang=\"{code}\"` on a chart names an unknown language"),
                    format!("name one of {}: the chart writes its numbers and dates in it", codes()),
                );
                ok = false;
                None
            }
        },
        // Un sparkline n'écrit ni nombre ni date : il se passe de langue.
        None if matches!(c.messages, crate::i18n::Keys::Absent) && s.kind != K::Sparkline => {
            c.err(
                "E0549",
                s.span,
                "a `ui=\"chart\"` has no language: the application declares no `[i18n]`",
                format!(
                    "write the language of its numbers and dates on it, `lang=\"en\"` (one of {}); with `[i18n]` in `lingot.toml`, the chart follows the language of the request",
                    codes()
                ),
            );
            ok = false;
            None
        }
        None => None,
    };
    let (src, fields) = match resolve(c, env, &s.list, s.span) {
        Some(Resolved::List(src, fields)) => (src, fields),
        Some(_) => {
            let p = s.list.join(".");
            c.err(
                "E0505",
                s.span,
                format!("`{p}` is not a list of rows"),
                "iterate over the rows of a view: `{{#each sales.rows as s}}`",
            );
            return None;
        }
        None => return None,
    };
    // La borne : celle du graphique, que la vue ne dépasse pas.
    let max = s.max.map_or(lingot_ui::components::CHART_MAX_POINTS, |m| m.0);
    // Une vue paginée rend jusqu'à son `max` (`?limit=`), sinon sa page :
    // elle se juge comme un `limit` (rapport n° 69, A-m1).
    let (limit, paged) = match &src {
        Src::LoadRows { load } => match env.lists.get(*load).and_then(|l| l.as_ref()) {
            Some(l) => (l.limit.or(l.page_most), l.limit.is_none()),
            None => (None, false),
        },
        _ => (None, false),
    };
    if let Some(limit) = limit.filter(|l| *l > max) {
        c.err(
            "E0549",
            s.max.map_or(s.span, |m| m.1),
            format!(
                "the view of this chart returns up to {limit} rows{}, the chart draws {max} points at most",
                if paged { " a page" } else { "" }
            ),
            if limit <= lingot_ui::components::CHART_MAX_DECLARED {
                format!(
                    "declare the bound on the chart, `data-chart-max=\"{limit}\"` (the page grows with it: a mark and a row of the table for each point), or lower the `{}` of the view to {max}, or group its rows (`group by`) so that it returns fewer",
                    if paged { "page ... max" } else { "limit" }
                )
            } else {
                format!(
                    "a chart draws {} points at most: give it its own view with a `{}` of {} or less, or group the rows (`group by`) so that it returns fewer",
                    lingot_ui::components::CHART_MAX_DECLARED,
                    if paged { "page ... max" } else { "limit" },
                    lingot_ui::components::CHART_MAX_DECLARED
                )
            },
        );
        ok = false;
    }
    let slot = env.nvars;
    env.nvars += 1;
    env.vars.push((s.var.clone(), fields, slot, false));
    env.blocks += 1;
    let value = |c: &mut Compiler, p: &(Vec<String>, lingot_syntax::Span), attr: &str, want: &str, fix: &str| {
        let fits = |ty: ColType| match attr {
            "data-y" => matches!(ty, ColType::Int | ColType::Decimal(_)),
            "data-series" => matches!(ty, ColType::Text | ColType::Enum(_)),
            _ => matches!(
                ty,
                ColType::Text
                    | ColType::Enum(_)
                    | ColType::Date
                    | ColType::Timestamp
                    | ColType::Int
                    | ColType::Decimal(_)
            ),
        };
        // Rapport n° 69, A-m10 : une valeur de la ligne, pas de la page
        // (chaque marque aurait la même).
        if p.0.first() != Some(&s.var) {
            c.err(
                "E0549",
                p.1,
                format!(
                    "`{attr}` reads `{}`, which is not a value of the row `{}`",
                    p.0.join("."),
                    s.var
                ),
                format!(
                    "read a column of the row of the loop, `{attr}=\"{{{{{}.<column>}}}}\"`: every point would have the same value otherwise; a value of another view goes in the view of the chart (a join, or a column of its own)",
                    s.var
                ),
            );
            return None;
        }
        match resolve(c, env, &p.0, p.1) {
            Some(Resolved::Scalar(src, ty)) if fits(ty) => Some((src, ty)),
            Some(_) => {
                c.err(
                    "E0549",
                    p.1,
                    format!("`{attr}` reads `{}`, which is not {want}", p.0.join(".")),
                    fix,
                );
                None
            }
            None => None,
        }
    };
    let y = value(
        c,
        &s.y,
        "data-y",
        "an `int` nor a `decimal`",
        "give `data-y` a number of the row, `data-y=\"{{s.amount}}\"`: an `int` or a `decimal` column, or an aggregate of the view (`count(*) as n`, `sum(o.total) as amount`)",
    );
    let x = s.x.as_ref().map(|p| {
        value(
            c,
            p,
            "data-x",
            "a text, an `enum`, a `date`, a `timestamp` nor a number",
            "give `data-x` what the axis shows, `data-x=\"{{s.month}}\"`: a `text`, an `enum`, a `date`, a `timestamp`, an `int` or a `decimal` of the row",
        )
    });
    let series = s.series.as_ref().map(|p| {
        value(
            c,
            p,
            "data-series",
            "a `text` nor an `enum`",
            "give `data-series` a `text` or an `enum` of the row, `data-series=\"{{s.region}}\"`: Lingot draws one color per value and names it in the legend; without it, the chart has one series",
        )
    });
    env.vars.pop();
    env.blocks -= 1;
    ok &= !matches!(x, Some(None)) && !matches!(series, Some(None));
    let (Some(open), Some(labels), Some(y), true) = (open, labels, y, ok) else {
        return None;
    };
    Some(Op::Chart(Box::new(ChartOp {
        open: merge_text(open),
        src,
        var: slot,
        x: x.flatten(),
        y: (
            y.0,
            match y.1 {
                ColType::Decimal(scale) => scale,
                _ => 0,
            },
        ),
        series: series.flatten(),
        labels,
        kind: match s.kind {
            K::Bar => ChartKind::Bar,
            K::Line => ChartKind::Line,
            K::Area => ChartKind::Area,
            K::Pie => ChartKind::Pie,
            K::Donut => ChartKind::Donut,
            K::Sparkline => ChartKind::Sparkline,
        },
        horizontal: s.horizontal,
        stacked: s.stacked,
        zero: s.zero,
        size: s.size,
        max,
        locale,
    })))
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
    // Un nom donné par `{{> nom var=source}}` à un chargement `returns
    // one` : le chemin se lit sur ce chargement.
    if let Some(load) = one_alias(env, &path[0]) {
        let mut real = path.to_vec();
        real[0] = env.loads[load].0.clone();
        let before = c.errs.len();
        let out = resolve_from(c, env, &real, span, true);
        // Rapport n° 61, m5 : l'erreur nomme ce que le fichier écrit
        // (`p.nope`), pas le chargement que l'inclusion lui a donné
        // (`post`) : une cause par faute, quelle que soit la page.
        if real[0] != path[0] {
            let (from, to) = (&real[0], &path[0]);
            for e in &mut c.errs[before..] {
                for text in [&mut e.message, &mut e.fix] {
                    *text = text
                        .replace(&format!("`{from}`"), &format!("`{to}`"))
                        .replace(&format!("`{from}."), &format!("`{to}."))
                        .replace(&format!("{{{{{from}."), &format!("{{{{{to}."));
                }
            }
        }
        return out;
    }
    resolve_from(c, env, path, span, false)
}

/// Le chargement `returns one` que `name` désigne par une inclusion à
/// argument, si aucune boucle ouverte depuis ne porte ce nom.
fn one_alias(env: &TEnv, name: &str) -> Option<usize> {
    let var_at = env.vars.iter().rposition(|v| v.0 == name);
    env.ones
        .iter()
        .rev()
        .find(|o| o.0 == name)
        .filter(|o| var_at.is_none_or(|i| i < o.2))
        .map(|o| o.1)
}

fn resolve_from(c: &mut Compiler, env: &TEnv, path: &[String], span: Span, loads_only: bool) -> Option<Resolved> {
    // Un champ : `x.nom`, ou `x.objet.clé` pour un alias pointé. Les lignes
    // sont plates : le rang trouvé est celui de la valeur.
    let field = |fields: &[Field], rest: &[String]| match rest {
        [name] => fields.iter().position(|f| f.object.is_none() && f.name == *name),
        [obj, key] => fields
            .iter()
            .position(|f| f.object.as_ref().is_some_and(|o| o.name == *obj) && f.name == *key),
        _ => None,
    };
    // `x.objet` seul : un objet ne s'affiche pas, ses clés oui.
    let object_keys = |fields: &[Field], rest: &[String]| -> Option<String> {
        let [obj] = rest else { return None };
        let keys: Vec<String> = fields
            .iter()
            .filter(|f| f.object.as_ref().is_some_and(|o| o.name == *obj))
            .map(|f| format!("{obj}.{}", f.name))
            .collect();
        (!keys.is_empty()).then(|| keys.join(", "))
    };
    let from_field = |f: &Field, src: Src| match &f.ty {
        Ty::Scalar(t) => Resolved::Scalar(src, *t),
        Ty::List(fs) => Resolved::List(src, fs.clone()),
        Ty::Values(t) => Resolved::Values(src, *t),
    };
    let head = path[0].as_str();
    let names = |fields: &[Field]| {
        fields
            .iter()
            .map(|f| match &f.object {
                Some(o) => format!("{}.{}", o.name, f.name),
                None => f.name.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    if let Some((vname, fields, slot, values)) = env.vars.iter().rev().find(|v| !loads_only && v.0 == head) {
        // Élément d'une liste de valeurs : `{{s}}`, jamais `{{s.x}}`.
        if *values {
            return match (path, fields.first().map(|f| &f.ty)) {
                ([_], Some(Ty::Scalar(t))) => Some(Resolved::Scalar(Src::VarField { var: *slot, field: 0 }, *t)),
                _ => {
                    c.err(
                        "E0505",
                        span,
                        format!("`{}` is not a value: `{vname}` is one value of a list of values, it has no field", path.join(".")),
                        format!("write `{{{{{vname}}}}}`; for fields, give the column an alias in the view: `array(select <expr> as name ...)` makes a list of objects read as `{{{{{vname}.name}}}}`"),
                    );
                    None
                }
            };
        }
        return match path {
            [_, rest @ ..] if matches!(rest.len(), 1 | 2) => match field(fields, rest) {
                Some(i) => Some(from_field(&fields[i], Src::VarField { var: *slot, field: i })),
                None => {
                    let f = rest.join(".");
                    match object_keys(fields, rest) {
                        Some(keys) => c.err(
                            "E0505",
                            span,
                            format!("`{vname}.{f}` is a nested object and cannot be printed"),
                            format!(
                                "read one of its keys: {keys} (for example `{{{{{vname}.{}}}}}`)",
                                keys.split(", ").next().unwrap_or_default()
                            ),
                        ),
                        None => c.err(
                            "E0505",
                            span,
                            format!("`{vname}` has no field `{f}`"),
                            format!("fields of `{vname}`: {}", names(fields)),
                        ),
                    }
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
            (LoadTy::One(fields), [_, rest @ ..]) if matches!(rest.len(), 1 | 2) => match field(fields, rest) {
                Some(i) => Some(from_field(
                    &fields[i],
                    Src::LoadField {
                        load: env.loads.iter().position(|l| l.0 == head)?,
                        field: i,
                    },
                )),
                None => {
                    let f = rest.join(".");
                    match object_keys(fields, rest) {
                        Some(keys) => c.err(
                            "E0505",
                            span,
                            format!("`{lname}.{f}` is a nested object and cannot be printed"),
                            format!(
                                "read one of its keys: {keys} (for example `{{{{{lname}.{}}}}}`)",
                                keys.split(", ").next().unwrap_or_default()
                            ),
                        ),
                        None => c.err(
                            "E0505",
                            span,
                            format!("`{lname}` has no field `{f}`"),
                            format!("fields of `{lname}`: {}", names(fields)),
                        ),
                    }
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
            // #44 (30 décembre 2026) : les numéros voisins d'une liste
            // `numbered`, pour un lien écrit à la main (`?page=N`).
            (LoadTy::Rows(_, true), [_, f]) if f == "next_page" || f == "prev_page" => {
                let load = env.loads.iter().position(|l| l.0 == head)?;
                let list = env.lists.get(load).and_then(Option::as_ref);
                match list.and_then(|l| Some((l.number?, l.number_max?))) {
                    Some((param, max)) if f == "next_page" => {
                        Some(Resolved::Scalar(Src::LoadNextPage { load, param, max }, ColType::Int))
                    }
                    Some((param, _)) => Some(Resolved::Scalar(Src::LoadPrevPage { param }, ColType::Int)),
                    None => {
                        c.err(
                            "E0505",
                            span,
                            format!("`{}` is the neighbour page number of a `numbered` list, and `{lname}` is not one", path.join(".")),
                            format!("end the view with `page 20 numbered 50` and pass `page => :page` from a page parameter `page int = 1`; for a cursor list, link with `{lname}.next_cursor`"),
                        );
                        None
                    }
                }
            }
            (LoadTy::Rows(_, true), [_, f]) if f == "prev_cursor" => Some(Resolved::Scalar(
                Src::LoadPrev {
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
                            format!("; the page cursors are `{lname}.next_cursor` and `{lname}.prev_cursor`")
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
        ("request", [_, f]) if f == "target" => Some(Resolved::Scalar(Src::RequestTarget, ColType::Text)),
        ("request", [_, f]) if f == "section" => Some(Resolved::Scalar(Src::RequestSection, ColType::Text)),
        ("request", [_, f]) if f == "url" => {
            if !c.origin {
                c.err(
                    "E0505",
                    span,
                    "`request.url` is the absolute address of the page on `[seo] origin`, and `lingot.toml` declares no `[seo]`",
                    "declare the public address in `lingot.toml`: `[seo]` then `origin = \"https://example.com\"`; or write a local link with `{{request.path}}`",
                );
                return None;
            }
            Some(Resolved::Scalar(Src::RequestUrl, ColType::Text))
        }
        ("request", [_, f]) if f == "lang" => {
            if matches!(c.messages, crate::i18n::Keys::Absent) {
                c.err(
                    "E0505",
                    span,
                    "`request.lang` is the language of the request, and the application declares no language",
                    "declare the languages in `lingot.toml`: `[i18n]` then `languages = \"en fr\"` (the first is the default), with one catalog `messages/<code>.toml` each; or write the language literally: `<html lang=\"en\">`",
                );
                return None;
            }
            Some(Resolved::Scalar(Src::RequestLang, ColType::Text))
        }
        ("request", [_, f]) if f == "theme" => {
            if !c.ui {
                c.err(
                    "E0505",
                    span,
                    "`request.theme` is the theme of the request, and the application declares no `[ui]`",
                    "add `[ui]` to `lingot.toml`, with `themes = \"...\"` for the themes a visitor may choose",
                );
                return None;
            }
            Some(Resolved::Scalar(Src::RequestTheme, ColType::Text))
        }
        ("request", [_, f]) if f == "error" => Some(Resolved::Scalar(Src::RequestError, ColType::Text)),
        ("request", [_, f]) if f == "error_field" => Some(Resolved::Scalar(Src::RequestErrorField, ColType::Text)),
        ("request", [_, f]) if f == "retry_after" => Some(Resolved::Scalar(Src::RequestRetryAfter, ColType::Int)),
        ("request", [_, i, name]) if i == "input" => {
            env.field_refs.borrow_mut().push((name.clone(), span, true));
            Some(Resolved::Scalar(Src::RequestInput(name.clone()), ColType::Text))
        }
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
                    "request.target",
                    "request.url",
                    "request.section",
                    "request.lang",
                    "request.theme",
                    "request.error",
                    "request.error_field",
                    "request.retry_after",
                    "request.input.<field>",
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

/// Une clé valide tirée d'une clé fautive : minuscules, tout autre signe
/// devenu `_`, segments vides retirés, un segment commence par une lettre.
fn valid_key(key: &str) -> String {
    let segs: Vec<String> = key
        .to_lowercase()
        .split('.')
        .map(|s| {
            let s: String = s
                .chars()
                .map(|c| {
                    if c.is_ascii_lowercase() || c.is_ascii_digit() {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let s = s.trim_matches('_').to_string();
            match s.chars().next() {
                None => s,
                Some(c) if c.is_ascii_lowercase() => s,
                Some(_) => format!("k{s}"),
            }
        })
        .filter(|s| !s.is_empty())
        .collect();
    let out: String = segs.join(".").chars().take(crate::i18n::KEY_MAX_CHARS).collect();
    let out = out.trim_end_matches(['.', '_']).to_string();
    if out.is_empty() { "section.name".into() } else { out }
}

/// Un appel de message `{{t 'clé' nom=chemin}}` (E0227). `Some(None)` :
/// catalogues fautifs, l'appel n'est pas jugé ; `None` : erreur signalée.
fn message(
    c: &mut Compiler,
    env: &TEnv,
    key: &str,
    args: &[(String, Vec<String>)],
    ctx: lingot_syntax::template::EscCtx,
    span: Span,
) -> Option<Option<Op>> {
    let i18n = match &c.messages {
        crate::i18n::Keys::Ready(i) => i,
        crate::i18n::Keys::Broken => return Some(None),
        crate::i18n::Keys::Absent => {
            c.err(
                "E0227",
                span,
                format!("message `{key}`, but the application declares no language"),
                format!(
                    "declare the languages in `lingot.toml` (`[i18n]` then `languages = \"en\"`, the first is the default) and write `messages/en.toml` with the line `{key} = \"...\"`"
                ),
            );
            return None;
        }
    };
    let Some(ki) = i18n.key(key) else {
        let base = key
            .rsplit_once('.')
            .filter(|(_, f)| *f == "one" || *f == "other")
            .map(|b| b.0);
        if let Some(base) = base.filter(|b| i18n.key(b).is_some()) {
            c.err(
                "E0227",
                span,
                format!("`{key}` is one form of the plural message `{base}`"),
                format!(
                    "call the message itself with its number, and Lingot picks the form: `{{{{t '{base}' count=...}}}}`"
                ),
            );
            return None;
        }
        let valid = !key.is_empty()
            && key.chars().count() <= crate::i18n::KEY_MAX_CHARS
            && key.split('.').all(|s| {
                s.starts_with(|c: char| c.is_ascii_lowercase())
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            });
        if !valid {
            // Une correction qui soit elle-même une clé valide (après le
            // rapport n° 43).
            let fixed = valid_key(key);
            let default = &i18n.langs[0].code;
            c.err(
                "E0227",
                span,
                format!("`{}` is not a message key", lingot_syntax::diag::clip(key)),
                format!(
                    "a key is lowercase words joined by dots, such as `home.title`: write `{{{{t '{fixed}'}}}}` and add `{fixed} = \"...\"` to `messages/{default}.toml` and to every other catalog"
                ),
            );
            return None;
        }
        let head = key.split('.').next().unwrap_or("");
        let near: Vec<String> = i18n
            .keys
            .iter()
            .filter(|k| k.name.split('.').next() == Some(head))
            .take(8)
            .map(|k| format!("`{}`", k.name))
            .collect();
        let default = &i18n.langs[0].code;
        c.err(
            "E0227",
            span,
            format!("unknown message `{}`", lingot_syntax::diag::clip(key)),
            if near.is_empty() {
                format!("add `{key} = \"...\"` to `messages/{default}.toml` and its translation to every other catalog")
            } else {
                format!(
                    "keys that start with `{head}.`: {}; or add `{key}` to every catalog",
                    near.join(", ")
                )
            },
        );
        return None;
    };
    let mk = i18n.keys[ki].clone();
    let mut ok = true;
    let wanted = |mk: &crate::i18n::MsgKey| {
        if mk.params.is_empty() {
            format!("`{{{{t '{}'}}}}` takes no parameter", mk.name)
        } else {
            format!(
                "write `{{{{t '{}' {}}}}}`",
                mk.name,
                mk.params
                    .iter()
                    .map(|p| format!("{p}=..."))
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        }
    };
    for (name, _) in args {
        if !mk.params.contains(name) {
            c.err(
                "E0227",
                span,
                format!("message `{key}` has no parameter `{name}`"),
                wanted(&mk),
            );
            ok = false;
        }
    }
    let mut out = Vec::with_capacity(mk.params.len());
    for (pi, p) in mk.params.iter().enumerate() {
        let Some((_, path)) = args.iter().find(|a| a.0 == *p) else {
            c.err(
                "E0227",
                span,
                if mk.count == Some(pi) {
                    format!("plural message `{key}` is called without `count`")
                } else {
                    format!("message `{key}` is called without its parameter `{p}`")
                },
                wanted(&mk),
            );
            ok = false;
            continue;
        };
        match resolve(c, env, path, span) {
            Some(Resolved::Scalar(src, ty)) => {
                let fits = if mk.count == Some(pi) {
                    ty == ColType::Int
                } else {
                    matches!(
                        ty,
                        ColType::Text
                            | ColType::Int
                            | ColType::Id
                            | ColType::Decimal(_)
                            | ColType::Date
                            | ColType::Timestamp
                    )
                };
                if !fits {
                    let shown = path.join(".");
                    c.err(
                        "E0227",
                        span,
                        if mk.count == Some(pi) {
                            format!("`count` of message `{key}` is `{shown}`, which is not an `int`")
                        } else {
                            format!("parameter `{p}` of message `{key}` is `{shown}`, which a message cannot write")
                        },
                        if mk.count == Some(pi) {
                            "pass the number that chooses the plural form, an `int` column such as `count=post.likes`".to_string()
                        } else {
                            "a message writes text, numbers, decimals, dates and timestamps; for a boolean or an enum value, choose the message with `{{#if x == 'value'}}{{t 'a'}}{{else}}{{t 'b'}}{{/if}}`".to_string()
                        },
                    );
                    ok = false;
                } else {
                    out.push((src, ty));
                }
            }
            Some(Resolved::List(..) | Resolved::Values(..)) => {
                c.err(
                    "E0227",
                    span,
                    format!("parameter `{p}` of message `{key}` is a list"),
                    format!(
                        "pass one value; iterate with `{{{{#each {} as item}}}}` and call the message inside",
                        path.join(".")
                    ),
                );
                ok = false;
            }
            None => ok = false,
        }
    }
    ok.then_some(Some(Op::Msg {
        key: ki,
        args: out,
        ctx,
    }))
}

/// Un `json` comparé dans un gabarit : E0505, avec la lecture à faire dans
/// la vue.
fn json_compared(c: &mut Compiler, sp: Span, p: &[String]) {
    c.err(
        "E0505",
        sp,
        format!("`{}` is a `json` value and cannot be compared", p.join(".")),
        "compare a part of the document instead: select it in the view with a `json_*` function (`json_text(x.data, '/status') as status`) and write `{{#if status == 'ok'}}`; `{{#if <json path>}}` alone tests that the value is not null",
    );
}

fn cond(c: &mut Compiler, env: &TEnv, e: &TExpr) -> Option<Cond> {
    Some(match e {
        TExpr::Path(p, sp) => match resolve(c, env, p, *sp)? {
            Resolved::Scalar(src, _) | Resolved::List(src, _) | Resolved::Values(src, _) => Cond::Truthy(src),
        },
        TExpr::Bool(b) => Cond::Const(*b),
        TExpr::Null => Cond::Const(false),
        TExpr::Str(s) => Cond::Const(!s.is_empty()),
        TExpr::Int(_) => Cond::Const(true),
        TExpr::Not(a) => Cond::Not(Box::new(cond(c, env, a)?)),
        TExpr::Ord(op, a, b) => ord_cond(c, env, *op, a, b)?,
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
                        (Resolved::Scalar(_, ColType::Json), _) | (_, Resolved::Scalar(_, ColType::Json)) => {
                            json_compared(c, *sp, p);
                            return None;
                        }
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
                    if let (Src::RequestErrorField, TExpr::Str(name)) = (&src, lit) {
                        env.field_refs.borrow_mut().push((name.clone(), *sp, false));
                    }
                    let v = match (lit, ty) {
                        (_, ColType::Json) => {
                            json_compared(c, *sp, p);
                            return None;
                        }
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
                        // Un décimal se compare à un nombre entier, ou à
                        // sa forme texte entre apostrophes : `'9.99'`.
                        (TExpr::Int(n), ColType::Decimal(s)) if n.checked_mul(lingot_store::value::pow10(s)).is_some() => {
                            Value::Int(*n * lingot_store::value::pow10(s))
                        }
                        // Un nombre entier trop grand pour l'échelle : le
                        // message des vues (« does not fit »), pas un type.
                        (TExpr::Int(n), ColType::Decimal(s)) => {
                            c.err(
                                "E0505",
                                *sp,
                                format!("{n} does not fit in a `decimal({s})`"),
                                format!("a `decimal({s})` is stored on 64 bits with {s} digits after the point: compare with a smaller value"),
                            );
                            return None;
                        }
                        (TExpr::Str(t), ColType::Decimal(s)) => {
                            Value::Int(lingot_store::value::parse_decimal(t, s).or_else(|| {
                                c.err(
                                    "E0505",
                                    *sp,
                                    format!("'{t}' is not a `decimal({s})`"),
                                    format!("write the number in quotes with at most {s} digit(s) after the point, for example '9.5', or a whole number without quotes"),
                                );
                                None
                            })?)
                        }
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

/// `a < b`, `a <= b`, `a > b`, `a >= b` dans un `{{#if}}` (banc n° 1) : un
/// chemin `int`, `decimal` ou `date` contre un littéral, ou deux chemins de
/// même type (`timestamp` compris). Une valeur nulle rend la condition
/// fausse.
fn ord_cond(c: &mut Compiler, env: &TEnv, op: lingot_syntax::template::OrdOp, a: &TExpr, b: &TExpr) -> Option<Cond> {
    use lingot_syntax::template::OrdOp;
    const FIX: &str = "an ordering compares a number or a date with a literal or with a value of the same type: `{{#if cart.count > 0}}`, `{{#if item.price <= '9.99'}}` (a decimal in quotes), `{{#if task.due < '2027-01-01'}}`, `{{#if a.stock < a.threshold}}`; anything else is computed in the view (`x.a < x.b as late`)";
    let ordered = |t: ColType| {
        matches!(
            t,
            ColType::Int | ColType::Decimal(_) | ColType::Date | ColType::Timestamp
        )
    };
    let flip = |op: OrdOp| match op {
        OrdOp::Lt => OrdOp::Gt,
        OrdOp::Le => OrdOp::Ge,
        OrdOp::Gt => OrdOp::Lt,
        OrdOp::Ge => OrdOp::Le,
    };
    match (a, b) {
        (TExpr::Path(p, sp), TExpr::Path(q, sq)) => {
            let (x, y) = (resolve(c, env, p, *sp), resolve(c, env, q, *sq));
            match (x?, y?) {
                (Resolved::Scalar(s1, t1), Resolved::Scalar(s2, t2)) if t1 == t2 && ordered(t1) => {
                    Some(Cond::OrdSrc(s1, op, s2))
                }
                _ => {
                    c.err(
                        "E0505",
                        *sp,
                        format!("`{}` and `{}` cannot be ordered", p.join("."), q.join(".")),
                        FIX,
                    );
                    None
                }
            }
        }
        (TExpr::Path(p, sp), lit) | (lit, TExpr::Path(p, sp)) => {
            let op = if matches!(a, TExpr::Path(..)) { op } else { flip(op) };
            let v = match (resolve(c, env, p, *sp)?, lit) {
                (Resolved::Scalar(src, ColType::Int), TExpr::Int(n)) => Some((src, Value::Int(*n))),
                (Resolved::Scalar(src, ColType::Decimal(s)), TExpr::Int(n)) => n
                    .checked_mul(lingot_store::value::pow10(s))
                    .map(|n| (src, Value::Int(n))),
                (Resolved::Scalar(src, ColType::Decimal(s)), TExpr::Str(t)) => {
                    lingot_store::value::parse_decimal(t, s).map(|n| (src, Value::Int(n)))
                }
                (Resolved::Scalar(src, ColType::Date), TExpr::Str(t)) => {
                    lingot_store::value::parse_date(t).map(|d| (src, Value::Date(d)))
                }
                _ => None,
            };
            match v {
                Some((src, v)) => Some(Cond::Ord(src, op, v)),
                None => {
                    c.err(
                        "E0505",
                        *sp,
                        format!("`{}` cannot be ordered against this literal", p.join(".")),
                        FIX,
                    );
                    None
                }
            }
        }
        _ => {
            // Deux littéraux, ou une condition entre parenthèses.
            let sp = Span::default();
            c.err("E0505", sp, "an ordering needs a value of the page on one side", FIX);
            None
        }
    }
}

/// Nom d'un paramètre de page qui porte un curseur : `cursor`, ou un nom qui
/// finit par `_cursor` (banc n° 4 : un curseur par liste paginée).
fn cursor_name(name: &str) -> bool {
    name == "cursor" || (name.len() > "_cursor".len() && name.ends_with("_cursor"))
}

/// La liste `list` du gabarit (tableau triable ou pagination, tranche 3),
/// jugée une fois par page contre ses chargements (E0522).
fn list_of(c: &mut Compiler, env: &mut TEnv, tpl: &Template, list: usize) -> Option<LoadList> {
    let u = tpl.lists.get(list)?;
    if let Some((_, done)) = env.lists_done.iter().find(|d| d.0 == u.span) {
        return done.clone();
    }
    let found = judge_list(c, env, u);
    env.lists_done.push((u.span, found.clone()));
    found
}

fn judge_list(c: &mut Compiler, env: &TEnv, u: &lingot_syntax::template::ListUse) -> Option<LoadList> {
    let what = if u.pager { "paginator" } else { "sortable table" };
    let Some(load) = u.load.as_deref() else {
        // Le gabarit l'a déjà refusé (tableau triable sans `{{#each}}`).
        return None;
    };
    let rows: Vec<&str> = env
        .loads
        .iter()
        .filter(|l| matches!(l.1, LoadTy::Rows(..)))
        .map(|l| l.0.as_str())
        .collect();
    let Some(i) = env.loads.iter().position(|l| l.0 == load) else {
        let near = lingot_ui::components::closest(load, rows.iter().copied());
        c.err(
            "E0522",
            u.span,
            format!("the {what} shows `{load}`, which is not a load of this page"),
            match near {
                Some(n) => format!("did you mean `{n}`? name a load of the page that returns rows"),
                None if rows.is_empty() => {
                    "load a paged view on the page first: `load tasks = my_tasks(cursor => :cursor)`".to_string()
                }
                None => format!("name a load of the page that returns rows: {}", rows.join(", ")),
            },
        );
        return None;
    };
    let info = env.lists.get(i).cloned().flatten()?;
    if matches!(env.loads[i].1, LoadTy::One(_)) {
        c.err(
            "E0522",
            u.span,
            format!("the {what} shows `{load}`, which returns one row"),
            "a list shows the rows of a view with `page n` or `limit n`",
        );
        return None;
    }
    if u.pager {
        if !info.paged {
            c.err(
                "E0522",
                u.span,
                format!("the paginator pages `{load}`, but view `{}` is not paged", info.view),
                format!("end view `{}` with `page n` (cursor pagination), or remove the paginator: a view with `limit n` has one page", info.view),
            );
            return None;
        }
        if info.cursor.is_none() {
            c.err(
                "E0522",
                u.span,
                format!("the paginator pages `{load}`, but the page passes it no cursor"),
                {
                    // Banc n° 4 : `cursor` est déjà pris par une autre liste
                    // de la page : celle-ci reçoit le sien.
                    let taken = env.lists.iter().flatten().any(|l| {
                        l.cursor.is_some_and(|pi| env.params[pi].name == "cursor")
                    });
                    let name = if taken { format!("{load}_cursor") } else { "cursor".to_string() };
                    format!("declare `{name} text = null` on the page and pass `cursor => :{name}` to `{load}`{}", if taken { ": each paged list of a page has its own cursor parameter, named `cursor` or `<list>_cursor`" } else { "" })
                },
            );
            return None;
        }
        return Some(info);
    }
    if info.keys.is_empty() {
        let (k, sp) = &u.keys[0];
        c.err(
            "E0522",
            *sp,
            format!("column `{k}` is sortable here, but view `{}` declares no `sort (...)`", info.view),
            format!("end view `{}` with `sort ({k})` (after `page n` or `limit n`): Lingot compiles one plan per sort; or write a plain `<th>`", info.view),
        );
        return None;
    }
    let plain: Vec<&str> = info
        .keys
        .iter()
        .filter(|k| !k.starts_with('-'))
        .map(|k| k.as_str())
        .collect();
    for (k, sp) in &u.keys {
        if !plain.contains(&k.as_str()) {
            let near = lingot_ui::components::closest(k, plain.iter().copied());
            c.err(
                "E0522",
                *sp,
                format!("view `{}` cannot be sorted by `{k}`", info.view),
                match near {
                    Some(n) => format!("did you mean `{n}`? the view sorts by {}; add `{k}` to its `sort (...)` to sort by it", plain.join(", ")),
                    None => format!("the view sorts by {}; add `{k}` to its `sort (...)` (a column of its first table for a paged view), or write a plain `<th>`", plain.join(", ")),
                },
            );
            return None;
        }
    }
    if info.sort.is_none() {
        c.err(
            "E0522",
            u.span,
            format!("the table sorts `{load}`, but the page passes it no `sort`"),
            format!("declare `sort text = null` on the page and pass `sort => :sort` to `{load}`"),
        );
        return None;
    }
    Some(info)
}

/// Pourquoi une page ne peut pas déclarer `cache` (9 décembre 2026) : elle
/// doit être la même pour tout visiteur pendant la durée, sans cookie. Ce
/// qui est vérifiable l'est ici : règle `public`, aucune lecture de la
/// session ni d'un message d'action, aucun formulaire à jeton CSRF, aucune
/// zone `lingot-live`, une langue et un thème qui ne viennent pas d'un
/// cookie. `None` : admise.
fn cache_refusal(
    p: &ast::PageDecl,
    secs: i64,
    loads: &[Load],
    views: &[Option<View>],
    ops: &[Op],
    live: bool,
    config: Option<&Config>,
) -> Option<(String, String)> {
    let path = &p.path;
    if !(1..=CACHE_MAX_SECONDS).contains(&secs) {
        return Some((
            format!("page \"{path}\" is cached for {secs} seconds"),
            "write a duration from one second to one day, for example `cache interval '5 minutes'`".into(),
        ));
    }
    if p.authenticated {
        return Some((
            format!("page \"{path}\" is `authenticated` and declares `cache`"),
            "a cached page is the same for every visitor: remove `cache`, or remove `authenticated` if the page is public".into(),
        ));
    }
    for l in loads {
        for (vi, srcs, ..) in l.calls() {
            let Some(view) = views.get(vi).and_then(|v| v.as_ref()) else {
                continue;
            };
            let what = if l.optional { "its layout loads" } else { "it loads" };
            if view.reads_session() || srcs.iter().any(|a| matches!(a, ArgSrc::SessionUser)) {
                return Some((
                    format!(
                        "page \"{path}\" declares `cache`, but {what} view `{}`, which depends on the visitor (policy not `public`, or `session.user_id` or `session.visitor`)",
                        view.name
                    ),
                    "a cached page is the same for every visitor: load only `public` views that read neither `session.user_id` nor `session.visitor`, or remove `cache`".into(),
                ));
            }
        }
    }
    if let Some(what) = ops_vary(ops) {
        return Some((
            format!("page \"{path}\" declares `cache`, but its templates {what}"),
            "a cached page is the same for every visitor and sets no cookie: read neither `session.*` nor `request.error`, `request.error_field`, `request.input`, `request.result`, `request.theme`, and post no `lingot-action` form (its CSRF token is per browser); or remove `cache`".into(),
        ));
    }
    if live {
        return Some((
            format!("page \"{path}\" declares `cache` and has a `lingot-live` zone"),
            "a cached page is kept by caches for its whole duration: remove `lingot-live`, or remove `cache`".into(),
        ));
    }
    if let Some(cfg) = config {
        if cfg.languages.len() > 1 && !cfg.lang_path {
            return Some((
                format!("page \"{path}\" declares `cache`, but its language comes from a cookie or `Accept-Language`"),
                "put the language in the address: `[i18n] path = true` and `[seo] origin = \"https://...\"` in `lingot.toml`; or remove `cache`".into(),
            ));
        }
        if cfg.ui.as_ref().is_some_and(|u| !u.themes.is_empty()) {
            return Some((
                format!("page \"{path}\" declares `cache`, but its theme comes from a cookie (`[ui] themes`)"),
                "a cache keeps one version of the page: remove `themes` from `[ui]`, or remove `cache`".into(),
            ));
        }
    }
    None
}

/// Ce qui, dans un gabarit compilé, change d'un visiteur à l'autre.
fn ops_vary(ops: &[Op]) -> Option<&'static str> {
    fn src(s: &Src) -> Option<&'static str> {
        match s {
            Src::SessionUser => Some("read `session.user_id`"),
            Src::RequestError | Src::RequestErrorField | Src::RequestRetryAfter => Some("read `request.error`"),
            Src::RequestInput(_) => Some("read `request.input`"),
            Src::RequestResult(_) => Some("read `request.result`"),
            Src::RequestTheme => Some("read `request.theme`"),
            _ => None,
        }
    }
    fn cond(c: &Cond) -> Option<&'static str> {
        match c {
            Cond::Truthy(s) | Cond::Eq(s, _) | Cond::Ord(s, _, _) => src(s),
            Cond::EqSrc(a, b) | Cond::OrdSrc(a, _, b) => src(a).or_else(|| src(b)),
            Cond::Const(_) => None,
            Cond::Not(a) => cond(a),
            Cond::And(a, b) | Cond::Or(a, b) => cond(a).or_else(|| cond(b)),
            Cond::FailedForm => Some("mark a failed form"),
        }
    }
    ops.iter().find_map(|op| match op {
        Op::Out { src: s, .. } | Op::Fmt { src: s, .. } => src(s),
        Op::If { cond: c, then, els } => cond(c).or_else(|| ops_vary(then)).or_else(|| ops_vary(els)),
        Op::Each { src: s, body, els, .. } => src(s).or_else(|| ops_vary(body)).or_else(|| ops_vary(els)),
        Op::Msg { args, .. } => args.iter().find_map(|(s, _)| src(s)),
        Op::Form { .. } => Some("hold a `lingot-action` form"),
        Op::Module { actions, .. } if !actions.is_empty() => {
            Some("hold a module that calls actions (`lingot-actions`)")
        }
        _ => None,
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
    env.live_seen |= tpl.live.is_some();
    for n in nodes {
        match n {
            TNode::Text(t) => out.push(Op::Text(t.clone())),
            // Langue dans le chemin : le préfixe pour un lien qui peut mener
            // à une page et à aucun téléchargement.
            TNode::LangPrefix { segs } => {
                let fits = |route: &[Option<String>]| {
                    route.len() == segs.len()
                        && route.iter().zip(segs).all(|(r, s)| match (r, s) {
                            (Some(r), Some(s)) => r == s,
                            _ => true,
                        })
                };
                let page = c.link_routes.iter().any(|(r, p)| *p && fits(r));
                let download = c.link_routes.iter().any(|(r, p)| !*p && fits(r));
                if page && !download {
                    out.push(Op::LangPrefix);
                }
            }
            TNode::LangHref { code } => match c.lang_codes.iter().position(|l| l == code) {
                Some(i) => out.push(Op::LangHref(i)),
                // Langue non déclarée : E0515, dit par les traductions.
                None => out.push(Op::Text("/".into())),
            },
            TNode::HeadLinks => out.push(Op::HeadLinks),
            // 30 décembre 2026 : le chemin local d'une meta d'image, absolu
            // sur `[seo] origin`.
            TNode::SeoOrigin { span } => {
                if c.origin {
                    out.push(Op::SeoOrigin);
                } else {
                    c.err(
                        "E0505",
                        *span,
                        "a local path in `og:image` or `twitter:image` is made absolute on `[seo] origin`, and `lingot.toml` declares no `[seo]`",
                        "declare the public address in `lingot.toml`: `[seo]` then `origin = \"https://example.com\"`; or write an absolute address: `content=\"https://example.com/img/cover.webp\"`",
                    );
                    ok = false;
                }
            }
            // Rapport n° 65, n8 : des étapes dont aucun lien ne mène à une
            // page de l'application n'auraient jamais d'étape courante.
            TNode::StepsAt { span } => {
                let (dead, live) = std::mem::take(&mut c.step_links);
                if dead > 0 && !live {
                    c.err(
                        "E0517",
                        *span,
                        "no step links to a page of the application",
                        "link each step to the path of a declared page, `<li><a href=\"/cart\">Cart</a></li>` for `page \"/cart\"`: Lingot marks the step of the page served; or mark the current step yourself, `<li aria-current=\"step\">`",
                    );
                    ok = false;
                }
            }
            TNode::StepsEnd => out.push(Op::StepsEnd),
            TNode::Current { href, step } => {
                if *step && !href.is_empty() {
                    // Une adresse interpolée se juge au rendu ; une adresse
                    // externe ne se marque jamais.
                    let literal = match href.as_slice() {
                        [TNode::Text(t)] => Some(lingot_syntax::template::decode_attr(t).unwrap_or_default()),
                        _ => None,
                    };
                    match literal {
                        None => c.step_links.1 = true,
                        Some(p) if p.starts_with('/') && !p.starts_with("//") => {
                            let p = p.split(['?', '#']).next().unwrap_or("");
                            let segs: Vec<&str> = if p == "/" {
                                Vec::new()
                            } else {
                                p[1..].split('/').collect()
                            };
                            let fits = c.page_routes.iter().any(|r| {
                                r.len() == segs.len()
                                    && r.iter().zip(&segs).all(|(r, s)| match r {
                                        Some(r) => r == s,
                                        None => !s.is_empty(),
                                    })
                            });
                            if fits {
                                c.step_links.1 = true;
                            } else {
                                c.step_links.0 += 1;
                            }
                        }
                        Some(_) => {}
                    }
                }
                match compile_nodes(c, env, tpl, href, content) {
                    Some(href) => out.push(Op::Current { href, step: *step }),
                    None => ok = false,
                }
            }
            // Tranche 6 (12 décembre 2026) : la note lue et l'agenda.
            TNode::Stars { path, span } => match resolve(c, env, path, *span) {
                Some(Resolved::Scalar(src, ColType::Int)) => out.push(Op::Stars { src, scale: 0 }),
                Some(Resolved::Scalar(src, ColType::Decimal(scale))) => out.push(Op::Stars { src, scale }),
                Some(_) => {
                    c.err(
                        "E0517",
                        *span,
                        format!("`data-rating` reads `{}`, which is not a number", path.join(".")),
                        "give the rating as an `int` or a `decimal` from 0 to 5, `data-rating=\"{{p.score}}\"`: Lingot rounds it to the nearest half star; an average is `avg(...)` rounded in the view, or a `decimal(1)` column",
                    );
                    ok = false;
                }
                None => ok = false,
            },
            TNode::Chart(s) => match chart(c, env, tpl, s, content) {
                Some(op) => out.push(op),
                None => ok = false,
            },
            TNode::Scheduler(s) => match scheduler(c, env, tpl, s, content) {
                Some(op) => out.push(op),
                None => ok = false,
            },
            // Rapport n° 60, M5 : sauf si le gabarit de la page écrit le sien.
            TNode::Viewport => {
                if !content.is_some_and(|page| page.seo.viewport) {
                    out.push(Op::Text(crate::ui::VIEWPORT.into()));
                }
            }
            // Rapport n° 51 : `{{#head}}`. Dans la mise en page, celui de la
            // page s'il y en a un, sinon le sien ; dans la page placée par
            // `{{> content}}`, rien (il est déjà placé) ; sans mise en page
            // ou dans une page d'erreur, le sien.
            TNode::Head { body, span } => {
                if !env.include_stack.is_empty() {
                    c.err(
                        "E0506",
                        *span,
                        "`{{#head}}` in an included template",
                        "write `{{#head}}` in the layout (inside `<head>`) or in the page template, not in a `_partial.html`",
                    );
                    ok = false;
                    continue;
                }
                if env.under_layout {
                    continue;
                }
                let page_head = content.and_then(|page| {
                    page.nodes.iter().find_map(|n| match n {
                        TNode::Head { body, .. } => Some((page, body)),
                        _ => None,
                    })
                });
                let (from, nodes) = page_head.unwrap_or((tpl, body));
                match compile_nodes(c, env, from, nodes, None) {
                    Some(ops) => out.extend(ops),
                    None => ok = false,
                }
            }
            TNode::Msg { key, args, ctx, span } => match message(c, env, key, args, *ctx, *span) {
                Some(Some(op)) => out.push(op),
                // Catalogues fautifs : leurs erreurs suffisent.
                Some(None) => {}
                None => ok = false,
            },
            TNode::Out { path, ctx, span } => match resolve(c, env, path, *span) {
                // `{{markdown x}}` (10 décembre 2026) : un texte, jamais un
                // nombre, une date ou une énumération.
                // 30 décembre 2026 : l'image d'une page, un chemin écrit
                // derrière `[seo] origin`.
                Some(Resolved::Scalar(_, ty)) if *ctx == EscCtx::OriginPath && (ty != ColType::Text || !c.origin) => {
                    let p = path.join(".");
                    if c.origin {
                        c.err(
                            "E0505",
                            *span,
                            format!("`{p}` in `og:image` or `twitter:image` is not `text`"),
                            format!("the image of a page is a path of the site held in a `text` column, `/img/cover.webp`; Lingot writes it after `[seo] origin`: `content=\"{{{{{p}}}}}\"` with a `text` value"),
                        );
                    } else {
                        c.err(
                            "E0505",
                            *span,
                            format!("`{p}` in `og:image` or `twitter:image` is made absolute on `[seo] origin`, and `lingot.toml` declares no `[seo]`"),
                            "declare the public address in `lingot.toml`: `[seo]` then `origin = \"https://example.com\"`",
                        );
                    }
                    ok = false;
                }
                Some(Resolved::Scalar(_, ty))
                    if matches!(ctx, EscCtx::Markdown | EscCtx::MarkdownEditorial) && ty != ColType::Text =>
                {
                    c.err(
                        "E0505",
                        *span,
                        format!("`{{{{markdown {}}}}}` reads a value that is not `text`", path.join(".")),
                        format!(
                            "`{{{{markdown ...}}}}` renders a `text` column written in Markdown; print this value with `{{{{{}}}}}`",
                            path.join(".")
                        ),
                    );
                    ok = false;
                }
                // Rapport n° 60, m4 : la coordonnée d'un lieu est un nombre.
                Some(Resolved::Scalar(_, ty))
                    if !matches!(ty, ColType::Int | ColType::Decimal(_))
                        && tpl.coords.iter().any(|(sp, _)| sp == span) =>
                {
                    let which = tpl.coords.iter().find(|(sp, _)| sp == span).map_or("data-lat", |c| c.1);
                    c.err(
                        "E0546",
                        *span,
                        format!("`{which}` reads `{}`, which is not a number", path.join(".")),
                        lingot_syntax::template::COORD_FIX,
                    );
                    ok = false;
                }
                Some(Resolved::Scalar(src, ty)) => out.push(Op::Out { src, ty, ctx: *ctx }),
                Some(Resolved::List(..) | Resolved::Values(..)) => {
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
            TNode::Fmt { path, kind, span } => {
                use lingot_syntax::template::Fmt;
                let shown = path.join(".");
                let Some(r) = resolve(c, env, path, *span) else {
                    ok = false;
                    continue;
                };
                let Resolved::Scalar(src, ty) = r else {
                    c.err(
                        "E0505",
                        *span,
                        format!("`{shown}` is a list and cannot be printed"),
                        format!("iterate: `{{{{#each {shown} as item}}}} ... {{{{/each}}}}`"),
                    );
                    ok = false;
                    continue;
                };
                match kind {
                    Fmt::Money { currency, lang } => {
                        if ty != ColType::Int {
                            c.err(
                                "E0505",
                                *span,
                                format!("`{{{{money {shown}}}}}` reads a value that is not an `int`"),
                                format!("`{{{{money ...}}}}` writes an `int` counted in the smallest unit of the currency (1990 is `19.90`); print this value with `{{{{{shown}}}}}`"),
                            );
                            ok = false;
                            continue;
                        }
                        let Some(cur) = crate::i18n::CURRENCIES.iter().position(|x| x.code == currency) else {
                            let known: Vec<String> = crate::i18n::CURRENCIES
                                .iter()
                                .map(|x| format!("'{}'", x.code))
                                .collect();
                            c.err(
                                "E0505",
                                *span,
                                format!("`{{{{money}}}}` names the unknown currency '{currency}'"),
                                format!("name one of {}: `{{{{money {shown} 'EUR'}}}}`", known.join(", ")),
                            );
                            ok = false;
                            continue;
                        };
                        let codes = || {
                            crate::i18n::LOCALES
                                .iter()
                                .map(|l| format!("'{}'", l.code))
                                .collect::<Vec<_>>()
                                .join(", ")
                        };
                        let locale = match lang {
                            Some(code) => match crate::i18n::LOCALES.iter().position(|l| l.code == code) {
                                Some(i) => Some(i),
                                None => {
                                    c.err(
                                        "E0505",
                                        *span,
                                        format!("`{{{{money}}}}` names the unknown language '{code}'"),
                                        format!("name one of {}: `{{{{money {shown} '{currency}' 'en'}}}}`", codes()),
                                    );
                                    ok = false;
                                    continue;
                                }
                            },
                            None if matches!(c.messages, crate::i18n::Keys::Absent) => {
                                c.err(
                                    "E0505",
                                    *span,
                                    format!("`{{{{money {shown} '{currency}'}}}}` has no language: the application declares no `[i18n]`"),
                                    format!("name the language of the page: `{{{{money {shown} '{currency}' 'en'}}}}` (one of {}); with `[i18n]` in `lingot.toml`, `{{{{money {shown} '{currency}'}}}}` follows the language of the request", codes()),
                                );
                                ok = false;
                                continue;
                            }
                            None => None,
                        };
                        out.push(Op::Fmt {
                            src,
                            kind: FmtOp::Money { currency: cur, locale },
                        });
                    }
                    Fmt::Number(lang) => {
                        let scale = match ty {
                            ColType::Int => None,
                            ColType::Decimal(s) => Some(s),
                            _ => {
                                c.err(
                                    "E0505",
                                    *span,
                                    format!("`{{{{number {shown}}}}}` reads a value that is neither an `int` nor a `decimal`"),
                                    format!("`{{{{number ...}}}}` writes an `int` or a `decimal` grouped by thousands (`12 345`); print this value with `{{{{{shown}}}}}`"),
                                );
                                ok = false;
                                continue;
                            }
                        };
                        let codes = || {
                            crate::i18n::LOCALES
                                .iter()
                                .map(|l| format!("'{}'", l.code))
                                .collect::<Vec<_>>()
                                .join(", ")
                        };
                        let locale = match lang {
                            Some(code) => match crate::i18n::LOCALES.iter().position(|l| l.code == code) {
                                Some(i) => Some(i),
                                None => {
                                    c.err(
                                        "E0505",
                                        *span,
                                        format!("`{{{{number}}}}` names the unknown language '{code}'"),
                                        format!("name one of {}: `{{{{number {shown} 'en'}}}}`", codes()),
                                    );
                                    ok = false;
                                    continue;
                                }
                            },
                            None if matches!(c.messages, crate::i18n::Keys::Absent) => {
                                c.err(
                                    "E0505",
                                    *span,
                                    format!("`{{{{number {shown}}}}}` has no language: the application declares no `[i18n]`"),
                                    format!("name the language of the page: `{{{{number {shown} 'fr'}}}}` (one of {}); with `[i18n]` in `lingot.toml`, `{{{{number {shown}}}}}` follows the language of the request", codes()),
                                );
                                ok = false;
                                continue;
                            }
                            None => None,
                        };
                        out.push(Op::Fmt {
                            src,
                            kind: FmtOp::Number { locale, scale },
                        });
                    }
                    Fmt::Date(lang) => {
                        if !matches!(ty, ColType::Date | ColType::Timestamp) {
                            c.err(
                                "E0505",
                                *span,
                                format!("`{{{{date {shown}}}}}` reads a value that is neither a `date` nor a `timestamp`"),
                                format!("`{{{{date ...}}}}` writes a `date` (`March 2, 2027`) or a `timestamp` (with the local time); print this value with `{{{{{shown}}}}}`"),
                            );
                            ok = false;
                            continue;
                        }
                        let codes = || {
                            crate::i18n::LOCALES
                                .iter()
                                .map(|l| format!("'{}'", l.code))
                                .collect::<Vec<_>>()
                                .join(", ")
                        };
                        let locale = match lang {
                            Some(code) => match crate::i18n::LOCALES.iter().position(|l| l.code == code) {
                                Some(i) => Some(i),
                                None => {
                                    c.err(
                                        "E0505",
                                        *span,
                                        format!("`{{{{date}}}}` names the unknown language '{code}'"),
                                        format!("name one of {}: `{{{{date {shown} 'en'}}}}`", codes()),
                                    );
                                    ok = false;
                                    continue;
                                }
                            },
                            None if matches!(c.messages, crate::i18n::Keys::Absent) => {
                                c.err(
                                    "E0505",
                                    *span,
                                    format!("`{{{{date {shown}}}}}` has no language: the application declares no `[i18n]`"),
                                    format!("name the language of the page: `{{{{date {shown} 'en'}}}}` (one of {}); with `[i18n]` in `lingot.toml`, `{{{{date {shown}}}}}` follows the language of the request", codes()),
                                );
                                ok = false;
                                continue;
                            }
                            None => None,
                        };
                        out.push(Op::Fmt {
                            src,
                            kind: FmtOp::Date(locale),
                        });
                    }
                    // Rapport n° 65, N4 : seul un `timestamp` change de
                    // forme ; toute autre valeur s'écrit telle quelle (une
                    // `date` est déjà `AAAA-MM-JJ`, une saisie rendue est
                    // déjà ce que le champ a envoyé).
                    Fmt::Input(kind) => out.push(if ty == ColType::Timestamp {
                        Op::Fmt {
                            src,
                            kind: FmtOp::Input(*kind),
                        }
                    } else {
                        Op::Out {
                            src,
                            ty,
                            ctx: lingot_syntax::template::EscCtx::Attr,
                        }
                    }),
                    Fmt::Links { tag, mention } => {
                        if ty != ColType::Text {
                            c.err(
                                "E0505",
                                *span,
                                format!("`{{{{links {shown}}}}}` reads a value that is not `text`"),
                                format!("`{{{{links ...}}}}` writes a `text` with its `#word` and `@name` as links; print this value with `{{{{{shown}}}}}`"),
                            );
                            ok = false;
                            continue;
                        }
                        out.push(Op::Fmt {
                            src,
                            kind: FmtOp::Links {
                                tag: tag.clone(),
                                mention: mention.clone(),
                            },
                        });
                    }
                }
            }
            TNode::If {
                cond: e,
                then,
                els,
                failed_form,
                ..
            } => {
                let cd = cond(c, env, e).map(|cd| {
                    if *failed_form {
                        Cond::And(Box::new(Cond::FailedForm), Box::new(cd))
                    } else {
                        cd
                    }
                });
                env.blocks += 1;
                let t = compile_nodes(c, env, tpl, then, content);
                let f = compile_nodes(c, env, tpl, els, content);
                env.blocks -= 1;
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
                let (resolved, values) = match resolve(c, env, list, *span) {
                    // Une liste de valeurs : la variable est la valeur.
                    Some(Resolved::Values(src, t)) => {
                        let one = Field {
                            name: String::new(),
                            ty: Ty::Scalar(t),
                            object: None,
                        };
                        (Some(Resolved::List(src, vec![one])), true)
                    }
                    other => (other, false),
                };
                match resolved {
                    Some(Resolved::List(src, fields)) => {
                        let slot = env.nvars;
                        env.nvars += 1;
                        env.vars.push((var.clone(), fields, slot, values));
                        env.blocks += 1;
                        let b = compile_nodes(c, env, tpl, body, content);
                        env.vars.pop();
                        let e = compile_nodes(c, env, tpl, els, content);
                        env.blocks -= 1;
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
                    Some(Resolved::Scalar(..) | Resolved::Values(..)) => {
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
            TNode::Include { name, args, span } => {
                // `{{> post p=post}}` (banc n° 1) : dans le gabarit inclus,
                // `p` est le chargement `returns one` ou la variable de
                // boucle nommée.
                let (nvars, nones) = (env.vars.len(), env.ones.len());
                let mut args_ok = true;
                for (k, v) in args {
                    if matches!(k.as_str(), "params" | "session" | "request") {
                        c.err(
                            "E0505",
                            *span,
                            format!("inclusion argument `{k}` is a reserved name"),
                            "choose another name",
                        );
                        args_ok = false;
                        continue;
                    }
                    let depth = env.vars.len();
                    if let Some(load) = one_alias(env, v) {
                        env.ones.push((k.clone(), load, depth));
                    } else if let Some(var) = env.vars.iter().rev().find(|x| x.0 == *v).cloned() {
                        env.vars.push((k.clone(), var.1, var.2, var.3));
                    } else if let Some(load) = env
                        .loads
                        .iter()
                        .position(|l| l.0 == *v && matches!(l.1, LoadTy::One(_)))
                    {
                        env.ones.push((k.clone(), load, depth));
                    } else {
                        let mut rows: Vec<String> = env.vars.iter().map(|x| x.0.clone()).collect();
                        rows.extend(
                            env.loads
                                .iter()
                                .filter(|l| matches!(l.1, LoadTy::One(_)))
                                .map(|l| l.0.clone()),
                        );
                        let is_list = env.loads.iter().any(|l| l.0 == *v);
                        c.err(
                            "E0505",
                            *span,
                            format!("`{{{{> {name} {k}={v}}}}}`: `{v}` is not a row"),
                            if is_list {
                                format!("`{v}` is a list view: loop first, `{{{{#each {v}.rows as {k}}}}}{{{{> {name}}}}}{{{{/each}}}}` (the template included reads the loop variable `{k}`)")
                            } else {
                                format!(
                                    "pass a `returns one` load of the page or a loop variable: {}",
                                    if rows.is_empty() { "none here".to_string() } else { rows.join(", ") }
                                )
                            },
                        );
                        args_ok = false;
                    }
                }
                if !args_ok {
                    env.vars.truncate(nvars);
                    env.ones.truncate(nones);
                    ok = false;
                    continue;
                }
                // Sous une inclusion écrite dans un bloc ou dans une zone,
                // rien de ce qui est inclus ne porte de zone `lingot-live`.
                // Un bloc ouvert ici est un bloc de ce gabarit : sous une
                // inclusion déjà gardée, la garde reste la sienne.
                let outer = env.no_live;
                let guard = outer.or(if env.blocks > 0 {
                    Some((*span, NoLive::Block))
                } else if tpl.live_includes.contains(span) {
                    Some((*span, NoLive::Zone))
                } else {
                    None
                });
                if name == "content" {
                    match content {
                        Some(page) => {
                            env.no_live = guard;
                            if !live_through_include(c, env, page, env.page_file) {
                                ok = false;
                            }
                            env.under_layout = true;
                            match compile_nodes(c, env, page, &page.nodes, None) {
                                Some(ops) => out.extend(ops),
                                None => ok = false,
                            }
                            env.under_layout = false;
                            env.no_live = outer;
                        }
                        None if env.error_slot => out.push(Op::Slot),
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
                        env.no_live = guard;
                        if !live_through_include(c, env, inc, &file) {
                            ok = false;
                        }
                        env.include_stack.push(file);
                        match compile_nodes(c, env, inc, &inc.nodes, content) {
                            Some(ops) => out.extend(ops),
                            None => ok = false,
                        }
                        env.include_stack.pop();
                        env.no_live = outer;
                    }
                    None => ok = false,
                }
                env.vars.truncate(nvars);
                env.ones.truncate(nones);
            }
            TNode::ListIf { list, test, then, els } => {
                let Some(info) = list_of(c, env, tpl, *list) else {
                    ok = false;
                    continue;
                };
                let t = compile_nodes(c, env, tpl, then, content);
                let f = compile_nodes(c, env, tpl, els, content);
                let cond = match test {
                    ListTest::Sorted(k) => match info.sort {
                        Some(pi) => {
                            let eq = Cond::Eq(Src::Param(pi), Value::text(k));
                            if info.default_sort.as_deref() == Some(k.as_str()) {
                                Cond::Or(
                                    Box::new(eq),
                                    Box::new(Cond::Not(Box::new(Cond::Truthy(Src::Param(pi))))),
                                )
                            } else {
                                eq
                            }
                        }
                        None => Cond::Const(false),
                    },
                    // Issue #4 : la page N > 1 d'une vue numérotée n'est
                    // pas la première non plus.
                    ListTest::NotFirst => match (info.cursor, info.number) {
                        (Some(pi), Some(ni)) => Cond::Or(
                            Box::new(Cond::Truthy(Src::Param(pi))),
                            Box::new(Cond::Ord(
                                Src::Param(ni),
                                lingot_syntax::template::OrdOp::Gt,
                                Value::Int(1),
                            )),
                        ),
                        (Some(pi), None) => Cond::Truthy(Src::Param(pi)),
                        (None, Some(ni)) => {
                            Cond::Ord(Src::Param(ni), lingot_syntax::template::OrdOp::Gt, Value::Int(1))
                        }
                        (None, None) => Cond::Const(false),
                    },
                    ListTest::HasNext => Cond::Truthy(Src::LoadCursor { load: info.load }),
                    ListTest::HasPrev => Cond::Truthy(Src::LoadPrev { load: info.load }),
                };
                match (t, f) {
                    (Some(then), Some(els)) => out.push(Op::If {
                        cond,
                        then: merge_text(then),
                        els: merge_text(els),
                    }),
                    _ => ok = false,
                }
            }
            TNode::ListHref { list, link } => {
                let Some(info) = list_of(c, env, tpl, *list) else {
                    ok = false;
                    continue;
                };
                let name = |pi: Option<usize>| pi.map(|i| env.params[i].name.clone());
                let mut drop: Vec<String> = name(info.cursor).into_iter().chain(name(info.number)).collect();
                let mut set = Vec::new();
                match link {
                    ListLink::Sort(k) => {
                        if let Some(n) = name(info.sort) {
                            drop.push(n.clone());
                            // L'ordre écrit de la vue se demande sans `sort`.
                            if info.default_sort.as_deref() != Some(k.as_str()) {
                                set.push((n, QueryValue::Text(k.clone())));
                            }
                        }
                    }
                    ListLink::First => {}
                    ListLink::Next => {
                        if let Some(n) = name(info.cursor) {
                            set.push((n, QueryValue::Cursor(info.load)));
                        }
                    }
                    ListLink::Prev => {
                        if !info.backward {
                            c.err(
                                "E0522",
                                tpl.lists[*list].span,
                                format!(
                                    "the paginator has a link to the previous page, but view `{}` is read by search or by distance",
                                    info.view
                                ),
                                "remove `<a rel=\"prev\">`: results ranked by relevance or distance only go forward; `<a rel=\"first\">` goes back to the start",
                            );
                            ok = false;
                            continue;
                        }
                        if let Some(n) = name(info.cursor) {
                            set.push((n, QueryValue::Before(info.load)));
                        }
                    }
                }
                out.push(Op::Query { drop, set });
            }
            TNode::Module { data, actions, span } => {
                let name = tpl
                    .modules
                    .iter()
                    .find(|m| m.span == *span)
                    .map(|m| m.name.clone())
                    .unwrap_or_default();
                let mut module_data = None;
                if let Some(load) = data {
                    match env.loads.iter().position(|l| l.0 == *load) {
                        Some(i) => {
                            let (fields, one) = match &env.loads[i].1 {
                                LoadTy::One(f) => (f.clone(), true),
                                LoadTy::Rows(f, _) => (f.clone(), false),
                            };
                            module_data = Some(ModuleData { load: i, fields, one });
                        }
                        None => {
                            let known: Vec<String> = env.loads.iter().map(|l| format!("`{}`", l.0)).collect();
                            c.err(
                                "E0542",
                                *span,
                                format!("`lingot-data=\"{load}\"` names no load of the page"),
                                if known.is_empty() {
                                    format!("load the view the module reads in each page that renders this template, `page \"/stats\" () load {load} = <view>(...) render ...`: Lingot hands its rows to the module as JSON, under the access rule of the view")
                                } else {
                                    format!("name a load of the page ({}), or add `load {load} = <view>(...)` to each page that renders this template", known.join(", "))
                                },
                            );
                            ok = false;
                        }
                    }
                }
                let mut called = Vec::new();
                for a in actions {
                    let declared = env.actions;
                    let found = declared.iter().position(|x| x.as_ref().is_some_and(|x| x.name == *a));
                    let fault = match found.and_then(|i| declared[i].as_ref()) {
                        None if declared.iter().any(|x| x.is_none()) => continue,
                        None => {
                            let mut names: Vec<&str> = declared
                                .iter()
                                .flatten()
                                .filter(|x| x.builtin.is_none())
                                .map(|x| x.name.as_str())
                                .collect();
                            names.sort();
                            Some((
                                format!("`lingot-actions` names `{a}`, which is not an action"),
                                format!("declared actions: {}", names.join(", ")),
                            ))
                        }
                        Some(x) if x.builtin.is_some() => Some((
                            format!("`lingot-actions` names `{a}`, a built-in action"),
                            "a module calls the actions the application declares; signing in, signing up and signing out stay forms (`<form lingot-action=\"auth_login\">`), which set the session cookie".to_string(),
                        )),
                        Some(x) if x.policy == Policy::Operator => Some((
                            format!("`lingot-actions` names `{a}`, whose policy is `operator`"),
                            "an `operator` action is reached by `expose` or `schedule` only: give the action another policy, or remove it from `lingot-actions`".to_string(),
                        )),
                        Some(x) if x.file_params() > 0 => Some((
                            format!("`lingot-actions` names `{a}`, which takes a file"),
                            "a module sends text values; send a file with a form: `<form lingot-action=\"...\"><input type=\"file\" ...>`".to_string(),
                        )),
                        Some(_) => None,
                    };
                    match (fault, found) {
                        (Some((msg, fix)), _) => {
                            c.err("E0543", *span, msg, fix);
                            ok = false;
                        }
                        (None, Some(i)) => called.push(i),
                        (None, None) => {}
                    }
                }
                out.push(Op::Module {
                    name,
                    data: module_data,
                    actions: called,
                });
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
                for f in &info.fields {
                    if let Some(pi) = action.params.iter().position(|p| p.name == f.name) {
                        env.form_fields.push((f.name.clone(), action.echoes(pi)));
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
                    // Interface riche : les règles de l'action que le module
                    // `form` juge à la sortie des champs. Sans champ à remplir
                    // (un bouton d'action, répété à chaque ligne), rien à juger.
                    if info.enhanced && info.typed {
                        let names: Vec<&str> = info.fields.iter().map(|f| f.name.as_str()).collect();
                        let rules = crate::formrules::client_rules(action, &names);
                        let mut v = String::with_capacity(rules.len() + 16);
                        for ch in rules.chars() {
                            match ch {
                                '"' => v.push_str("&quot;"),
                                '&' => v.push_str("&amp;"),
                                '<' => v.push_str("&lt;"),
                                '>' => v.push_str("&gt;"),
                                c => v.push(c),
                            }
                        }
                        attrs.insert(0, Op::Text(format!(" data-rules=\"{v}\"")));
                    }
                    attrs
                });
                // Une sauvegarde automatique n'écrase pas en silence ce qui a
                // changé ailleurs : l'action dit le conflit par un code de
                // statut 409, que le module annonce.
                if info.autosave && !action.statuses.iter().any(|s| s.1 == 409) {
                    c.err(
                        "E0517",
                        info.span,
                        format!("`ui=\"form autosave\"` calls action `{}`, which has no conflict code", action.name),
                        "an autosave would overwrite a change made elsewhere: give the row a `version int not null default 0` column, send it in a hidden field, and check it first, `check exists (select 1 from notes n where n.id = :id and n.version = :version) else 'stale' status 409;`, then `update notes set ..., version = :version + 1 where ...`",
                    );
                    ok = false;
                } else if info.autosave && !guards_version(action) {
                    // Rapport n° 54, m9 : un `status 409` qui ne compare
                    // rien (`check 1 = 1 ...`) ne protège pas la ligne.
                    let table = action
                        .stmts
                        .iter()
                        .find_map(|s| match s {
                            CStmt::Update { table, .. } => c.schema.tables.get(*table).map(|t| t.name.clone()),
                            _ => None,
                        })
                        .unwrap_or_else(|| "notes".into());
                    let a = table.chars().next().unwrap_or('t');
                    c.err(
                        "E0517",
                        info.span,
                        format!(
                            "`ui=\"form autosave\"` calls action `{}`, whose conflict code (`status 409`) checks no version of the row it updates",
                            action.name
                        ),
                        format!(
                            "compare a column of the row to a parameter in the `check ... status 409`, before the `update` that writes that column: `check exists (select 1 from {table} {a} where {a}.id = :id and {a}.version = :version) else 'stale' status 409;` then `update {table} set ..., version = :version + 1 where id = :id;`"
                        ),
                    );
                    ok = false;
                }
                // Rapport n° 56, M3 : un formulaire dont l'action vérifie une
                // version (`check ... status 409`) est protégé au retour
                // arrière comme une sauvegarde automatique : la saisie que
                // le navigateur restaure va à côté, sous `data-form-kept`, et
                // `data-form-conflict` l'annonce. Les deux textes sont
                // exigés ; sans version vérifiée, ils n'ont pas d'objet.
                if info.enhanced && !info.autosave {
                    let versioned = guards_version(action);
                    let missing = [("data-form-kept", info.kept), ("data-form-conflict", info.conflict)]
                        .into_iter()
                        .find(|(_, has)| !has)
                        .map(|(attr, _)| attr);
                    match (versioned, missing) {
                        (true, Some(attr)) => {
                            let example = if attr == "data-form-kept" {
                                "Your text, not saved:"
                            } else {
                                "Changed elsewhere: the latest version is shown; your text is kept below it."
                            };
                            c.err(
                                "E0518",
                                info.span,
                                format!(
                                    "a `<form ui=\"form\">` without `{attr}` calls action `{}`, which checks a version (`status 409`)",
                                    action.name
                                ),
                                format!(
                                    "add the text shown when the page comes back (Back button) with a version changed elsewhere: `{attr}=\"{example}\"` (or a message, `{attr}=\"{{{{t '...'}}}}\"`); the browser's restored text is put next to the latest version, never sent over it"
                                ),
                            );
                            ok = false;
                        }
                        (false, _) if info.kept || info.conflict => {
                            let attr = if info.kept {
                                "data-form-kept"
                            } else {
                                "data-form-conflict"
                            };
                            c.err(
                                "E0517",
                                info.span,
                                format!(
                                    "`{attr}` on a form whose action `{}` checks no version",
                                    action.name
                                ),
                                "the texts of a conflict belong to a form whose action checks a version, `check exists (select 1 from notes n where n.id = :id and n.version = :version) else 'stale' status 409;`, or to `ui=\"form autosave\"`: remove the attribute, or check the version",
                            );
                            ok = false;
                        }
                        _ => {}
                    }
                }
                match (a, t) {
                    (Some(attrs), Some(then)) => out.push(Op::Form {
                        action: ai,
                        attrs: merge_text(attrs),
                        then: then.map(merge_text),
                        keyed: info.keyed,
                    }),
                    _ => ok = false,
                }
            }
        }
    }
    ok.then_some(out)
}

/// Rapport n° 54, m9 : l'action d'un `ui="form autosave"` protège-t-elle sa
/// ligne par une version ? Il faut un `check ... status 409` qui compare
/// (`=`), en conjonction, une colonne d'une table lue à un paramètre de
/// l'action, et, plus loin dans l'action, un `update` de cette table qui
/// écrit cette colonne. Formes reconnues :
/// - `check exists (select 1 from t x where x.id = :id and x.version = :version)` ;
/// - `check (select x.version from t x where x.id = :id) = :version` ;
/// - `let v = select x.version from t x where ...; check :v = :version`.
///
/// Limite : c'est une heuristique sur la forme, pas une preuve. Elle ne
/// vérifie pas que la ligne lue par le `check` est celle que l'`update`
/// écrit (les deux `where` peuvent désigner des lignes différentes), ni que
/// la nouvelle valeur de la colonne diffère de l'ancienne (`set version =
/// :version` passe et laisse deux onglets s'écraser), ni que le `check`
/// s'applique dans toutes les branches. Une comparaison sous `or` ou `not`,
/// ou par une sous-requête imbriquée, n'est pas reconnue (refus).
fn guards_version(action: &Action) -> bool {
    !version_params(action).is_empty()
}

/// Rapport n° 57, G2 : les paramètres de l'action que `guards_version`
/// reconnaît comme une version (comparés par le `check ... status 409` à
/// une colonne qu'un `update` suivant écrit), par rang, sans doublon. Les
/// autres champs cachés d'un formulaire de cette action désignent la ligne :
/// une réponse ne rend que le formulaire de la même ligne.
pub fn version_params(action: &Action) -> Vec<usize> {
    let n = action.params.len();
    // (rang de l'instruction, table, colonne) de chaque colonne écrite par
    // un `update`.
    let mut written: Vec<(usize, usize, usize)> = Vec::new();
    // Variables `let` lues d'une colonne : (variable, table, colonne).
    let mut lets: Vec<(usize, usize, usize)> = Vec::new();
    for (i, s) in action.stmts.iter().enumerate() {
        match s {
            CStmt::Update { table, sets, .. } => written.extend(sets.iter().map(|(col, _)| (i, *table, *col))),
            CStmt::LetSelect { param, query } => {
                if let Some(tc) = projected_col(query) {
                    lets.push((*param, tc.0, tc.1));
                }
            }
            _ => {}
        }
    }
    let mut params: Vec<usize> = Vec::new();
    for (i, s) in action.stmts.iter().enumerate() {
        if let CStmt::Check { cond, code } = s
            && action.status_of(code) == 409
        {
            let mut found = Vec::new();
            versioned(cond, n, &lets, &mut found);
            // La colonne 0 est l'`id` : comparée, elle désigne la ligne
            // sans dire sa version.
            for &(t, col, p) in &found {
                if col != 0 && written.iter().any(|&(j, wt, wc)| j > i && wt == t && wc == col) && !params.contains(&p)
                {
                    params.push(p);
                }
            }
        }
    }
    params
}

/// Table et colonne qu'une requête rend, si elle ne rend qu'une colonne
/// d'une de ses tables.
fn projected_col(q: &Query) -> Option<(usize, usize)> {
    match q.project.as_slice() {
        [CExpr::Col { slot, col }] => q.steps.iter().find(|s| s.slot == *slot).map(|s| (s.table, *col)),
        _ => None,
    }
}

/// Triplets (table, colonne, paramètre) qu'une condition compare à un
/// paramètre de l'action (rang inférieur à `n`), en conjonction seulement.
fn versioned(e: &CExpr, n: usize, lets: &[(usize, usize, usize)], out: &mut Vec<(usize, usize, usize)>) {
    let param = |e: &CExpr| match e {
        CExpr::Param(p) if *p < n => Some(*p),
        _ => None,
    };
    match e {
        CExpr::And(items) => {
            for x in items {
                versioned(x, n, lets, out);
            }
        }
        CExpr::Exists { query, negated: false } => {
            let table = |slot: usize| query.steps.iter().find(|s| s.slot == slot).map(|s| s.table);
            for step in &query.steps {
                if let Access::Range { eq, eq_cols, .. } = &step.access {
                    for (v, col) in eq.iter().zip(eq_cols) {
                        if let Some(p) = param(v) {
                            out.push((step.table, *col, p));
                        }
                    }
                }
                let mut conds: Vec<&CExpr> = Vec::new();
                for c in step.on.iter().chain(&step.post) {
                    flatten_and(c, &mut conds);
                }
                for c in conds {
                    if let CExpr::Cmp(ast::CmpOp::Eq, a, b) = c {
                        for (x, y) in [(a, b), (b, a)] {
                            if let CExpr::Col { slot, col } = x.as_ref()
                                && let Some(p) = param(y)
                                && let Some(t) = table(*slot)
                            {
                                out.push((t, *col, p));
                            }
                        }
                    }
                }
            }
        }
        CExpr::Cmp(ast::CmpOp::Eq, a, b) => {
            for (x, y) in [(a, b), (b, a)] {
                let Some(p) = param(y) else {
                    continue;
                };
                match x.as_ref() {
                    CExpr::Scalar(q) => out.extend(projected_col(q).map(|(t, c)| (t, c, p))),
                    CExpr::Param(l) if *l >= n => {
                        out.extend(lets.iter().filter(|v| v.0 == *l).map(|v| (v.1, v.2, p)));
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn flatten_and<'a>(e: &'a CExpr, out: &mut Vec<&'a CExpr>) {
    match e {
        CExpr::And(items) => {
            for x in items {
                flatten_and(x, out);
            }
        }
        e => out.push(e),
    }
}

/// E0513 : un `<img src>` qui désigne à coup sûr un `download` servi en
/// pièce jointe. Le navigateur n'afficherait rien : la route répond
/// `attachment` et `sandbox`. Un segment interpolé tient lieu d'un
/// paramètre du chemin, jamais d'un segment littéral : seul le cas sûr est
/// refusé.
pub fn image_sources(c: &mut Compiler, downloads: &[Download], templates: &HashMap<String, (Template, u32)>) {
    let mut names: Vec<&String> = templates.keys().collect();
    names.sort();
    for name in names {
        let (t, _) = &templates[name];
        for (url, span) in &t.images {
            let Some(d) = downloads.iter().find(|d| {
                d.segs.len() == url.len()
                    && d.segs.iter().zip(url).all(|(s, u)| match (s, u) {
                        (Seg::Lit(l), Some(u)) => l == u,
                        (Seg::Lit(_), None) => false,
                        (Seg::Param(_), _) => true,
                    })
            }) else {
                continue;
            };
            if d.image {
                continue;
            }
            c.err(
                "E0513",
                *span,
                format!(
                    "`<img src>` points to download \"{}\", which is served as an attachment: the browser shows no image",
                    d.path
                ),
                format!(
                    "end the declaration `download \"{}\" ... ;` with `as image` (`... from <view>(...) as image;`): it is then shown in the page, for png, jpeg, gif and webp files only; or link to the file with `<a href=\"...\">` instead of `<img>`",
                    d.path
                ),
            );
        }
    }
}

/// Compile un `download` (ou l'une des vues suivantes de son `or`,
/// `is_alt`) et l'ajoute à `dls`.
fn compile_download(
    c: &mut Compiler,
    d: &ast::DownloadDecl,
    is_alt: bool,
    views: &[Option<View>],
    shapes: &mut HashMap<String, String>,
    dls: &mut Vec<Download>,
) {
    let Some(raw) = parse_path(c, &d.path, d.span, "E0605", false) else {
        return;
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
        return;
    }
    let sh = shape(&raw);
    // Une vue suivante d'un `or` partage le chemin de la première.
    if !is_alt {
        if let Some(prev) = shapes.get(&sh) {
            c.err(
                "E0602",
                d.span,
                format!("download \"{}\" conflicts with \"{prev}\"", d.path),
                "give each page and each download a distinct path",
            );
            return;
        }
        shapes.insert(sh, d.path.clone());
    }
    let Some(params) = crate::params(c, &d.params, &[]) else {
        return;
    };
    let mut ok = crate::no_file_params(c, &d.params, "download") & crate::no_else_params(c, &d.params, "download");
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
        return;
    };
    let Some(view) = views[vi].as_ref() else { return };
    if d.csv || d.json {
        if let Some(dl) = csv_download(c, d, view, vi, segs, params, ok, file_name_of(&d.path)) {
            dls.push(dl);
        }
        return;
    }
    if let Some(f) = &d.through {
        if let Some(dl) = through_download(c, d, f, view, vi, segs, params, ok) {
            dls.push(dl);
        }
        return;
    }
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
        return;
    }
    if view.policy == Policy::Operator {
        c.err(
            "E0306",
            d.view.span,
            format!("download \"{}\" reads view `{}`, whose policy is `operator`", d.path, view.name),
            "a download is reached by a browser, with the session of a user: give the view a policy that tests `session.user_id`",
        );
        return;
    }
    let (args, _, args_ok) = view_args(c, view, &d.args, &params, d.view.span, "download", "cursor");
    if ok && args_ok {
        let shared = d.image
            && !view.reads_session()
            && view.user_conds.is_empty()
            && !args.iter().any(|a| matches!(a, ArgSrc::SessionUser));
        dls.push(Download {
            path: d.path.clone(),
            segs,
            params,
            view: vi,
            args,
            alts: Vec::new(),
            alt: false,
            image: d.image,
            shared,
            csv: None,
            through: None,
            through_type: None,
            sort: None,
        });
    }
}

/// L'en-tête servi pour `through f type "<t>"`, ou `None` si le type n'est
/// pas admis : un type de `THROUGH_TYPES`, écrit tel quel, et pour un type
/// `text/...` un jeu de caractères de `THROUGH_CHARSETS` (rapport n° 81, m5).
fn through_served(t: &str) -> Option<String> {
    let (base, param) = match t.split_once(';') {
        Some((b, p)) => (b, Some(p.trim())),
        None => (t, None),
    };
    let (name, served) = crate::ir::THROUGH_TYPES.iter().find(|(name, _)| *name == base)?;
    match param {
        None => Some((*served).to_string()),
        Some(p) => {
            let cs = p.strip_prefix("charset=")?;
            (name.starts_with("text/") && crate::ir::THROUGH_CHARSETS.contains(&cs))
                .then(|| format!("{name}; charset={cs}"))
        }
    }
}

/// Où se trouve un `or` dont chaque vue a une règle écrite comme condition.
#[derive(Clone, Copy, PartialEq)]
enum OrSite {
    Page,
    Download,
    Api,
}

/// Issues #10 et #34 : la note d'un `or` fermé à un visiteur sans compte, ou
/// à un navigateur neuf quand les règles lisent `session.visitor`.
fn closed_or_note(subject: &str, rules: &[&Policy], site: OrSite) -> String {
    let browser = rules.iter().filter(|r| r.admits_anonymous()).count();
    let refused = if site == OrSite::Api {
        // `session.visitor` est nul sur `/api/` : une règle qui le lit n'y
        // admet personne sans compte.
        // Rapport n° 84, m1 : une règle sur `session.visitor` répond 403 sur
        // l'API, à tout appelant.
        if browser == rules.len() {
            "a rule written as a condition on `session.visitor`, which is null under `/api/`, so the route admits no caller, with or without a token (403); expose a view whose rule reads `session.user_id`, or serve these rows on a page"
        } else if browser > 0 {
            "a rule written as a condition, and `session.visitor` is null under `/api/`, so a caller without an account gets none of them (403)"
        } else {
            "a rule written as a condition, which implies `authenticated`, so a caller without an account gets none of them (401)"
        }
    } else if browser == rules.len() {
        "a rule written as a condition on `session.visitor`, which refuses a new browser: it has no row yet (403, or 404 with `else not_found`). A new visitor gets none of them"
    } else if browser > 0 {
        "a rule written as a condition: one on `session.user_id` implies `authenticated`, and one on `session.visitor` refuses a new browser, which has no row yet (403, or 404 with `else not_found`). A visitor without an account who is new gets none of them"
    } else if site == OrSite::Page {
        "a rule written as a condition, which implies `authenticated`, so a visitor without an account gets none of them and is sent to `login_page`"
    } else {
        "a rule written as a condition, which implies `authenticated`, so a visitor without an account gets none of them"
    };
    let choose = match site {
        OrSite::Page => {
            "give each view but the last a condition on the page's parameters, `load x = a(...) when (:sort = 'name') or b(...)`, and make the views `public`"
        }
        OrSite::Download | OrSite::Api => {
            "replace the `or` by one `public` view whose `where` holds each choice (`where (:sort = 'name' and ...) or (:sort = 'pop' and ...)`), or by one route per view"
        }
    };
    format!(
        "{subject}: each of these views has {refused}. To serve visitors without an account, end the `or` with one `public` view that shows what they may see (it answers whenever no view before it admits the caller); or, to choose a view by a parameter for every visitor, {choose}"
    )
}

/// `sitemap <vue>` d'une page (30 décembre 2026) : la vue est publique, sans
/// paramètre, et rend une colonne du même nom et du même type pour chaque
/// paramètre du chemin, plus `lastmod` (`date` ou `timestamp`) si elle veut.
/// Lingot fait l'adresse depuis la route : elle existe toujours, et seul ce
/// que la vue rend est listé. `None` : refusé (E0525).
fn sitemap_source(
    c: &mut Compiler,
    p: &ast::PageDecl,
    v: &ast::Ident,
    segs: &[Seg],
    params: &[ParamDef],
    views: &[Option<View>],
    config: Option<&Config>,
) -> Option<SitemapSource> {
    let example = "for `page \"/games/{game}/{slug}/\"`, write `view guides_listed() as select s.slug as game, g.slug, g.updated as lastmod from guides g join games s on s.id = g.game_id order by g.id limit 5000 scan (guides);`, `policy guides_listed: public;`, then `sitemap guides_listed` just before `render`";
    let mut refuse = |msg: String, fix: String| {
        c.err("E0525", v.span, msg, fix);
        None::<SitemapSource>
    };
    if !config.and_then(|c| c.seo.as_ref()).is_some_and(|s| s.sitemap) {
        return refuse(
            format!(
                "page \"{}\" declares `sitemap {}`, but `/sitemap.xml` is not served",
                p.path, v.name
            ),
            "add `[seo]` with `origin = \"https://example.com\"` and `sitemap = true` to lingot.toml".into(),
        );
    }
    let path_params: Vec<usize> = segs
        .iter()
        .filter_map(|s| match s {
            Seg::Param(i) => Some(*i),
            Seg::Lit(_) => None,
        })
        .collect();
    if path_params.is_empty() {
        return refuse(
            format!("page \"{}\" has no path parameter: `sitemap {}` has no address to make", p.path, v.name),
            "remove `sitemap ...`: a page without path parameter is listed by itself when it declares `cache interval '<n> <unit>'`".into(),
        );
    }
    if p.authenticated {
        return refuse(
            format!("page \"{}\" is `authenticated`: a sitemap lists public pages", p.path),
            "remove `sitemap ...`, or make the page public".into(),
        );
    }
    let Some(vi) = views.iter().position(|x| x.as_ref().is_some_and(|x| x.name == v.name)) else {
        let names: Vec<&str> = views.iter().flatten().map(|x| x.name.as_str()).collect();
        return refuse(
            format!("`sitemap {}`: no view of that name", v.name),
            if names.is_empty() {
                example.into()
            } else {
                format!("name one of the views ({}), or declare it: {example}", names.join(", "))
            },
        );
    };
    let view = views[vi].as_ref()?;
    if !view.params.is_empty() {
        return refuse(
            format!(
                "`sitemap {}`: the view takes parameters, and the sitemap calls it without any",
                v.name
            ),
            format!("declare a view without parameter that lists every address: {example}"),
        );
    }
    if view.policy != Policy::Public || view.reads_session_user() {
        return refuse(
            format!(
                "`sitemap {}`: the view is not `public`, and `/sitemap.xml` is read by anyone",
                v.name
            ),
            format!(
                "write `policy {}: public;` on a view that only reads public rows (no `session.user_id`)",
                v.name
            ),
        );
    }
    let mut cols = Vec::new();
    for &pi in &path_params {
        let want = &params[pi];
        let Some(fi) = view.out.iter().position(|f| f.object.is_none() && f.name == want.name) else {
            return refuse(
                format!(
                    "`sitemap {}`: the view has no column `{}` for the path parameter `{{{}}}`",
                    v.name, want.name, want.name
                ),
                format!(
                    "name a column of the view after each path parameter: `... as {}`; {example}",
                    want.name
                ),
            );
        };
        if view.out[fi].ty != Ty::Scalar(want.ty) {
            return refuse(
                format!(
                    "`sitemap {}`: column `{}` does not have the type of the path parameter `{{{}}}`",
                    v.name, want.name, want.name
                ),
                format!(
                    "give the column `{}` the type of the page parameter, as the page declares it",
                    want.name
                ),
            );
        }
        cols.push((pi, fi));
    }
    let lastmod = match view.out.iter().position(|f| f.object.is_none() && f.name == "lastmod") {
        Some(fi) if matches!(view.out[fi].ty, Ty::Scalar(ColType::Date | ColType::Timestamp)) => Some(fi),
        Some(_) => {
            return refuse(
                format!(
                    "`sitemap {}`: column `lastmod` must be a `date` or a `timestamp`",
                    v.name
                ),
                "rename the column, or give it the date of the last change: `g.updated as lastmod`".into(),
            );
        }
        None => None,
    };
    Some(SitemapSource {
        view: vi,
        cols,
        lastmod,
    })
}

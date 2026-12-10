//! `columns nom(a, b) as <colonnes>;` (banc n° 1, 10 décembre 2026) : une
//! liste de colonnes nommée, reprise par la projection d'une vue
//! (`select nom(p, x), ... from posts p join profiles x ...`).
//!
//! C'est une recopie faite avant toute vérification : la vue est jugée avec
//! ses colonnes écrites en entier (types, accès, index, budget), comme si
//! l'auteur les avait recopiées. Rien d'autre ne lit une déclaration
//! `columns` : elle ne donne aucun droit et ne lit aucune table.

use lingot_syntax::ast::*;
use lingot_syntax::diag::{Diagnostic, Span};

/// Recopie les colonnes nommées dans les vues qui les reprennent. Rend les
/// noms déclarés, pour le message d'un appel mal placé.
pub(crate) fn expand(decls: &mut [Decl], files: &[String], errs: &mut Vec<Diagnostic>) -> Vec<String> {
    let mut err = |span: Span, msg: String, fix: String| {
        let file = files.get(span.file as usize).cloned().unwrap_or_default();
        errs.push(Diagnostic::new(
            if msg.contains("declared twice") || msg.contains("already") {
                "E0207"
            } else {
                "E0204"
            },
            &file,
            span,
            msg,
            fix,
        ));
    };
    // Noms déjà pris par une fonction, un prédicat ou une fonction externe.
    let taken: Vec<String> = decls
        .iter()
        .filter_map(|d| match d {
            Decl::Predicate(p) => Some(p.name.name.clone()),
            Decl::Extern(x) => Some(x.name.name.clone()),
            _ => None,
        })
        .collect();
    let mut all: Vec<String> = Vec::new();
    let mut good: Vec<ColumnsDecl> = Vec::new();
    for d in decls.iter() {
        let Decl::Columns(c) = d else { continue };
        let name = &c.name.name;
        if all.contains(name) {
            err(
                c.name.span,
                format!("columns `{name}` is declared twice"),
                "keep one, or choose another name".into(),
            );
            continue;
        }
        all.push(name.clone());
        if crate::BUILTIN_FUNCS.contains(&name.as_str()) || name == "decimal" || taken.contains(name) {
            err(
                c.name.span,
                format!("`{name}` is already a function or a predicate"),
                format!("choose another name for the columns, for example `{name}_columns`"),
            );
            continue;
        }
        if let Some(a) = c
            .aliases
            .iter()
            .enumerate()
            .find(|(i, a)| c.aliases[..*i].iter().any(|b| b.name == a.name))
        {
            err(
                a.1.span,
                format!("alias `{}` is declared twice", a.1.name),
                "name each table alias once: `columns card(p, a) as ...`".into(),
            );
            continue;
        }
        good.push(c.clone());
    }
    // Une liste ne reprend pas une liste : un seul niveau.
    let nested: Vec<(String, Span, String)> = good
        .iter()
        .flat_map(|c| {
            c.items.iter().filter_map(|i| match &i.expr.kind {
                ExprKind::Call { name, .. } if all.contains(name) => {
                    Some((c.name.name.clone(), i.expr.span, name.clone()))
                }
                _ => None,
            })
        })
        .collect();
    for (outer, span, inner) in &nested {
        err(
            *span,
            format!("columns `{outer}` uses columns `{inner}`"),
            format!(
                "write the columns of `{inner}` in `{outer}`, or take both in the view: `select {inner}(...), {outer}(...)`"
            ),
        );
    }
    good.retain(|c| !nested.iter().any(|n| n.0 == c.name.name));
    for d in decls.iter_mut() {
        let Decl::View(v) = d else { continue };
        if !v.select.items.iter().any(|i| call_of(i, &all).is_some()) {
            continue;
        }
        let aliases: Vec<String> = std::iter::once(v.select.from.alias.name.clone())
            .chain(v.select.joins.iter().map(|j| j.table.alias.name.clone()))
            .collect();
        let mut items: Vec<SelectItem> = Vec::new();
        for item in std::mem::take(&mut v.select.items) {
            let Some((name, args)) = call_of(&item, &all) else {
                items.push(item);
                continue;
            };
            // Déclaration refusée plus haut : son erreur suffit.
            let Some(c) = good.iter().find(|c| c.name.name == name) else {
                continue;
            };
            let params: Vec<&str> = c.aliases.iter().map(|a| a.name.as_str()).collect();
            let form = format!("`{name}({})`", params.join(", "));
            if item.alias.is_some() {
                err(
                    item.expr.span,
                    format!("columns `{name}` taken with `as`"),
                    format!("write {form} alone: it brings its columns under their own names"),
                );
                continue;
            }
            let given: Option<Vec<String>> = args
                .iter()
                .map(|a| match &a.kind {
                    ExprKind::Column { table: None, name } => Some(name.clone()),
                    _ => None,
                })
                .collect();
            let Some(given) = given.filter(|g| g.len() == params.len()) else {
                err(
                    item.expr.span,
                    format!(
                        "columns `{name}` takes {} table alias{}",
                        params.len(),
                        if params.len() == 1 { "" } else { "es" }
                    ),
                    format!(
                        "write {form} with the aliases of this view in place of {} ({})",
                        params.iter().map(|p| format!("`{p}`")).collect::<Vec<_>>().join(", "),
                        aliases.join(", ")
                    ),
                );
                continue;
            };
            if let Some(bad) = given.iter().find(|g| !aliases.contains(g)) {
                err(
                    item.expr.span,
                    format!("`{bad}` is not a table alias of view `{}`", v.name.name),
                    format!("pass aliases of its `from` and `join`: {}", aliases.join(", ")),
                );
                continue;
            }
            let map: Vec<(&str, &str)> = params.iter().copied().zip(given.iter().map(String::as_str)).collect();
            for mut it in c.items.iter().cloned() {
                rename(&mut it.expr, &map, &mut Vec::new());
                items.push(it);
            }
        }
        v.select.items = items;
    }
    all
}

/// L'appel `nom(args)` d'une liste de colonnes, s'il en est un.
fn call_of<'a>(item: &'a SelectItem, names: &[String]) -> Option<(&'a str, &'a [Expr])> {
    match &item.expr.kind {
        ExprKind::Call {
            name,
            args,
            star: false,
            filter: None,
        } if names.contains(name) => Some((name.as_str(), args.as_slice())),
        _ => None,
    }
}

/// Remplace les alias de la déclaration par ceux de la vue. Un alias ouvert
/// par une sous-requête de la liste masque celui de même nom.
fn rename(e: &mut Expr, map: &[(&str, &str)], hidden: &mut Vec<String>) {
    match &mut e.kind {
        ExprKind::Column { table: Some(t), .. } => {
            if !hidden.contains(t)
                && let Some((_, to)) = map.iter().find(|m| m.0 == t)
            {
                *t = to.to_string();
            }
        }
        ExprKind::Call { args, filter, .. } => {
            for a in args {
                rename(a, map, hidden);
            }
            if let Some(f) = filter {
                rename(f, map, hidden);
            }
        }
        ExprKind::Not(a) | ExprKind::Neg(a) => rename(a, map, hidden),
        ExprKind::And(a, b)
        | ExprKind::Or(a, b)
        | ExprKind::Cmp(_, a, b)
        | ExprKind::Arith(_, a, b)
        | ExprKind::Concat(a, b) => {
            rename(a, map, hidden);
            rename(b, map, hidden);
        }
        ExprKind::Extract { expr, .. } | ExprKind::IsNull { expr, .. } => rename(expr, map, hidden),
        ExprKind::Between(a, b, c) => {
            rename(a, map, hidden);
            rename(b, map, hidden);
            rename(c, map, hidden);
        }
        ExprKind::InList(a, xs) => {
            rename(a, map, hidden);
            for x in xs {
                rename(x, map, hidden);
            }
        }
        ExprKind::Exists { select, .. } | ExprKind::Array(select) | ExprKind::Scalar(select) => {
            rename_select(select, map, hidden)
        }
        ExprKind::Case { whens, els } => {
            for (c, v) in whens {
                rename(c, map, hidden);
                rename(v, map, hidden);
            }
            if let Some(x) = els {
                rename(x, map, hidden);
            }
        }
        _ => {}
    }
}

fn rename_select(s: &mut Select, map: &[(&str, &str)], hidden: &mut Vec<String>) {
    let before = hidden.len();
    hidden.push(s.from.alias.name.clone());
    hidden.extend(s.joins.iter().map(|j| j.table.alias.name.clone()));
    for j in &mut s.joins {
        rename(&mut j.on, map, hidden);
    }
    for x in s.series.iter_mut().flatten() {
        rename(x, map, hidden);
    }
    if let Some(w) = &mut s.where_ {
        rename(w, map, hidden);
    }
    for i in &mut s.items {
        rename(&mut i.expr, map, hidden);
    }
    for g in &mut s.group_by {
        rename(g, map, hidden);
    }
    for o in &mut s.order_by {
        rename(&mut o.expr, map, hidden);
    }
    hidden.truncate(before);
}

/// Vues qui lisent une table sans le prédicat de visibilité que les autres
/// lui appliquent (banc n° 1, 10 décembre 2026) : un oubli que le
/// vérificateur ne peut pas refuser (la vue peut être voulue), signalé en
/// tête de `lingot access`.
///
/// Un prédicat `P` garde la table `T` quand la majorité stricte des vues
/// qui lisent `T` dans leur `from` ou leurs `join` (deux au moins), hors
/// celles bornées à l'utilisateur par une colonne de `T` comparée à
/// `session.user_id`, appellent `P` sur une colonne de `T` dans leur
/// `where`. Les autres sont rendues, sauf si elles appliquent un autre
/// prédicat à `T`.
pub(crate) fn unguarded(decls: &[Decl]) -> Vec<crate::ir::Unguarded> {
    let preds: Vec<&str> = decls
        .iter()
        .filter_map(|d| match d {
            Decl::Predicate(p) if !p.value => Some(p.name.name.as_str()),
            _ => None,
        })
        .collect();
    // Par vue : (table lue, prédicats appliqués à ses colonnes, bornée à
    // l'utilisateur).
    struct Read<'a> {
        view: &'a str,
        table: &'a str,
        preds: Vec<&'a str>,
        own: bool,
    }
    let mut reads: Vec<Read> = Vec::new();
    for d in decls {
        let Decl::View(v) = d else { continue };
        let s = &v.select;
        if s.series.is_some() {
            continue;
        }
        let mut tables: Vec<(&str, &str)> = vec![(s.from.alias.name.as_str(), s.from.table.name.as_str())];
        tables.extend(
            s.joins
                .iter()
                .map(|j| (j.table.alias.name.as_str(), j.table.table.name.as_str())),
        );
        // Appels de prédicat et égalités de session du `where`, sans entrer
        // dans les sous-requêtes.
        let mut calls: Vec<(&str, &str)> = Vec::new();
        let mut own: Vec<&str> = Vec::new();
        let mut stack: Vec<&Expr> = s.where_.iter().collect();
        while let Some(e) = stack.pop() {
            match &e.kind {
                ExprKind::And(a, b) | ExprKind::Or(a, b) => {
                    stack.push(a);
                    stack.push(b);
                }
                ExprKind::Not(a) => stack.push(a),
                ExprKind::Call { name, args, .. } if preds.contains(&name.as_str()) => {
                    for a in args {
                        if let ExprKind::Column { table: Some(t), .. } = &a.kind {
                            calls.push((t.as_str(), name.as_str()));
                        }
                    }
                }
                ExprKind::Cmp(CmpOp::Eq, a, b) => {
                    for (x, y) in [(a, b), (b, a)] {
                        if let (ExprKind::Column { table: Some(t), .. }, ExprKind::SessionUserId) = (&x.kind, &y.kind) {
                            own.push(t.as_str());
                        }
                    }
                }
                _ => {}
            }
        }
        for (alias, table) in &tables {
            let preds: Vec<&str> = calls.iter().filter(|c| c.0 == *alias).map(|c| c.1).collect();
            let is_own = own.contains(alias);
            match reads.iter_mut().find(|r| r.view == v.name.name && r.table == *table) {
                Some(r) => {
                    r.preds.extend(preds);
                    r.own |= is_own;
                }
                None => reads.push(Read {
                    view: &v.name.name,
                    table,
                    preds,
                    own: is_own,
                }),
            }
        }
    }
    let mut out = Vec::new();
    let mut tables: Vec<&str> = reads.iter().map(|r| r.table).collect();
    tables.sort_unstable();
    tables.dedup();
    for t in tables {
        let of: Vec<&Read> = reads.iter().filter(|r| r.table == t && !r.own).collect();
        // Le prédicat le plus appliqué à cette table.
        let mut best: Option<(&str, usize)> = None;
        for p in &preds {
            let n = of.iter().filter(|r| r.preds.contains(p)).count();
            if n > best.map_or(0, |b| b.1) {
                best = Some((p, n));
            }
        }
        let Some((p, n)) = best else { continue };
        if n < 2 || n * 2 <= of.len() {
            continue;
        }
        for r in of.iter().filter(|r| r.preds.is_empty()) {
            out.push(crate::ir::Unguarded {
                view: r.view.to_string(),
                table: t.to_string(),
                predicate: p.to_string(),
                by: n,
            });
        }
    }
    out
}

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
        ExprKind::Extract { expr, .. } | ExprKind::IsNull { expr, .. } | ExprKind::IsAbsent { expr, .. } => {
            rename(expr, map, hidden)
        }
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

/// Les requêtes d'une expression : `exists`, `(select ...)`,
/// `array(select ...)`, à toute profondeur.
fn subselects<'a>(e: &'a Expr, out: &mut Vec<&'a Select>) {
    match &e.kind {
        ExprKind::Call { args, filter, .. } => {
            for a in args {
                subselects(a, out);
            }
            if let Some(f) = filter {
                subselects(f, out);
            }
        }
        ExprKind::Not(a) | ExprKind::Neg(a) => subselects(a, out),
        ExprKind::And(a, b)
        | ExprKind::Or(a, b)
        | ExprKind::Cmp(_, a, b)
        | ExprKind::Arith(_, a, b)
        | ExprKind::Concat(a, b) => {
            subselects(a, out);
            subselects(b, out);
        }
        ExprKind::Extract { expr, .. } | ExprKind::IsNull { expr, .. } | ExprKind::IsAbsent { expr, .. } => {
            subselects(expr, out)
        }
        ExprKind::Between(a, b, c) => {
            subselects(a, out);
            subselects(b, out);
            subselects(c, out);
        }
        ExprKind::InList(a, xs) => {
            subselects(a, out);
            for x in xs {
                subselects(x, out);
            }
        }
        ExprKind::Exists { select, .. } | ExprKind::Array(select) | ExprKind::Scalar(select) => {
            all_selects(select, out)
        }
        ExprKind::Case { whens, els } => {
            for (c, v) in whens {
                subselects(c, out);
                subselects(v, out);
            }
            if let Some(x) = els {
                subselects(x, out);
            }
        }
        _ => {}
    }
}
fn all_selects<'a>(s: &'a Select, out: &mut Vec<&'a Select>) {
    out.push(s);
    for x in s.series.iter().flatten() {
        subselects(x, out);
    }
    for j in &s.joins {
        subselects(&j.on, out);
    }
    if let Some(w) = &s.where_ {
        subselects(w, out);
    }
    for i in &s.items {
        subselects(&i.expr, out);
    }
    for g in &s.group_by {
        subselects(g, out);
    }
    for o in &s.order_by {
        subselects(&o.expr, out);
    }
}

/// Les tables qu'une requête lit, sous-requêtes comprises (`from` et
/// `join` ; ni `generate_series` ni `json_each`).
pub(crate) fn tables_read(s: &Select) -> Vec<&str> {
    let mut selects = Vec::new();
    all_selects(s, &mut selects);
    let mut out = Vec::new();
    for s in selects {
        if s.series.is_none() {
            out.push(s.from.table.name.as_str());
        }
        out.extend(s.joins.iter().map(|j| j.table.table.name.as_str()));
    }
    out
}

/// Vues qui lisent une table sans le prédicat de visibilité que les autres
/// lui appliquent (banc n° 1, 10 décembre 2026) : un oubli que le
/// vérificateur ne peut pas refuser (la vue peut être voulue), signalé par
/// `lingot check` et en tête de `lingot access`.
///
/// Un prédicat `P` garde la table `T` quand deux vues au moins l'appellent
/// sur des colonnes de `T`, et qu'aucun autre prédicat n'y est appelé par
/// plus de vues (rapport n° 62, M4 : la majorité stricte faisait taire la
/// note dès que deux vues oubliaient le prédicat). Sont alors rendues les
/// vues qui lisent `T`, dans leur requête ou dans une sous-requête
/// (`exists`, `(select count(*) ...)`, `array(select ...)`), sans appeler
/// `P` avec les colonnes que les autres lui passent : sans prédicat, avec un
/// littéral à la place d'une colonne, ou avec un autre prédicat qu'aucune
/// autre vue n'applique à `T`. N'est pas rendue : une lecture bornée au
/// compte (`t.col = session.user_id`), une vue dont la règle appelle `P`
/// sur des paramètres que son `where` égale aux colonnes (m9), une vue qui
/// déclare `unguarded (T)` dans sa règle.
///
/// Rapport n° 63, m13 : la garde écrite dans la condition d'une jointure
/// externe (`left join q on q.id = p.id and can_see(q...)`) ne garde que
/// l'alias joint ; les lignes de gauche restent toutes. Et une vue qui
/// déclare `unguarded (T)` alors que chacune de ses lectures de `T` est
/// gardée est rendue à part (second élément) : la déclaration ferait taire
/// la note le jour où la garde disparaît.
pub(crate) fn unguarded(decls: &[Decl]) -> (Vec<crate::ir::Unguarded>, Vec<(String, String)>) {
    let preds: Vec<&str> = decls
        .iter()
        .filter_map(|d| match d {
            Decl::Predicate(p) if !p.value => Some(p.name.name.as_str()),
            _ => None,
        })
        .collect();
    let policy_of = |view: &str| {
        decls.iter().find_map(|d| match d {
            Decl::Policy(p) if p.target.name == view => Some(p),
            _ => None,
        })
    };
    /// Les colonnes d'un alias reçues par un appel, une par argument
    /// (`None` : autre chose qu'une colonne de cet alias).
    type Sig<'a> = Vec<Option<&'a str>>;
    /// Les gardes d'une condition : appels de prédicat (alias, prédicat,
    /// colonnes reçues) et égalités de session (alias), sans entrer dans
    /// les sous-requêtes. Rapport n° 61, m4 : une garde sous un `or` ne
    /// compte que si l'autre branche garde le même alias (`can_see(s.owner)
    /// or s.id > 0` ne garde rien) ; une garde niée ne compte pas.
    type Guards<'a> = (Vec<(&'a str, &'a str, Sig<'a>)>, Vec<&'a str>);
    fn guards<'a>(e: &'a Expr, preds: &[&'a str]) -> Guards<'a> {
        match &e.kind {
            ExprKind::And(a, b) => {
                let (mut calls, mut own) = guards(a, preds);
                let (c2, o2) = guards(b, preds);
                calls.extend(c2);
                own.extend(o2);
                (calls, own)
            }
            ExprKind::Or(a, b) => {
                let (ca, oa) = guards(a, preds);
                let (cb, ob) = guards(b, preds);
                let guarded = |calls: &[(&str, &str, Sig)], own: &[&str], alias: &str| {
                    own.contains(&alias) || calls.iter().any(|c| c.0 == alias)
                };
                let calls = ca
                    .iter()
                    .filter(|c| guarded(&cb, &ob, c.0))
                    .chain(cb.iter().filter(|c| guarded(&ca, &oa, c.0)))
                    .cloned()
                    .collect();
                let own = oa
                    .iter()
                    .filter(|o| guarded(&cb, &ob, o))
                    .chain(ob.iter().filter(|o| guarded(&ca, &oa, o)))
                    .copied()
                    .collect();
                (calls, own)
            }
            ExprKind::Call { name, args, .. } if preds.contains(&name.as_str()) => {
                let name = preds.iter().find(|p| **p == name.as_str()).copied().unwrap_or("");
                let column = |a: &'a Expr| match &a.kind {
                    ExprKind::Column {
                        table: Some(t),
                        name: col,
                    } => Some((t.as_str(), col.as_str())),
                    _ => None,
                };
                let mut aliases: Vec<&str> = args.iter().filter_map(|a| column(a).map(|c| c.0)).collect();
                aliases.sort_unstable();
                aliases.dedup();
                let calls = aliases
                    .into_iter()
                    .map(|alias| {
                        let sig = args
                            .iter()
                            .map(|a| column(a).filter(|c| c.0 == alias).map(|c| c.1))
                            .collect();
                        (alias, name, sig)
                    })
                    .collect();
                (calls, Vec::new())
            }
            ExprKind::Cmp(CmpOp::Eq, a, b) => {
                let mut own = Vec::new();
                for (x, y) in [(a, b), (b, a)] {
                    if let (
                        ExprKind::Column { table: Some(t), .. },
                        ExprKind::SessionUserId | ExprKind::SessionVisitor,
                    ) = (&x.kind, &y.kind)
                    {
                        own.push(t.as_str());
                    }
                }
                (Vec::new(), own)
            }
            _ => (Vec::new(), Vec::new()),
        }
    }
    /// Les conjonctions d'une condition.
    fn conjuncts<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
        match &e.kind {
            ExprKind::And(a, b) => {
                conjuncts(a, out);
                conjuncts(b, out);
            }
            _ => out.push(e),
        }
    }
    /// Les conditions qui filtrent toutes les lignes d'une requête : le
    /// `where` et les conditions des jointures internes.
    fn filters(s: &Select) -> Vec<&Expr> {
        let mut parts = Vec::new();
        if let Some(w) = &s.where_ {
            conjuncts(w, &mut parts);
        }
        for j in s.joins.iter().filter(|j| !j.left) {
            conjuncts(&j.on, &mut parts);
        }
        parts
    }
    /// `x.c = <autre>` ou `<autre> = x.c` : l'autre côté.
    fn eq_col<'a>(part: &'a Expr, alias: &str, col: &str) -> Vec<&'a Expr> {
        let ExprKind::Cmp(CmpOp::Eq, a, b) = &part.kind else {
            return Vec::new();
        };
        [(a, b), (b, a)]
            .into_iter()
            .filter(|(x, _)| matches!(&x.kind, ExprKind::Column { table: Some(t), name } if t == alias && name == col))
            .map(|(_, y)| &**y)
            .collect()
    }
    // Retours de Notes v0.2 (28 décembre 2026) : un prédicat d'appartenance
    // (`is_member(notebook_id)` = `exists (select 1 from members m where
    // m.notebook_id = :notebook_id and m.user_id = session.user_id)`) peut
    // s'écrire en ligne, par une jointure : `from members m join notes n on
    // n.notebook_id = m.notebook_id where m.user_id = session.user_id`. La
    // jointure garde `n` comme l'appel `is_member(n.notebook_id)`. Le corps
    // reconnu : une table, sans jointure, chaque condition une égalité d'une
    // colonne à un paramètre (tous les paramètres) ou à `session.user_id`
    // (une au moins).
    struct Inline<'a> {
        name: &'a str,
        table: &'a str,
        /// La colonne égalée à chaque paramètre, dans l'ordre.
        params: Vec<&'a str>,
        session: Vec<&'a str>,
    }
    let bodies: Vec<&lingot_syntax::ast::PredicateDecl> = decls
        .iter()
        .filter_map(|d| match d {
            Decl::Predicate(p) if !p.value => Some(p),
            _ => None,
        })
        .collect();
    fn exists_body(p: &lingot_syntax::ast::PredicateDecl) -> Option<&Select> {
        match &p.body.kind {
            ExprKind::Exists { select, negated: false } if select.series.is_none() => Some(select.as_ref()),
            _ => None,
        }
    }
    let inlines: Vec<Inline> = bodies
        .iter()
        .filter_map(|p| {
            let s = exists_body(p)?;
            if !s.joins.is_empty() || p.params.is_empty() {
                return None;
            }
            let x = s.from.alias.name.as_str();
            let mut params: Vec<Option<&str>> = vec![None; p.params.len()];
            let mut session = Vec::new();
            for part in filters(s) {
                let ExprKind::Cmp(CmpOp::Eq, a, b) = &part.kind else {
                    return None;
                };
                let mut known = false;
                for (c, y) in [(a, b), (b, a)] {
                    let ExprKind::Column { table: Some(t), name } = &c.kind else {
                        continue;
                    };
                    if t != x {
                        continue;
                    }
                    match &y.kind {
                        ExprKind::Param(q) => {
                            if let Some(i) = p.params.iter().position(|d| d.name.name == *q) {
                                params[i] = Some(name.as_str());
                                known = true;
                            }
                        }
                        ExprKind::SessionUserId => {
                            session.push(name.as_str());
                            known = true;
                        }
                        _ => {}
                    }
                }
                if !known {
                    return None;
                }
            }
            let params: Option<Vec<&str>> = params.into_iter().collect();
            Some(Inline {
                name: p.name.name.as_str(),
                table: s.from.table.name.as_str(),
                params: params?,
                session,
            })
            .filter(|i| !i.session.is_empty())
        })
        .collect();
    /// Les colonnes égales à `alias.col` par des égalités entre colonnes,
    /// de proche en proche (`b.id = n.notebook_id and m.notebook_id =
    /// n.notebook_id` : `b.id` est `m.notebook_id`).
    fn same_as<'a>(parts: &[&'a Expr], alias: &'a str, col: &'a str) -> Vec<(&'a str, &'a str)> {
        let mut seen: Vec<(&str, &str)> = vec![(alias, col)];
        let mut i = 0;
        while i < seen.len() {
            let (a, c) = seen[i];
            for y in parts.iter().flat_map(|p| eq_col(p, a, c)) {
                if let ExprKind::Column { table: Some(t), name } = &y.kind
                    && !seen.contains(&(t.as_str(), name.as_str()))
                {
                    seen.push((t.as_str(), name.as_str()));
                }
            }
            i += 1;
        }
        seen.remove(0);
        seen
    }
    /// Les appels de prédicat d'appartenance écrits en ligne dans une
    /// requête : (alias gardé, prédicat, colonnes reçues).
    fn inlined<'a>(s: &'a Select, inlines: &[Inline<'a>]) -> Vec<(&'a str, &'a str, Vec<Option<&'a str>>)> {
        let mut aliases: Vec<(&str, &str)> = vec![(s.from.alias.name.as_str(), s.from.table.name.as_str())];
        if s.series.is_some() {
            aliases.clear();
        }
        aliases.extend(
            s.joins
                .iter()
                .filter(|j| !j.left)
                .map(|j| (j.table.alias.name.as_str(), j.table.table.name.as_str())),
        );
        let parts = filters(s);
        let mut out = Vec::new();
        for (a, table) in &aliases {
            for q in inlines.iter().filter(|q| q.table == *table) {
                let bound = q.session.iter().all(|c| {
                    parts.iter().any(|p| {
                        eq_col(p, a, c)
                            .iter()
                            .any(|y| matches!(y.kind, ExprKind::SessionUserId))
                    })
                });
                if !bound {
                    continue;
                }
                // Le côté gardé peut être joint par un `left join` : sa
                // condition filtre ses propres lignes (jamais celles des
                // autres alias).
                let outer = s
                    .joins
                    .iter()
                    .filter(|j| j.left)
                    .map(|j| (j.table.alias.name.as_str(), Some(&j.on)));
                let sides = aliases.iter().map(|(b, _)| (*b, None)).chain(outer);
                for (b, on) in sides.filter(|(b, _)| b != a) {
                    let mut with = parts.clone();
                    if let Some(on) = on {
                        conjuncts(on, &mut with);
                    }
                    let sig: Option<Vec<&str>> = q
                        .params
                        .iter()
                        .map(|c| same_as(&with, a, c).into_iter().find(|x| x.0 == b).map(|x| x.1))
                        .collect();
                    if let Some(sig) = sig {
                        out.push((b, q.name, sig.into_iter().map(Some).collect()));
                    }
                }
            }
        }
        out
    }
    // Retours de Notes v0.2 : la règle `can_read_note(:note_id)` d'une vue
    // qui lit `notes n where n.id = :note_id` garde `n` comme le corps du
    // prédicat garde sa propre lecture de la même ligne (`notes x where x.id
    // = :note_id` et `is_member(x.notebook_id)`, appelé ou en ligne). Par
    // prédicat : (table, rang du paramètre égalé à `id`, gardes héritées,
    // bornée au compte).
    type Heir<'a> = (&'a str, usize, Vec<(&'a str, Sig<'a>)>, bool);
    let heirs: Vec<(&str, Heir)> = bodies
        .iter()
        .filter_map(|p| {
            let s = exists_body(p)?;
            let parts = filters(s);
            let mut aliases = vec![(s.from.alias.name.as_str(), s.from.table.name.as_str())];
            aliases.extend(
                s.joins
                    .iter()
                    .filter(|j| !j.left)
                    .map(|j| (j.table.alias.name.as_str(), j.table.table.name.as_str())),
            );
            let (x, table, i) = aliases.iter().find_map(|(x, t)| {
                parts
                    .iter()
                    .flat_map(|part| eq_col(part, x, "id"))
                    .find_map(|y| match &y.kind {
                        ExprKind::Param(q) => p.params.iter().position(|d| d.name.name == *q).map(|i| (*x, *t, i)),
                        _ => None,
                    })
            })?;
            let mut calls: Vec<(&str, Sig)> = Vec::new();
            let mut own = false;
            for part in &parts {
                let (c, o) = guards(part, &preds);
                calls.extend(c.into_iter().filter(|c| c.0 == x).map(|c| (c.1, c.2)));
                own |= o.contains(&x);
            }
            calls.extend(
                inlined(s, &inlines)
                    .into_iter()
                    .filter(|c| c.0 == x)
                    .map(|c| (c.1, c.2)),
            );
            (own || !calls.is_empty()).then_some((p.name.name.as_str(), (table, i, calls, own)))
        })
        .collect();
    // Une lecture d'une table par une vue : ce qui la garde.
    struct Occ<'a> {
        /// (prédicat, colonnes reçues, par la règle de la vue). Un appel
        /// fait par la règle garde la vue, mais ne dit pas que le prédicat
        /// est celui de la table : les vues d'une table que chacune garde
        /// par sa règle (`is_staff()`, `can_see_booking(:id)`) n'ont rien
        /// oublié.
        sigs: Vec<(&'a str, Sig<'a>, bool)>,
        own: bool,
        alias: &'a str,
    }
    struct Read<'a> {
        view: &'a str,
        table: &'a str,
        occ: Vec<Occ<'a>>,
        declared: bool,
        /// Les appels de prédicat de la règle : (prédicat, paramètre passé
        /// à chaque argument).
        rule: Vec<(&'a str, Vec<Option<&'a str>>)>,
    }
    let mut reads: Vec<Read> = Vec::new();
    for d in decls {
        let Decl::View(v) = d else { continue };
        if v.select.series.is_some() {
            continue;
        }
        let policy = policy_of(&v.name.name);
        // L'opérateur lit tout par définition : sa vue n'oublie rien.
        if policy.is_some_and(|p| matches!(p.rule, PolicyRule::Operator)) {
            continue;
        }
        // Rapport n° 62, m9 : la règle appelle le prédicat sur des
        // paramètres, et le `where` de la vue égale ces paramètres aux
        // colonnes d'un alias : la vue est gardée par sa règle.
        let mut by_rule: Vec<(&str, &str, Sig)> = Vec::new();
        if let (Some(PolicyRule::Expr(rule)), Some(w)) = (policy.map(|p| &p.rule), &v.select.where_) {
            let mut bound: Vec<(&str, &str, &str)> = Vec::new();
            let mut parts = Vec::new();
            conjuncts(w, &mut parts);
            for part in parts {
                if let ExprKind::Cmp(CmpOp::Eq, a, b) = &part.kind {
                    for (x, y) in [(a, b), (b, a)] {
                        if let (
                            ExprKind::Column {
                                table: Some(t),
                                name: col,
                            },
                            ExprKind::Param(p),
                        ) = (&x.kind, &y.kind)
                        {
                            bound.push((p.as_str(), t.as_str(), col.as_str()));
                        }
                    }
                }
            }
            // De proche en proche (retours de Notes v0.1) : `v.note_id =
            // :note_id and n.id = v.note_id` lie aussi `n.id` au paramètre.
            let all = filters(&v.select);
            let direct = bound.clone();
            for (p, t, col) in direct {
                for (t2, c2) in same_as(&all, t, col) {
                    if !bound.contains(&(p, t2, c2)) {
                        bound.push((p, t2, c2));
                    }
                }
            }
            let mut parts = Vec::new();
            conjuncts(rule, &mut parts);
            for part in parts {
                let ExprKind::Call { name, args, .. } = &part.kind else {
                    continue;
                };
                let Some(name) = preds.iter().find(|p| **p == name.as_str()).copied() else {
                    continue;
                };
                let mut aliases: Vec<&str> = bound.iter().map(|b| b.1).collect();
                aliases.sort_unstable();
                aliases.dedup();
                for alias in aliases {
                    let sig: Sig = args
                        .iter()
                        .map(|a| match &a.kind {
                            ExprKind::Param(p) => bound.iter().find(|b| b.0 == p && b.1 == alias).map(|b| b.2),
                            _ => None,
                        })
                        .collect();
                    if sig.iter().any(Option::is_some) {
                        by_rule.push((alias, name, sig));
                    }
                }
            }
        }
        let mut rule_calls: Vec<(&str, Vec<Option<&str>>)> = Vec::new();
        if let Some(PolicyRule::Expr(rule)) = policy.map(|p| &p.rule) {
            let mut parts = Vec::new();
            conjuncts(rule, &mut parts);
            for part in parts {
                if let ExprKind::Call { name, args, .. } = &part.kind
                    && let Some(name) = preds.iter().find(|p| **p == name.as_str()).copied()
                {
                    let params = args
                        .iter()
                        .map(|a| match &a.kind {
                            ExprKind::Param(q) => Some(q.as_str()),
                            _ => None,
                        })
                        .collect();
                    rule_calls.push((name, params));
                }
            }
        }
        let mut selects: Vec<&Select> = Vec::new();
        all_selects(&v.select, &mut selects);
        for (k, s) in selects.into_iter().enumerate() {
            let mut tables: Vec<(&str, &str)> = Vec::new();
            if s.series.is_none() {
                tables.push((s.from.alias.name.as_str(), s.from.table.name.as_str()));
            }
            tables.extend(
                s.joins
                    .iter()
                    .map(|j| (j.table.alias.name.as_str(), j.table.table.name.as_str())),
            );
            let (mut calls, mut own) = match &s.where_ {
                Some(w) => guards(w, &preds),
                None => (Vec::new(), Vec::new()),
            };
            // La condition d'une jointure interne filtre les lignes jointes
            // comme le `where`. Celle d'une jointure externe ne filtre que
            // l'alias qu'elle joint : ni les autres alias, ni un jumeau.
            let mut outer_calls: Vec<(&str, &str, Sig)> = Vec::new();
            let mut outer_own: Vec<&str> = Vec::new();
            for j in &s.joins {
                let (c2, o2) = guards(&j.on, &preds);
                if j.left {
                    let joined = j.table.alias.name.as_str();
                    outer_calls.extend(c2.into_iter().filter(|c| c.0 == joined));
                    outer_own.extend(o2.into_iter().filter(|o| *o == joined));
                } else {
                    calls.extend(c2);
                    own.extend(o2);
                }
            }
            calls.extend(inlined(s, &inlines));
            let ruled: &[(&str, &str, Sig)] = if k == 0 { &by_rule } else { &[] };
            // Deux alias de la même table liés par `a.id = b.id` nomment la
            // même ligne : la garde de l'un garde l'autre.
            let mut twins: Vec<(&str, &str)> = Vec::new();
            let mut parts = Vec::new();
            if let Some(w) = &s.where_ {
                conjuncts(w, &mut parts);
            }
            for j in &s.joins {
                conjuncts(&j.on, &mut parts);
            }
            for part in parts {
                if let ExprKind::Cmp(CmpOp::Eq, a, b) = &part.kind
                    && let (
                        ExprKind::Column {
                            table: Some(ta),
                            name: na,
                        },
                        ExprKind::Column {
                            table: Some(tb),
                            name: nb,
                        },
                    ) = (&a.kind, &b.kind)
                    && na == "id"
                    && nb == "id"
                {
                    let table_of = |alias: &str| tables.iter().find(|t| t.0 == alias).map(|t| t.1);
                    if table_of(ta).is_some() && table_of(ta) == table_of(tb) {
                        twins.push((ta.as_str(), tb.as_str()));
                    }
                }
            }
            for (alias, table) in &tables {
                let same = |other: &str| {
                    other == *alias
                        || twins
                            .iter()
                            .any(|t| (t.0 == *alias && t.1 == other) || (t.1 == *alias && t.0 == other))
                };
                // La règle appelle un prédicat dont le corps garde la même
                // ligne (`id` égalé au même paramètre) : ses gardes valent ici.
                let inherited: Vec<&Heir> = ruled
                    .iter()
                    .filter(|c| same(c.0))
                    .filter_map(|c| {
                        let (_, h) = heirs.iter().find(|h| h.0 == c.1)?;
                        (h.0 == *table && c.2.get(h.1).copied().flatten() == Some("id")).then_some(h)
                    })
                    .collect();
                let occ = Occ {
                    sigs: calls
                        .iter()
                        .filter(|c| same(c.0))
                        .map(|c| (c.1, c.2.clone(), false))
                        .chain(
                            outer_calls
                                .iter()
                                .filter(|c| c.0 == *alias)
                                .map(|c| (c.1, c.2.clone(), false)),
                        )
                        .chain(ruled.iter().filter(|c| same(c.0)).map(|c| (c.1, c.2.clone(), true)))
                        .chain(
                            inherited
                                .iter()
                                .flat_map(|h| h.2.iter().map(|c| (c.0, c.1.clone(), false))),
                        )
                        .collect(),
                    own: own.iter().any(|o| same(o)) || outer_own.contains(alias) || inherited.iter().any(|h| h.3),
                    alias,
                };
                match reads.iter_mut().find(|r| r.view == v.name.name && r.table == *table) {
                    Some(r) => r.occ.push(occ),
                    None => reads.push(Read {
                        view: &v.name.name,
                        table,
                        occ: vec![occ],
                        declared: policy.is_some_and(|p| p.unguarded.iter().any(|t| t.name == *table)),
                        rule: rule_calls.clone(),
                    }),
                }
            }
        }
    }
    let mut out = Vec::new();
    let mut unneeded: Vec<(String, String)> = Vec::new();
    let mut tables: Vec<&str> = reads.iter().map(|r| r.table).collect();
    tables.sort_unstable();
    tables.dedup();
    let show = |p: &str, sig: &Sig| {
        let cols: Vec<&str> = sig.iter().map(|c| c.unwrap_or("_")).collect();
        format!("{p}({})", cols.join(", "))
    };
    for t in tables {
        // `unguarded (t)` sur une vue bornée au compte à chaque lecture.
        for r in reads.iter().filter(|r| r.table == t && r.declared) {
            if r.occ.iter().all(|o| o.own) {
                unneeded.push((r.view.to_string(), t.to_string()));
            }
        }
        // Hors les vues bornées au compte à chaque lecture.
        let of: Vec<&Read> = reads
            .iter()
            .filter(|r| r.table == t && !r.occ.iter().all(|o| o.own))
            .collect();
        // Une vue applique `p` quand chacune de ses lectures non bornées au
        // compte l'appelle dans sa requête.
        let applies = |r: &Read, p: &str| r.occ.iter().all(|o| o.own || o.sigs.iter().any(|x| x.0 == p && !x.2));
        let count = |p: &str| of.iter().filter(|r| applies(r, p)).count();
        // Le prédicat le plus appliqué à cette table.
        let mut best: Option<(&str, usize)> = None;
        for p in &preds {
            let n = count(p);
            if n > best.map_or(0, |b| b.1) {
                best = Some((p, n));
            }
        }
        let Some((p, n)) = best else { continue };
        if n < 2 {
            continue;
        }
        // Les colonnes qu'il reçoit le plus souvent.
        let sigs: Vec<&Sig> = of
            .iter()
            .flat_map(|r| r.occ.iter())
            .flat_map(|o| o.sigs.iter().filter(|x| x.0 == p && !x.2).map(|x| &x.1))
            .collect();
        let Some(usual) = sigs
            .iter()
            .max_by_key(|s| sigs.iter().filter(|x| x == s).count())
            .copied()
        else {
            continue;
        };
        let settled = sigs.iter().filter(|s| **s == usual).count() * 2 > sigs.len();
        for r in of.iter() {
            // Chaque lecture non bornée au compte : par le prédicat avec ses
            // colonnes usuelles, ou par un autre prédicat que deux vues au
            // moins appliquent à la table.
            let mut bare = false;
            let mut other_args = false;
            let mut tie: Option<String> = None;
            for o in r.occ.iter().filter(|o| !o.own) {
                let with_usual = o.sigs.iter().any(|x| x.0 == p && (x.1 == *usual || !settled));
                let other_guard = o.sigs.iter().any(|x| x.0 != p && count(x.0) >= 2);
                if with_usual || other_guard {
                    continue;
                }
                if o.sigs.iter().any(|x| x.0 == p) {
                    other_args = true;
                } else {
                    bare = true;
                }
                // La règle appelle déjà `p(:a)` : égaler la colonne usuelle
                // de l'alias au même paramètre lie les lignes lues à la règle.
                if tie.is_none() {
                    tie = r.rule.iter().filter(|c| c.0 == p).find_map(|c| {
                        let eqs: Vec<String> = usual
                            .iter()
                            .zip(&c.1)
                            .filter_map(|(col, q)| Some(format!("{}.{} = :{}", o.alias, (*col)?, (*q)?)))
                            .collect();
                        (eqs.len() == usual.len()).then(|| eqs.join(" and "))
                    });
                }
            }
            if r.declared {
                // Déclarée sans besoin : chaque lecture est gardée.
                if !(bare || other_args) {
                    unneeded.push((r.view.to_string(), t.to_string()));
                }
                continue;
            }
            if bare || other_args {
                out.push(crate::ir::Unguarded {
                    view: r.view.to_string(),
                    table: t.to_string(),
                    // Rapport n° 61, m4 : le prédicat appliqué à une autre
                    // colonne que les autres vues (`can_see(s.id)` pour
                    // `can_see(s.owner)`), ou à un littéral (rapport n° 62),
                    // ne garde pas la même chose.
                    predicate: if other_args && !bare {
                        show(p, usual)
                    } else {
                        p.to_string()
                    },
                    // Les autres vues : celle-ci ne se compte pas quand
                    // elle appelle le prédicat autrement.
                    by: n - usize::from(applies(r, p)),
                    tie,
                });
            }
        }
    }
    (out, unneeded)
}

//! Sélecteurs (interface riche, tranche 3, 10 décembre 2026).
//!
//! - Un `<select multiple>` d'un formulaire `lingot-action` envoie plusieurs
//!   valeurs sous un même nom. Son paramètre est un `json` : le serveur en
//!   fait la liste des identifiants reçus (`[3,8]`), que l'action lit par
//!   `json_each` et `json_id`, sous le contrôle des ingestions (E0409).
//!   Refusé (E0507) : un autre type, une action qui reçoit un fichier (le
//!   corps `multipart` n'admet pas deux parties du même nom), un paramètre
//!   qu'un autre formulaire nomme par un champ ordinaire.
//! - `ui="reference <vue>"` : la vue existe, cherche (`matches`) avec son
//!   seul paramètre `text`, projette `id` puis `label` (`text`), porte
//!   `limit n` (50 au plus) et n'est pas `operator` ; le paramètre de
//!   l'action est un `id` (E0524). Le serveur ouvre alors
//!   `GET /_lingot/ui/reference/<vue>`, sous la règle de la vue.
//! - Rapport n° 58 : le libellé de la vue n'est jamais `null` (m4), et
//!   l'action qui reçoit l'`id` relit la vue pour cette ligne par un
//!   `check exists (...)` (G1, voir `Guard`). Les deux par E0524.

use crate::compile::Compiler;
use crate::ir::{Access, Action, Policy, Ty, View};
use crate::report;
use lingot_store::ColType;
use lingot_syntax::ast::{self, Expr, ExprKind, Select};
use lingot_syntax::template::Template;
use std::collections::HashMap;

/// Réponses d'une référence au plus : une liste à parcourir, pas une page.
pub const REFERENCE_MAX_ROWS: u64 = 50;

/// Ce que le serveur doit savoir : (action, paramètre) qui reçoivent une
/// liste, et les vues interrogées par une référence.
pub struct Pickers {
    pub multi: Vec<(usize, usize)>,
    pub references: Vec<usize>,
}

const SEARCH_VIEW: &str = "view find_notes(q text = null) as select n.id, n.title as label from notes n where n.owner = session.user_id and matches(n.title, :q) order by rank desc, n.id desc limit 10;";

pub fn check(
    c: &mut Compiler,
    templates: &HashMap<String, (Template, u32)>,
    views: &[Option<View>],
    actions: &[Option<Action>],
    g: &Guard,
) -> Pickers {
    let mut out = Pickers {
        multi: Vec::new(),
        references: Vec::new(),
    };
    let mut names: Vec<&String> = templates.keys().collect();
    names.sort();
    // (action, paramètre) : un champ multiple, un champ ordinaire.
    let mut plain: Vec<(usize, usize, lingot_syntax::Span)> = Vec::new();
    let mut multi_at: Vec<(usize, usize, lingot_syntax::Span)> = Vec::new();
    // (action, paramètre, vue, champ) : un `id` reçu d'une référence.
    let mut ref_at: Vec<(usize, usize, String, lingot_syntax::Span)> = Vec::new();
    for name in &names {
        let (t, _) = &templates[*name];
        for form in &t.forms {
            let Some(ai) = actions
                .iter()
                .position(|a| a.as_ref().is_some_and(|a| a.name == form.action))
            else {
                continue;
            };
            let Some(action) = actions[ai].as_ref() else { continue };
            for f in &form.fields {
                let Some(pi) = action.params.iter().position(|p| p.name == f.name) else {
                    continue;
                };
                let p = &action.params[pi];
                // Rapport n° 64, m16 : un code garde ses zéros de tête.
                if f.otp && p.ty != ColType::Text {
                    c.err(
                        "E0517",
                        f.span,
                        format!(
                            "a `ui=\"inputotp\"` sends its code to parameter `{}` of action `{}`, which is not `text`",
                            p.name, action.name
                        ),
                        format!(
                            "declare `{} text`: a code may start with 0, which a number loses; the action judges it, `check length(:{}) = 6 and only(:{}, '0123456789') else 'code_format'`",
                            p.name, p.name, p.name
                        ),
                    );
                }
                if f.multiple {
                    if p.ty != ColType::Json {
                        c.err(
                            "E0507",
                            f.span,
                            format!(
                                "`<select multiple>` sends several values, but parameter `{}` of action `{}` is not `json`",
                                p.name, action.name
                            ),
                            format!(
                                "declare `{} json = null`: it receives the list of the chosen identifiers (`[3,8]`), read by `insert ... select ... from json_each(:{}, '') e join <table> x on x.id = json_id(e.value, '') where x.<owner> = session.user_id`",
                                p.name, p.name
                            ),
                        );
                    } else if action.file_params() > 0 {
                        c.err(
                            "E0507",
                            f.span,
                            format!(
                                "`<select multiple>` in a form of action `{}`, which takes a file",
                                action.name
                            ),
                            "a form that sends a file allows one part per name: choose the values in a form of their own, for an action without a `file`",
                        );
                    } else {
                        multi_at.push((ai, pi, f.span));
                    }
                } else {
                    plain.push((ai, pi, f.span));
                }
                if let Some(view) = &f.reference
                    && p.ty == ColType::Id
                {
                    if !ref_at.iter().any(|r| r.0 == ai && r.1 == pi && r.2 == *view) {
                        ref_at.push((ai, pi, view.clone(), f.span));
                    }
                } else if let Some(view) = &f.reference {
                    c.err(
                        "E0524",
                        f.span,
                        format!(
                            "`ui=\"reference {view}\"` sends an `id`, but parameter `{}` of action `{}` is not `id`",
                            p.name, action.name
                        ),
                        format!(
                            "declare `{} id` (or `{} id = null` when the choice may stay empty): the field sends the `id` of the row it found",
                            p.name, p.name
                        ),
                    );
                }
            }
        }
    }
    for (ai, pi, sp) in &multi_at {
        if let Some((_, _, other)) = plain.iter().find(|x| x.0 == *ai && x.1 == *pi) {
            let a = actions[*ai].as_ref().map_or("", |a| a.name.as_str());
            let p = actions[*ai].as_ref().map_or("", |a| a.params[*pi].name.as_str());
            c.err(
                "E0507",
                *sp,
                format!(
                    "parameter `{p}` of action `{a}` is a `<select multiple>` here and another field at line {}",
                    other.line
                ),
                "a `json` parameter fed by a multiple choice receives a list from every form: give the other form a `<select multiple>` too, or its own parameter",
            );
        } else if !out.multi.contains(&(*ai, *pi)) {
            out.multi.push((*ai, *pi));
        }
    }
    for name in &names {
        let (t, _) = &templates[*name];
        for (view, sp) in &t.references {
            if let Some(i) = reference_view(c, view, *sp, views, g)
                && !out.references.contains(&i)
            {
                out.references.push(i);
            }
        }
    }
    // G1 : l'action relit la vue pour l'`id` reçu.
    for (ai, pi, view, sp) in &ref_at {
        let ok = views
            .iter()
            .position(|v| v.as_ref().is_some_and(|v| v.name == *view))
            .is_some_and(|i| out.references.contains(&i));
        let Some(action) = actions[*ai].as_ref() else { continue };
        let (Some(vd), Some(ad)) = (
            g.views.iter().find(|v| v.name.name == *view),
            g.actions.iter().find(|a| a.name.name == action.name),
        ) else {
            continue;
        };
        if !ok {
            continue;
        }
        let p = &action.params[*pi].name;
        if let Some((why, fix)) = unguarded(g, vd, ad, p) {
            c.err(
                "E0524",
                *sp,
                format!(
                    "action `{}` receives `{p}` from `ui=\"reference {view}\"` but {why}",
                    action.name
                ),
                fix,
            );
        }
    }
    out
}

/// La vue d'une référence, si elle a la forme attendue.
fn reference_view(
    c: &mut Compiler,
    name: &str,
    sp: lingot_syntax::Span,
    views: &[Option<View>],
    g: &Guard,
) -> Option<usize> {
    let Some(i) = views.iter().position(|v| v.as_ref().is_some_and(|v| v.name == name)) else {
        // Une vue qui ne s'analyse pas : rien à dire de plus.
        if views.iter().any(|v| v.is_none()) {
            return None;
        }
        let near = lingot_ui::components::closest(name, views.iter().flatten().map(|v| v.name.as_str()));
        c.err(
            "E0524",
            sp,
            format!("`ui=\"reference {name}\"` names no view"),
            match near {
                Some(n) => format!("did you mean `{n}`? the field searches with a view like `{SEARCH_VIEW}`"),
                None => format!("declare the search view: `{SEARCH_VIEW}`"),
            },
        );
        return None;
    };
    let v = views[i].as_ref()?;
    let searches = v
        .query
        .steps
        .iter()
        .any(|s| matches!(&s.access, Access::Search { geo: None, .. }));
    let label = |k: usize, want: &str, ty: ColType| {
        v.out
            .get(k)
            .is_some_and(|f| f.name == want && f.object.is_none() && f.ty == Ty::Scalar(ty))
    };
    let fault = if v.policy == Policy::Operator {
        Some("is `operator`: a visitor's page cannot call it".to_string())
    } else if v.params.len() != 1 || v.params[0].ty != ColType::Text {
        Some("must take exactly one parameter, the `text` typed in the field".to_string())
    } else if !searches {
        Some("does not search: its `where` has no `matches(..., :q)`".to_string())
    } else if v.out.len() != 2 || !label(0, "id", ColType::Id) || !label(1, "label", ColType::Text) {
        Some("must select two columns, `id` (the row sent) then a `text` named `label` (shown)".to_string())
    } else if v.query.page.is_some() || v.returns_one || v.query.limit.is_none_or(|n| n > REFERENCE_MAX_ROWS) {
        Some(format!(
            "must end with `limit n`, {REFERENCE_MAX_ROWS} at most: the field lists the first matches"
        ))
    } else {
        None
    };
    // Rapport n° 58, m4 : un libellé `null` laisserait une ligne trouvée
    // sans texte à montrer.
    // Rapport n° 68 (M3) : sauf le résultat d'une fonction d'extension. Il
    // peut être `null` (un argument `null`, une fonction qui ne rend rien),
    // et aucune forme ne le garantit (`coalesce` autour d'un appel est
    // E0553) : le serveur ne liste pas une ligne sans libellé.
    let called = matches!(v.query.project.get(1), Some(crate::ir::CExpr::Ext(..)));
    if fault.is_none()
        && !called
        && let Some(vd) = g.views.iter().find(|x| x.name.name == name)
        && let Some(item) = vd.select.items.get(1)
        && !label_not_null(&c.schema, &vd.select, &item.expr)
    {
        let text = report::fmt_expr(&item.expr);
        c.err(
            "E0524",
            sp,
            format!("the label of the view `{name}` of a `ui=\"reference\"` may be `null`: a row found would have no text to show"),
            format!("write `coalesce({text}, <a column that is never null>) as label`, or select a `not null` column"),
        );
        return None;
    }
    match fault {
        Some(why) => {
            c.err(
                "E0524",
                sp,
                format!("the view `{name}` of a `ui=\"reference\"` {why}"),
                format!("write it like `{SEARCH_VIEW}`"),
            );
            None
        }
        None => Some(i),
    }
}

/// Rapport n° 58, G1 : l'`id` qu'une référence envoie est forgeable. Une
/// action qui le reçoit doit prouver que la ligne est de celles que la vue
/// de la référence laisse lire à l'appelant. Forme exigée, la plus stricte :
/// une instruction `check` dont un terme de premier niveau est
/// `exists (select ... from <les tables de la vue> where <x>.id = :p and
/// <chaque condition de portée de la vue>)`, ou `:p is null or exists
/// (...)`. Les tables et les jointures sont celles de la vue, dans le même
/// ordre et avec les mêmes conditions de jointure ; les conditions de
/// portée sont les termes de premier niveau du `where` de la vue qui ne
/// lisent pas son paramètre (la recherche) ; les alias peuvent différer.
/// La règle de la vue vaut aussi : `authenticated` interdit une action
/// `public` ; une règle écrite doit se retrouver, terme pour terme, dans la
/// règle de l'action ou dans un `check`. Une action `operator` en est
/// dispensée, comme d'E0409.
///
/// Limite : la preuve est syntaxique. Une règle d'action qui contrôle
/// l'`id` par un prédicat (`owns_client(:client_id)`) n'est pas reconnue ;
/// le `check` reste exigé.
pub struct Guard<'a> {
    pub views: &'a [&'a ast::ViewDecl],
    pub actions: &'a [&'a ast::ActionDecl],
    pub policies: &'a [&'a ast::PolicyDecl],
}

impl Guard<'_> {
    fn policy(&self, name: &str) -> Option<&ast::PolicyRule> {
        self.policies.iter().find(|p| p.target.name == name).map(|p| &p.rule)
    }
}

/// Termes de premier niveau d'une conjonction.
fn conjuncts(e: &Expr) -> Vec<&Expr> {
    match &e.kind {
        ExprKind::And(a, b) => {
            let mut v = conjuncts(a);
            v.extend(conjuncts(b));
            v
        }
        _ => vec![e],
    }
}

/// Vrai si `e`, ou une de ses sous-expressions (sous-requêtes comprises),
/// vérifie `f`.
fn any_ast(e: &Expr, f: &dyn Fn(&Expr) -> bool) -> bool {
    if f(e) {
        return true;
    }
    let sel = |s: &Select| {
        s.items.iter().any(|i| any_ast(&i.expr, f))
            || s.series.iter().flatten().any(|x| any_ast(x, f))
            || s.joins.iter().any(|j| any_ast(&j.on, f))
            || s.where_.as_ref().is_some_and(|w| any_ast(w, f))
            || s.group_by.iter().any(|x| any_ast(x, f))
            || s.order_by.iter().any(|o| any_ast(&o.expr, f))
    };
    match &e.kind {
        ExprKind::Call { args, filter, .. } => {
            args.iter().any(|a| any_ast(a, f)) || filter.as_ref().is_some_and(|x| any_ast(x, f))
        }
        ExprKind::Not(a) | ExprKind::Neg(a) => any_ast(a, f),
        ExprKind::And(a, b)
        | ExprKind::Or(a, b)
        | ExprKind::Cmp(_, a, b)
        | ExprKind::Arith(_, a, b)
        | ExprKind::Concat(a, b) => any_ast(a, f) || any_ast(b, f),
        ExprKind::Extract { expr, .. } | ExprKind::IsNull { expr, .. } | ExprKind::IsAbsent { expr, .. } => {
            any_ast(expr, f)
        }
        ExprKind::Between(a, b, c) => any_ast(a, f) || any_ast(b, f) || any_ast(c, f),
        ExprKind::InList(a, xs) => any_ast(a, f) || xs.iter().any(|x| any_ast(x, f)),
        ExprKind::Exists { select, .. } | ExprKind::Array(select) | ExprKind::Scalar(select) => sel(select),
        ExprKind::Case { whens, els } => {
            whens.iter().any(|(c, v)| any_ast(c, f) || any_ast(v, f)) || els.as_ref().is_some_and(|x| any_ast(x, f))
        }
        _ => false,
    }
}

fn reads_param(e: &Expr) -> bool {
    any_ast(e, &|x| matches!(x.kind, ExprKind::Param(_)))
}

/// Renomme les alias d'une expression d'après leur rang : `_<profondeur>_<rang>`,
/// pour comparer deux requêtes écrites avec des alias différents. Une colonne
/// sans alias prend celui de la seule table de sa requête.
fn rename(e: &mut Expr, scope: &mut Vec<Vec<String>>) {
    let canon = |scope: &[Vec<String>], t: &str| {
        scope
            .iter()
            .enumerate()
            .rev()
            .find_map(|(d, xs)| xs.iter().position(|x| x == t).map(|p| format!("_{d}_{p}")))
    };
    match &mut e.kind {
        ExprKind::Column { table, .. } => match table {
            Some(t) => {
                if let Some(n) = canon(scope, t) {
                    *t = n;
                }
            }
            None => {
                if let Some(last) = scope.last()
                    && last.len() == 1
                {
                    *table = Some(format!("_{}_0", scope.len() - 1));
                }
            }
        },
        ExprKind::Call { args, filter, .. } => {
            for a in args {
                rename(a, scope);
            }
            if let Some(x) = filter {
                rename(x, scope);
            }
        }
        ExprKind::Not(a) | ExprKind::Neg(a) => rename(a, scope),
        ExprKind::And(a, b)
        | ExprKind::Or(a, b)
        | ExprKind::Cmp(_, a, b)
        | ExprKind::Arith(_, a, b)
        | ExprKind::Concat(a, b) => {
            rename(a, scope);
            rename(b, scope);
        }
        ExprKind::Extract { expr, .. } | ExprKind::IsNull { expr, .. } | ExprKind::IsAbsent { expr, .. } => {
            rename(expr, scope)
        }
        ExprKind::Between(a, b, c) => {
            rename(a, scope);
            rename(b, scope);
            rename(c, scope);
        }
        ExprKind::InList(a, xs) => {
            rename(a, scope);
            for x in xs {
                rename(x, scope);
            }
        }
        ExprKind::Exists { select, .. } | ExprKind::Array(select) | ExprKind::Scalar(select) => {
            rename_select(select, scope)
        }
        ExprKind::Case { whens, els } => {
            for (c, v) in whens {
                rename(c, scope);
                rename(v, scope);
            }
            if let Some(x) = els {
                rename(x, scope);
            }
        }
        _ => {}
    }
}

fn rename_select(s: &mut Select, scope: &mut Vec<Vec<String>>) {
    let aliases: Vec<String> = std::iter::once(s.from.alias.name.clone())
        .chain(s.joins.iter().map(|j| j.table.alias.name.clone()))
        .collect();
    let d = scope.len();
    scope.push(aliases);
    s.from.alias.name = format!("_{d}_0");
    for (k, j) in s.joins.iter_mut().enumerate() {
        j.table.alias.name = format!("_{d}_{}", k + 1);
        rename(&mut j.on, scope);
    }
    for x in s.series.iter_mut().flatten() {
        rename(x, scope);
    }
    if let Some(w) = &mut s.where_ {
        rename(w, scope);
    }
    for i in &mut s.items {
        rename(&mut i.expr, scope);
    }
    scope.pop();
}

/// Texte d'une expression d'une requête de tête dont les alias sont
/// `aliases`, alias renommés par rang.
fn canon(e: &Expr, aliases: &[String]) -> String {
    let mut e = e.clone();
    rename(&mut e, &mut vec![aliases.to_vec()]);
    report::fmt_expr(&e)
}

fn aliases_of(s: &Select) -> Vec<String> {
    std::iter::once(s.from.alias.name.clone())
        .chain(s.joins.iter().map(|j| j.table.alias.name.clone()))
        .collect()
}

/// Les tables et jointures d'une requête, alias renommés.
fn shape(s: &Select) -> (String, Vec<(bool, String, String)>) {
    let al = aliases_of(s);
    (
        s.from.table.name.clone(),
        s.joins
            .iter()
            .map(|j| (j.left, j.table.table.name.clone(), canon(&j.on, &al)))
            .collect(),
    )
}

/// Ce que la vue d'une référence exige de l'action : sa forme, son rang
/// de la table qui donne `id`, ses conditions de portée, les termes de sa
/// règle (et de ses `check` sans paramètre).
struct Scope {
    shape: (String, Vec<(bool, String, String)>),
    id_at: usize,
    conds: Vec<String>,
    /// Texte source des conditions de portée, pour la correction.
    conds_text: Vec<String>,
    rule: Vec<String>,
    rule_text: Vec<String>,
    authenticated: bool,
}

fn view_scope(v: &ast::ViewDecl, rule: Option<&ast::PolicyRule>) -> Scope {
    let s = &v.select;
    let al = aliases_of(s);
    let id_at = match s.items.first().map(|i| &i.expr.kind) {
        Some(ExprKind::Column { table: Some(t), .. }) => al.iter().position(|a| a == t).unwrap_or(0),
        _ => 0,
    };
    let scoped: Vec<&Expr> = s
        .where_
        .as_ref()
        .map(conjuncts)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| !reads_param(e))
        .collect();
    let mut rule_terms: Vec<&Expr> = Vec::new();
    let mut authenticated = false;
    match rule {
        Some(ast::PolicyRule::Expr(e)) => {
            authenticated = true;
            rule_terms.extend(conjuncts(e).into_iter().filter(|e| !reads_param(e)));
        }
        Some(ast::PolicyRule::Authenticated) => authenticated = true,
        _ => {}
    }
    rule_terms.extend(v.checks.iter().map(|c| &c.cond).filter(|e| !reads_param(e)));
    Scope {
        shape: shape(s),
        id_at,
        conds: scoped.iter().map(|e| canon(e, &al)).collect(),
        conds_text: scoped.iter().map(|e| report::fmt_expr(e)).collect(),
        rule: rule_terms.iter().map(|e| canon(e, &[])).collect(),
        rule_text: rule_terms.iter().map(|e| report::fmt_expr(e)).collect(),
        authenticated,
    }
}

/// Vrai si `sel` relit la vue pour la ligne `:p` : mêmes tables, mêmes
/// jointures, `<table de id>.id = :p` et chaque condition de portée.
fn rereads(sel: &Select, scope: &Scope, p: &str) -> bool {
    if sel.series.is_some() || shape(sel) != scope.shape {
        return false;
    }
    let al = aliases_of(sel);
    let terms: Vec<String> = sel
        .where_
        .as_ref()
        .map(conjuncts)
        .unwrap_or_default()
        .into_iter()
        .map(|e| canon(e, &al))
        .collect();
    let id = format!("_0_{}.id", scope.id_at);
    let eq = [format!("{id} = :{p}"), format!(":{p} = {id}")];
    terms.iter().any(|t| eq.contains(t)) && scope.conds.iter().all(|c| terms.contains(c))
}

/// Le `exists` non nié d'un terme de `check` : `exists (...)`, ou
/// `:p is null or exists (...)` (dans un sens ou dans l'autre).
fn exists_of<'e>(e: &'e Expr, p: &str) -> Option<&'e Select> {
    let null_p = |x: &Expr| matches!(&x.kind, ExprKind::IsNull { expr, negated: false } if matches!(&expr.kind, ExprKind::Param(n) if n == p));
    match &e.kind {
        ExprKind::Exists { select, negated: false } => Some(select),
        ExprKind::Or(a, b) if null_p(a) => match &b.kind {
            ExprKind::Exists { select, negated: false } => Some(select),
            _ => None,
        },
        ExprKind::Or(a, b) if null_p(b) => match &a.kind {
            ExprKind::Exists { select, negated: false } => Some(select),
            _ => None,
        },
        _ => None,
    }
}

/// Pourquoi l'action `a` ne prouve pas que `:p`, reçu de la référence de
/// `v`, nomme une ligne que la vue laisse lire ; `None` si elle le prouve.
/// La correction proposée est rendue avec la raison.
fn unguarded(g: &Guard, v: &ast::ViewDecl, a: &ast::ActionDecl, p: &str) -> Option<(String, String)> {
    let a_rule = g.policy(&a.name.name);
    if matches!(a_rule, Some(ast::PolicyRule::Operator)) {
        return None;
    }
    let scope = view_scope(v, g.policy(&v.name.name));
    let checks: Vec<&Expr> = a
        .body
        .iter()
        .filter_map(|st| match st {
            ast::Stmt::Check { cond, .. } => Some(cond),
            _ => None,
        })
        .flat_map(conjuncts)
        .collect();
    let found = checks
        .iter()
        .filter_map(|e| exists_of(e, p))
        .any(|sel| rereads(sel, &scope, p));
    let mut terms: Vec<String> = checks.iter().map(|e| canon(e, &[])).collect();
    if let Some(ast::PolicyRule::Expr(e)) = a_rule {
        terms.extend(conjuncts(e).into_iter().map(|e| canon(e, &[])));
    }
    let missing_rule: Vec<&String> = scope
        .rule
        .iter()
        .zip(&scope.rule_text)
        .filter(|(r, _)| !terms.contains(r))
        .map(|(_, t)| t)
        .collect();
    let public = matches!(a_rule, Some(ast::PolicyRule::Public));
    if found && missing_rule.is_empty() && !(scope.authenticated && public) {
        return None;
    }
    // La correction : la vue relue pour la ligne reçue.
    let s = &v.select;
    let al = aliases_of(s);
    let mut from = format!("{} {}", s.from.table.name, s.from.alias.name);
    for j in &s.joins {
        from.push_str(&format!(
            " {}join {} {} on {}",
            if j.left { "left " } else { "" },
            j.table.table.name,
            j.table.alias.name,
            report::fmt_expr(&j.on)
        ));
    }
    let mut conds = vec![format!("{}.id = :{p}", al[scope.id_at])];
    conds.extend(scope.conds_text.iter().cloned());
    let optional = a
        .params
        .iter()
        .any(|x| x.name.name == p && x.default.as_ref().is_some_and(|d| matches!(d.kind, ExprKind::Null)));
    let exists = format!("exists (select 1 from {from} where {})", conds.join(" and "));
    let exists = if optional {
        format!("(:{p} is null or {exists})")
    } else {
        exists
    };
    let mut cond: Vec<String> = missing_rule.iter().map(|t| t.to_string()).collect();
    cond.push(exists);
    let mut fix = format!(
        "add to the action, before the write: `check {} else 'not_found';`: the row is one the view `{}` lets this user read",
        cond.join(" and "),
        v.name.name
    );
    if scope.authenticated && public {
        fix.push_str(&format!(
            "; the view is not `public`: write `policy {}: authenticated;`",
            a.name.name
        ));
    }
    let why = if !found {
        "never checks that the row it names is one the view lets the user read: a forged `id` would name any row"
            .to_string()
    } else if scope.authenticated && public {
        "is `public` while the view is not: an anonymous visitor could name a row".to_string()
    } else {
        "checks the row but not the view's rule".to_string()
    };
    Some((why, fix))
}

/// Libellé d'une référence jamais `null` : une colonne `not null` d'une
/// table qui n'est pas jointe par `left join`, un littéral, une
/// concaténation de tels termes, ou un `coalesce` dont un terme l'est.
fn label_not_null(schema: &lingot_store::schema::Schema, s: &Select, e: &Expr) -> bool {
    let table_of = |alias: Option<&str>| -> Option<(usize, bool)> {
        let (name, left) = match alias {
            Some(a) if s.from.alias.name == a => (s.from.table.name.as_str(), false),
            Some(a) => {
                let j = s.joins.iter().find(|j| j.table.alias.name == a)?;
                (j.table.table.name.as_str(), j.left)
            }
            None if s.joins.is_empty() => (s.from.table.name.as_str(), false),
            None => return None,
        };
        schema.table(name).map(|t| (t, left))
    };
    match &e.kind {
        ExprKind::Str(_) | ExprKind::Int(_) | ExprKind::Dec(..) | ExprKind::Bool(_) => true,
        ExprKind::Column { table, name } => table_of(table.as_deref()).is_some_and(|(t, left)| {
            !left
                && schema.tables[t]
                    .col(name)
                    .is_some_and(|k| schema.tables[t].cols[k].not_null || k == 0)
        }),
        ExprKind::Concat(a, b) => label_not_null(schema, s, a) && label_not_null(schema, s, b),
        ExprKind::Call { name, args, .. } if name == "coalesce" => args.iter().any(|a| label_not_null(schema, s, a)),
        ExprKind::Call { name, args, .. } if matches!(name.as_str(), "lower" | "upper" | "trim" | "unaccent") => {
            args.iter().all(|a| label_not_null(schema, s, a))
        }
        _ => false,
    }
}

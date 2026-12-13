//! Historique par ligne (8 décembre 2026) : `table t (...) with history;`.
//!
//! Lingot ajoute, dans la transaction de chaque écriture d'une ligne de `t`
//! (insertion, modification, suppression, cascade et `set null` compris), une
//! entrée à la table `history(t)` : `id` de l'entrée, `row_id`, `at`,
//! `author`, `action`, `kind`, puis les colonnes de `t` (valeurs après
//! l'écriture, avant pour `delete` ; un fichier n'y laisse que son nom, sa
//! taille et son type). Le stockage est dans `lingot_store::rows`.
//!
//! La lecture est la seule chose que la source fait d'un historique, et elle
//! est étroite :
//!
//! - `history(t)` n'est que la première table d'une vue (`compile::select`,
//!   E0224) : ni jointure, ni sous-requête, ni règle, ni action ;
//! - la vue l'atteint par `h.row_id = :p`, `:p` paramètre de la vue : un
//!   index `(row_id, ...)` borne la lecture à l'histoire d'une ligne
//!   (`shape`) ; pas de parcours, même pour l'opérateur ;
//! - sa règle contrôle `:p` pour le domaine `t`, au sens du contrôle des
//!   écritures (`writes::policy_controls`, colonnes de confiance comprises) :
//!   qui lit l'histoire d'une ligne a le droit de désigner cette ligne
//!   (`rule`). Une règle `operator` en est dispensée ; `public` et
//!   `authenticated` ne contrôlent rien ;
//! - aucune colonne `file` de l'historique ne se projette nue : il n'a pas
//!   de contenu à télécharger.
//!
//! Et l'écriture ne garde jamais un secret : `auth_user` n'a pas
//! d'historique (elle ne se déclare pas), et une table dont une action écrit
//! une valeur tirée de `random_token()` ne peut pas en avoir (`tokens`).

use crate::authority::Trust;
use crate::compile::visit_expr;
use crate::ir::*;
use crate::writes::{owner_col, policy_controls, top_eqs};
use lingot_store::schema::{HISTORY_COLS, history_base};
use lingot_store::{ColType, Schema};
use lingot_syntax::diag::Span;

/// Colonne `row_id` d'une table d'historique.
const ROW_ID: usize = 1;

/// La table dont `table` est l'historique.
pub(crate) fn base_of(schema: &Schema, table: usize) -> Option<usize> {
    schema.table(history_base(&schema.tables[table].name)?)
}

/// Le paramètre `:p` de `h.row_id = :p` qui borne la lecture de la première
/// table de `q`, si cette table est un historique. `Some((base, None))` :
/// historique lu sans cette égalité.
pub(crate) fn row_param(schema: &Schema, q: &Query, nparams: usize) -> Option<(usize, Option<usize>)> {
    let step = q.steps.first()?;
    let base = base_of(schema, step.table)?;
    // Une égalité de premier niveau : l'accès par index, ou un filtre de la
    // conjonction (`h.row_id = :id and h.id = :e` lit l'entrée par sa clé,
    // puis la garde si elle est de cette ligne).
    let p = top_eqs(q).iter().find_map(|e| match e.rhs {
        CExpr::Param(p) if e.slot == step.slot && e.col == ROW_ID && *p < nparams => Some(*p),
        _ => None,
    });
    Some((base, p))
}

/// Forme d'une vue qui lit un historique : `h.row_id = :p`, aucune colonne
/// `file` nue. Rend le message et la correction d'E0224.
pub(crate) fn shape(
    schema: &Schema,
    view: &str,
    q: &Query,
    cols: &[(Option<ColType>, bool)],
    nparams: usize,
) -> Option<(String, String)> {
    let (base, p) = row_param(schema, q, nparams)?;
    let bn = &schema.tables[base].name;
    if p.is_none() {
        return Some((
            format!(
                "view `{view}` reads `history({bn})` without `h.row_id = :<parameter>`: a history is read one row at a time, never whole"
            ),
            format!(
                "give the view the row as a parameter and bound the history by it: `view {view}(id id) as select h.at, h.author, h.kind from history({bn}) h where h.row_id = :id order by h.id desc page 20;`, its policy controlling `:id` for `{bn}`"
            ),
        ));
    }
    if cols.iter().any(|c| c.0 == Some(ColType::File)) {
        return Some((
            format!("view `{view}` projects a `file` column of `history({bn})`: the history keeps a file's name, size and type, not its content"),
            "project `file_name(h.<column>)`, `file_size(h.<column>)` or `file_type(h.<column>)`; download the current file from the table itself".to_string(),
        ));
    }
    None
}

/// La règle d'une vue d'historique contrôle-t-elle la ligne lue ? Rend le
/// message et la correction d'E0224 sinon.
pub(crate) fn rule(schema: &Schema, view: &View, trust: &Trust) -> Option<(String, String)> {
    let (base, Some(p)) = row_param(schema, &view.query, view.params.len())? else {
        return None;
    };
    if matches!(view.policy, Policy::Operator) {
        return None;
    }
    if policy_controls(schema, &view.policy, p, trust)
        .iter()
        .any(|c| c.covers(base))
    {
        return None;
    }
    let bn = &schema.tables[base].name;
    let pn = &view.params[p].name;
    let example = match owner_col(schema, base) {
        Some(owner) => format!("exists (select 1 from {bn} x where x.id = :{pn} and x.{owner} = session.user_id)"),
        None => format!(
            "exists (select 1 from {bn} x join <members> m on m.<container> = x.<container> where x.id = :{pn} and m.user_id = session.user_id)"
        ),
    };
    Some((
        format!(
            "the policy of view `{}` (`{}`) does not control `:{pn}` for `{bn}`: any caller it admits could read the history of any row of `{bn}`",
            view.name, view.policy_text
        ),
        format!(
            "write a policy that ties the row to the caller, the same as an action that updates it: `policy {}: {example};` (or a predicate of yours that does); a deleted row's history is then read by no one",
            view.name
        ),
    ))
}

/// Tables à historique dont une action écrit une valeur tirée de
/// `random_token()` : (table, action, colonne). L'historique garderait le
/// jeton après son usage.
pub(crate) fn tokens(schema: &Schema, actions: &[Option<Action>]) -> Vec<(usize, String, String, String)> {
    let mut out = Vec::new();
    for a in actions.iter().flatten() {
        let mut tainted: Vec<(usize, String)> = Vec::new();
        for st in &a.stmts {
            // La source de la valeur : `random_token()` ou `random_code(n)`.
            let hit = |e: &CExpr, t: &[(usize, String)]| {
                let mut found: Option<String> = None;
                visit_expr(e, &mut |x| {
                    if let (None, CExpr::Param(i)) = (&found, x) {
                        found = t.iter().find(|(p, _)| p == i).map(|(_, s)| s.clone());
                    }
                });
                found
            };
            match st {
                CStmt::LetToken { param } => tainted.push((*param, "random_token()".to_string())),
                CStmt::LetCode { param, digits } => tainted.push((*param, format!("random_code({digits})"))),
                CStmt::Let { param, expr } => {
                    if let Some(s) = hit(expr, &tainted) {
                        tainted.push((*param, s));
                    }
                }
                CStmt::InsertValues {
                    table, values, upsert, ..
                } if schema.tables[*table].history.is_some() => {
                    for (c, v) in values.iter().enumerate() {
                        if let InsertValue::Expr(e) = v
                            && let Some(s) = hit(e, &tainted)
                        {
                            out.push((*table, a.name.clone(), schema.tables[*table].cols[c].name.clone(), s));
                        }
                    }
                    for (c, e) in upsert.iter().flat_map(|u| &u.sets) {
                        if let Some(s) = hit(e, &tainted) {
                            out.push((*table, a.name.clone(), schema.tables[*table].cols[*c].name.clone(), s));
                        }
                    }
                }
                CStmt::InsertSelect {
                    table,
                    cols,
                    query,
                    upsert,
                    ..
                } if schema.tables[*table].history.is_some() => {
                    for (e, c) in query.project.iter().zip(cols) {
                        if let Some(s) = hit(e, &tainted) {
                            out.push((*table, a.name.clone(), schema.tables[*table].cols[*c].name.clone(), s));
                        }
                    }
                    for (c, e) in upsert.iter().flat_map(|u| &u.sets) {
                        if let Some(s) = hit(e, &tainted) {
                            out.push((*table, a.name.clone(), schema.tables[*table].cols[*c].name.clone(), s));
                        }
                    }
                }
                CStmt::Update { table, sets, .. } if schema.tables[*table].history.is_some() => {
                    for (c, e) in sets {
                        if let Some(s) = hit(e, &tainted) {
                            out.push((*table, a.name.clone(), schema.tables[*table].cols[*c].name.clone(), s));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out.dedup();
    out
}

/// Colonnes d'une table qui prennent un nom propre à son historique.
pub(crate) fn clashes(schema: &Schema, table: usize) -> Vec<&str> {
    schema.tables[table]
        .cols
        .iter()
        .skip(1)
        .map(|c| c.name.as_str())
        .filter(|n| HISTORY_COLS.contains(n))
        .collect()
}

/// Rétention la plus longue : cent ans. Au-delà, `keep` ne borne plus rien
/// d'utile ; sans `keep`, l'historique garde tout.
pub(crate) const KEEP_MAX_DAYS: u32 = 36_500;

/// `with history keep <n> <unité>` (8 décembre 2026) : la rétention en jours,
/// ou le refus (position, message, correction) sous E0224. Seule l'unité
/// `days` (ou `day`) est admise : un âge en jours se compare à la colonne
/// `at` d'une entrée, sans rien tenir de plus à chaque écriture.
pub(crate) fn keep_days(table: &str, k: &lingot_syntax::ast::HistoryKeep) -> Result<u32, (Span, String, String)> {
    let n: Option<u64> = k.count.parse().ok();
    let unit = k.unit.name.as_str();
    // (jours par unité, unités par jour)
    let per_day: Option<(u64, u64)> = match unit {
        "day" | "days" => None,
        "week" | "weeks" => Some((7, 1)),
        "month" | "months" => Some((30, 1)),
        "year" | "years" => Some((365, 1)),
        "hour" | "hours" => Some((1, 24)),
        "minute" | "minutes" => Some((1, 1_440)),
        "second" | "seconds" => Some((1, 86_400)),
        "version" | "versions" | "entry" | "entries" | "row" | "rows" => {
            return Err((
                k.unit.span,
                format!(
                    "a history is kept by age, not by a number of `{unit}`: counting the entries of each row would cost an index read on every write of `{table}`"
                ),
                format!("keep the entries for a number of days: `table {table} (...) with history keep 90 days;`"),
            ));
        }
        _ => {
            return Err((
                k.unit.span,
                format!("unknown unit `{unit}` for the retention of the history of `{table}`"),
                format!(
                    "count the retention in days: `table {table} (...) with history keep {} days;`",
                    k.count
                ),
            ));
        }
    };
    if let Some((days, per)) = per_day {
        let n = match n {
            Some(n) if n > 0 => n.saturating_mul(days).div_ceil(per).max(1),
            _ => 90,
        };
        return Err((
            k.unit.span,
            format!("the retention of a history is counted in days, not in `{unit}`"),
            format!("write it in days: `table {table} (...) with history keep {n} days;`"),
        ));
    }
    match n {
        Some(0) => Err((
            k.span,
            format!(
                "the history of `{table}` would be kept 0 days: every entry would be removed as soon as it is written"
            ),
            format!(
                "keep at least 1 day (`with history keep 1 day`), or remove `with history` from `table {table}` if it needs no history"
            ),
        )),
        Some(n) if n <= u64::from(KEEP_MAX_DAYS) => Ok(n as u32),
        _ => Err((
            k.span,
            format!(
                "the history of `{table}` would be kept {} days, more than the limit of {KEEP_MAX_DAYS} days (100 years)",
                k.count
            ),
            format!(
                "write at most `keep {KEEP_MAX_DAYS} days`, or remove `keep` to keep every entry: `table {table} (...) with history;`"
            ),
        )),
    }
}

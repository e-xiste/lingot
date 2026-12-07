//! Ingestion d'un flux (`insert ... select ... from json_each(...)`) : ce
//! qu'un élément du flux a le droit de désigner (E0409), et le domaine d'une
//! clé écrite (E0205).
//!
//! **Promesse.** Hors `operator`, une ingestion ne rattache rien à une ligne
//! d'autrui et ne lit rien d'une ligne d'autrui. Chaque table lue par la
//! requête d'un `insert ... select` mené par `json_each`, qu'elle soit jointe
//! par `json_id`, par une colonne `unique` ou autrement, et chaque table lue
//! par une de ses sous-requêtes, doit être **à l'utilisateur par
//! elle-même** :
//!
//! - elle porte, au premier niveau des conditions (`where`, ou `on` d'une
//!   jointure interne), une égalité entre une de ses colonnes qui porte un
//!   compte (`references auth_user(id)`, ou `id` remplie par `default
//!   session.user_id`) et `session.user_id` ;
//! - ou un `exists (...)` non nié de premier niveau est corrélé sur sa
//!   propre clé (`m.list_id = x.id`, la colonne `m.list_id` référençant la
//!   table de `x`), et la table corrélée de cet `exists` porte elle-même
//!   `colonne = session.user_id` : une table d'appartenance.
//!
//! Plus stricte que le lien d'E0305 (`writes.rs`) : aucune chaîne de
//! jointures, aucune corrélation par une autre colonne que la clé. Une
//! chaîne passe par une colonne que l'utilisateur écrit lui-même (`insert`
//! n'est pas contrôlé) : `mine.parent = x.id`, où `mine` est la liste de
//! l'utilisateur et `parent` une clé qu'il a choisie, désignerait la liste
//! d'un autre (rapport n° 32, M2). Un paramètre que la règle contrôle ne lie
//! pas non plus.

use crate::compile::visit_query;
use crate::ir::*;
use crate::writes::{is_session_eq, owner_col, top_eqs, top_terms};
use lingot_store::schema::TABLE_AUTH_USER;

fn domain(schema: &Schema, table: usize, col: usize) -> Option<usize> {
    if col == 0 {
        Some(table)
    } else {
        schema.tables[table].cols[col].references.map(|r| r.0)
    }
}

/// Une table lue par une ingestion qui n'est pas à l'utilisateur.
pub struct Untied {
    pub slot: usize,
    pub table: usize,
    /// Lue par une sous-requête, pas jointe par la requête de l'ingestion.
    pub sub: bool,
}

/// Vrai si l'étape `slot` (table `table`) de `q` est à l'utilisateur par
/// elle-même, au sens de l'en-tête.
pub(crate) fn own_tied(schema: &Schema, q: &Query, slot: usize, table: usize) -> bool {
    let eqs = top_eqs(q);
    if eqs.iter().any(|e| e.slot == slot && is_session_eq(schema, e)) {
        return true;
    }
    top_terms(q).into_iter().any(|t| {
        let CExpr::Exists {
            query: sub,
            negated: false,
        } = t
        else {
            return false;
        };
        let sub_eqs = top_eqs(sub);
        sub_eqs.iter().any(|e| {
            matches!(*e.rhs, CExpr::Col { slot: s, col: 0 } if s == slot)
                && domain(schema, e.table, e.col) == Some(table)
                && sub_eqs.iter().any(|u| u.slot == e.slot && is_session_eq(schema, u))
        })
    })
}

/// Tables d'une ingestion `json_each` qui ne sont pas à l'utilisateur : vide
/// si la requête n'est pas menée par `json_each`. Une action `public` n'a
/// pas d'utilisateur : toutes ses tables le sont.
pub fn untied(schema: &Schema, q: &Query, public: bool) -> Vec<Untied> {
    if q.series.as_ref().is_none_or(|g| g.each.is_none()) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut check = |sub: &Query, nested: bool| {
        for s in &sub.steps {
            if public || !own_tied(schema, sub, s.slot, s.table) {
                out.push(Untied {
                    slot: s.slot,
                    table: s.table,
                    sub: nested,
                });
            }
        }
    };
    check(q, false);
    visit_query(q, &mut |e| {
        if let CExpr::Exists { query, .. } | CExpr::Array(query) | CExpr::Scalar(query) = e {
            check(query, true);
        }
    });
    out
}

/// Table d'appartenance de `table` : une autre table qui a une colonne vers
/// `table` et une colonne vers `auth_user`. (table, colonne vers `table`,
/// colonne de compte, colonne de rôle : la première énumération).
fn membership(schema: &Schema, table: usize) -> Option<(usize, usize, usize, Option<usize>)> {
    schema.tables.iter().enumerate().find_map(|(mi, m)| {
        if mi == table || mi == TABLE_AUTH_USER {
            return None;
        }
        let to = (1..m.cols.len()).find(|&c| m.cols[c].references.map(|r| r.0) == Some(table))?;
        let user = (1..m.cols.len()).find(|&c| m.cols[c].references.map(|r| r.0) == Some(TABLE_AUTH_USER))?;
        let role = (1..m.cols.len()).find(|&c| matches!(m.cols[c].ty, ColType::Enum(_)));
        Some((mi, to, user, role))
    })
}

/// Un alias libre : `base`, sinon `base2`, `base3`...
fn free_alias(base: &str, used: &[&str]) -> String {
    if !used.contains(&base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base}{n}"))
        .find(|a| !used.contains(&a.as_str()))
        .unwrap_or_default()
}

/// Ce qu'on sait d'une table refusée, pour écrire la correction d'E0409.
pub struct FixCtx<'a> {
    pub action: &'a str,
    pub table: usize,
    pub alias: &'a str,
    /// La requête qui lit la table a déjà un `where` : on ajoute par `and`.
    /// `None` : une sous-requête, dont on ne connaît pas la forme.
    pub has_where: Option<bool>,
    pub public: bool,
    /// Alias déjà employés par l'action.
    pub used: &'a [&'a str],
}

/// Condition qui lie `alias` à l'utilisateur, citée avec les vraies
/// colonnes de l'application ; `None` si la table n'a ni colonne de compte ni
/// table d'appartenance. Le second terme dit si une colonne de rôle existe.
pub fn tie(schema: &Schema, table: usize, alias: &str, used: &[&str]) -> Option<(String, bool)> {
    if let Some(o) = owner_col(schema, table) {
        return Some((format!("{alias}.{o} = session.user_id"), false));
    }
    let (mi, to, user, role) = membership(schema, table)?;
    let m = &schema.tables[mi];
    let first: String = m.name.chars().take(1).collect();
    let ma = free_alias(&first, used);
    let role_txt = role
        .and_then(|r| match m.cols[r].ty {
            ColType::Enum(e) => Some((r, e)),
            _ => None,
        })
        .map(|(r, e)| {
            let vals: Vec<String> = schema.enums[e as usize].1.iter().map(|v| format!("'{v}'")).collect();
            format!(" and {ma}.{} in ({})", m.cols[r].name, vals.join(", "))
        })
        .unwrap_or_default();
    Some((
        format!(
            "exists (select 1 from {} {ma} where {ma}.{} = {alias}.id and {ma}.{} = session.user_id{role_txt})",
            m.name, m.cols[to].name, m.cols[user].name
        ),
        role.is_some(),
    ))
}

/// Correction proposée d'E0409. Elle nomme l'alias fautif, cite les vraies
/// colonnes, et ne contient aucun emplacement à remplir.
pub fn fix(schema: &Schema, f: &FixCtx) -> String {
    let tn = &schema.tables[f.table].name;
    let a = f.alias;
    let start = if f.public {
        format!(
            "a `public` action has no user: write `policy {}: authenticated;` (or a rule), then ",
            f.action
        )
    } else {
        String::new()
    };
    let place = |cond: &str| match f.has_where {
        Some(true) => format!("add `and {cond}` to the `where`"),
        Some(false) => format!("add `where {cond}`"),
        None => format!(
            "add `{cond}` to the conditions of the subquery that reads `{a}` (`where`, or `and` after its `where`)"
        ),
    };
    let tie_txt = match tie(schema, f.table, a, f.used) {
        Some((cond, role)) if cond.starts_with("exists") => {
            let role_note = if role {
                "; membership alone says nothing of the right to write: keep in `in (...)` only the roles allowed to add rows"
            } else {
                "; membership alone says nothing of the right to write: if the members have a role, filter it in the same `exists`"
            };
            format!(
                "`{tn}` has no column that holds an account: tie `{a}` through its members, {}{role_note}",
                place(&cond)
            )
        }
        Some((cond, _)) => format!("keep only the user's rows of `{tn}` through `{a}`: {}", place(&cond)),
        None => format!(
            "`{tn}` has no column that holds an account and no table of members refers to it: give it one (`owner id not null references auth_user(id)`) and compare it to `session.user_id` through `{a}`, or add a table of members whose columns reference `{tn}(id)` and `auth_user(id)` and tie `{a}` by an `exists` on it"
        ),
    };
    format!(
        "{start}{tie_txt}. Only a condition on `{a}` itself counts: not a chain of joins, a column another row points to, or a parameter checked by the policy. An element naming another user's row then gives no row. A feed trusted to name any row is read by an `operator` action: `policy {}: operator;`",
        f.action
    )
}

/// Variables dont la ligne est connue : (variable, domaine). La clé d'une
/// ligne créée par `let x = insert ... returning <colonne>`, le compte créé
/// par `auth_signup` ou ouvert par `auth_login`, et la colonne lue par `let
/// x = select t.<colonne> ...`.
pub fn var_domains(schema: &Schema, stmts: &[CStmt]) -> Vec<(usize, usize)> {
    stmts
        .iter()
        .filter_map(|st| match st {
            CStmt::InsertValues {
                table,
                let_param: Some((param, col)),
                ..
            } => domain(schema, *table, *col).map(|d| (*param, d)),
            CStmt::Signup { param } | CStmt::Login { param } => Some((*param, TABLE_AUTH_USER)),
            CStmt::LetSelect { param, query } => match query.project.first() {
                Some(CExpr::Col { slot, col }) => query
                    .steps
                    .iter()
                    .find(|s| s.slot == *slot)
                    .and_then(|s| domain(schema, s.table, *col))
                    .map(|d| (*param, d)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// Correction proposée d'E0223 pour un `json_id` hors de sa seule place :
/// une ingestion écrite avec les vraies tables de l'application. `target` :
/// la table de l'`insert` en cours, s'il y en a un. L'instruction montrée
/// compile telle quelle quand chaque autre colonne obligatoire de la table
/// écrite est un texte, un nombre, un booléen, un `json` ou une énumération.
pub fn json_id_fix(schema: &Schema, target: Option<usize>) -> String {
    let rule = "an element whose row is absent or not the user's gives no row; a value, a `where`, a view, a `let` or an effect never takes `json_id`";
    // Une colonne `references P(id)`, P n'étant pas `auth_user` : celle de
    // la table écrite d'abord, puis la première de l'application, une table
    // liable à l'utilisateur de préférence.
    let fks = |t: usize| {
        (1..schema.tables[t].cols.len())
            .filter_map(move |c| match schema.tables[t].cols[c].references {
                Some((p, _)) if p != TABLE_AUTH_USER && p != t => Some((t, c, p)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let mut cands: Vec<(usize, usize, usize)> = target.map(fks).unwrap_or_default();
    if cands.is_empty() {
        cands = (0..schema.tables.len())
            .filter(|t| *t != TABLE_AUTH_USER)
            .flat_map(fks)
            .collect();
    }
    let pick = cands
        .iter()
        .find(|(_, _, p)| tie(schema, *p, "x", &[]).is_some())
        .or(cands.first());
    let Some(&(t, c, p)) = pick else {
        return format!(
            "read an `id` from a stream only to name an existing row of a table joined under `json_each`, as `x.id = json_id(e.value, '/key')` in the `on` of that join, then write `x.id`; {rule}"
        );
    };
    let tt = &schema.tables[t];
    let cn = &tt.cols[c].name;
    let mut cols = vec![cn.clone()];
    let mut vals = vec!["x.id".to_string()];
    for (i, col) in tt.cols.iter().enumerate().skip(1) {
        if i == c || !col.not_null || col.default != lingot_store::schema::DefaultKind::None {
            continue;
        }
        let v = match col.ty {
            ColType::Text => format!("coalesce(json_text(e.value, '/{}'), '')", col.name),
            ColType::Int => "e.index".to_string(),
            ColType::Bool => "false".to_string(),
            ColType::Json => "e.value".to_string(),
            ColType::Enum(en) => match schema.enums[en as usize].1.first() {
                Some(v) => format!("'{v}'"),
                None => continue,
            },
            _ => continue,
        };
        cols.push(col.name.clone());
        vals.push(v);
    }
    let (pn, tn) = (&schema.tables[p].name, &tt.name);
    let cond = match tie(schema, p, "x", &[]) {
        Some((cond, _)) => format!(" where {cond}"),
        None => String::new(),
    };
    let unowned = if cond.is_empty() {
        format!(" (`{pn}` cannot be tied to a user: such a feed is read by an `operator` action)")
    } else {
        String::new()
    };
    format!(
        "read an `id` from a stream only to name an existing row, by a join under `json_each`, and write that row's `id`: `insert into {tn} ({}) select {} from json_each(:doc, '/items') e join {pn} x on x.id = json_id(e.value, '/{cn}'){cond};`{unowned}; {rule}",
        cols.join(", "),
        vals.join(", ")
    )
}

/// Colonnes de l'étape comparées, au premier niveau de sa condition `on` ou
/// de son accès, à une lecture de l'élément courant d'un `json_each`.
pub(crate) fn element_cols(s: &Step) -> Vec<usize> {
    let reads_each = |e: &CExpr| {
        let mut found = false;
        crate::compile::visit_expr(e, &mut |x| found |= matches!(x, CExpr::EachValue(_)));
        found
    };
    let mut cols = Vec::new();
    match &s.access {
        Access::Point { id } if reads_each(id) => cols.push(0),
        Access::Range { eq, eq_cols, .. } => {
            for (e, c) in eq.iter().zip(eq_cols) {
                if reads_each(e) {
                    cols.push(*c);
                }
            }
        }
        _ => {}
    }
    for e in s.on.iter().chain(&s.post) {
        let mut parts = Vec::new();
        let mut stack = vec![e];
        while let Some(x) = stack.pop() {
            match x {
                CExpr::And(v) => stack.extend(v.iter()),
                other => parts.push(other),
            }
        }
        for t in parts {
            if let CExpr::Cmp(CmpOp::Eq, l, r) = t {
                for (x, y) in [(l, r), (r, l)] {
                    if let CExpr::Col { slot, col } = **x
                        && slot == s.slot
                        && reads_each(y)
                        && !cols.contains(&col)
                    {
                        cols.push(col);
                    }
                }
            }
        }
    }
    cols
}

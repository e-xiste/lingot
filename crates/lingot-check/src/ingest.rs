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
//! elle porte, au premier niveau des conditions (`where`, ou `on` d'une
//! jointure interne), une égalité entre une de ses colonnes qui porte un
//! compte (`references auth_user(id)`, ou `id` remplie par `default
//! session.user_id` ; `id` pour `auth_user`) et `session.user_id`.
//!
//! ou bien (tables d'autorité, 7 décembre 2026) un `exists` non nié de
//! premier niveau corrélé sur sa clé (`m.list_id = x.id`), sur une table dont
//! les colonnes de la corrélation et du compte sont de confiance
//! (`authority.rs`) : une table d'appartenance que seuls ceux qui contrôlent
//! la ligne remplissent.
//!
//! Plus stricte que le lien d'E0305 (`writes.rs`) : aucune chaîne de
//! jointures. Une chaîne passe par une colonne que
//! l'utilisateur écrit lui-même (`insert` n'est pas contrôlé) :
//! `mine.parent = x.id`, où `mine` est la liste de l'utilisateur et `parent`
//! une clé qu'il a choisie, désignerait la liste d'un autre (rapport n° 32,
//! M2). Un `exists` sur une « table d'appartenance » ne vaut pas mieux :
//! Lingot ne sait pas quelle table porte une autorité, et une table que
//! l'utilisateur remplit lui-même (des favoris, la table écrite) suffirait
//! (rapport n° 33, H1). Un paramètre que la règle contrôle ne lie pas non
//! plus. Une table partagée, sans colonne de compte, se lit sous `operator`
//! ou se déclare par `unscoped (t)` (`lib.rs`).

use crate::authority::Trust;
use crate::compile::visit_query;
use crate::ir::*;
use crate::writes::{is_session_eq, owner_col, tied_steps, top_eqs, unscoped_with};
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

/// Vrai si l'étape `slot` de `q` est à l'utilisateur par elle-même : elle
/// porte, au premier niveau, `colonne de compte = session.user_id`, ou un
/// `exists` la désigne par sa clé depuis une table d'autorité (colonnes de
/// confiance, `authority.rs`). Une table que l'utilisateur remplit lui-même
/// ne lie rien (rapport n° 33, H1).
pub(crate) fn own_tied(schema: &Schema, q: &Query, slot: usize, trust: &Trust) -> bool {
    let eqs = top_eqs(q);
    eqs.iter().any(|e| e.slot == slot && is_session_eq(schema, e))
        || tied_steps(schema, q, &eqs, trust, true).contains(&slot)
}

/// Retours de Notes v0.2 (28 décembre 2026) : l'étape `slot` désigne une
/// ligne par sa clé, ou par une référence de confiance, égalée au premier
/// niveau à un paramètre `:p` que la règle de l'action contrôle pour ce
/// domaine (forme (C) des écritures : `policy add_keywords:
/// can_edit_note(:note_id);` et `join notes n on n.id = :note_id`). La
/// ligne est celle que la règle a prouvée : le flux ne la choisit pas.
pub(crate) fn rule_tied(schema: &Schema, q: &Query, slot: usize, trust: &Trust, policy: &Policy) -> bool {
    top_eqs(q).iter().any(|e| {
        let (true, CExpr::Param(p)) = (e.slot == slot, e.rhs) else {
            return false;
        };
        let Some(d) = crate::writes::domain(schema, e.table, e.col) else {
            return false;
        };
        d != TABLE_AUTH_USER
            && (e.col == 0 || trust.holds(e.table, e.col))
            && crate::writes::policy_controls(schema, policy, *p, trust)
                .iter()
                .any(|c| c.covers(d))
    })
}

/// Tables d'une ingestion `json_each` qui ne sont pas à l'utilisateur : vide
/// si la requête n'est pas menée par `json_each`. Une action `public` n'a
/// pas d'utilisateur : toutes ses tables le sont.
pub fn untied(schema: &Schema, q: &Query, public: bool, trust: &Trust, policy: &Policy) -> Vec<Untied> {
    if q.series.as_ref().is_none_or(|g| g.each.is_none()) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut check = |sub: &Query, nested: bool| {
        for s in &sub.steps {
            if public || !(own_tied(schema, sub, s.slot, trust) || rule_tied(schema, sub, s.slot, trust, policy)) {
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

/// Ce qu'on sait d'une table refusée, pour écrire la correction d'E0409.
pub struct FixCtx<'a> {
    pub action: &'a str,
    pub table: usize,
    pub alias: &'a str,
    /// La requête qui lit la table a déjà un `where` : on ajoute par `and`.
    /// `None` : une sous-requête, dont on ne connaît pas la forme.
    pub has_where: Option<bool>,
    pub public: bool,
    /// Texte de la règle de l'action, sans dérogation.
    pub rule: &'a str,
    /// Tables déjà nommées par `unscoped (...)`.
    pub unscoped: &'a [usize],
}

/// Condition qui lie `alias` à l'utilisateur, citée avec les vraies
/// colonnes de l'application : sa colonne de compte, ou sa clé pour
/// `auth_user`. `None` si la table n'a pas de colonne de compte : aucune
/// autre table ne la lie (rapport n° 33, H1), une table de membres pas plus
/// qu'une autre.
pub fn tie(schema: &Schema, table: usize, alias: &str) -> Option<String> {
    if table == TABLE_AUTH_USER {
        return Some(format!("{alias}.id = session.user_id"));
    }
    owner_col(schema, table).map(|o| format!("{alias}.{o} = session.user_id"))
}

/// Les deux voies d'une table partagée, sans colonne de compte : un flux de
/// confiance (`operator`), ou la dérogation déclarée `unscoped (t)`.
pub fn shared_ways(schema: &Schema, action: &str, rule: &str, unscoped: &[usize], table: usize) -> String {
    let tn = &schema.tables[table].name;
    format!(
        "read the feed in an `operator` action if it is trusted to name any row (`policy {action}: operator;`), or, if the rows of `{tn}` are shared and any user may name them, say so: `policy {action}: {};` (listed first by `lingot access`, under `review first`): you then answer yourself for who may write there, Lingot checks nothing on `{tn}`",
        unscoped_with(schema, rule, unscoped, table)
    )
}

/// Correction proposée d'E0409. Elle nomme l'alias fautif, cite les vraies
/// colonnes, et ne contient aucun emplacement à remplir. Elle ne propose
/// jamais d'`exists` sur une table d'appartenance.
pub fn fix(schema: &Schema, f: &FixCtx) -> String {
    let tn = &schema.tables[f.table].name;
    let a = f.alias;
    let (start, rule) = if f.public {
        (
            format!(
                "a `public` action has no user: write `policy {}: authenticated;` (or a rule), then ",
                f.action
            ),
            "authenticated",
        )
    } else {
        (String::new(), f.rule)
    };
    let place = |cond: &str| match f.has_where {
        Some(true) => format!("add `and {cond}` to the `where`"),
        Some(false) => format!("add `where {cond}`"),
        None => format!(
            "add `{cond}` to the conditions of the subquery that reads `{a}` (`where`, or `and` after its `where`)"
        ),
    };
    let tie_txt = match tie(schema, f.table, a) {
        // `auth_user` ne se déclare pas partagé : ses lignes sont des
        // adresses.
        Some(cond) if f.table == TABLE_AUTH_USER => format!(
            "keep only the user's rows of `{tn}` through `{a}`: {} (a feed trusted to name any row is read by an `operator` action: `policy {}: operator;`)",
            place(&cond),
            f.action
        ),
        // Banc n° 1 : les lignes d'autrui voulues (notifier les comptes
        // nommés) se déclarent, comme pour une table sans compte.
        Some(cond) => format!(
            "to keep only the user's rows of `{tn}` through `{a}`, {}; if the feed is meant to name rows of other accounts (notify the accounts it names), say so: `policy {}: {};` (listed first by `lingot access`, under `review first`: you then answer yourself for what the action does with these rows); a feed trusted to name any row is read by an `operator` action (`policy {}: operator;`)",
            place(&cond),
            f.action,
            unscoped_with(schema, rule, f.unscoped, f.table),
            f.action
        ),
        None => format!(
            "`{tn}` has no column that holds an account: give it one (`owner id not null references auth_user(id)`) and compare it to `session.user_id` through `{a}`; or tie `{a}` by an `exists` on a table of members correlated on `{a}.id`, whose columns are trusted (written only by actions whose policies control them: see `authority` in `lingot access`; a table each user fills for himself ties nothing); or {}",
            shared_ways(schema, f.action, rule, f.unscoped, f.table)
        ),
    };
    format!(
        "{start}{tie_txt}. Only a column of `{a}` that holds an account, compared to `session.user_id`, or a trusted table of members, counts: not a chain of joins, a column any user writes, or a parameter checked by the policy. An element naming another user's row then gives no row"
    )
}

/// Domaines des clés que peut rendre la valeur `e` : une colonne
/// identifiante d'un emplacement de `slots` (emplacement, table), une
/// variable de `vars` dont la ligne est connue, `session.user_id`, et les
/// mêmes sous `coalesce`, `case` et `min`/`max` (`aggs` : agrégats de la
/// requête de `e`). Rapport n° 33, B2 : un agrégat ou un calcul ne perd pas
/// le domaine.
pub(crate) fn value_domains(
    schema: &Schema,
    e: &CExpr,
    slots: &[(usize, usize)],
    aggs: &[AggSpec],
    vars: &[(usize, usize)],
) -> Vec<usize> {
    let mut found: Vec<usize> = Vec::new();
    let mut stack = vec![e];
    while let Some(x) = stack.pop() {
        match x {
            CExpr::Col { slot, col } => {
                if let Some(d) = slots
                    .iter()
                    .find(|s| s.0 == *slot)
                    .and_then(|s| domain(schema, s.1, *col))
                {
                    found.push(d);
                }
            }
            CExpr::Param(p) => found.extend(vars.iter().filter(|v| v.0 == *p).map(|v| v.1)),
            CExpr::SessionUser => found.push(TABLE_AUTH_USER),
            CExpr::Coalesce(a, b) => {
                stack.push(a);
                stack.push(b);
            }
            CExpr::Case(arms, other) => {
                arms.iter().for_each(|(_, v)| stack.push(v));
                stack.push(other);
            }
            CExpr::Agg(i) => {
                if let Some(AggSpec {
                    func: AggFunc::Min | AggFunc::Max,
                    arg: Some(arg),
                    ..
                }) = aggs.get(*i)
                {
                    stack.push(arg);
                }
            }
            _ => {}
        }
    }
    found
}

/// Variables dont la ligne est connue : (variable, domaine). La clé d'une
/// ligne créée par `let x = insert ... returning <colonne>`, le compte créé
/// par `auth_signup` ou ouvert par `auth_login`, et la colonne lue par `let
/// x = select ...`, aussi sous `coalesce`, `case`, `min` ou `max` (une
/// variable peut avoir plusieurs domaines).
pub fn var_domains(schema: &Schema, stmts: &[CStmt]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for st in stmts {
        match st {
            CStmt::InsertValues {
                table,
                let_param: Some((param, col)),
                ..
            } => out.extend(domain(schema, *table, *col).map(|d| (*param, d))),
            CStmt::Signup { param } | CStmt::Login { param } => out.push((*param, TABLE_AUTH_USER)),
            CStmt::LetSelect { param, query } => {
                if let Some(e) = query.project.first() {
                    let slots: Vec<(usize, usize)> = query.steps.iter().map(|s| (s.slot, s.table)).collect();
                    let ds = value_domains(schema, e, &slots, &query.aggs, &out);
                    out.extend(ds.into_iter().map(|d| (*param, d)));
                }
            }
            _ => {}
        }
    }
    out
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
        .find(|(_, _, p)| tie(schema, *p, "x").is_some())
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
    let cond = match tie(schema, p, "x") {
        Some(cond) => format!(" where {cond}"),
        None => String::new(),
    };
    let unowned = if cond.is_empty() {
        format!(
            " (`{pn}` has no column that holds an account, so nothing ties `x` to the user: such a feed is read by an `operator` action, or the action declares the shared table after its rule, `unscoped ({pn})`, and its author then answers for who may write there)"
        )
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

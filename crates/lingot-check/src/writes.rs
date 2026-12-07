//! Contrôle des écritures (E0305) : une action ne modifie (`update`,
//! `delete`, `auth_set_password`) que des lignes que sa règle d'accès contrôle.
//! C'est le seul contrôle ; toute la règle est énoncée ici.
//!
//! **Vocabulaire.**
//!
//! - Le *domaine* d'une colonne : la table `T` pour la colonne `id` de `T`, la
//!   table référencée pour une colonne `references T'(id)`, aucun sinon.
//! - Les *égalités de premier niveau* d'une requête : son accès par clé
//!   (`id = x`), les égalités de son préfixe d'index, et chaque terme
//!   `colonne = x` de la conjonction de ses conditions. On ne traverse que
//!   `and` : jamais `or`, `not`, `case`, `coalesce` ni un calcul. Une table
//!   jointe par `left join` ne donne que les égalités du `where` : sa condition
//!   `on` ne retire aucune ligne.
//! - Une égalité avec `session.user_id` ne compte que sur une colonne de
//!   domaine `auth_user` (`item_id = session.user_id` compare deux numéros
//!   sans rapport ; une colonne `id` sans `references` ne dit pas ce qu'elle
//!   désigne, sauf si son défaut est `session.user_id`).
//! - Deux étapes d'une sous-requête sont *reliées* si une chaîne d'égalités
//!   de premier niveau entre colonnes de même domaine, autre que `auth_user`,
//!   mène de l'une à l'autre. Un compte n'est pas un lien : toutes les
//!   colonnes d'utilisateur ont `auth_user` pour cible, et « b a commandé un
//!   article de c » ne donne à c aucun droit sur les autres lignes de b.
//!
//! **Une écriture** sur la table `T` (la ligne écrite est la première étape
//! de sa requête) est couverte si une égalité de premier niveau de son
//! `where`, sur une colonne de la ligne écrite, est :
//!
//! - (A) `colonne = session.user_id` ;
//! - (C) `colonne = :p`, la colonne ayant un domaine `D`, et la règle
//!   contrôle `:p` pour `D` ;
//! - (D) `colonne = :x`, `:x` venant d'un `let x = insert into D ...
//!   returning id` de la même action (ou de `auth_signup`, `D` est alors
//!   `auth_user`), et le domaine de la colonne est `D` ;
//!
//! ou bien (B) si un terme de premier niveau est un `exists` non nié dont la
//! requête porte, à son premier niveau, une égalité entre une de ses colonnes
//! et une colonne identifiante de la ligne écrite (corrélation), et dont
//! l'étape corrélée est reliée à une étape *liée à l'utilisateur* : une étape
//! qui porte une égalité `colonne = session.user_id` de premier niveau, ou
//! qu'un `exists` non nié de premier niveau désigne à son tour par (B). Un
//! `exists` imbriqué et corrélé dit la même chose que la jointure qu'il
//! remplace ; un `exists` imbriqué sans corrélation ne lie rien.
//!
//! **La règle contrôle `:p` pour le domaine `D`** selon sa forme :
//!
//! - `a and b` : un terme au moins le contrôle ;
//! - `a or b` : chaque branche le contrôle. Une branche de rôle
//!   (`... or is_admin()`) ne contrôle rien : rien ne distingue, à la
//!   compilation, un administrateur de « quiconque a une commande ». Une
//!   action d'administrateur porte la dérogation `unscoped` ;
//! - `exists (...)` non nié : sa requête porte à son premier niveau une
//!   égalité `colonne = :p` de domaine `D` autre que `auth_user`, sur une
//!   étape reliée à une étape liée à l'utilisateur ;
//! - `:p = session.user_id` : contrôle `:p` pour `auth_user`. C'est la seule
//!   forme pour un compte : seule l'identité désigne un utilisateur ;
//! - toute autre forme : non.
//!
//! Les prédicats sont développés à la compilation : la règle n'en contient
//! plus, seulement leur corps.
//!
//! **Une mise à jour sur conflit** (`insert ... on conflict (k) do update`)
//! écrit la ligne dont la clé `unique` vaut la clé proposée : elle est jugée
//! comme `update T set ... where k1 = v1 and ...`, voir `upsert_covered`.
//!
//! **`auth_set_password(compte, ...)`** est couvert si `compte` est
//! `session.user_id`, un `:p` que la règle compare à `session.user_id`, ou
//! le compte créé par `auth_signup` dans l'action. Changer le mot de passe
//! d'un autre compte demande `unscoped (auth_user)`. Même règle, même
//! dérogation, pour le compte de **`auth_revoke_tokens(compte, ...)`**.
//!
//! `public` suit la même règle (sans utilisateur ni règle, seule la ligne
//! créée par l'action reste) ; seul `operator` en est dispensé. La seule
//! autre issue est la dérogation écrite `unscoped (t1, t2)` de la règle,
//! visible dans `lingot access`.
//!
//! Limite connue : rien ne distingue une table de membres d'une table que
//! l'utilisateur remplit lui-même (`insert` n'est pas contrôlé). La règle
//! attrape l'écriture dont la ligne n'est liée à personne, pas l'application
//! qui laisse chacun s'inscrire où il veut.

use crate::ir::*;
use lingot_store::schema::{DefaultKind, TABLE_AUTH_USER};

/// Égalité de premier niveau : `table.col = rhs`, la colonne étant celle de
/// l'étape `slot` de la requête.
pub(crate) struct TopEq<'a> {
    pub slot: usize,
    pub table: usize,
    pub col: usize,
    pub rhs: &'a CExpr,
}

/// Ce que la règle compare à un paramètre : la colonne et son domaine.
#[derive(Clone, Copy)]
struct Control {
    domain: usize,
    table: usize,
    col: usize,
}

/// Pourquoi une écriture n'est pas couverte : de quoi écrire la correction.
#[derive(Default)]
pub struct Uncovered {
    /// `colonne = :p` du `where`, la colonne ayant un domaine : (colonne,
    /// paramètre déclaré).
    pub by_param: Option<(usize, usize)>,
    /// La règle contrôle bien ce paramètre, mais par une colonne d'un autre
    /// domaine : (table, colonne) de la règle.
    pub other: Option<(usize, usize)>,
    /// `colonne = :x` où `:x` est la clé d'une ligne créée dans une autre
    /// table : (paramètre, table de l'insertion).
    pub created_other: Option<(usize, usize)>,
}

fn domain(schema: &Schema, table: usize, col: usize) -> Option<usize> {
    if col == 0 {
        Some(table)
    } else {
        schema.tables[table].cols[col].references.map(|r| r.0)
    }
}

/// Deux colonnes qui désignent la même ligne : même domaine, connu, et qui
/// n'est pas `auth_user`. `o.qty = orders.qty` ne relie rien, `o.buyer =
/// orders.buyer` non plus.
fn same_row(schema: &Schema, a: (usize, usize), b: (usize, usize)) -> bool {
    match (domain(schema, a.0, a.1), domain(schema, b.0, b.1)) {
        (Some(x), Some(y)) => x == y && x != TABLE_AUTH_USER,
        _ => false,
    }
}

fn conj<'a>(e: &'a CExpr, out: &mut Vec<&'a CExpr>) {
    match e {
        CExpr::And(v) => v.iter().for_each(|x| conj(x, out)),
        other => out.push(other),
    }
}

/// Termes de la conjonction des conditions d'une requête. La condition `on`
/// d'un `left join` n'en fait pas partie : elle ne retire aucune ligne.
pub(crate) fn top_terms(q: &Query) -> Vec<&CExpr> {
    let mut out = Vec::new();
    q.pre.iter().for_each(|e| conj(e, &mut out));
    for s in &q.steps {
        if !s.left {
            s.on.iter().for_each(|e| conj(e, &mut out));
        }
        s.post.iter().for_each(|e| conj(e, &mut out));
    }
    out
}

pub(crate) fn top_eqs(q: &Query) -> Vec<TopEq<'_>> {
    let mut out = Vec::new();
    for s in q.steps.iter().filter(|s| !s.left) {
        match &s.access {
            Access::Point { id } => out.push(TopEq {
                slot: s.slot,
                table: s.table,
                col: 0,
                rhs: id,
            }),
            Access::Range { eq, eq_cols, .. } => {
                for (rhs, col) in eq.iter().zip(eq_cols) {
                    out.push(TopEq {
                        slot: s.slot,
                        table: s.table,
                        col: *col,
                        rhs,
                    });
                }
            }
            Access::Scan => {}
        }
    }
    for t in top_terms(q) {
        if let CExpr::Cmp(CmpOp::Eq, a, b) = t {
            for (x, rhs) in [(a, b), (b, a)] {
                if let CExpr::Col { slot, col } = **x
                    && let Some(s) = q.steps.iter().find(|s| s.slot == slot)
                {
                    out.push(TopEq {
                        slot,
                        table: s.table,
                        col,
                        rhs,
                    });
                }
            }
        }
    }
    out
}

/// `colonne = session.user_id` sur une colonne qui peut porter un compte.
pub(crate) fn is_session_eq(schema: &Schema, e: &TopEq) -> bool {
    let c = &schema.tables[e.table].cols[e.col];
    // Un compte : clé étrangère vers `auth_user`, ou colonne `id` remplie
    // par défaut avec `session.user_id`.
    matches!(e.rhs, CExpr::SessionUser)
        && (domain(schema, e.table, e.col) == Some(TABLE_AUTH_USER)
            || (e.col != 0 && c.references.is_none() && c.ty == ColType::Id && c.default == DefaultKind::SessionUser))
}

/// Vrai si une étape de `from` est une étape de `to`, ou lui est reliée par
/// des égalités de premier niveau entre colonnes identifiantes de la requête.
fn linked(schema: &Schema, q: &Query, eqs: &[TopEq], from: &[usize], to: &[usize]) -> bool {
    let table_of = |slot: usize| q.steps.iter().find(|s| s.slot == slot).map(|s| s.table);
    let mut reach = from.to_vec();
    let mut grown = true;
    while grown {
        grown = false;
        for e in eqs {
            let CExpr::Col { slot, col } = *e.rhs else { continue };
            let Some(t) = table_of(slot) else { continue };
            if !same_row(schema, (e.table, e.col), (t, col)) {
                continue;
            }
            for (a, b) in [(e.slot, slot), (slot, e.slot)] {
                if reach.contains(&a) && !reach.contains(&b) {
                    reach.push(b);
                    grown = true;
                }
            }
        }
    }
    reach.iter().any(|s| to.contains(s))
}

/// Étapes de la requête *liées à l'utilisateur* : celles qui portent une
/// égalité de premier niveau avec `session.user_id`, et celles qu'un `exists`
/// non nié de premier niveau désigne par une corrélation sur une colonne
/// identifiante, quand l'étape corrélée de cet `exists` est elle-même reliée
/// à une étape liée à l'utilisateur. Un `exists` imbriqué et corrélé dit la
/// même chose que la jointure correspondante.
fn user_steps(schema: &Schema, q: &Query, eqs: &[TopEq]) -> Vec<usize> {
    let mut out: Vec<usize> = eqs
        .iter()
        .filter(|e| is_session_eq(schema, e))
        .map(|e| e.slot)
        .collect();
    for t in top_terms(q) {
        let CExpr::Exists {
            query: sub,
            negated: false,
        } = t
        else {
            continue;
        };
        let sub_eqs = top_eqs(sub);
        let sub_user = user_steps(schema, sub, &sub_eqs);
        for e in &sub_eqs {
            if let CExpr::Col { slot, col } = *e.rhs
                && let Some(outer) = q.steps.iter().find(|s| s.slot == slot)
                && same_row(schema, (e.table, e.col), (outer.table, col))
                && linked(schema, sub, &sub_eqs, &[e.slot], &sub_user)
            {
                out.push(slot);
            }
        }
    }
    out
}

/// Colonnes par lesquelles la règle `e` contrôle le paramètre `p` : vide si
/// elle ne le contrôle pas.
fn controls(schema: &Schema, e: &CExpr, p: usize) -> Vec<Control> {
    let is_p = |x: &CExpr| matches!(x, CExpr::Param(i) if *i == p);
    match e {
        CExpr::And(v) => v.iter().flat_map(|x| controls(schema, x, p)).collect(),
        CExpr::Or(v) => {
            let mut all: Option<Vec<Control>> = None;
            for branch in v {
                let c = controls(schema, branch, p);
                if c.is_empty() {
                    return Vec::new();
                }
                all = Some(match all {
                    None => c,
                    Some(prev) => prev
                        .into_iter()
                        .filter(|x| c.iter().any(|y| y.domain == x.domain))
                        .collect(),
                });
            }
            all.unwrap_or_default()
        }
        CExpr::Exists { query, negated: false } => {
            let eqs = top_eqs(query);
            let user = user_steps(schema, query, &eqs);
            eqs.iter()
                .filter(|e| is_p(e.rhs) && linked(schema, query, &eqs, &[e.slot], &user))
                .filter_map(|e| {
                    // Un compte ne se contrôle que par l'identité.
                    domain(schema, e.table, e.col)
                        .filter(|d| *d != TABLE_AUTH_USER)
                        .map(|domain| Control {
                            domain,
                            table: e.table,
                            col: e.col,
                        })
                })
                .collect()
        }
        CExpr::Cmp(CmpOp::Eq, a, b)
            if (is_p(a) && matches!(**b, CExpr::SessionUser)) || (is_p(b) && matches!(**a, CExpr::SessionUser)) =>
        {
            vec![Control {
                domain: TABLE_AUTH_USER,
                table: TABLE_AUTH_USER,
                col: 0,
            }]
        }
        _ => Vec::new(),
    }
}

fn policy_controls(schema: &Schema, policy: &Policy, p: usize) -> Vec<Control> {
    match policy {
        Policy::Expr(e) => controls(schema, e, p),
        _ => Vec::new(),
    }
}

/// Lignes créées par l'action : (variable, table). Seule la clé d'une ligne
/// créée la désigne : ni une valeur lue, ni un nombre de lignes, ni une autre
/// colonne rendue par `returning`, ni le compte d'un `auth_login`, qui
/// existait avant l'action.
pub fn created(stmts: &[CStmt]) -> Vec<(usize, usize)> {
    stmts
        .iter()
        .filter_map(|st| match st {
            CStmt::InsertValues {
                table,
                let_param: Some((param, 0)),
                ..
            } => Some((*param, *table)),
            CStmt::Signup { param } => Some((*param, TABLE_AUTH_USER)),
            _ => None,
        })
        .collect()
}

/// Applique la règle à la requête d'un `update` ou d'un `delete`.
/// `nparams` : nombre de paramètres déclarés (les variables `let` suivent).
pub fn write_covered(
    schema: &Schema,
    policy: &Policy,
    created: &[(usize, usize)],
    nparams: usize,
    q: &Query,
) -> Result<(), Uncovered> {
    let slot = q.steps[0].slot;
    let eqs = top_eqs(q);
    // (A) et (B) : la ligne écrite est liée à l'utilisateur.
    if user_steps(schema, q, &eqs).contains(&slot) {
        return Ok(());
    }
    let mut why = Uncovered::default();
    for e in eqs.iter().filter(|e| e.slot == slot) {
        if param_covers(schema, policy, created, nparams, e, &mut why) {
            return Ok(());
        }
    }
    Err(why)
}

/// (C) et (D) pour une égalité `colonne = :p` de la ligne écrite ; note dans
/// `why` de quoi écrire la correction.
fn param_covers(
    schema: &Schema,
    policy: &Policy,
    created: &[(usize, usize)],
    nparams: usize,
    e: &TopEq,
    why: &mut Uncovered,
) -> bool {
    let (CExpr::Param(p), Some(d)) = (e.rhs, domain(schema, e.table, e.col)) else {
        return false;
    };
    // (D)
    if let Some(c) = created.iter().find(|c| c.0 == *p) {
        if c.1 == d {
            return true;
        }
        why.created_other.get_or_insert(*c);
        return false;
    }
    // (C)
    let ctl = policy_controls(schema, policy, *p);
    if ctl.iter().any(|c| c.domain == d) {
        return true;
    }
    if *p < nparams {
        if let (None, Some(c)) = (why.other, ctl.first()) {
            why.other = Some((c.table, c.col));
            why.by_param = Some((e.col, *p));
        } else if why.by_param.is_none() {
            why.by_param = Some((e.col, *p));
        }
    }
    false
}

/// Applique la règle à la mise à jour sur conflit d'un `insert` (`on
/// conflict (k) do update`). La ligne mise à jour est celle dont la clé
/// `unique` vaut la clé proposée : c'est l'écriture `update T set ... where
/// k1 = v1 and k2 = v2`, et elle est jugée comme telle. `key` donne, pour
/// chaque colonne de la contrainte, la valeur insérée (`session.user_id`
/// pour un défaut `session.user_id`, l'expression du `select` pour un
/// `insert ... select`, `None` pour un défaut d'horloge). Elle est couverte
/// si une colonne de la clé reçoit :
///
/// - (A) `session.user_id`, la colonne portant un compte ;
/// - (C) ou (D) `:p`, comme l'égalité `colonne = :p` d'un `update` ;
/// - (E) sous `insert ... select` (`q`), la colonne `x.c` d'une étape `x` du
///   `select` : soit `x.c` désigne la même ligne que la colonne (même
///   domaine, `x.id` pour une clé étrangère) et l'étape `x` est liée à
///   l'utilisateur (au sens de `user_linked`, celui de `json_id`) ; soit
///   `x.c` est un compte que le `select` égale à `session.user_id` au
///   premier niveau, et la colonne porte un compte.
///
/// Un calcul, une constante, une valeur lue de l'élément d'un flux ne
/// couvrent rien : le flux nommerait la ligne d'un autre.
pub fn upsert_covered(
    schema: &Schema,
    policy: &Policy,
    created: &[(usize, usize)],
    nparams: usize,
    table: usize,
    key: &[(usize, Option<&CExpr>)],
    q: Option<&Query>,
) -> Result<(), Uncovered> {
    let mut why = Uncovered::default();
    for &(col, value) in key {
        let Some(rhs) = value else { continue };
        let e = TopEq {
            slot: usize::MAX,
            table,
            col,
            rhs,
        };
        // (A)
        if is_session_eq(schema, &e) || param_covers(schema, policy, created, nparams, &e, &mut why) {
            return Ok(());
        }
        // (E)
        if let (Some(q), CExpr::Col { slot, col: c2 }) = (q, rhs)
            && let Some(step) = q.steps.iter().find(|s| s.slot == *slot)
        {
            if same_row(schema, (table, col), (step.table, *c2)) && user_linked(schema, q, *slot) {
                return Ok(());
            }
            let account = TopEq {
                rhs: &CExpr::SessionUser,
                ..e
            };
            if is_session_eq(schema, &account)
                && top_eqs(q)
                    .iter()
                    .any(|t| t.slot == *slot && t.col == *c2 && is_session_eq(schema, t))
            {
                return Ok(());
            }
        }
    }
    Err(why)
}

/// Correction proposée pour une mise à jour sur conflit non couverte.
pub fn upsert_fix(schema: &Schema, action: &str, rule: &str, unscoped: &[usize], table: usize, index: usize) -> String {
    let t = &schema.tables[table];
    let tn = &t.name;
    let key: Vec<&str> = t.indexes[index]
        .cols
        .iter()
        .map(|k| t.cols[k.col].name.as_str())
        .collect();
    let key = key.join(", ");
    let mut ways: Vec<String> = Vec::new();
    match owner_col(schema, table) {
        Some(o) if !key.split(", ").any(|k| k == o) => ways.push(format!(
            "if a row of `{tn}` belongs to the user in `{tn}.{o}`, make the key the user's: declare `unique ({o}, {key})` in `table {tn}`, insert `session.user_id` into `{o}`, and write `on conflict ({o}, {key}) do update ...`"
        )),
        Some(o) => ways.push(format!(
            "insert `session.user_id` into `{tn}.{o}`: the row found is then the user's"
        )),
        None => ways.push(format!(
            "put in the key of `{tn}` a column that names the user's row: a column `references auth_user(id)` that receives `session.user_id`, or a column whose value is a parameter the policy controls, or `x.id` of a row of the user joined in the `select`"
        )),
    }
    ways.push(format!(
        "if the rows of `{tn}` are shared (a catalogue fed by everyone), say so: `policy {action}: {};` (the exemption is listed by `lingot access`)",
        unscoped_with(schema, rule, unscoped, table)
    ));
    format!(
        "{}. Without it, a user would overwrite another user's row by inserting a row with the same key `({key})`",
        ways.join("; ")
    )
}

/// Applique la règle au compte visé par `auth_set_password` ou
/// `auth_revoke_tokens`.
pub fn account_covered(schema: &Schema, policy: &Policy, created: &[(usize, usize)], user: &CExpr) -> bool {
    match user {
        CExpr::SessionUser => true,
        CExpr::Param(p) => {
            created.contains(&(*p, TABLE_AUTH_USER))
                || policy_controls(schema, policy, *p)
                    .iter()
                    .any(|c| c.domain == TABLE_AUTH_USER)
        }
        _ => false,
    }
}

/// Étapes d'une requête dont la ligne est désignée par `json_id` (la
/// condition `x.id = json_id(e.value, '/p')` d'une jointure sous
/// `json_each`) : (emplacement, table).
pub fn json_id_steps(q: &Query) -> Vec<(usize, usize)> {
    let is_id = |x: &CExpr| matches!(x, CExpr::Json(r, _) if r.kind == JsonKind::Id);
    q.steps
        .iter()
        .filter(|s| {
            matches!(&s.access, Access::Point { id } if crate::compile::any_expr(id, &is_id))
                || s.on.iter().any(|x| crate::compile::any_expr(x, &is_id))
        })
        .map(|s| (s.slot, s.table))
        .collect()
}

/// Vrai si l'étape `slot` est liée à l'utilisateur (même définition que pour
/// une écriture : égalité de premier niveau avec `session.user_id`, `exists`
/// corrélé), ou reliée à une étape qui l'est par des égalités de premier
/// niveau entre colonnes identifiantes (la jointure qui remplace l'`exists`).
pub fn user_linked(schema: &Schema, q: &Query, slot: usize) -> bool {
    let eqs = top_eqs(q);
    let user = user_steps(schema, q, &eqs);
    linked(schema, q, &eqs, &[slot], &user)
}

/// Correction proposée pour une ligne désignée par `json_id` sans lien avec
/// l'utilisateur (E0409).
pub fn json_id_fix(schema: &Schema, action: &str, table: usize, public: bool) -> String {
    let tn = &schema.tables[table].name;
    let tie = match owner_col(schema, table) {
        Some(o) => format!(
            "keep only the user's rows of `{tn}`: add `where x.{o} = session.user_id` (`x` being the alias joined by `json_id`)"
        ),
        None => format!(
            "keep only the rows of `{tn}` the user may use: add `where exists (select 1 from <members> m where m.<{tn}_id> = x.id and m.<user_id> = session.user_id)` (`x` being the alias joined by `json_id`), or join the table that holds the owner and compare it to `session.user_id`"
        ),
    };
    let start = if public {
        format!("a `public` action has no user: write `policy {action}: authenticated;` (or a rule), then ")
    } else {
        String::new()
    };
    format!(
        "{start}{tie}; an element naming another user's row then gives no row. A feed trusted to name any row is read by an `operator` action: `policy {action}: operator;`"
    )
}

/// Colonne de `table` qui porte un compte : `references auth_user(id)` ou
/// `default session.user_id`.
pub(crate) fn owner_col(schema: &Schema, table: usize) -> Option<&str> {
    schema.tables[table]
        .cols
        .iter()
        .find(|c| {
            matches!(c.references, Some((TABLE_AUTH_USER, _)))
                || (c.default == DefaultKind::SessionUser && c.ty == ColType::Id)
        })
        .map(|c| c.name.as_str())
}

/// Texte de la dérogation `unscoped (...)` qui ajoute `table` à celles déjà
/// nommées.
pub fn unscoped_with(schema: &Schema, rule: &str, unscoped: &[usize], table: usize) -> String {
    let mut names: Vec<&str> = unscoped.iter().map(|t| schema.tables[*t].name.as_str()).collect();
    names.push(&schema.tables[table].name);
    format!("{rule} unscoped ({})", names.join(", "))
}

/// Suite du message d'E0305 : la règle contrôle le paramètre pour une autre
/// table, ou la variable désigne une ligne d'une autre table.
pub fn detail(schema: &Schema, table: usize, why: &Uncovered, names: &[ParamDef]) -> String {
    let tn = &schema.tables[table].name;
    let col = |t: usize, c: usize| format!("`{}.{}`", schema.tables[t].name, schema.tables[t].cols[c].name);
    let row_of = |t: usize, c: usize| domain(schema, t, c).map_or("?", |d| schema.tables[d].name.as_str());
    if let (Some((wc, p)), Some((pt, pc))) = (why.by_param, why.other) {
        let p = &names[p].name;
        format!(
            ": the policy checks `:{p}` against {}, a row of `{}`, but the action uses `:{p}` as {}, a row of `{}`",
            col(pt, pc),
            row_of(pt, pc),
            col(table, wc),
            row_of(table, wc),
        )
    } else if let Some((x, it)) = why.created_other {
        format!(
            ": `:{}` is the `id` of the row inserted into `{}`, not of a row of `{tn}`",
            names[x].name, schema.tables[it].name
        )
    } else {
        String::new()
    }
}

/// Correction proposée pour une écriture non couverte, selon son cas.
pub fn fix(
    schema: &Schema,
    action: &str,
    rule: &str,
    unscoped: &[usize],
    table: usize,
    why: &Uncovered,
    names: &[ParamDef],
) -> String {
    let t = &schema.tables[table];
    let tn = &t.name;
    let owner = owner_col(schema, table);
    let mut ways: Vec<String> = Vec::new();
    if let Some(o) = owner {
        ways.push(format!(
            "if a row of `{tn}` belongs to the user in `{tn}.{o}`, add `and {o} = session.user_id` to the `where`"
        ));
    }
    let (cn, pn) = match why.by_param {
        Some((c, p)) => (t.cols[c].name.clone(), names[p].name.clone()),
        None => ("id".to_string(), "<param>".to_string()),
    };
    let designated = if why.by_param.is_some() {
        format!("if `:{pn}` names the row,")
    } else {
        format!("select the row by `where id = :{pn}` and")
    };
    let target = why
        .by_param
        .and_then(|(c, _)| domain(schema, table, c))
        .unwrap_or(table);
    let target_owner = owner_col(schema, target).filter(|_| target != table);
    ways.push(match (owner, target_owner) {
        (Some(o), _) => format!(
            "{designated} make the policy check it on the same table: `policy {action}: exists (select 1 from {tn} x where x.{cn} = :{pn} and x.{o} = session.user_id);`"
        ),
        (None, Some(o)) => format!(
            "{designated} make the policy check it on the table it references: `policy {action}: exists (select 1 from {} x where x.id = :{pn} and x.{o} = session.user_id);`",
            schema.tables[target].name
        ),
        (None, None) => format!(
            "{designated} make the policy check it through a table of members whose column references `{}(id)`: `policy {action}: exists (select 1 from <members> m where m.<{}_id> = :{pn} and m.<user_id> = session.user_id);`",
            schema.tables[target].name, schema.tables[target].name
        ),
    });
    ways.push(format!(
        "if this write is not tied to the user (shared rows such as a stock or a counter, a token, or an administrator's action), say so: `policy {action}: {};` (the exemption is listed by `lingot access`; a role such as `... or is_admin()` never covers a write by itself)",
        unscoped_with(schema, rule, unscoped, table)
    ));
    format!(
        "{}. Only a first-level `column = value` equality counts: not `is not null`, `<>`, `or`, a computed value or a value read by `let ... = select`",
        ways.join("; ")
    )
}

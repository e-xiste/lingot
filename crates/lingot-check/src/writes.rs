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
//!   (`... or is_admin()`) ne contrôle rien par elle-même : rien ne
//!   distingue, dans sa forme, un administrateur de « quiconque a une
//!   commande ». Elle contrôle tout, pour tout domaine sauf le mot de passe
//!   d'un autre compte, quand son rôle est un **rôle global prouvé**
//!   (banc n° 3, 12 décembre 2026 ; forme (G), `roles::Globals`) : la ligne
//!   du rôle n'est attachée qu'au compte, une par compte (`unique` sur la
//!   colonne de compte seule, une seule colonne de compte), la valeur exigée
//!   n'est pas le défaut, et chaque action qui peut l'écrire, ou changer le
//!   compte d'une ligne, exige elle-même ce rôle. Non prouvé : `unscoped`,
//!   ou la correction que l'erreur nomme ;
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
//! **Tables d'autorité** (7 décembre 2026, `authority.rs`) : dans le bras
//! `exists` de la règle et dans (B), une égalité qui relie, `colonne = :p` et
//! `colonne de compte = session.user_id` ne comptent que sur des colonnes de
//! confiance (chaque écriture de l'application y met une valeur contrôlée),
//! du côté de l'utilisateur (`reach`). Une table que chacun remplit
//! librement (une liste dont on choisit le `parent`, une table où l'on
//! s'inscrit soi-même) ne relie plus rien. (A) reste sans condition.
//!
//! **Ligne déposée dans un conteneur gardé** (rapport n° 37, `lib.rs`,
//! `authority::guards`) : un `insert` qui met une valeur non sûre pour `D`
//! dans une colonne identifiante `M.c` est refusé quand une lecture (vue,
//! règle d'accès, `select` d'une action) range les lignes de `M` par `c`
//! derrière une règle ; `D` autre qu'`auth_user`, ou colonne de compte
//! `default session.user_id`. Seule issue : `unscoped (D)`.
//!
//! **Colonnes de rôle** (7 décembre 2026, `roles.rs`) : une colonne qu'une
//! règle compare à une valeur sur la ligne de l'utilisateur (`m.role =
//! 'owner'`) ne s'écrit que sous une règle qui exige un rôle ayant au moins
//! les droits de la valeur écrite (ou par le propriétaire du conteneur), par
//! la ligne créatrice, avec une valeur sans droit, ou sous `unscoped (M)` ;
//! sinon toute règle qui l'éprouve est refusée (E0305).

use crate::authority::Trust;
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
pub(crate) struct Control {
    pub domain: usize,
    table: usize,
    col: usize,
}

/// Domaine d'un contrôle par rôle global prouvé : toute table.
const ANY: usize = usize::MAX;

impl Control {
    /// Le contrôle vaut-il pour une ligne de `d` ? Un rôle global prouvé
    /// vaut pour toute table.
    pub(crate) fn covers(&self, d: usize) -> bool {
        self.domain == d || self.domain == ANY
    }

    fn any() -> Control {
        Control {
            domain: ANY,
            table: 0,
            col: 0,
        }
    }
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

pub(crate) fn domain(schema: &Schema, table: usize, col: usize) -> Option<usize> {
    if col == 0 {
        Some(table)
    } else {
        schema.tables[table].cols[col].references.map(|r| r.0)
    }
}

/// Deux colonnes qui désignent la même ligne : même domaine, connu, et qui
/// n'est pas `auth_user`. `o.qty = orders.qty` ne relie rien, `o.buyer =
/// orders.buyer` non plus.
pub(crate) fn same_row(schema: &Schema, a: (usize, usize), b: (usize, usize)) -> bool {
    match (domain(schema, a.0, a.1), domain(schema, b.0, b.1)) {
        (Some(x), Some(y)) => x == y && x != TABLE_AUTH_USER,
        _ => false,
    }
}

pub(crate) fn conj<'a>(e: &'a CExpr, out: &mut Vec<&'a CExpr>) {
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
            Access::Range { eq, eq_cols, .. } | Access::Search { eq, eq_cols, .. } => {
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

/// Polarité d'une position dans une règle (8 décembre 2026) : un terme y
/// accorde (`Pos`), y retire (`Neg`, sous un `not` ou un `not exists`), ou
/// on ne sait pas (`Any` : condition d'un `case`, opérande d'une
/// comparaison, d'un `coalesce`, projection d'une sous-requête, condition
/// `on` d'un `left join`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pol {
    Pos,
    Neg,
    Any,
}

impl Pol {
    fn flip(self) -> Pol {
        match self {
            Pol::Pos => Pol::Neg,
            Pol::Neg => Pol::Pos,
            Pol::Any => Pol::Any,
        }
    }
}

/// Tout ce qu'une règle lit, **à toute profondeur** (8 décembre 2026) :
/// chaque requête (`exists` sous `or`, sous `case`, sous `not`, imbriqué
/// dans une autre requête, sous-requête de valeur), ses étapes, chaque
/// égalité `colonne = valeur` où qu'elle soit, et chaque terme atomique, avec
/// sa polarité. Sert aux contrôles qui **détectent** ce qu'une règle lit
/// (tables de preuve des droits dérivés, épreuves de rôle) : en manquer un
/// relâche le contrôle, en voir un de trop le resserre. Les contrôles qui
/// **accordent** (une règle contrôle `:p`, (B)) gardent les égalités de
/// premier niveau. Les emplacements sont propres à l'unité : les étapes de
/// requêtes sœurs ne se confondent pas.
pub(crate) struct Pool<'q> {
    pub steps: Vec<(usize, usize)>,
    pub eqs: Vec<(TopEq<'q>, Pol)>,
    pub atoms: Vec<(&'q CExpr, Pol)>,
}

impl Pool<'_> {
    pub(crate) fn table_of(&self, slot: usize) -> Option<usize> {
        self.steps.iter().find(|s| s.0 == slot).map(|s| s.1)
    }
}

/// Les expressions propres d'une requête, sans descendre dans ses
/// sous-requêtes, avec leur polarité relative (`Pos` : une condition qui
/// retire des lignes).
fn own_exprs(q: &Query) -> Vec<(&CExpr, Pol)> {
    let mut out: Vec<(&CExpr, Pol)> = Vec::new();
    out.extend(q.pre.iter().map(|e| (e, Pol::Pos)));
    out.extend(q.series_exprs().map(|e| (e, Pol::Any)));
    for s in &q.steps {
        let on = if s.left { Pol::Any } else { Pol::Pos };
        match &s.access {
            Access::Point { id } => out.push((id, Pol::Any)),
            Access::Scan => {}
            Access::Range { eq, lo, hi, prefix, .. } => {
                out.extend(eq.iter().chain(prefix).map(|e| (e, Pol::Any)));
                out.extend([lo, hi].into_iter().flatten().map(|b| (&b.0, Pol::Any)));
            }
            Access::Search { .. } => out.extend(s.access.exprs().into_iter().map(|e| (e, Pol::Any))),
        }
        out.extend(s.on.iter().map(|e| (e, on)));
        out.extend(s.post.iter().map(|e| (e, Pol::Pos)));
    }
    out.extend(q.group_by.iter().chain(&q.project).map(|e| (e, Pol::Any)));
    for a in &q.aggs {
        out.extend(a.arg.iter().chain(&a.filter).map(|e| (e, Pol::Any)));
    }
    out.extend(q.sort.iter().map(|k| (&k.expr, Pol::Any)));
    out
}

fn compose(outer: Pol, inner: Pol) -> Pol {
    match (outer, inner) {
        (Pol::Any, _) | (_, Pol::Any) => Pol::Any,
        (o, Pol::Pos) => o,
        (o, Pol::Neg) => o.flip(),
    }
}

/// Le pool d'une règle : voir `Pool`.
pub(crate) fn pool(e: &CExpr) -> Pool<'_> {
    let mut out = Pool {
        steps: Vec::new(),
        eqs: Vec::new(),
        atoms: Vec::new(),
    };
    let mut access: Vec<(TopEq, Pol)> = Vec::new();
    walk(e, Pol::Pos, false, &mut out, &mut access);
    // Les égalités, une fois toutes les étapes connues (une corrélation
    // désigne une étape englobante).
    let mut eqs = access;
    for &(a, pol) in &out.atoms {
        if let CExpr::Cmp(CmpOp::Eq, x, y) = a {
            for (c, rhs) in [(x, y), (y, x)] {
                if let CExpr::Col { slot, col } = **c
                    && let Some(table) = out.table_of(slot)
                {
                    eqs.push((TopEq { slot, table, col, rhs }, pol));
                }
            }
        }
    }
    out.eqs = eqs;
    out
}

/// Parcourt `e` à la polarité `pol`. `operand` : `e` est un opérande d'un
/// terme (une colonne y est une valeur, pas un terme booléen).
fn walk<'q>(e: &'q CExpr, pol: Pol, operand: bool, out: &mut Pool<'q>, access: &mut Vec<(TopEq<'q>, Pol)>) {
    let query = |q: &'q Query, pol: Pol, out: &mut Pool<'q>, access: &mut Vec<(TopEq<'q>, Pol)>| {
        out.steps.extend(q.steps.iter().map(|s| (s.slot, s.table)));
        for s in &q.steps {
            let p = if s.left { Pol::Any } else { pol };
            let mut eq = |col: usize, rhs: &'q CExpr| {
                access.push((
                    TopEq {
                        slot: s.slot,
                        table: s.table,
                        col,
                        rhs,
                    },
                    p,
                ))
            };
            match &s.access {
                Access::Point { id } => eq(0, id),
                Access::Range { eq: v, eq_cols, .. } | Access::Search { eq: v, eq_cols, .. } => {
                    v.iter().zip(eq_cols).for_each(|(rhs, c)| eq(*c, rhs))
                }
                Access::Scan => {}
            }
        }
        for (x, rel) in own_exprs(q) {
            walk(x, compose(pol, rel), false, out, access);
        }
    };
    match e {
        CExpr::And(v) | CExpr::Or(v) => v.iter().for_each(|x| walk(x, pol, operand, out, access)),
        CExpr::Not(x) => walk(x, pol.flip(), operand, out, access),
        CExpr::Exists { query: q, negated } => query(q, if *negated { pol.flip() } else { pol }, out, access),
        CExpr::Array(q) | CExpr::Scalar(q) => query(q, Pol::Any, out, access),
        CExpr::Case(whens, other) => {
            for (c, v) in whens {
                walk(c, Pol::Any, false, out, access);
                walk(v, pol, operand, out, access);
            }
            walk(other, pol, operand, out, access);
        }
        CExpr::Col { .. } if operand => {}
        _ => {
            out.atoms.push((e, pol));
            let mut sub = |x: &'q CExpr| walk(x, Pol::Any, true, out, access);
            match e {
                CExpr::Lower(a)
                | CExpr::Length(a)
                | CExpr::Unary(_, a)
                | CExpr::IsNull(a, _)
                | CExpr::InList(a, _)
                | CExpr::Json(_, a) => sub(a),
                CExpr::Coalesce(a, b)
                | CExpr::Cmp(_, a, b)
                | CExpr::Arith(_, a, b)
                | CExpr::Round(_, a, b)
                | CExpr::Contains(a, b)
                | CExpr::ContainsAll(a, b)
                | CExpr::StartsWith(a, b)
                | CExpr::Only(a, b) => {
                    sub(a);
                    sub(b);
                }
                CExpr::Concat(v) | CExpr::Text(_, v) | CExpr::Ext(_, v) => v.iter().for_each(sub),
                _ => {}
            }
        }
    }
}

/// `colonne = session.user_id` sur une colonne qui peut porter un compte.
pub(crate) fn is_session_eq(schema: &Schema, e: &TopEq) -> bool {
    let c = &schema.tables[e.table].cols[e.col];
    // Issue #5 : `colonne = session.visitor` sur la colonne `default
    // session.visitor`, que seul `session.visitor` écrit.
    if matches!(e.rhs, CExpr::SessionVisitor) {
        return c.default == DefaultKind::SessionVisitor && c.ty == ColType::Text;
    }
    // Un compte : clé étrangère vers `auth_user`, ou colonne `id` remplie
    // par défaut avec `session.user_id`.
    matches!(e.rhs, CExpr::SessionUser)
        && (domain(schema, e.table, e.col) == Some(TABLE_AUTH_USER)
            || (e.col != 0 && c.references.is_none() && c.ty == ColType::Id && c.default == DefaultKind::SessionUser))
}

/// Étapes *liées à l'utilisateur* d'une requête, au sens strict des tables
/// d'autorité : celles qui portent `colonne de compte = session.user_id` au
/// premier niveau, la colonne étant de confiance, et celles qu'un `exists`
/// non nié de premier niveau désigne par une corrélation, quand l'étape
/// corrélée de cet `exists` est atteinte depuis l'utilisateur (`reach`) et
/// que sa colonne de corrélation est de confiance. `key_only` : la
/// corrélation porte sur la clé de l'étape désignée (`m.list_id = x.id`),
/// pas sur une de ses clés étrangères : l'étape est alors une ligne de
/// l'utilisateur, pas seulement un contenu d'une de ses lignes.
pub(crate) fn tied_steps(schema: &Schema, q: &Query, eqs: &[TopEq], trust: &Trust, key_only: bool) -> Vec<usize> {
    let mut out: Vec<usize> = eqs
        .iter()
        .filter(|e| is_session_eq(schema, e) && trust.trusted(e.table, e.col))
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
        let sub_reach = reach(schema, sub, &sub_eqs, trust, &[]);
        for e in &sub_eqs {
            if let CExpr::Col { slot, col } = *e.rhs
                && let Some(outer) = q.steps.iter().find(|s| s.slot == slot)
                && (!key_only || col == 0)
                && same_row(schema, (e.table, e.col), (outer.table, col))
                && sub_reach.contains(&e.slot)
                && trust.trusted(e.table, e.col)
                // Rapport n° 68 (M1) : la ligne désignée ne tient à celle de
                // l'utilisateur que par une référence libre.
                && trust.holds(outer.table, col)
            {
                out.push(slot);
            }
        }
    }
    out
}

/// Étapes d'une requête que l'utilisateur atteint : les étapes liées
/// (`tied_steps`), puis, de proche en proche, par une égalité de premier
/// niveau `u.a = v.b` entre colonnes de même domaine (autre qu'`auth_user`).
/// On passe de `u`, atteinte, à `v` si `u.a` est de confiance : `u.a` est ce
/// que la ligne de l'utilisateur affirme désigner (`mine.parent`,
/// `m.list_id`), et une colonne que chacun écrit librement n'affirme rien.
/// Une clé (`id`) est toujours de confiance : `v` dont la clé étrangère
/// désigne `u` est un contenu de `u` (le droit sur le conteneur vaut pour le
/// contenu). `seeds` : étapes déjà atteintes par ailleurs (une ligne que la
/// règle contrôle, pour `authority.rs`).
pub(crate) fn reach(schema: &Schema, q: &Query, eqs: &[TopEq], trust: &Trust, seeds: &[usize]) -> Vec<usize> {
    let mut start = tied_steps(schema, q, eqs, trust, false);
    start.extend_from_slice(seeds);
    grow(schema, q, eqs, trust, start)
}

/// Étend les étapes atteintes `reached` de proche en proche (voir `reach`).
/// Sans utilisateur (action lancée par le code, rapport n° 36), on part des
/// seules étapes désignées par une valeur sûre, sans `tied_steps`.
pub(crate) fn grow(schema: &Schema, q: &Query, eqs: &[TopEq], trust: &Trust, mut reached: Vec<usize>) -> Vec<usize> {
    let table_of = |slot: usize| q.steps.iter().find(|s| s.slot == slot).map(|s| s.table);
    let mut grown = true;
    while grown {
        grown = false;
        for e in eqs {
            let CExpr::Col { slot, col } = *e.rhs else { continue };
            let Some(t) = table_of(slot) else { continue };
            if !same_row(schema, (e.table, e.col), (t, col)) {
                continue;
            }
            for (a, ac, b, bc) in [
                (e.slot, (e.table, e.col), slot, (t, col)),
                (slot, (t, col), e.slot, (e.table, e.col)),
            ] {
                // Rapport n° 68 (M1) : `b` rangée sous `a` par une référence
                // libre (écrite sous `unscoped`) n'est pas un contenu de `a`.
                if reached.contains(&a) && !reached.contains(&b) && trust.trusted(ac.0, ac.1) && trust.holds(bc.0, bc.1)
                {
                    reached.push(b);
                    grown = true;
                }
            }
        }
    }
    reached
}

/// Profondeur de substitution des `or` d'un `exists` (`or_variants`).
const OR_DEPTH: u8 = 4;

/// Colonnes par lesquelles la règle `e` contrôle le paramètre `p` : vide si
/// elle ne le contrôle pas. Une règle (ou une branche) qui exige un rôle
/// global prouvé contrôle tout (`Control::any`).
fn controls(schema: &Schema, e: &CExpr, p: usize, trust: &Trust, depth: u8) -> Vec<Control> {
    if global(schema, e, trust, depth) {
        return vec![Control::any()];
    }
    let is_p = |x: &CExpr| matches!(x, CExpr::Param(i) if *i == p);
    match e {
        CExpr::And(v) => v.iter().flat_map(|x| controls(schema, x, p, trust, depth)).collect(),
        CExpr::Or(v) => meet_branches(v.iter().map(|b| controls(schema, b, p, trust, depth))),
        CExpr::Exists { query, negated: false } => {
            // `exists (... and (lien or rôle global))` : chaque branche qui
            // n'est pas le rôle doit contrôler `:p`.
            if depth < OR_DEPTH
                && let Some(variants) = or_variants(schema, query, trust, depth)
            {
                return meet_branches(variants.into_iter().map(|q| {
                    let e = CExpr::Exists {
                        query: Box::new(q),
                        negated: false,
                    };
                    controls(schema, &e, p, trust, depth + 1)
                }));
            }
            let eqs = top_eqs(query);
            let reached = reach(schema, query, &eqs, trust, &[]);
            // `colonne = :p` sur une étape atteinte, la colonne étant de
            // confiance : `mine.parent = :p` ne dit rien si chacun écrit
            // `parent` librement.
            eqs.iter()
                .filter(|e| is_p(e.rhs) && reached.contains(&e.slot) && trust.trusted(e.table, e.col))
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

/// `a or b` : chaque branche contrôle. Une branche de rôle global prouvé
/// contrôle tout ; les autres doivent s'accorder sur un domaine.
fn meet_branches(branches: impl Iterator<Item = Vec<Control>>) -> Vec<Control> {
    let mut all: Option<Vec<Control>> = None;
    let mut wild = false;
    for c in branches {
        if c.is_empty() {
            return Vec::new();
        }
        if c.iter().any(|x| x.domain == ANY) {
            wild = true;
            continue;
        }
        all = Some(match all {
            None => c,
            Some(prev) => prev
                .into_iter()
                .filter(|x| c.iter().any(|y| y.domain == x.domain))
                .collect(),
        });
    }
    match all {
        Some(v) => v,
        None if wild => vec![Control::any()],
        None => Vec::new(),
    }
}

/// La règle `e` exige-t-elle, de quiconque la passe, un rôle global prouvé
/// (`roles::Globals`) ? `a and b` : un terme ; `a or b` : chaque branche ;
/// `exists` : sa requête l'exige au premier niveau, ou dans chaque branche
/// d'un `or` de premier niveau.
pub(crate) fn global(schema: &Schema, e: &CExpr, trust: &Trust, depth: u8) -> bool {
    if trust.global.is_empty() {
        return false;
    }
    if trust.global.proves(schema, e) {
        return true;
    }
    match e {
        CExpr::And(v) => v.iter().any(|x| global(schema, x, trust, depth)),
        CExpr::Or(v) => !v.is_empty() && v.iter().all(|x| global(schema, x, trust, depth)),
        CExpr::Exists { query, negated: false } if depth < OR_DEPTH => {
            or_variants(schema, query, trust, depth).is_some_and(|v| v.is_empty())
        }
        _ => false,
    }
}

/// Le premier terme `a or b` de premier niveau de la requête dont une
/// branche exige un rôle global prouvé : la requête, une fois par branche
/// qui ne l'exige pas, ce terme remplacé par la branche (`exists (q and (a
/// or r))` vaut `exists (q and a) or (r and exists (q))`). Vide : toutes
/// l'exigent. `None` : aucun terme de ce genre. La condition `on` d'un
/// `left join` n'est pas lue (`top_terms`).
fn or_variants(schema: &Schema, q: &Query, trust: &Trust, depth: u8) -> Option<Vec<Query>> {
    if trust.global.is_empty() {
        return None;
    }
    let is_global = |x: &CExpr| global(schema, x, trust, depth + 1);
    // Emplacement du terme : (0, i) `pre[i]`, (1 + 2k, i) `steps[k].on[i]`,
    // (2 + 2k, i) `steps[k].post[i]`.
    let mut lists: Vec<(usize, &Vec<CExpr>)> = vec![(0, &q.pre)];
    for (k, s) in q.steps.iter().enumerate() {
        if !s.left {
            lists.push((1 + 2 * k, &s.on));
        }
        lists.push((2 + 2 * k, &s.post));
    }
    for (place, list) in lists {
        for (i, x) in list.iter().enumerate() {
            let Some(alts) = split_or(x, &is_global) else { continue };
            return Some(
                alts.into_iter()
                    .map(|alt| {
                        let mut v = q.clone();
                        let target = match place {
                            0 => &mut v.pre,
                            n if n % 2 == 1 => &mut v.steps[(n - 1) / 2].on,
                            n => &mut v.steps[(n - 2) / 2].post,
                        };
                        target[i] = alt;
                        v
                    })
                    .collect(),
            );
        }
    }
    None
}

/// `x`, une fois par branche sans rôle global de son premier `or` de
/// premier niveau qui en porte une ; `None` s'il n'en a pas.
fn split_or(x: &CExpr, is_global: &dyn Fn(&CExpr) -> bool) -> Option<Vec<CExpr>> {
    match x {
        CExpr::Or(v) if v.iter().any(is_global) => Some(v.iter().filter(|b| !is_global(b)).cloned().collect()),
        CExpr::And(v) => v.iter().enumerate().find_map(|(i, t)| {
            split_or(t, is_global).map(|alts| {
                alts.into_iter()
                    .map(|alt| {
                        let mut w = v.clone();
                        w[i] = alt;
                        CExpr::And(w)
                    })
                    .collect()
            })
        }),
        _ => None,
    }
}

/// Les rôles globaux prouvés qu'une règle exige, dans l'une de ses branches
/// au moins, lisibles (`profiles.role = 'admin'`) : pour `lingot access`.
pub(crate) fn global_roles(schema: &Schema, policy: &Policy, trust: &Trust) -> Vec<String> {
    fn go(schema: &Schema, e: &CExpr, trust: &Trust, out: &mut Vec<String>) {
        if let Some(s) = trust.global.shown(schema, e) {
            if !out.contains(&s) {
                out.push(s);
            }
            return;
        }
        match e {
            CExpr::And(v) | CExpr::Or(v) => v.iter().for_each(|x| go(schema, x, trust, out)),
            CExpr::Exists { query, negated: false } => {
                top_terms(query).into_iter().for_each(|x| go(schema, x, trust, out))
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    if let Policy::Expr(e) = policy
        && !trust.global.is_empty()
    {
        go(schema, e, trust, &mut out);
    }
    out
}

/// Les rôles globaux prouvés qu'exige une branche de la règle : (table,
/// colonne, valeurs).
fn global_proofs(schema: &Schema, policy: &Policy, trust: &Trust) -> Vec<(usize, usize, Vec<Value>)> {
    fn go(schema: &Schema, e: &CExpr, trust: &Trust, out: &mut Vec<(usize, usize, Vec<Value>)>) {
        if let Some(p) = trust.global.proof(schema, e) {
            if !out.contains(&p) {
                out.push(p);
            }
            return;
        }
        match e {
            CExpr::And(v) | CExpr::Or(v) => v.iter().for_each(|x| go(schema, x, trust, out)),
            CExpr::Exists { query, negated: false } => {
                top_terms(query).into_iter().for_each(|x| go(schema, x, trust, out))
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    if let Policy::Expr(e) = policy
        && !trust.global.is_empty()
    {
        go(schema, e, trust, &mut out);
    }
    out
}

/// Rapport n° 66 (M1) : l'écriture d'une ligne de `table`, que seul un rôle
/// global prouvé couvre, atteint-elle la ligne d'un **pair** ? Rend (rôle
/// lisible, colonne de compte) si une colonne de compte de `table` désigne
/// des porteurs de ce même rôle (`Globals::peers`). `sets` : les colonnes
/// qu'un `update` écrit ; `query` : sa requête (`c is null` au premier
/// niveau : la ligne n'est à personne, on ne la prend à personne).
pub(crate) fn peer_write(
    schema: &Schema,
    policy: &Policy,
    table: usize,
    sets: &[(usize, CExpr)],
    query: Option<&Query>,
    trust: &Trust,
) -> Option<Peer> {
    let proofs = global_proofs(schema, policy, trust);
    // Rapport n° 67 (M1) : la règle a une branche propriétaire (elle
    // n'exige pas le rôle d'un bout à l'autre, et l'écriture est couverte).
    let owner_branch = !policy_global(schema, policy, trust);
    let own = |table: usize, sets: &[(usize, CExpr)], query: Option<&Query>| -> Option<(String, usize)> {
        let tb = &schema.tables[table];
        for c in 1..tb.cols.len() {
            if crate::authority::id_domain(schema, table, c) != Some(TABLE_AUTH_USER) {
                continue;
            }
            let free = query.is_some_and(|q| {
                let slot = q.steps[0].slot;
                top_terms(q).into_iter().any(
                    |t| matches!(t, CExpr::IsNull(x, false) if matches!(**x, CExpr::Col { slot: s, col } if s == slot && col == c)),
                )
            });
            if free {
                continue;
            }
            let takes = sets.iter().any(|(k, e)| *k == c && matches!(e, CExpr::SessionUser));
            for (m, r, s) in &proofs {
                // Ce rôle est au-dessus des propriétaires : la règle est
                // « le propriétaire, `or` un rôle plus élevé », la forme
                // même que la note conseille.
                if owner_branch && trust.global.above(table, c, *m, *r, s) {
                    continue;
                }
                if trust.global.peers(table, c, *m, *r, s, takes) {
                    return Some((trust.global.show_role(schema, *m, *r, s), c));
                }
            }
        }
        None
    };
    if let Some((role, col)) = own(table, sets, query) {
        return Some(Peer { role, col, via: None });
    }
    // Rapport n° 67 (m8) : une table fille. La ligne n'a pas de colonne de
    // compte, mais une référence la rattache à une ligne dont la colonne de
    // compte désigne des pairs (`notes.case_id` vers `cases.staff_id`) : le
    // porteur écrit ce qui est rattaché au dossier d'un autre. Un seul
    // saut, par une colonne `references` de la table écrite ; une chaîne
    // plus longue n'est pas suivie (limite écrite, `docs/08`).
    let tb = &schema.tables[table];
    (1..tb.cols.len()).find_map(|c| {
        let parent = domain(schema, table, c).filter(|d| *d != TABLE_AUTH_USER && *d != table)?;
        let (role, col) = own(parent, &[], None)?;
        Some(Peer {
            role,
            col,
            via: Some((c, parent)),
        })
    })
}

/// Ce que `peer_write` a trouvé : le rôle lisible, la colonne de compte qui
/// désigne des pairs, et, pour une table fille, la référence qui y mène
/// (colonne de la table écrite, table parente où est la colonne de compte).
pub(crate) struct Peer {
    pub role: String,
    pub col: usize,
    pub via: Option<(usize, usize)>,
}

/// Une branche de la règle exige un rôle global qui n'est pas prouvé :
/// (épreuve, pourquoi, correction). Voir `roles::Globals::unproven`.
pub(crate) fn policy_unproven(schema: &Schema, policy: &Policy, trust: &Trust) -> Option<(String, String, String)> {
    match policy {
        Policy::Expr(e) => trust.global.unproven(schema, e),
        _ => None,
    }
}

/// La règle exige-t-elle un rôle global prouvé ? Toute écriture de l'action
/// est alors couverte.
pub(crate) fn policy_global(schema: &Schema, policy: &Policy, trust: &Trust) -> bool {
    matches!(policy, Policy::Expr(e) if global(schema, e, trust, 0))
}

pub(crate) fn policy_controls(schema: &Schema, policy: &Policy, p: usize, trust: &Trust) -> Vec<Control> {
    match policy {
        Policy::Expr(e) => controls(schema, e, p, trust, 0),
        _ => Vec::new(),
    }
}

/// La règle prouve-t-elle, pour la ligne de `table` dont la clé est `:p`,
/// que sa colonne `col` désigne une ligne de `d` que l'utilisateur atteint ?
/// (rapport n° 69, B-m1 ; forme (R) de `authority.rs`.) Comme `controls`,
/// la colonne lue tenant la place du paramètre : un `exists` non nié dont
/// une étape `y` porte `y.id = :p` au premier niveau, et où `y.col` est
/// égalée, au premier niveau de sa requête ou d'un `exists` non nié de
/// premier niveau, à une colonne de confiance d'une étape atteinte depuis
/// l'utilisateur. `a and b` : un terme ; `a or b` : chaque branche ; un rôle
/// global prouvé contrôle tout. Jamais pour un compte.
pub(crate) fn policy_row_controls(
    schema: &Schema,
    policy: &Policy,
    table: usize,
    p: usize,
    col: usize,
    d: usize,
    trust: &Trust,
) -> bool {
    match policy {
        Policy::Expr(e) => d != TABLE_AUTH_USER && row_controls(schema, e, (table, p, col, d), trust, 0),
        _ => false,
    }
}

fn row_controls(schema: &Schema, e: &CExpr, row: (usize, usize, usize, usize), trust: &Trust, depth: u8) -> bool {
    let (table, p, col, d) = row;
    if global(schema, e, trust, depth) {
        return true;
    }
    match e {
        CExpr::And(v) => v.iter().any(|x| row_controls(schema, x, row, trust, depth)),
        CExpr::Or(v) => v.iter().all(|x| row_controls(schema, x, row, trust, depth)),
        CExpr::Exists { query, negated: false } => {
            if depth < OR_DEPTH
                && let Some(variants) = or_variants(schema, query, trust, depth)
            {
                return variants.into_iter().all(|q| {
                    let e = CExpr::Exists {
                        query: Box::new(q),
                        negated: false,
                    };
                    row_controls(schema, &e, row, trust, depth + 1)
                });
            }
            let eqs = top_eqs(query);
            // La ligne même : sa clé égale au paramètre.
            let Some(y) = eqs
                .iter()
                .find(|e| e.table == table && e.col == 0 && matches!(e.rhs, CExpr::Param(i) if *i == p))
                .map(|e| e.slot)
            else {
                return false;
            };
            // `z.k = y.col`, `z` atteinte sans passer par `y.col` (`grow` ne
            // traverse pas une colonne qui n'est pas de confiance), `z.k` de
            // confiance et de domaine `d`.
            let proves = |eqs: &[TopEq], reached: &[usize]| {
                eqs.iter().any(|e| {
                    matches!(*e.rhs, CExpr::Col { slot, col: c } if slot == y && c == col)
                        && e.slot != y
                        && reached.contains(&e.slot)
                        && trust.trusted(e.table, e.col)
                        && domain(schema, e.table, e.col) == Some(d)
                })
            };
            if proves(&eqs, &reach(schema, query, &eqs, trust, &[])) {
                return true;
            }
            top_terms(query).into_iter().any(|t| {
                let CExpr::Exists {
                    query: sub,
                    negated: false,
                } = t
                else {
                    return false;
                };
                let sub_eqs = top_eqs(sub);
                proves(&sub_eqs, &reach(schema, sub, &sub_eqs, trust, &[]))
            })
        }
        _ => false,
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
    trust: &Trust,
    strict: bool,
) -> Result<(), Uncovered> {
    // (G) : la règle exige un rôle global prouvé.
    if policy_global(schema, policy, trust) {
        return Ok(());
    }
    let slot = q.steps[0].slot;
    let eqs = top_eqs(q);
    // (A) : la ligne écrite porte elle-même `compte = session.user_id`.
    // (B) : un `exists` la relie à une ligne de l'utilisateur, par des
    // colonnes de confiance.
    // `strict` (rapport n° 67, M2) : sauf colonne libre, où chacun s'inscrit.
    if eqs
        .iter()
        .any(|e| e.slot == slot && is_session_eq(schema, e) && !(strict && trust.free_by(e.table, e.col).is_some()))
        || tied_steps(schema, q, &eqs, trust, false).contains(&slot)
    {
        return Ok(());
    }
    let mut why = Uncovered::default();
    for e in eqs.iter().filter(|e| e.slot == slot) {
        if param_covers(schema, policy, created, nparams, e, &mut why, trust, strict) {
            return Ok(());
        }
    }
    Err(why)
}

/// (C) et (D) pour une égalité `colonne = :p` de la ligne écrite ; note dans
/// `why` de quoi écrire la correction.
#[allow(clippy::too_many_arguments)]
fn param_covers(
    schema: &Schema,
    policy: &Policy,
    created: &[(usize, usize)],
    nparams: usize,
    e: &TopEq,
    why: &mut Uncovered,
    trust: &Trust,
    strict: bool,
) -> bool {
    let (CExpr::Param(p), Some(d)) = (e.rhs, domain(schema, e.table, e.col)) else {
        return false;
    };
    // Rapport n° 68 (M1) : `référence libre = :p` désigne une ligne que
    // n'importe qui a rangée là. Un compte libre, comme pour (A) : il ne
    // couvre pas l'écriture d'une preuve (`strict`).
    if d == TABLE_AUTH_USER {
        if strict && e.col != 0 && trust.free_by(e.table, e.col).is_some() {
            return false;
        }
    } else if !trust.holds(e.table, e.col) {
        return false;
    }
    // (D)
    if let Some(c) = created.iter().find(|c| c.0 == *p) {
        if c.1 == d {
            return true;
        }
        why.created_other.get_or_insert(*c);
        return false;
    }
    // (C)
    let ctl = policy_controls(schema, policy, *p, trust);
    if ctl.iter().any(|c| c.covers(d)) {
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
///   domaine, `x.id` seulement) et l'étape `x` est à l'utilisateur par
///   elle-même (`ingest::own_tied`, celui d'E0409 : sa propre colonne
///   de compte, ni chaîne de jointures ni `exists`, rapports n° 32 et 33) ;
///   soit
///   `x.c` est un compte que le `select` égale à `session.user_id` au
///   premier niveau, et la colonne porte un compte.
///
/// Un calcul, une constante, une valeur lue de l'élément d'un flux ne
/// couvrent rien : le flux nommerait la ligne d'un autre.
#[allow(clippy::too_many_arguments)]
pub fn upsert_covered(
    schema: &Schema,
    policy: &Policy,
    created: &[(usize, usize)],
    nparams: usize,
    table: usize,
    key: &[(usize, Option<&CExpr>)],
    q: Option<&Query>,
    trust: &Trust,
    strict: bool,
) -> Result<(), Uncovered> {
    if policy_global(schema, policy, trust) {
        return Ok(());
    }
    let unfree = |col: usize| !(strict && trust.free_by(table, col).is_some());
    let mut why = Uncovered::default();
    for &(col, value) in key {
        let Some(rhs) = value else { continue };
        let e = TopEq {
            slot: usize::MAX,
            table,
            col,
            rhs,
        };
        // (A), sauf colonne libre (rapport n° 67, M2).
        if (is_session_eq(schema, &e) && unfree(col))
            || param_covers(schema, policy, created, nparams, &e, &mut why, trust, strict)
        {
            return Ok(());
        }
        // (E)
        if let (Some(q), CExpr::Col { slot, col: c2 }) = (q, rhs)
            && let Some(step) = q.steps.iter().find(|s| s.slot == *slot)
        {
            // Lien direct seulement (rapport n° 32, M2) : la clé `x.id` d'une
            // étape à l'utilisateur par elle-même, jamais une chaîne de
            // jointures ni une clé étrangère que l'utilisateur a écrite.
            if *c2 == 0
                && trust.holds(table, col)
                && same_row(schema, (table, col), (step.table, *c2))
                && crate::ingest::own_tied(schema, q, *slot, trust)
            {
                return Ok(());
            }
            let account = TopEq {
                rhs: &CExpr::SessionUser,
                ..e
            };
            if is_session_eq(schema, &account)
                && unfree(col)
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

/// Rapport n° 67 (M2) : l'écriture exige-t-elle la forme stricte de (A) ?
/// Oui si elle met quelque chose dans une colonne identifiante de la ligne
/// (une preuve pour d'autres règles), sauf à vider la colonne libre
/// elle-même (`set client_id = null where client_id = session.user_id` :
/// l'inscrit s'en va). Renommer ou supprimer par une colonne libre reste
/// couvert : c'est ce que la dérogation a déclaré (chacun s'y inscrit).
pub fn strict_sets(schema: &Schema, trust: &Trust, table: usize, sets: &[(usize, CExpr)]) -> bool {
    sets.iter().any(|(c, e)| {
        crate::authority::id_domain(schema, table, *c).is_some()
            && !(matches!(e, CExpr::Const(Value::Null)) && trust.free_by(table, *c).is_some())
    })
}

/// Rapport n° 67 (M2) : la ligne écrite n'est dite à l'utilisateur que par
/// une colonne de compte libre. Rend la suite du message d'E0305 et le début
/// de sa correction. `cols` : les colonnes de `table` comparées à
/// `session.user_id` (le `where` d'un `update`, la clé d'un upsert).
pub fn free_note(schema: &Schema, trust: &Trust, table: usize, cols: &[usize]) -> Option<(String, String)> {
    let tn = &schema.tables[table].name;
    let (col, by) = cols.iter().find_map(|c| trust.free_by(table, *c).map(|a| (*c, a)))?;
    let cn = &schema.tables[table].cols[col].name;
    Some((
        format!(
            ". `{tn}.{cn} = session.user_id` does not say whose row it is: action `{by}` writes an account into `{tn}.{cn}` under `unscoped ({tn})`, so whoever may call `{by}` puts an account on any row of `{tn}`"
        ),
        format!(
            "make the policy of `{by}` control the row it updates and remove `{tn}` from its `unscoped` (a proven global role does: `policy {by}: is_staff();`, `lingot://recettes/roles`; so does a token: `lingot://erreurs/E0305`), then `{tn}.{cn}` names the user's rows again; or: "
        ),
    ))
}

/// Colonnes de la ligne écrite par `q` que son `where` égale à
/// `session.user_id` au premier niveau, ou, colonnes de compte, à un
/// paramètre (que la règle égale à `session.user_id`, forme (C) ; rapport
/// n° 68).
pub fn session_cols(schema: &Schema, q: &Query) -> Vec<usize> {
    let slot = q.steps[0].slot;
    top_eqs(q)
        .iter()
        .filter(|e| {
            e.slot == slot
                && (is_session_eq(schema, e)
                    || (e.col != 0
                        && matches!(e.rhs, CExpr::Param(_))
                        && domain(schema, e.table, e.col) == Some(TABLE_AUTH_USER)))
        })
        .map(|e| e.col)
        .collect()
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
    // Rapport n° 82, M4 : la clé d'un navigateur, sans compte.
    if let Some(v) = visitor_col(schema, table)
        && !key.split(", ").any(|k| k == v)
    {
        ways.push(format!(
            "if a row of `{tn}` belongs to the browser in `{tn}.{v}`, make the key the browser's: declare `unique ({v}, {key})` in `table {tn}` in place of `unique ({key})` (kept, it would still refuse a key another browser holds), leave `{v}` to its default, and write `on conflict ({v}, {key}) do update ...`"
        ));
    }
    match owner_col(schema, table) {
        Some(o) if !key.split(", ").any(|k| k == o) => ways.push(format!(
            "if a row of `{tn}` belongs to the user in `{tn}.{o}`, make the key the user's: declare `unique ({o}, {key})` in `table {tn}`, insert `session.user_id` into `{o}`, and write `on conflict ({o}, {key}) do update ...`"
        )),
        Some(o) => ways.push(format!(
            "insert `session.user_id` into `{tn}.{o}`: the row found is then the user's"
        )),
        None => ways.push(format!(
            "put in the key of `{tn}` a column that names the user's row: a column `references auth_user(id)` that receives `session.user_id`, or a column whose value is a parameter the policy controls, or `x.id` of a row joined in the `select` whose own account column is compared to `session.user_id` (an `exists` on a table of members does not tie it)"
        )),
    }
    ways.push(format!(
        "if the rows of `{tn}` are shared (a catalogue fed by everyone), say so: `policy {action}: {};` (listed first by `lingot access`, under `review first`): you then answer yourself for who may overwrite them",
        unscoped_with(schema, rule, unscoped, table)
    ));
    format!(
        "{}. Without it, a user would overwrite another user's row by inserting a row with the same key `({key})`",
        ways.join("; ")
    )
}

/// Applique la règle au compte visé par `auth_set_password` ou
/// `auth_revoke_tokens`.
pub fn account_covered(
    schema: &Schema,
    policy: &Policy,
    created: &[(usize, usize)],
    user: &CExpr,
    trust: &Trust,
) -> bool {
    match user {
        CExpr::SessionUser => true,
        CExpr::Param(p) => {
            created.contains(&(*p, TABLE_AUTH_USER))
                || policy_controls(schema, policy, *p, trust)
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

/// Colonne de `table` qui porte le navigateur auteur : `text default
/// session.visitor` (issue #5).
pub(crate) fn visitor_col(schema: &Schema, table: usize) -> Option<&str> {
    schema.tables[table]
        .cols
        .iter()
        .find(|c| c.default == DefaultKind::SessionVisitor && c.ty == ColType::Text)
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
/// `frees` : l'écriture pose une colonne identifiante (un compte, une
/// référence). Sous `unscoped`, cette colonne deviendrait libre et les
/// règles qui s'y fient seraient refusées à leur tour (rapport n° 69,
/// B-m2) : la dérogation n'est alors pas proposée, chaque ligne à coller
/// doit compiler.
#[allow(clippy::too_many_arguments)]
pub fn fix(
    schema: &Schema,
    action: &str,
    rule: &str,
    unscoped: &[usize],
    table: usize,
    why: &Uncovered,
    names: &[ParamDef],
    frees: bool,
) -> String {
    let t = &schema.tables[table];
    let tn = &t.name;
    let owner = owner_col(schema, table);
    // Rapport n° 82, M4 : une ligne qui appartient à un navigateur se
    // contrôle par sa colonne, sans compte ni table de membres.
    let visitor = visitor_col(schema, table);
    let mut ways: Vec<String> = Vec::new();
    if let Some(o) = owner {
        ways.push(format!(
            "if a row of `{tn}` belongs to the user in `{tn}.{o}`, add `and {o} = session.user_id` to the `where`"
        ));
    }
    if let Some(v) = visitor {
        ways.push(format!(
            "if a row of `{tn}` belongs to the browser in `{tn}.{v}`, add `and {v} = session.visitor` to the `where`"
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
    let target_visitor = visitor_col(schema, target).filter(|_| target != table);
    if let Some(v) = visitor {
        ways.push(format!(
            "{designated} make the policy check that it belongs to the browser: `policy {action}: exists (select 1 from {tn} x where x.{cn} = :{pn} and x.{v} = session.visitor);`"
        ));
    } else if let (None, Some(v)) = (target_owner, target_visitor) {
        ways.push(format!(
            "{designated} make the policy check that the row it references belongs to the browser: `policy {action}: exists (select 1 from {} x where x.id = :{pn} and x.{v} = session.visitor);`",
            schema.tables[target].name
        ));
    }
    let browser_only = owner.is_none() && target_owner.is_none() && (visitor.is_some() || target_visitor.is_some());
    if !browser_only {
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
    }
    if !frees {
        ways.push(format!(
            "if this write is not tied to the user (a stock, a counter, a token), say so: `policy {action}: {};` (listed by `lingot access`; an administrator's action needs none: a proven global role covers it, `lingot://recettes/roles`)",
            unscoped_with(schema, rule, unscoped, table)
        ));
    }
    format!("{}. Accepted forms: `lingot://erreurs/E0305`", ways.join("; "))
}

//! Colonnes de rôle (7 décembre 2026) : une colonne qu'une règle d'accès
//! compare à une valeur pour accorder un droit ne vaut que si chacun ne
//! peut pas s'y écrire le rôle qu'il veut.
//!
//! **Défaut corrigé.** `owns(:l)` lisait `m.role = 'owner'` sur la ligne de
//! membre de l'utilisateur ; une action `update members set role = :r where
//! list_id = :l and user_id = session.user_id` sous `is_member(:l)` laissait
//! une lectrice se faire propriétaire, puis retirer le vrai propriétaire.
//!
//! **Épreuve de rôle.** Dans une règle d'accès (vue ou action, prédicats
//! développés), un `exists` non nié dont une ligne `y` est la ligne de
//! l'utilisateur (`y.<compte> = session.user_id` au premier niveau) et porte
//! au premier niveau un terme sur une colonne `y.r` qui n'est ni la clé ni
//! une colonne identifiante : `y.r = 'c'`, `y.r in (...)`, `y.r <> 'c'`,
//! `y.r not in (...)`, `y.r = :p`, `y.r` (booléen), `not y.r`. Chaque terme
//! accepte un ensemble de valeurs ; `M.r` (`M` la table de `y`) est alors une
//! **colonne de rôle**. Depuis le 8 décembre 2026, toute la règle est lue
//! (`writes::pool`) : un `exists` à toute profondeur (sous `or`, `case`,
//! `not`, dans une autre requête), un terme sous un `or` de la requête ou
//! sous `case`, une ligne liée par une égalité où qu'elle soit. Un terme
//! sous une négation accepte le complément ; sous une polarité inconnue
//! (condition d'un `case`), le terme et son complément. `S` (ci-dessous),
//! ce qui accorde, reste lu au premier niveau.
//!
//! **Droits d'une valeur.** Les droits de `v` : les épreuves de `M.r` de
//! toute l'application qui acceptent `v`. Une valeur grimpe si ses droits ne
//! sont pas compris dans ceux du rôle de l'auteur de l'écriture.
//!
//! **Écriture sûre** de `M.r` (`insert` avec ses défauts, `insert ...
//! select` y compris sous `json_each`, `update ... set`, `set` d'un `do
//! update`) : l'ensemble `V` des valeurs possibles (une constante ; un
//! paramètre : son énumération ou ses deux booléens, resserrés par les
//! `check :p in (...)` et `check :p = '...'` qui précèdent l'écriture ;
//! sinon toute valeur) et l'une de ces conditions :
//!
//! 1. aucune valeur de `V` n'a de droit (une constante sans droit, `null`) ;
//! 2. l'instruction est un `insert` dont une colonne identifiante reçoit la
//!    clé d'une ligne créée par l'action (`let x = insert ... returning id`,
//!    `auth_signup`) : la ligne créatrice, celle du premier propriétaire ;
//! 3. la règle de l'action exige un rôle `S` dans `M.r`, sur la ligne de
//!    l'utilisateur **du même conteneur** que la ligne écrite (son `exists`
//!    relie la ligne de rôle, par des égalités entre colonnes identifiantes,
//!    à une ligne désignée par le paramètre qui désigne aussi la ligne
//!    écrite), ou sur une ligne sans autre attache que le compte (un rôle
//!    global, `profiles.role`), et **chaque** valeur `w` de `S` a au moins
//!    les droits de chaque valeur de `V` ;
//! 4. l'action porte `unscoped (M)` : l'auteur en répond, `lingot access` la
//!    liste ;
//! 5. l'action est `operator` et seul le jeton l'appelle (`lingot import`
//!    ne passe par aucune action).
//!
//! `S` se lit dans la règle : `a and b` croise les rôles exigés, `a or b`
//! les réunit si chaque branche en exige un (sinon rien n'est exigé).
//!
//! Sinon la colonne de rôle n'est pas de confiance, et toute règle qui
//! l'éprouve est refusée (E0305, vue comme action). L'erreur nomme
//! l'écriture fautive et propose d'ajouter à sa règle une règle de
//! l'application qui exige un rôle suffisant, paramètre renommé.

use crate::authority::{Launch, MAX_DEPTH, Site, SuiteArg, Trust, id_domain};
use crate::ir::*;
use crate::writes::{Pol, TopEq, created, domain, is_session_eq, owner_col, pool, same_row, top_eqs, top_terms};
use lingot_store::schema::TABLE_AUTH_USER;
use std::cell::RefCell;
use std::collections::HashMap;

/// Valeurs qu'un terme accepte.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Accept {
    Only(Vec<Value>),
    AllBut(Vec<Value>),
}

impl Accept {
    fn has(&self, v: &Value) -> bool {
        match self {
            Accept::Only(s) => s.contains(v),
            Accept::AllBut(s) => !s.contains(v),
        }
    }

    fn meet(self, o: Accept) -> Accept {
        match (self, o) {
            (Accept::Only(a), b) | (b, Accept::Only(a)) => Accept::Only(a.into_iter().filter(|v| b.has(v)).collect()),
            (Accept::AllBut(mut a), Accept::AllBut(b)) => {
                for v in b {
                    if !a.contains(&v) {
                        a.push(v);
                    }
                }
                Accept::AllBut(a)
            }
        }
    }

    fn join(self, o: Accept) -> Accept {
        match (self, o) {
            (Accept::Only(mut a), Accept::Only(b)) => {
                for v in b {
                    if !a.contains(&v) {
                        a.push(v);
                    }
                }
                Accept::Only(a)
            }
            (Accept::Only(a), Accept::AllBut(b)) | (Accept::AllBut(b), Accept::Only(a)) => {
                Accept::AllBut(b.into_iter().filter(|v| !a.contains(v)).collect())
            }
            (Accept::AllBut(a), Accept::AllBut(b)) => Accept::AllBut(a.into_iter().filter(|v| b.contains(v)).collect()),
        }
    }
}

/// Une colonne qui peut porter un rôle : ni la clé, ni une colonne
/// identifiante, ni un `id`.
fn role_col(schema: &Schema, t: usize, c: usize) -> bool {
    let col = &schema.tables[t].cols[c];
    c != 0 && domain(schema, t, c).is_none() && col.ty != ColType::Id && col.ty != ColType::File
}

/// Une valeur, écrite comme dans la source.
fn show(schema: &Schema, ty: ColType, v: &Value) -> String {
    match (ty, v) {
        (ColType::Enum(i), Value::Enum(r)) => schema
            .enums
            .get(i as usize)
            .and_then(|e| e.1.get(*r as usize))
            .map_or_else(|| "?".to_string(), |n| format!("'{n}'")),
        (_, Value::Text(t)) => format!("'{}'", t.replace('\'', "''")),
        (_, Value::Bool(b)) => b.to_string(),
        (_, Value::Int(i)) => i.to_string(),
        (_, Value::Null) => "null".to_string(),
        (_, other) => format!("{other:?}"),
    }
}

fn show_list(schema: &Schema, ty: ColType, vs: &[Value]) -> String {
    vs.iter().map(|v| show(schema, ty, v)).collect::<Vec<_>>().join(", ")
}

/// Toutes les valeurs d'un type, quand il en a peu : une énumération, un
/// booléen.
fn universe(schema: &Schema, ty: ColType) -> Option<Vec<Value>> {
    match ty {
        ColType::Enum(i) => schema
            .enums
            .get(i as usize)
            .map(|e| (0..e.1.len()).map(|r| Value::Enum(r as u8)).collect()),
        ColType::Bool => Some(vec![Value::Bool(true), Value::Bool(false)]),
        _ => None,
    }
}

/// Une requête d'`exists` et ses `exists` non niés de premier niveau, de
/// proche en proche (un prédicat appelé dans un `exists`).
pub(crate) struct Cluster<'q> {
    pub(crate) steps: Vec<(usize, usize)>,
    pub(crate) eqs: Vec<TopEq<'q>>,
    terms: Vec<&'q CExpr>,
}

pub(crate) fn cluster(q: &Query) -> Cluster<'_> {
    let mut out = Cluster {
        steps: Vec::new(),
        eqs: Vec::new(),
        terms: Vec::new(),
    };
    let mut todo = vec![q];
    while let Some(q) = todo.pop() {
        out.steps.extend(q.steps.iter().map(|s| (s.slot, s.table)));
        out.eqs.extend(top_eqs(q));
        for t in top_terms(q) {
            out.terms.push(t);
            if let CExpr::Exists { query, negated: false } = t {
                todo.push(query);
            }
        }
    }
    out
}

impl Cluster<'_> {
    pub(crate) fn table_of(&self, slot: usize) -> Option<usize> {
        self.steps.iter().find(|s| s.0 == slot).map(|s| s.1)
    }

    /// La ligne de l'utilisateur : `y.<compte> = session.user_id`.
    fn tied(&self, schema: &Schema, y: usize) -> bool {
        self.eqs.iter().any(|e| e.slot == y && is_session_eq(schema, e))
    }

    /// Les termes de rôle portés par la ligne `y` : (colonne, valeurs
    /// acceptées).
    fn role_terms(&self, schema: &Schema, y: usize) -> Vec<(usize, Accept)> {
        let Some(t) = self.table_of(y) else { return Vec::new() };
        let is_role = |slot: usize, col: usize| slot == y && role_col(schema, t, col);
        let mut out = Vec::new();
        for e in self.eqs.iter().filter(|e| is_role(e.slot, e.col)) {
            match e.rhs {
                CExpr::Const(Value::Null) => out.push((e.col, Accept::Only(Vec::new()))),
                CExpr::Const(v) => out.push((e.col, Accept::Only(vec![v.clone()]))),
                CExpr::Param(_) => out.push((e.col, Accept::AllBut(Vec::new()))),
                _ => {}
            }
        }
        let col_of = |x: &CExpr| match x {
            CExpr::Col { slot, col } if is_role(*slot, *col) => Some(*col),
            _ => None,
        };
        for term in &self.terms {
            match term {
                CExpr::Cmp(CmpOp::Ne, a, b) => {
                    for (x, v) in [(a, b), (b, a)] {
                        if let (Some(c), CExpr::Const(v)) = (col_of(x), &**v) {
                            out.push((c, Accept::AllBut(vec![v.clone()])));
                        }
                    }
                }
                CExpr::InList(x, vs) => {
                    if let Some(c) = col_of(x) {
                        out.push((c, Accept::Only(vs.clone())));
                    }
                }
                CExpr::Not(inner) => match &**inner {
                    CExpr::InList(x, vs) => {
                        if let Some(c) = col_of(x) {
                            out.push((c, Accept::AllBut(vs.clone())));
                        }
                    }
                    CExpr::Cmp(CmpOp::Eq, a, b) => {
                        for (x, v) in [(a, b), (b, a)] {
                            if let (Some(c), CExpr::Const(v)) = (col_of(x), &**v) {
                                out.push((c, Accept::AllBut(vec![v.clone()])));
                            }
                        }
                    }
                    x => {
                        if let Some(c) = col_of(x) {
                            out.push((c, Accept::Only(vec![Value::Bool(false)])));
                        }
                    }
                },
                x => {
                    if let Some(c) = col_of(x) {
                        out.push((c, Accept::Only(vec![Value::Bool(true)])));
                    }
                }
            }
        }
        out
    }

    /// Égalités entre colonnes identifiantes de même domaine : (a, b).
    fn edges(&self, schema: &Schema) -> Vec<(usize, usize)> {
        self.eqs
            .iter()
            .filter_map(|e| match *e.rhs {
                CExpr::Col { slot, col } => self
                    .table_of(slot)
                    .filter(|t| same_row(schema, (e.table, e.col), (*t, col)))
                    .map(|_| (e.slot, slot)),
                _ => None,
            })
            .filter(|(a, b)| a != b)
            .collect()
    }

    /// Lignes désignées par un paramètre : (ligne, paramètre, domaine).
    fn anchors(&self, schema: &Schema) -> Vec<(usize, usize, usize)> {
        self.eqs
            .iter()
            .filter_map(|e| match e.rhs {
                CExpr::Param(p) => domain(schema, e.table, e.col)
                    .filter(|d| *d != TABLE_AUTH_USER)
                    .map(|d| (e.slot, *p, d)),
                _ => None,
            })
            .collect()
    }

    /// Le rôle que cet `exists` exige dans `m.r` de l'utilisateur, pour la
    /// ligne désignée par `anchor` (paramètre, domaine) ou pour un rôle
    /// global.
    fn requires(&self, schema: &Schema, m: usize, r: usize, anchor: Option<(usize, usize)>) -> Option<Accept> {
        let edges = self.edges(schema);
        let anchors = self.anchors(schema);
        let connected = |y: usize, z: usize| {
            let mut seen = vec![y];
            let mut i = 0;
            while i < seen.len() {
                let a = seen[i];
                for &(u, v) in &edges {
                    for (from, to) in [(u, v), (v, u)] {
                        if from == a && !seen.contains(&to) {
                            seen.push(to);
                        }
                    }
                }
                i += 1;
            }
            seen.contains(&z)
        };
        let mut acc: Option<Accept> = None;
        for &(y, t) in &self.steps {
            if t != m || !self.tied(schema, y) {
                continue;
            }
            let terms: Vec<Accept> = self
                .role_terms(schema, y)
                .into_iter()
                .filter(|x| x.0 == r)
                .map(|x| x.1)
                .collect();
            if terms.is_empty() {
                continue;
            }
            let global = !anchors.iter().any(|a| a.0 == y) && !edges.iter().any(|(a, b)| *a == y || *b == y);
            let same =
                anchor.is_some_and(|(p, d)| anchors.iter().any(|&(z, p2, d2)| p2 == p && d2 == d && connected(y, z)));
            if !global && !same {
                continue;
            }
            let a = terms
                .into_iter()
                .reduce(Accept::meet)
                .unwrap_or(Accept::AllBut(Vec::new()));
            acc = Some(match acc {
                None => a,
                Some(b) => b.meet(a),
            });
        }
        acc
    }
}

/// Le rôle que la règle `e` exige dans `m.r` (voir l'en-tête).
fn requires(schema: &Schema, e: &CExpr, m: usize, r: usize, anchor: Option<(usize, usize)>) -> Option<Accept> {
    match e {
        CExpr::And(v) => v
            .iter()
            .filter_map(|x| requires(schema, x, m, r, anchor))
            .reduce(Accept::meet),
        CExpr::Or(v) => {
            let mut acc: Option<Accept> = None;
            for x in v {
                let a = requires(schema, x, m, r, anchor)?;
                acc = Some(match acc {
                    None => a,
                    Some(b) => b.join(a),
                });
            }
            acc
        }
        CExpr::Exists { query, negated: false } => cluster(query).requires(schema, m, r, anchor),
        _ => None,
    }
}

fn policy_requires(schema: &Schema, p: &Policy, m: usize, r: usize, anchor: Option<(usize, usize)>) -> Option<Accept> {
    match p {
        Policy::Expr(e) => requires(schema, e, m, r, anchor),
        _ => None,
    }
}

/// Une épreuve de rôle : `M.r` et les valeurs qu'elle accepte.
#[derive(Clone, Debug)]
pub(crate) struct Test {
    pub table: usize,
    pub col: usize,
    pub accept: Accept,
}

/// Les épreuves de rôle d'une règle, **dans toute la règle** (8 décembre
/// 2026, `writes::pool`) : chaque `exists` à toute profondeur (sous `or`,
/// `case`, `not`, dans une autre requête), chaque terme où qu'il soit (sous
/// un `or` de la requête, un `case`). Une ligne est celle de l'utilisateur
/// si une égalité `y.<compte> = session.user_id` la désigne, où qu'elle
/// soit. Un terme sous une négation accepte le complément de ses valeurs ;
/// sous une polarité inconnue (condition d'un `case`, opérande), les deux :
/// au plus strict, une épreuve de trop ne fait que resserrer.
fn tests_of(schema: &Schema, e: &CExpr, out: &mut Vec<Test>) {
    let pl = pool(e);
    let tied = |y: usize| pl.eqs.iter().any(|(e, _)| e.slot == y && is_session_eq(schema, e));
    let role_of = |x: &CExpr| match *x {
        CExpr::Col { slot, col } if tied(slot) => pl
            .table_of(slot)
            .filter(|t| role_col(schema, *t, col))
            .map(|t| (t, col)),
        _ => None,
    };
    let mut add = |(t, c): (usize, usize), a: Accept, pol: Pol| {
        let flip = |a: Accept| match a {
            Accept::Only(v) => Accept::AllBut(v),
            Accept::AllBut(v) => Accept::Only(v),
        };
        let all = match pol {
            Pol::Pos => vec![a],
            Pol::Neg => vec![flip(a)],
            Pol::Any => vec![a.clone(), flip(a)],
        };
        for accept in all {
            if !out.iter().any(|x| x.table == t && x.col == c && x.accept == accept) {
                out.push(Test {
                    table: t,
                    col: c,
                    accept,
                });
            }
        }
    };
    for (e, pol) in &pl.eqs {
        let Some(k) = role_of(&CExpr::Col {
            slot: e.slot,
            col: e.col,
        }) else {
            continue;
        };
        match e.rhs {
            // `y.r = null` ne vaut jamais, nié ou non.
            CExpr::Const(Value::Null) => add(k, Accept::Only(Vec::new()), Pol::Pos),
            CExpr::Const(v) => add(k, Accept::Only(vec![v.clone()]), *pol),
            // Toute valeur peut passer, niée ou non.
            CExpr::Param(_) => add(k, Accept::AllBut(Vec::new()), Pol::Pos),
            _ => {}
        }
    }
    for &(atom, pol) in &pl.atoms {
        match atom {
            CExpr::Cmp(CmpOp::Ne, a, b) => {
                for (x, v) in [(a, b), (b, a)] {
                    if let (Some(k), CExpr::Const(v)) = (role_of(x), &**v) {
                        add(k, Accept::AllBut(vec![v.clone()]), pol);
                    }
                }
            }
            CExpr::InList(x, vs) => {
                if let Some(k) = role_of(x) {
                    add(k, Accept::Only(vs.clone()), pol);
                }
            }
            // Une colonne booléenne en position de terme : `y.r`, `not y.r`.
            CExpr::Col { .. } => {
                if let Some(k) = role_of(atom) {
                    match pol {
                        Pol::Pos => add(k, Accept::Only(vec![Value::Bool(true)]), Pol::Pos),
                        Pol::Neg => add(k, Accept::Only(vec![Value::Bool(false)]), Pol::Pos),
                        Pol::Any => {
                            add(k, Accept::Only(vec![Value::Bool(true)]), Pol::Pos);
                            add(k, Accept::Only(vec![Value::Bool(false)]), Pol::Pos);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// L'épreuve, lisible : `members.role in ('owner', 'write')`.
fn show_test(schema: &Schema, t: &Test) -> String {
    let tb = &schema.tables[t.table];
    let col = &tb.cols[t.col];
    let name = format!("{}.{}", tb.name, col.name);
    match &t.accept {
        Accept::Only(v) if v.len() == 1 => format!("{name} = {}", show(schema, col.ty, &v[0])),
        Accept::Only(v) => format!("{name} in ({})", show_list(schema, col.ty, v)),
        Accept::AllBut(v) if v.is_empty() => format!("{name} = <parameter>"),
        Accept::AllBut(v) if v.len() == 1 => format!("{name} <> {}", show(schema, col.ty, &v[0])),
        Accept::AllBut(v) => format!("{name} not in ({})", show_list(schema, col.ty, v)),
    }
}

/// Une unité qui porte une règle : vue ou action.
pub struct Unit<'a> {
    pub policy: &'a Policy,
    /// Le texte de la règle, sans `unscoped`.
    pub rule: &'a str,
    /// Paramètres (et variables) de l'unité, par rang.
    pub names: Vec<&'a str>,
    /// « view `x` », « action `x` ».
    pub by: String,
}

/// Une écriture de colonne de rôle qui n'est pas sûre, ou qui ne l'est que
/// par `unscoped`.
pub struct Bad {
    /// Rang de l'action dans `sites`.
    pub site: usize,
    pub table: usize,
    pub col: usize,
    /// Sûre seulement par `unscoped (M)`.
    pub by_unscoped: bool,
    pub text: String,
    pub fix: String,
}

/// Les colonnes de rôle d'une application et leurs écritures fautives.
pub struct Roles {
    tests: Vec<Test>,
    pub bad: Vec<Bad>,
}

/// Une colonne de rôle pour `lingot access`.
pub struct RoleCol {
    pub table: usize,
    pub col: usize,
    pub trusted: bool,
    pub why: Option<String>,
}

impl Roles {
    /// Les colonnes de rôle, de confiance ou non.
    pub fn columns(&self) -> Vec<RoleCol> {
        let mut out: Vec<RoleCol> = Vec::new();
        for t in &self.tests {
            if out.iter().any(|c| c.table == t.table && c.col == t.col) {
                continue;
            }
            let bad: Vec<&Bad> = self
                .bad
                .iter()
                .filter(|b| !b.by_unscoped && b.table == t.table && b.col == t.col)
                .collect();
            // De confiance, mais par une dérogation : on dit laquelle.
            let exempt: Vec<String> = self
                .bad
                .iter()
                .filter(|b| b.by_unscoped && b.table == t.table && b.col == t.col)
                .map(|b| {
                    format!(
                        "{}; it is written under `unscoped`, so its author answers for it",
                        b.text
                    )
                })
                .collect();
            let why = (!bad.is_empty() || !exempt.is_empty()).then(|| {
                if bad.is_empty() {
                    return exempt.join("; ");
                }
                let mut s: Vec<&str> = bad.iter().take(3).map(|b| b.text.as_str()).collect();
                let more = if bad.len() > 3 {
                    format!("; and {} more such writes", bad.len() - 3)
                } else {
                    String::new()
                };
                s.dedup();
                format!("{}{more}", s.join("; "))
            });
            out.push(RoleCol {
                table: t.table,
                col: t.col,
                trusted: bad.is_empty(),
                why,
            });
        }
        out.sort_by_key(|c| (c.table, c.col));
        out
    }

    /// Les tables dont `unscoped` couvre une écriture de rôle de l'action.
    pub fn unscoped_used(&self, site: usize) -> Vec<usize> {
        self.bad
            .iter()
            .filter(|b| b.site == site && b.by_unscoped)
            .map(|b| b.table)
            .collect()
    }

    /// La règle s'appuie-t-elle sur une colonne de rôle hors de confiance ?
    /// (message, correction) de l'erreur.
    pub fn refusal(&self, schema: &Schema, unit: &Unit) -> Option<(String, String)> {
        let Policy::Expr(e) = unit.policy else { return None };
        let mut tests = Vec::new();
        tests_of(schema, e, &mut tests);
        let mut cols: Vec<(usize, usize)> = Vec::new();
        for t in &tests {
            if !cols.contains(&(t.table, t.col)) {
                cols.push((t.table, t.col));
            }
        }
        let mut whys = Vec::new();
        let mut fixes: Vec<&str> = Vec::new();
        let mut names = Vec::new();
        for (m, r) in cols {
            let bad: Vec<&Bad> = self
                .bad
                .iter()
                .filter(|b| !b.by_unscoped && b.table == m && b.col == r)
                .collect();
            if bad.is_empty() {
                continue;
            }
            let tb = &schema.tables[m];
            let n = format!("`{}.{}`", tb.name, tb.cols[r].name);
            let shown: Vec<String> = tests
                .iter()
                .filter(|t| t.table == m && t.col == r)
                .map(|t| format!("`{}`", show_test(schema, t)))
                .collect();
            let mut s: Vec<&str> = bad.iter().take(3).map(|b| b.text.as_str()).collect();
            s.dedup();
            let more = if bad.len() > 3 {
                format!("; and {} more such writes", bad.len() - 3)
            } else {
                String::new()
            };
            whys.push(format!(
                "{n} ({}), which a user may write without holding a role that grants as much, so the test proves nothing: {}{more}",
                shown.join(", "),
                s.join("; ")
            ));
            for b in bad {
                if !fixes.contains(&b.fix.as_str()) {
                    fixes.push(&b.fix);
                }
            }
            names.push(n);
        }
        if whys.is_empty() {
            return None;
        }
        Some((
            format!(
                "the policy `{}` of {} tests the role in {}",
                unit.rule,
                unit.by,
                whys.join("; and in ")
            ),
            format!(
                "{}; then every write of {} is made by a user whose own role grants at least what is written, and the policy holds as written",
                fixes.join("; "),
                names.join(", ")
            ),
        ))
    }
}

/// Les valeurs qu'une expression peut écrire : `None` pour toute valeur.
struct Values<'a> {
    schema: &'a Schema,
    act: &'a Action,
    /// Instructions qui précèdent l'écriture (leurs `check` bornent un
    /// paramètre).
    before: &'a [CStmt],
    /// Valeurs proposées d'une mise à jour sur conflit (`excluded.c`).
    excluded: Option<(usize, &'a [InsertValue], Option<&'a Query>)>,
}

impl Values<'_> {
    fn of(&self, e: &CExpr) -> Option<Vec<Value>> {
        match e {
            CExpr::Const(Value::Null) => Some(Vec::new()),
            CExpr::Const(v) => Some(vec![v.clone()]),
            CExpr::Param(p) => self.param(*p),
            CExpr::Coalesce(a, b) => union(self.of(a), self.of(b)),
            CExpr::Case(arms, other) => arms.iter().map(|(_, v)| self.of(v)).fold(self.of(other), union),
            CExpr::Col { slot, col } if self.excluded.is_some_and(|x| x.0 == *slot) => {
                let (_, vals, q) = self.excluded?;
                match vals.get(*col)? {
                    InsertValue::Expr(x) => self.of(x),
                    InsertValue::FromSelect(i) => self.of(q?.project.get(*i)?),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Un paramètre : son type, resserré par les `check` qui précèdent et
    /// par la règle de l'action.
    fn param(&self, p: usize) -> Option<Vec<Value>> {
        let def = self.act.params.get(p)?;
        let mut acc: Option<Accept> = None;
        let mut add = |a: Accept| {
            acc = Some(match acc.take() {
                None => a,
                Some(b) => b.meet(a),
            })
        };
        let mut terms: Vec<&CExpr> = Vec::new();
        for st in self.before {
            if let CStmt::Check { cond, .. } = st {
                conj(cond, &mut terms);
            }
        }
        if let Policy::Expr(e) = &self.act.policy {
            conj(e, &mut terms);
        }
        let is_p = |x: &CExpr| matches!(x, CExpr::Param(i) if *i == p);
        for t in terms {
            match t {
                CExpr::InList(x, vs) if is_p(x) => add(Accept::Only(vs.clone())),
                CExpr::Cmp(CmpOp::Eq, a, b) => {
                    for (x, v) in [(a, b), (b, a)] {
                        if let (true, CExpr::Const(v)) = (is_p(x), &**v) {
                            add(Accept::Only(vec![v.clone()]));
                        }
                    }
                }
                CExpr::Cmp(CmpOp::Ne, a, b) => {
                    for (x, v) in [(a, b), (b, a)] {
                        if let (true, CExpr::Const(v)) = (is_p(x), &**v) {
                            add(Accept::AllBut(vec![v.clone()]));
                        }
                    }
                }
                CExpr::Not(inner) => {
                    if let CExpr::InList(x, vs) = &**inner
                        && is_p(x)
                    {
                        add(Accept::AllBut(vs.clone()));
                    }
                }
                _ => {}
            }
        }
        match (acc, universe(self.schema, def.ty)) {
            (Some(Accept::Only(v)), _) => Some(v),
            (Some(a), Some(u)) => Some(u.into_iter().filter(|v| a.has(v)).collect()),
            (None, Some(u)) => Some(u),
            (_, None) => None,
        }
    }
}

fn conj<'a>(e: &'a CExpr, out: &mut Vec<&'a CExpr>) {
    match e {
        CExpr::And(v) => v.iter().for_each(|x| conj(x, out)),
        other => out.push(other),
    }
}

fn union(a: Option<Vec<Value>>, b: Option<Vec<Value>>) -> Option<Vec<Value>> {
    let (mut a, b) = (a?, b?);
    for v in b {
        if !a.contains(&v) {
            a.push(v);
        }
    }
    Some(a)
}

/// Une écriture de `M.r` : l'instruction et ce qu'on sait de la ligne.
struct Write<'a> {
    table: usize,
    col: usize,
    value: &'a CExpr,
    /// Un `insert` (pas le `set` d'un `do update`).
    insert: bool,
    /// Paramètres qui désignent la ligne écrite : (paramètre, domaine).
    anchors: Vec<(usize, usize)>,
    /// Une colonne identifiante reçoit la clé d'une ligne créée par l'action.
    creator: bool,
    values: Values<'a>,
    nth: usize,
}

/// Les colonnes de rôle de l'application et les écritures qui ne sont pas
/// sûres (voir l'en-tête).
pub fn compute(schema: &Schema, units: &[Unit], sites: &[Site], files: &[String], trust: &Trust) -> Roles {
    let mut tests: Vec<Test> = Vec::new();
    for u in units {
        if let Policy::Expr(e) = u.policy {
            tests_of(schema, e, &mut tests);
        }
    }
    let mut bad = Vec::new();
    if tests.is_empty() {
        return Roles { tests, bad };
    }
    let is_role = |t: usize, c: usize| tests.iter().any(|x| x.table == t && x.col == c);
    for (i, s) in sites.iter().enumerate() {
        let act = s.action;
        // L'opérateur, appelé par son seul jeton, écrit ce qu'il veut.
        if act.policy == Policy::Operator && s.launches.is_empty() {
            continue;
        }
        let made = created(&act.stmts);
        let mut nth = 0;
        for (k, st) in act.stmts.iter().enumerate() {
            let before = &act.stmts[..k];
            let mut writes: Vec<Write> = Vec::new();
            let values = |excluded| Values {
                schema,
                act,
                before,
                excluded,
            };
            match st {
                CStmt::InsertValues {
                    table,
                    values: vals,
                    upsert,
                    ..
                }
                | CStmt::InsertSelect {
                    table,
                    defaults: vals,
                    upsert,
                    ..
                } => {
                    let q = match st {
                        CStmt::InsertSelect { query, .. } => Some(query),
                        _ => None,
                    };
                    let expr_of = |c: usize| -> Option<&CExpr> {
                        match vals.get(c)? {
                            InsertValue::Expr(x) => Some(x),
                            InsertValue::FromSelect(j) => q?.project.get(*j),
                            _ => None,
                        }
                    };
                    let ncols = schema.tables[*table].cols.len();
                    let mut anchors = Vec::new();
                    let mut creator = false;
                    for c in 1..ncols {
                        let Some(d) = id_domain(schema, *table, c) else {
                            continue;
                        };
                        if let Some(CExpr::Param(p)) = expr_of(c) {
                            if made.contains(&(*p, d)) {
                                creator = true;
                            }
                            if d != TABLE_AUTH_USER {
                                anchors.push((*p, d));
                            }
                        }
                    }
                    for c in (1..ncols).filter(|c| is_role(*table, *c)) {
                        if let Some(e) = expr_of(c) {
                            writes.push(Write {
                                table: *table,
                                col: c,
                                value: e,
                                insert: true,
                                anchors: anchors.clone(),
                                creator,
                                values: values(None),
                                nth,
                            });
                        }
                    }
                    if let Some(u) = upsert {
                        // La ligne présente est désignée par la clé du conflit.
                        let key_anchors: Vec<(usize, usize)> = schema.tables[*table].indexes[u.index]
                            .cols
                            .iter()
                            .filter_map(|kc| match (expr_of(kc.col), domain(schema, *table, kc.col)) {
                                (Some(CExpr::Param(p)), Some(d)) if d != TABLE_AUTH_USER => Some((*p, d)),
                                _ => None,
                            })
                            .collect();
                        for (c, e) in u.sets.iter().filter(|(c, _)| is_role(*table, *c)) {
                            if matches!(e, CExpr::Col { slot, col } if *slot == u.cur && col == c) {
                                continue;
                            }
                            writes.push(Write {
                                table: *table,
                                col: *c,
                                value: e,
                                insert: false,
                                anchors: key_anchors.clone(),
                                creator: false,
                                values: values(Some((u.excluded, vals.as_slice(), q))),
                                nth,
                            });
                        }
                    }
                    nth += 1;
                }
                CStmt::Update { table, query, sets, .. } => {
                    let slot = query.steps[0].slot;
                    let anchors: Vec<(usize, usize)> = top_eqs(query)
                        .iter()
                        .filter(|e| e.slot == slot)
                        .filter_map(|e| match (e.rhs, domain(schema, e.table, e.col)) {
                            (CExpr::Param(p), Some(d)) if d != TABLE_AUTH_USER => Some((*p, d)),
                            _ => None,
                        })
                        .collect();
                    for (c, e) in sets.iter().filter(|(c, _)| is_role(*table, *c)) {
                        if matches!(e, CExpr::Col { slot: s2, col } if *s2 == slot && col == c) {
                            continue;
                        }
                        writes.push(Write {
                            table: *table,
                            col: *c,
                            value: e,
                            insert: false,
                            anchors: anchors.clone(),
                            creator: false,
                            values: values(None),
                            nth,
                        });
                    }
                    nth += 1;
                }
                CStmt::Delete { .. } => nth += 1,
                _ => {}
            }
            for w in writes {
                if let Some(b) = judge(schema, units, &tests, sites, i, &w, files, trust) {
                    bad.push(b);
                }
            }
        }
    }
    Roles { tests, bad }
}

/// Les droits d'un ensemble de valeurs : les épreuves de `M.r` qui en
/// acceptent une (toutes pour une valeur quelconque).
fn rights(tests: &[&Test], vals: &Option<Vec<Value>>) -> Vec<usize> {
    (0..tests.len())
        .filter(|&i| match vals {
            None => true,
            Some(vs) => vs.iter().any(|v| tests[i].accept.has(v)),
        })
        .collect()
}

/// Le rôle exigé `s` a-t-il au moins les droits `need` ? Chaque valeur de
/// `s` doit passer chaque épreuve de `need`. Rend la première valeur qui
/// manque, ou `Ok`.
fn covers(tests: &[&Test], s: &Accept, need: &[usize]) -> Result<(), Option<Value>> {
    match s {
        Accept::Only(ws) => {
            for w in ws {
                if need.iter().any(|&i| !tests[i].accept.has(w)) {
                    return Err(Some(w.clone()));
                }
            }
            Ok(())
        }
        Accept::AllBut(_) => Err(None),
    }
}

/// Juge une écriture de colonne de rôle : `None` si elle est sûre.
#[allow(clippy::too_many_arguments)]
fn judge(
    schema: &Schema,
    units: &[Unit],
    all: &[Test],
    sites: &[Site],
    i: usize,
    w: &Write,
    files: &[String],
    trust: &Trust,
) -> Option<Bad> {
    let act = sites[i].action;
    let tests: Vec<&Test> = all.iter().filter(|t| t.table == w.table && t.col == w.col).collect();
    let vals = w.values.of(w.value);
    let need = rights(&tests, &vals);
    if need.is_empty() || (w.insert && w.creator) {
        return None;
    }
    let launched = act.policy == Policy::Operator;
    let grant = Grant {
        schema,
        sites,
        tests: &tests,
        need: &need,
        table: w.table,
        col: w.col,
        trust,
        memo: RefCell::new(HashMap::new()),
    };
    let mut asked: Option<Accept> = None;
    if launched {
        // Sans utilisateur : la valeur qui désigne la ligne est suivie
        // jusqu'à chaque `perform` qui lance l'action ; chacun doit être
        // fait sous un rôle suffisant pour cette valeur.
        if w.anchors
            .iter()
            .any(|&(p, d)| p < act.params.len() && grant.traced(i, p, d, 0))
        {
            return None;
        }
    } else {
        for &(p, d) in &w.anchors {
            if grant.owner(&act.policy, p, d) {
                return None;
            }
        }
        for anchor in w.anchors.iter().map(|a| Some(*a)).chain([None]) {
            if let Some(s) = policy_requires(schema, &act.policy, w.table, w.col, anchor) {
                if covers(&tests, &s, &need).is_ok() {
                    return None;
                }
                asked.get_or_insert(s);
            }
        }
    }
    let by_unscoped = act.unscoped.contains(&w.table);
    let tb = &schema.tables[w.table];
    let col = &tb.cols[w.col];
    let tn = &tb.name;
    let cn = &col.name;
    let an = &act.name;
    let names: Vec<&str> = act.params.iter().chain(&act.lets).map(|p| p.name.as_str()).collect();
    let at = sites[i]
        .spans
        .get(w.nth)
        .map(|sp| {
            format!(
                " ({}:{})",
                files.get(sp.file as usize).map_or("?", |f| f.as_str()),
                sp.line
            )
        })
        .unwrap_or_default();
    let v = match w.value {
        CExpr::Param(p) => format!("`:{}`", names.get(*p).unwrap_or(&"?")),
        CExpr::Const(c) => format!("`{}`", show(schema, col.ty, c)),
        CExpr::Col { .. } => "a value read by the statement".to_string(),
        _ => "a computed value".to_string(),
    };
    let possible = match (&vals, w.value) {
        (Some(vs), CExpr::Param(_)) if vs.len() > 1 => {
            let shown: Vec<String> = vs.iter().map(|v| format!("`{}`", show(schema, col.ty, v))).collect();
            let (last, first) = shown.split_last().map_or(("", &[][..]), |(l, f)| (l.as_str(), f));
            format!(" (any of {} or {last})", first.join(", "))
        }
        (None, CExpr::Param(_)) => " (any value)".to_string(),
        _ => String::new(),
    };
    let passes: Vec<String> = need
        .iter()
        .take(3)
        .map(|&k| format!("`{}`", show_test(schema, tests[k])))
        .collect();
    let required = match &asked {
        Some(s) => match covers(&tests, s, &need) {
            Err(Some(wv)) => format!(
                "its policy `{}` also admits a user whose own role is only `{}`, which does not pass them all",
                act.policy_text,
                show(schema, col.ty, &wv)
            ),
            _ => format!(
                "its policy `{}` does not bound the role of its user to listed values",
                act.policy_text
            ),
        },
        None if launched => format!(
            "action `{an}` is launched by the code, without the operator token and without a user, so it vouches for no role"
        ),
        None => format!(
            "its policy `{}` requires of its user no role in `{tn}.{cn}` for the row it writes",
            act.policy_text
        ),
    };
    let text = format!(
        "action `{an}`{at} writes {v}{possible} into `{tn}.{cn}`, a role that passes {}, while {required}",
        passes.join(" and ")
    );
    let fix = role_fix(
        schema,
        units,
        &tests,
        act,
        &names,
        w,
        &need,
        &vals,
        sites[i].action.unscoped.as_slice(),
    );
    Some(Bad {
        site: i,
        table: w.table,
        col: w.col,
        by_unscoped,
        text,
        fix,
    })
}

/// De quoi juger qu'une règle accorde le rôle écrit.
struct Grant<'a> {
    schema: &'a Schema,
    sites: &'a [Site<'a>],
    tests: &'a [&'a Test],
    need: &'a [usize],
    table: usize,
    col: usize,
    trust: &'a Trust,
    memo: RefCell<HashMap<(usize, usize, usize, u8), bool>>,
}

impl Grant<'_> {
    /// La règle exige, pour la ligne de `d` désignée par `:p`, un rôle qui a
    /// au moins les droits écrits, ou elle prouve que l'utilisateur possède
    /// cette ligne par sa colonne de compte (le propriétaire d'une liste
    /// donne tout rôle dans sa liste).
    fn policy_grants(&self, policy: &Policy, p: usize, d: usize) -> bool {
        self.owner(policy, p, d)
            || policy_requires(self.schema, policy, self.table, self.col, Some((p, d)))
                .is_some_and(|s| covers(self.tests, &s, self.need).is_ok())
    }

    /// La règle prouve que l'utilisateur possède la ligne de `d` désignée
    /// par `:p` : `x.id = :p and x.<compte> = session.user_id` sur la même
    /// ligne, la colonne de compte étant de confiance.
    fn owner(&self, policy: &Policy, p: usize, d: usize) -> bool {
        match policy {
            Policy::Expr(e) => self.owns(e, p, d),
            _ => false,
        }
    }

    fn owns(&self, e: &CExpr, p: usize, d: usize) -> bool {
        match e {
            CExpr::And(v) => v.iter().any(|x| self.owns(x, p, d)),
            CExpr::Or(v) => !v.is_empty() && v.iter().all(|x| self.owns(x, p, d)),
            CExpr::Exists { query, negated: false } => {
                let cl = cluster(query);
                cl.eqs.iter().any(|z| {
                    z.table == d
                        && z.col == 0
                        && matches!(z.rhs, CExpr::Param(q) if *q == p)
                        && cl.eqs.iter().any(|u| {
                            u.slot == z.slot && is_session_eq(self.schema, u) && self.trust.trusted(u.table, u.col)
                        })
                })
            }
            _ => false,
        }
    }

    /// L'action `sites[i]`, lancée par le code, reçoit dans `:p` une valeur
    /// de `d` : chaque voie qui la lance la tient d'un `perform` fait sous
    /// une règle qui accorde le rôle écrit pour cette valeur (de proche en
    /// proche à travers les suites, `MAX_DEPTH` étapes au plus).
    fn traced(&self, i: usize, p: usize, d: usize, depth: u8) -> bool {
        // Mémoïsé : une suite que lancent plusieurs `perform` d'une même
        // action ne se suit qu'une fois par profondeur (sinon le suivi
        // croîtrait comme le nombre de chemins, exponentiel).
        let key = (i, p, d, depth);
        if let Some(ok) = self.memo.borrow().get(&key) {
            return *ok;
        }
        let ok = self.traced_now(i, p, d, depth);
        self.memo.borrow_mut().insert(key, ok);
        ok
    }

    fn traced_now(&self, i: usize, p: usize, d: usize, depth: u8) -> bool {
        let s = &self.sites[i];
        let Some(name) = s.action.params.get(p).map(|x| x.name.as_str()) else {
            return false;
        };
        if depth >= MAX_DEPTH || s.launches.is_empty() {
            return false;
        }
        s.launches.iter().all(|l| match l {
            Launch::Schedule => false,
            Launch::Suite { effect, args, .. } => match args.iter().find(|a| a.0 == name).map(|a| &a.1) {
                Some(SuiteArg::Effect(ep)) => self.sites.iter().enumerate().all(|(j, sj)| {
                    sj.action.stmts.iter().all(|st| match st {
                        CStmt::Perform { name, names, args, .. } if name == effect => {
                            match names.iter().position(|n| n == ep).and_then(|k| args.get(k)) {
                                Some(CExpr::Param(q)) if *q < sj.action.params.len() => {
                                    if sj.action.policy == Policy::Operator {
                                        sj.launches.is_empty() || self.traced(j, *q, d, depth + 1)
                                    } else {
                                        self.policy_grants(&sj.action.policy, *q, d)
                                    }
                                }
                                _ => false,
                            }
                        }
                        _ => true,
                    })
                }),
                _ => false,
            },
        })
    }
}

/// La correction d'une écriture de rôle non sûre : ajouter à la règle de
/// l'action une règle de l'application qui exige un rôle suffisant,
/// paramètre renommé ; sinon un `exists` sur la ligne de rôle de
/// l'utilisateur ; sinon n'écrire qu'une valeur sans droit.
#[allow(clippy::too_many_arguments)]
fn role_fix(
    schema: &Schema,
    units: &[Unit],
    tests: &[&Test],
    act: &Action,
    names: &[&str],
    w: &Write,
    need: &[usize],
    vals: &Option<Vec<Value>>,
    unscoped: &[usize],
) -> String {
    let tb = &schema.tables[w.table];
    let col = &tb.cols[w.col];
    let an = &act.name;
    let anchor = w.anchors.iter().find(|a| a.0 < act.params.len()).copied();
    let rule_text = act.policy_text.split(" unscoped (").next().unwrap_or(&act.policy_text);
    let mut best: Option<String> = None;
    for u in units {
        let Policy::Expr(e) = u.policy else { continue };
        let mut params: Vec<usize> = Vec::new();
        crate::compile::visit_expr(e, &mut |x| {
            if let CExpr::Param(p) = x
                && !params.contains(p)
            {
                params.push(*p);
            }
        });
        let cand = match (params.as_slice(), anchor) {
            ([], _) => policy_requires(schema, u.policy, w.table, w.col, None)
                .filter(|s| covers(tests, s, need).is_ok())
                .map(|_| u.rule.to_string()),
            ([q], Some((p, d))) => policy_requires(schema, u.policy, w.table, w.col, Some((*q, d)))
                .filter(|s| covers(tests, s, need).is_ok())
                .and_then(|_| {
                    let from = u.names.get(*q)?;
                    Some(crate::rename_param(u.rule, from, names[p]))
                }),
            _ => None,
        };
        if let Some(c) = cand
            && best.as_ref().is_none_or(|b| c.len() < b.len())
        {
            best = Some(c);
        }
    }
    // Sinon : un `exists` sur la ligne de rôle de l'utilisateur.
    if best.is_none()
        && let Some(owner) = owner_col(schema, w.table)
    {
        let ws: Vec<Value> = universe(schema, col.ty)
            .unwrap_or_default()
            .into_iter()
            .filter(|v| need.iter().all(|&k| tests[k].accept.has(v)))
            .collect();
        let link = match anchor {
            Some((p, d)) => (1..tb.cols.len())
                .find(|c| domain(schema, w.table, *c) == Some(d) || (*c == 0 && d == w.table))
                .map(|c| format!("x.{} = :{} and ", tb.cols[c].name, names[p])),
            None => Some(String::new()),
        };
        if !ws.is_empty()
            && let Some(link) = link
        {
            best = Some(format!(
                "exists (select 1 from {} x where {link}x.{owner} = session.user_id and x.{} in ({}))",
                tb.name,
                col.name,
                show_list(schema, col.ty, &ws)
            ));
        }
    }
    let low: Vec<Value> = match vals {
        Some(vs) => vs
            .iter()
            .filter(|v| tests.iter().all(|t| !t.accept.has(v)))
            .cloned()
            .collect(),
        None => universe(schema, col.ty)
            .unwrap_or_default()
            .into_iter()
            .filter(|v| tests.iter().all(|t| !t.accept.has(v)))
            .collect(),
    };
    let mut ways = Vec::new();
    if let Some(c) = best {
        let rule = match &act.policy {
            Policy::Expr(_) if rule_text.contains(" or ") => format!("({rule_text}) and {c}"),
            Policy::Expr(_) => format!("{rule_text} and {c}"),
            _ => c,
        };
        let rule = if unscoped.is_empty() {
            rule
        } else {
            let n: Vec<&str> = unscoped.iter().map(|t| schema.tables[*t].name.as_str()).collect();
            format!("{rule} unscoped ({})", n.join(", "))
        };
        ways.push(format!(
            "in action `{an}`, require of its user a role that grants at least what it writes into `{}.{}`: `policy {an}: {rule};`",
            tb.name, col.name
        ));
    }
    if let (CExpr::Param(p), false) = (w.value, low.is_empty())
        && *p < act.params.len()
    {
        ways.push(format!(
            "write there only a value that passes no role test: `check :{} in ({}) else 'invalid_role';`",
            names[*p],
            show_list(schema, col.ty, &low)
        ));
    }
    if ways.is_empty() {
        ways.push(format!(
            "in action `{an}`, write into `{}.{}` only a value that passes no role test, or move the write to an action whose policy requires a role that grants as much",
            tb.name, col.name
        ));
    }
    ways.join("; or ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meet_and_join_of_accepted_values() {
        let a = Accept::Only(vec![Value::Int(1), Value::Int(2)]);
        let b = Accept::AllBut(vec![Value::Int(2)]);
        assert_eq!(a.clone().meet(b.clone()), Accept::Only(vec![Value::Int(1)]));
        assert_eq!(a.join(b), Accept::AllBut(Vec::new()));
        let c = Accept::AllBut(vec![Value::Int(1), Value::Int(3)]);
        assert_eq!(
            Accept::AllBut(vec![Value::Int(1)]).meet(c.clone()),
            Accept::AllBut(vec![Value::Int(1), Value::Int(3)])
        );
        assert_eq!(
            Accept::AllBut(vec![Value::Int(1)]).join(c),
            Accept::AllBut(vec![Value::Int(1)])
        );
    }

    #[test]
    fn a_role_must_pass_every_test_the_written_value_passes() {
        let owner = Test {
            table: 1,
            col: 1,
            accept: Accept::Only(vec![Value::Enum(0)]),
        };
        let write = Test {
            table: 1,
            col: 1,
            accept: Accept::Only(vec![Value::Enum(0), Value::Enum(1)]),
        };
        let tests = vec![&owner, &write];
        let need = rights(&tests, &Some(vec![Value::Enum(0)]));
        assert_eq!(need, vec![0, 1]);
        assert!(covers(&tests, &Accept::Only(vec![Value::Enum(0)]), &need).is_ok());
        assert_eq!(
            covers(&tests, &Accept::Only(vec![Value::Enum(0), Value::Enum(1)]), &need),
            Err(Some(Value::Enum(1)))
        );
        // Une valeur sans droit ne demande rien.
        assert!(rights(&tests, &Some(vec![Value::Enum(2)])).is_empty());
        assert!(covers(&tests, &Accept::AllBut(Vec::new()), &[0]).is_err());
    }
}

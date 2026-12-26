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
//! 2. l'instruction est un `insert` **fondateur** pour chaque épreuve que
//!    passe une valeur de `V` (rapport n° 40, `founded`) : chaque colonne de
//!    compte de l'épreuve reçoit `session.user_id` ou un compte créé ;
//!    chaque autre colonne qu'elle compare (ses **clés**) est un `id` qui
//!    `references T(id)` et reçoit une ligne de `T` créée par l'action
//!    (`let x = insert ... returning id`, `auth_signup`) ; sans clé (un
//!    rôle global), l'épreuve accepte la valeur par défaut de la colonne.
//!    Les droits fondés ne portent alors que sur des lignes nées dans
//!    l'action : personne n'en avait avant ;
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
//!
//! **Rôle donné par un membre (8 décembre 2026).** Une valeur est
//! *fondatrice* si seules la ligne créatrice et la propriété du conteneur
//! par sa colonne de compte l'écrivent (l'opérateur appelé par son seul
//! jeton compte comme fondateur). Une écriture sûre par la condition 3 dont
//! chaque rôle exigé suffisant contient une valeur non fondatrice est un
//! *don par un membre* (un éditeur qui invite, un propriétaire par rôle qui
//! nomme un autre propriétaire), sauf un `update` de la ligne de
//! l'utilisateur lui-même. Il doit écrire, dans une colonne `g references
//! M(id) on delete cascade` de `M`, la clé de la ligne de `M` de l'auteur
//! dans le même conteneur (étape de l'`insert ... select`, `let` qui la lit,
//! ou paramètre que la règle désigne ; ses colonnes fixées couvrent un
//! `unique`), et pour un `do update`, `g = excluded.g`. Une suite d'effet
//! ne porte pas cette ligne : refusée. Dans une table où un don est ainsi
//! lié, un `update` du rôle qui peut retirer des droits (rétrograder) est
//! refusé, la cascade ne courant qu'à la suppression ; toute écriture de
//! `g` autre que la ligne de l'auteur (ou `null` à l'insertion) aussi.
//! `unscoped (M)` déclare la survie. Faute : `Kind::Given`, E0305 comme
//! ci-dessus. Une colonne qui référence `M` elle-même ne désigne pas le
//! conteneur de la ligne écrite (elle comptait comme tel : un membre qui
//! tenait sa propre ligne se donnait tout rôle).

use crate::authority::{Launch, MAX_DEPTH, Site, SuiteArg, Trust, id_domain};
use crate::ir::*;
use crate::writes::{Pol, TopEq, created, domain, is_session_eq, owner_col, pool, same_row, top_eqs, top_terms};
use lingot_store::schema::{DefaultKind, OnDelete, TABLE_AUTH_USER};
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

    /// La ligne `y` est-elle, sans doute possible, la ligne de l'utilisateur
    /// dans le conteneur désigné par `anchor` (ou sa ligne globale) ? Liée
    /// au compte par une colonne de confiance, reliée à la ligne désignée,
    /// et ses colonnes fixées par une égalité couvrent un `unique` de sa
    /// table (sinon l'utilisateur pourrait y avoir deux lignes).
    fn giver(&self, schema: &Schema, trust: &Trust, y: usize, anchor: Option<(usize, usize)>) -> bool {
        let Some(m) = self.table_of(y) else { return false };
        let tied = self
            .eqs
            .iter()
            .any(|e| e.slot == y && is_session_eq(schema, e) && trust.is_ok(e.table, e.col));
        let linked = match anchor {
            None => true,
            Some((p, d)) => {
                let edges = self.edges(schema);
                self.anchors(schema)
                    .iter()
                    .any(|&(z, p2, d2)| p2 == p && d2 == d && connected(&edges, y, z))
            }
        };
        let fixed: Vec<usize> = self
            .eqs
            .iter()
            .filter(|e| e.slot == y && e.col != 0)
            .map(|e| e.col)
            .collect();
        tied && linked
            && schema.tables[m]
                .indexes
                .iter()
                .any(|ix| ix.unique && ix.cols.iter().all(|k| fixed.contains(&k.col)))
    }

    /// Le rôle que cet `exists` exige dans `m.r` de l'utilisateur, pour la
    /// ligne désignée par `anchor` (paramètre, domaine) ou pour un rôle
    /// global.
    fn requires(&self, schema: &Schema, m: usize, r: usize, anchor: Option<(usize, usize)>) -> Option<Accept> {
        let edges = self.edges(schema);
        let anchors = self.anchors(schema);
        let connected = |y: usize, z: usize| connected(&edges, y, z);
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

/// Deux lignes reliées par des égalités entre colonnes identifiantes.
fn connected(edges: &[(usize, usize)], y: usize, z: usize) -> bool {
    let mut seen = vec![y];
    let mut i = 0;
    while i < seen.len() {
        let a = seen[i];
        for &(u, v) in edges {
            for (from, to) in [(u, v), (v, u)] {
                if from == a && !seen.contains(&to) {
                    seen.push(to);
                }
            }
        }
        i += 1;
    }
    seen.contains(&z)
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

/// Une épreuve de rôle vue par la fondation (rapport n° 40) : la colonne,
/// les valeurs acceptées, les colonnes **clé** de la ligne de rôle (celles
/// que l'épreuve compare à autre chose qu'une constante de rôle : un
/// paramètre, une autre ligne, une constante d'identifiant) et ses colonnes
/// de compte (comparées à `session.user_id`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Proof {
    pub table: usize,
    pub col: usize,
    pub accept: Accept,
    pub keys: Vec<usize>,
    pub accounts: Vec<usize>,
}

/// Les colonnes clé et de compte de la ligne `y` pour l'épreuve de sa
/// colonne `r` (voir `Proof`). Au plus strict : toute comparaison de la
/// ligne, à toute profondeur et sous toute polarité, compte.
fn keys_of(schema: &Schema, pl: &crate::writes::Pool, y: usize, r: usize) -> (Vec<usize>, Vec<usize>) {
    let Some(t) = pl.table_of(y) else {
        return (Vec::new(), Vec::new());
    };
    let push = |v: &mut Vec<usize>, c: usize| {
        if !v.contains(&c) {
            v.push(c);
        }
    };
    let mut accounts: Vec<usize> = Vec::new();
    for (e, _) in pl.eqs.iter().filter(|(e, _)| e.slot == y) {
        if is_session_eq(schema, e) {
            push(&mut accounts, e.col);
        }
    }
    // `y.c` comparée à `o` : une clé, sauf la colonne éprouvée elle-même,
    // une colonne de rôle comparée à une constante (un terme de rôle), la
    // ligne comparée à elle-même, et le compte comparé à la session.
    let key = |c: usize, o: &CExpr| -> bool {
        c != r
            && match o {
                CExpr::Const(_) => !role_col(schema, t, c),
                CExpr::Col { slot, .. } => *slot != y,
                CExpr::SessionUser => !accounts.contains(&c),
                _ => true,
            }
    };
    let mut keys: Vec<usize> = Vec::new();
    for (e, _) in pl.eqs.iter().filter(|(e, _)| e.slot == y) {
        if key(e.col, e.rhs) {
            push(&mut keys, e.col);
        }
    }
    for &(atom, _) in &pl.atoms {
        match atom {
            CExpr::Cmp(_, a, b) => {
                for (x, o) in [(a, b), (b, a)] {
                    if let CExpr::Col { slot, col } = **x
                        && slot == y
                        && key(col, o)
                    {
                        push(&mut keys, col);
                    }
                }
            }
            CExpr::InList(x, _) => {
                if let CExpr::Col { slot, col } = **x
                    && slot == y
                    && col != r
                    && !role_col(schema, t, col)
                {
                    push(&mut keys, col);
                }
            }
            _ => {}
        }
    }
    keys.sort_unstable();
    accounts.sort_unstable();
    (keys, accounts)
}

/// Les épreuves de rôle d'une règle, **dans toute la règle** (8 décembre
/// 2026, `writes::pool`) : chaque `exists` à toute profondeur (sous `or`,
/// `case`, `not`, dans une autre requête), chaque terme où qu'il soit (sous
/// un `or` de la requête, un `case`). Une ligne est celle de l'utilisateur
/// si une égalité `y.<compte> = session.user_id` la désigne, où qu'elle
/// soit. Un terme sous une négation accepte le complément de ses valeurs ;
/// sous une polarité inconnue (condition d'un `case`, opérande), les deux :
/// au plus strict, une épreuve de trop ne fait que resserrer. `proofs`
/// reçoit en plus les colonnes clé et de compte de chaque épreuve
/// (rapport n° 40, `Proof`).
fn tests_of(schema: &Schema, e: &CExpr, out: &mut Vec<Test>, mut proofs: Option<&mut Vec<Proof>>) {
    let pl = pool(e);
    let tied = |y: usize| pl.eqs.iter().any(|(e, _)| e.slot == y && is_session_eq(schema, e));
    let role_of = |x: &CExpr| match *x {
        CExpr::Col { slot, col } if tied(slot) => pl
            .table_of(slot)
            .filter(|t| role_col(schema, *t, col))
            .map(|t| (slot, t, col)),
        _ => None,
    };
    let mut add = |(y, t, c): (usize, usize, usize), a: Accept, pol: Pol| {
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
            if let Some(ps) = proofs.as_deref_mut() {
                let (keys, accounts) = keys_of(schema, &pl, y, c);
                let p = Proof {
                    table: t,
                    col: c,
                    accept: accept.clone(),
                    keys,
                    accounts,
                };
                if !ps.contains(&p) {
                    ps.push(p);
                }
            }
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
    /// Un rôle qui grimpe, ou un rôle donné qui survivrait à son donneur.
    pub kind: Kind,
    pub text: String,
    pub fix: String,
    /// Rapport n° 66 : les épreuves que passe une valeur que l'écriture
    /// peut mettre (`None` : toutes). Seules ces épreuves ne prouvent plus
    /// rien : un compte qui se fait `'staff'` ne passe pas `role = 'admin'`.
    pub(crate) passes: Option<Vec<Accept>>,
}

/// La faute d'une écriture de rôle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// L'auteur n'a pas un rôle au moins égal à celui qu'il écrit.
    Climb,
    /// Un rôle donné par un membre survivrait au retrait ou à la
    /// rétrogradation de ce membre (8 décembre 2026).
    Given,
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

    /// Les tables où l'action écrit un rôle sans en tenir un qui l'égale
    /// (`Kind::Climb`, sans dérogation) : la règle de chaque unité qui
    /// éprouve ce rôle est refusée, avec la correction (rapport n° 66).
    pub fn climbs(&self, site: usize) -> Vec<usize> {
        self.bad
            .iter()
            .filter(|b| b.site == site && !b.by_unscoped && b.kind == Kind::Climb)
            .map(|b| b.table)
            .collect()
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
        tests_of(schema, e, &mut tests, None);
        let mut cols: Vec<(usize, usize)> = Vec::new();
        for t in &tests {
            if !cols.contains(&(t.table, t.col)) {
                cols.push((t.table, t.col));
            }
        }
        let mut whys = Vec::new();
        let mut given = false;
        let mut fixes: Vec<&str> = Vec::new();
        let mut names = Vec::new();
        for (m, r) in cols {
            // Une écriture ne retire sa preuve qu'aux épreuves que passe une
            // valeur qu'elle peut mettre (rapport n° 66).
            let hit = |b: &Bad, t: &Test| b.passes.as_ref().is_none_or(|p| p.contains(&t.accept));
            let mine: Vec<&Test> = tests.iter().filter(|t| t.table == m && t.col == r).collect();
            let all: Vec<&Bad> = self
                .bad
                .iter()
                .filter(|b| !b.by_unscoped && b.table == m && b.col == r && mine.iter().any(|t| hit(b, t)))
                .collect();
            if all.is_empty() {
                continue;
            }
            let tb = &schema.tables[m];
            let n = format!("`{}.{}`", tb.name, tb.cols[r].name);
            let shown: Vec<String> = mine
                .iter()
                .filter(|t| all.iter().any(|b| hit(b, t)))
                .map(|t| format!("`{}`", show_test(schema, t)))
                .collect();
            let mut parts = Vec::new();
            for (kind, what) in [
                (
                    Kind::Climb,
                    "a user may write without holding a role that grants as much, so the test proves nothing",
                ),
                (
                    Kind::Given,
                    "a member may give to another without tying the role given to the giver's own row, so the role given would outlive the giver's removal or demotion",
                ),
            ] {
                let bad: Vec<&&Bad> = all.iter().filter(|b| b.kind == kind).collect();
                if bad.is_empty() {
                    continue;
                }
                given |= kind == Kind::Given;
                let mut s: Vec<&str> = bad.iter().take(3).map(|b| b.text.as_str()).collect();
                s.dedup();
                let more = if bad.len() > 3 {
                    format!("; and {} more such writes", bad.len() - 3)
                } else {
                    String::new()
                };
                parts.push(format!("which {what}: {}{more}", s.join("; ")));
            }
            whys.push(format!("{n} ({}), {}", shown.join(", "), parts.join("; and ")));
            for b in all {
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
                "{}; then every write of {} is made by a user whose own role grants at least what is written{}, and the policy holds as written",
                fixes.join("; "),
                names.join(", "),
                if given {
                    ", a role given by a member goes with that member's row"
                } else {
                    ""
                }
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
    /// Ce que l'`insert` met dans chaque colonne de la ligne (rapport
    /// n° 40) : de quoi juger la ligne fondatrice ; vide hors `insert`.
    row: Vec<Fill>,
    values: Values<'a>,
    nth: usize,
    /// L'instruction qui écrit.
    stmt: &'a CStmt,
    /// Un `update` de la ligne de l'utilisateur lui-même
    /// (`<compte> = session.user_id` dans son `where`) : rien n'est donné.
    own: bool,
    /// Les valeurs que la ligne peut avoir avant l'écriture (un `update` :
    /// resserrées par son `where`) ; `None` : toutes.
    old: Option<Vec<Value>>,
}

/// Ce qu'un `insert` met dans une colonne, pour la fondation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fill {
    /// `session.user_id`.
    Session,
    /// La clé d'une ligne que l'action crée dans cette table
    /// (`let x = insert ... returning id`, `auth_signup`).
    Made(usize),
    /// Rien, ou `null`.
    Null,
    /// Toute autre valeur.
    Other,
}

/// Ce que l'`insert` met dans chaque colonne de la table écrite.
fn fills(schema: &Schema, table: usize, vals: &[InsertValue], q: Option<&Query>, made: &[(usize, usize)]) -> Vec<Fill> {
    (0..schema.tables[table].cols.len())
        .map(|c| match vals.get(c) {
            _ if c == 0 => Fill::Other,
            Some(InsertValue::SessionUser) => Fill::Session,
            Some(InsertValue::Expr(_) | InsertValue::FromSelect(_)) => match inserted(vals, q, c) {
                Some(CExpr::SessionUser) => Fill::Session,
                Some(CExpr::Const(Value::Null)) | None => Fill::Null,
                Some(CExpr::Param(p)) => made.iter().find(|m| m.0 == *p).map_or(Fill::Other, |m| Fill::Made(m.1)),
                Some(_) => Fill::Other,
            },
            None => Fill::Null,
            Some(_) => Fill::Other,
        })
        .collect()
}

/// Comment une écriture de rôle est sûre.
enum How {
    /// Aucune valeur écrite n'a de droit.
    Free,
    /// La ligne créatrice, la propriété du conteneur par sa colonne de
    /// compte : un droit qu'aucun membre ne donne.
    Founding,
    /// La règle exige un rôle suffisant : (ligne désignée, rôle exigé).
    Requires(Vec<(Option<(usize, usize)>, Accept)>),
    /// Lancée par le code, chaque `perform` sous un rôle suffisant.
    Traced,
    /// La règle exige un rôle global prouvé, et chaque épreuve que passe
    /// la valeur écrite est, dans toute règle, la branche d'un `or` qui
    /// admet aussi ce rôle (banc n° 4, 14 décembre 2026, `beside_global`).
    Global,
}

/// Remplace par `true`, dans `e`, chaque `or` dont une branche admet tout
/// porteur du rôle global `g` (table, colonne, valeurs exigées par la règle
/// de l'auteur). Seulement en position positive : sous une négation, un
/// `exists` nié, groupé ou borné, une jointure externe, rien n'est retiré
/// (au plus strict : l'épreuve reste).
fn strip_beside_global(schema: &Schema, e: &mut CExpr, g: &(usize, usize, Vec<Value>)) {
    match e {
        CExpr::Or(v) => {
            let admits = v.iter().any(|x| {
                global_requires(schema, x, g.0, g.1).is_some_and(|a| !g.2.is_empty() && g.2.iter().all(|y| a.has(y)))
            });
            if admits {
                *e = CExpr::Const(Value::Bool(true));
            } else {
                v.iter_mut().for_each(|x| strip_beside_global(schema, x, g));
            }
        }
        CExpr::And(v) => v.iter_mut().for_each(|x| strip_beside_global(schema, x, g)),
        CExpr::Exists { query, negated: false } if !loose(query) => {
            query.pre.iter_mut().for_each(|x| strip_beside_global(schema, x, g));
            for st in query.steps.iter_mut() {
                if !st.left {
                    st.on.iter_mut().for_each(|x| strip_beside_global(schema, x, g));
                }
                st.post.iter_mut().for_each(|x| strip_beside_global(schema, x, g));
            }
        }
        _ => {}
    }
}

/// Banc n° 4 (14 décembre 2026). Le porteur du rôle global `g` passe-t-il
/// déjà, partout, ce que passent les épreuves `need` de `M.r` ? Vrai si,
/// dans chaque règle de l'application, toute épreuve de `M.r` qui accepte
/// comme l'une de `need` est la branche d'un `or` dont une autre branche
/// admet ce rôle (`manages(w)` : `exists (... m.role = 'manager') or
/// is_admin()`). Écrire la valeur ne donne alors à personne un droit que
/// l'auteur n'a pas déjà, au même endroit de la même règle : c'est la
/// condition 3, lue d'une colonne de rôle à l'autre.
fn beside_global(
    schema: &Schema,
    units: &[Unit],
    tests: &[&Test],
    need: &[usize],
    (m, r): (usize, usize),
    g: &(usize, usize, Vec<Value>),
) -> bool {
    let mut left: Vec<Test> = Vec::new();
    for u in units {
        if let Policy::Expr(e) = u.policy {
            let mut e = e.clone();
            strip_beside_global(schema, &mut e, g);
            tests_of(schema, &e, &mut left, None);
        }
    }
    !left
        .iter()
        .any(|t| t.table == m && t.col == r && need.iter().any(|&k| tests[k].accept == t.accept))
}

/// Les valeurs d'un `where` sur la colonne `col` de la ligne `slot`.
fn old_values(schema: &Schema, q: &Query, slot: usize, col: usize) -> Option<Vec<Value>> {
    let ty = schema.tables[q.steps[0].table].cols[col].ty;
    let mut acc: Option<Accept> = None;
    let mut add = |a: Accept| {
        acc = Some(match acc.take() {
            None => a,
            Some(b) => b.meet(a),
        })
    };
    let is_c = |x: &CExpr| matches!(x, CExpr::Col { slot: s, col: c } if *s == slot && *c == col);
    for e in top_eqs(q).iter().filter(|e| e.slot == slot && e.col == col) {
        if let CExpr::Const(v) = e.rhs {
            add(Accept::Only(vec![v.clone()]));
        }
    }
    for t in top_terms(q) {
        match t {
            CExpr::InList(x, vs) if is_c(x) => add(Accept::Only(vs.clone())),
            CExpr::Cmp(CmpOp::Ne, a, b) => {
                for (x, v) in [(a, b), (b, a)] {
                    if let (true, CExpr::Const(v)) = (is_c(x), &**v) {
                        add(Accept::AllBut(vec![v.clone()]));
                    }
                }
            }
            CExpr::Not(inner) => {
                if let CExpr::InList(x, vs) = &**inner
                    && is_c(x)
                {
                    add(Accept::AllBut(vs.clone()));
                }
            }
            _ => {}
        }
    }
    match (acc, universe(schema, ty)) {
        (Some(Accept::Only(v)), _) => Some(v),
        (Some(a), Some(u)) => Some(u.into_iter().filter(|v| a.has(v)).collect()),
        (None, Some(u)) => Some(u),
        (_, None) => None,
    }
}

/// Les colonnes de rôle de l'application et les écritures qui ne sont pas
/// sûres (voir l'en-tête).
pub fn compute(schema: &Schema, units: &[Unit], sites: &[Site], files: &[String], trust: &Trust) -> Roles {
    let mut tests: Vec<Test> = Vec::new();
    let mut proofs: Vec<Proof> = Vec::new();
    for u in units {
        if let Policy::Expr(e) = u.policy {
            tests_of(schema, e, &mut tests, Some(&mut proofs));
        }
    }
    let mut bad = Vec::new();
    if tests.is_empty() {
        return Roles { tests, bad };
    }
    let is_role = |t: usize, c: usize| tests.iter().any(|x| x.table == t && x.col == c);
    let mut judged: Vec<(usize, Write, Result<How, Bad>)> = Vec::new();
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
                    for c in 1..ncols {
                        if let (Some(d), Some(CExpr::Param(p))) = (id_domain(schema, *table, c), expr_of(c))
                            && d != TABLE_AUTH_USER
                            && d != *table
                        {
                            anchors.push((*p, d));
                        }
                    }
                    let row = fills(schema, *table, vals, q, &made);
                    for c in (1..ncols).filter(|c| is_role(*table, *c)) {
                        if let Some(e) = expr_of(c) {
                            writes.push(Write {
                                table: *table,
                                col: c,
                                value: e,
                                insert: true,
                                anchors: anchors.clone(),
                                row: row.clone(),
                                values: values(None),
                                nth,
                                stmt: st,
                                own: false,
                                old: None,
                            });
                        }
                    }
                    if let Some(u) = upsert {
                        // La ligne présente est désignée par la clé du conflit.
                        let key_anchors: Vec<(usize, usize)> = schema.tables[*table].indexes[u.index]
                            .cols
                            .iter()
                            .filter_map(|kc| match (expr_of(kc.col), domain(schema, *table, kc.col)) {
                                (Some(CExpr::Param(p)), Some(d)) if d != TABLE_AUTH_USER && d != *table => {
                                    Some((*p, d))
                                }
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
                                row: Vec::new(),
                                values: values(Some((u.excluded, vals.as_slice(), q))),
                                nth,
                                stmt: st,
                                own: false,
                                old: None,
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
                    let own = top_eqs(query)
                        .iter()
                        .any(|e| e.slot == slot && is_session_eq(schema, e) && trust.is_ok(e.table, e.col));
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
                            row: Vec::new(),
                            values: values(None),
                            nth,
                            stmt: st,
                            own,
                            old: old_values(schema, query, slot, *c),
                        });
                    }
                    nth += 1;
                }
                CStmt::Delete { .. } => nth += 1,
                _ => {}
            }
            for w in writes {
                let how = judge(schema, units, &tests, &proofs, sites, i, &w, files, trust);
                judged.push((i, w, how));
            }
        }
    }
    given(schema, &tests, sites, files, trust, &judged, &mut bad);
    for (_, _, how) in judged {
        if let Err(b) = how {
            bad.push(b);
        }
    }
    Roles { tests, bad }
}

/// **Rôle global prouvé** (12 décembre 2026, banc n° 3). Une règle (ou une
/// branche d'un `or`) qui exige de son utilisateur un rôle global, par
/// exemple `exists (select 1 from profiles p where p.user_id =
/// session.user_id and p.role = 'admin')`, couvre toute écriture de
/// l'action (`writes.rs`, (G)) quand **personne ne peut se donner ce rôle** :
///
/// 1. l'épreuve est globale : la ligne de rôle n'a d'autre attache que le
///    compte (`Cluster::requires`, sans ancre), dans un `exists` ni groupé
///    ni borné ;
/// 2. la table de rôle n'a qu'une colonne de compte, celle que l'épreuve
///    compare à `session.user_id`, et elle est `unique` à elle seule : une
///    ligne par compte, le rôle est un attribut du compte (« a une commande
///    payée » n'est pas un rôle) ;
/// 3. l'ensemble `S` des valeurs acceptées est fini et ne contient pas le
///    défaut de la colonne (le rôle d'un compte ordinaire) ;
/// 4. chaque écriture de la colonne de rôle qui peut y mettre une valeur de
///    `S` (un `insert`, un `update`, le `set` d'un `do update`), et chaque
///    `update` de la colonne de compte, est faite par une action dont la
///    règle exige elle-même un rôle global compris dans `S`. Ni la ligne
///    créatrice, ni `unscoped`, ni une action lancée par le code n'en
///    dispensent. L'opérateur appelé par son seul jeton, `lingot import` et
///    le jeu de données restent hors du contrôle : ce sont eux qui nomment
///    le premier administrateur.
///
/// Par récurrence, seul un compte qui passe l'épreuve en fait passer un
/// autre : un compte sans le rôle n'atteint jamais la branche. Le calcul ne
/// lit pas les colonnes de confiance (`authority.rs`), qui en dépendent.
#[derive(Default, Debug)]
pub struct Globals {
    cols: Vec<GlobalCol>,
    /// Colonnes de compte par lesquelles une règle, ou le `where` d'une
    /// écriture, dit « cette ligne est à l'utilisateur » (rapport n° 66) :
    /// (table, colonne).
    owned: Vec<(usize, usize)>,
    /// Colonnes de compte qui reçoivent `session.user_id` sous une règle
    /// qui exige un rôle global : (table, colonne, table du rôle, colonne
    /// du rôle, valeurs exigées). Le compte ainsi inscrit porte ce rôle.
    held: Vec<(usize, usize, usize, usize, Vec<Value>)>,
}

impl GlobalCol {
    /// L'écriture ne met aucune valeur de `s`, ou son action exige un rôle
    /// compris dans `s`.
    fn harmless(&self, w: &(Option<Vec<Value>>, Option<Accept>, String), s: &[Value]) -> bool {
        w.0.as_ref().is_some_and(|v| v.iter().all(|x| !s.contains(x)))
            || matches!(&w.1, Some(Accept::Only(rs)) if rs.iter().all(|x| s.contains(x)))
    }
}

#[derive(Debug)]
struct GlobalCol {
    table: usize,
    col: usize,
    /// Une seule colonne de compte dans la table.
    sound: bool,
    default: Option<Value>,
    /// Chaque écriture : (valeurs possibles, `None` : toutes ; rôle global
    /// qu'exige la règle de l'action ; nom de l'action).
    writes: Vec<(Option<Vec<Value>>, Option<Accept>, String)>,
}

impl Globals {
    pub(crate) fn is_empty(&self) -> bool {
        self.cols.is_empty()
    }

    /// `e` exige-t-elle un rôle global prouvé ?
    pub(crate) fn proves(&self, schema: &Schema, e: &CExpr) -> bool {
        self.proof(schema, e).is_some()
    }

    /// Le rôle global prouvé qu'exige `e` : (table, colonne, valeurs).
    pub(crate) fn proof(&self, schema: &Schema, e: &CExpr) -> Option<(usize, usize, Vec<Value>)> {
        self.cols.iter().filter(|g| g.sound).find_map(|g| {
            let Some(Accept::Only(s)) = global_requires(schema, e, g.table, g.col) else {
                return None;
            };
            if s.is_empty() || g.default.as_ref().is_some_and(|d| s.contains(d)) {
                return None;
            }
            g.writes
                .iter()
                .all(|w| g.harmless(w, &s))
                .then_some((g.table, g.col, s))
        })
    }

    /// Une règle qui exige un rôle global **non prouvé**, dans l'une de ses
    /// branches : (épreuve lisible, pourquoi, correction). Pour l'E0305
    /// d'une écriture que ce rôle aurait couverte.
    pub(crate) fn unproven(&self, schema: &Schema, e: &CExpr) -> Option<(String, String, String)> {
        for g in &self.cols {
            let Some(Accept::Only(s)) = global_requires(schema, e, g.table, g.col) else {
                continue;
            };
            if s.is_empty() {
                continue;
            }
            let tb = &schema.tables[g.table];
            let (tn, cn, ty) = (&tb.name, &tb.cols[g.col].name, tb.cols[g.col].ty);
            let test = show_test(
                schema,
                &Test {
                    table: g.table,
                    col: g.col,
                    accept: Accept::Only(s.clone()),
                },
            );
            if !g.sound {
                return Some((
                    test,
                    format!(
                        "table `{tn}` is not a table of one row per account (a single column that `references auth_user(id)`, `unique` by itself), so the test reads a row among others, not a role of the account"
                    ),
                    "keep the role in a table of one row per account: a single `references auth_user(id)` column and `unique (<that column>)`".to_string(),
                ));
            }
            if let Some(d) = g.default.as_ref().filter(|d| s.contains(d)) {
                return Some((
                    test,
                    format!(
                        "`{}` is the default of `{tn}.{cn}`, the role of every account",
                        show(schema, ty, d)
                    ),
                    format!("require a role that is not the default of `{tn}.{cn}`"),
                ));
            }
            let free: Vec<&str> = g
                .writes
                .iter()
                .filter(|w| !g.harmless(w, &s))
                .map(|w| w.2.as_str())
                .collect();
            if let Some(first) = free.first() {
                let mut names: Vec<String> = Vec::new();
                for n in &free {
                    let n = format!("`{n}`");
                    if !names.contains(&n) {
                        names.push(n);
                    }
                }
                return Some((
                    test.clone(),
                    format!(
                        "action {} may write that role into `{tn}.{cn}` (or move the account of a row of `{tn}`) while its own policy does not require it, so a user could reach the role without holding it",
                        names.join(", ")
                    ),
                    format!(
                        "make the policy of action `{first}` require the role (`{test}`), or bound what it writes by a `check :p in (...)` that leaves the role out"
                    ),
                ));
            }
        }
        match e {
            CExpr::And(v) | CExpr::Or(v) => v.iter().find_map(|x| self.unproven(schema, x)),
            CExpr::Exists { query, negated: false } => {
                top_terms(query).into_iter().find_map(|x| self.unproven(schema, x))
            }
            _ => None,
        }
    }

    /// Rapport n° 66 : un rôle global ne cloisonne pas ses porteurs entre
    /// eux. La colonne de compte `c` de `table` désigne-t-elle des **pairs**
    /// de qui tient le rôle (`m.r` dans `s`) ? Oui si l'application compte
    /// ailleurs sur elle pour dire à qui est la ligne (`owned`), et si un
    /// porteur d'un rôle compris dans `s` s'y inscrit ou y lit « ses
    /// lignes » par une vue réservée à ce rôle (`held`), ou si l'écriture
    /// jugée y met elle-même `session.user_id` (`takes`). Un rôle plus
    /// large que `s` (`staff` ou `admin` pour une action d'`admin`) ne fait
    /// pas des pairs : l'administrateur est au-dessus.
    pub(crate) fn peers(&self, table: usize, c: usize, m: usize, r: usize, s: &[Value], takes: bool) -> bool {
        self.owned.contains(&(table, c))
            && (takes
                || self
                    .held
                    .iter()
                    .any(|h| h.0 == table && h.1 == c && h.2 == m && h.3 == r && h.4.iter().all(|v| s.contains(v))))
    }

    /// Rapport n° 67 (M1) : le rôle `m.r` dans `s` est-il **au-dessus** de
    /// comptes que la colonne `c` désigne ? Oui si un rôle plus large que
    /// `s` s'y inscrit ou y lit « ses lignes » (`held`) : `staff` ou `admin`
    /// tiennent des dossiers, `admin` seul passe la branche. Une règle
    /// « le propriétaire, `or` ce rôle » est alors la forme que la note
    /// conseille : il n'y a rien à lui reprocher.
    pub(crate) fn above(&self, table: usize, c: usize, m: usize, r: usize, s: &[Value]) -> bool {
        self.held
            .iter()
            .any(|h| h.0 == table && h.1 == c && h.2 == m && h.3 == r && !h.4.iter().all(|v| s.contains(v)))
    }

    /// Le rôle `m.r` dans `s`, lisible.
    pub(crate) fn show_role(&self, schema: &Schema, m: usize, r: usize, s: &[Value]) -> String {
        show_test(
            schema,
            &Test {
                table: m,
                col: r,
                accept: Accept::Only(s.to_vec()),
            },
        )
    }

    /// Le rôle global prouvé d'une règle, lisible : `profiles.role = 'admin'`.
    pub(crate) fn shown(&self, schema: &Schema, e: &CExpr) -> Option<String> {
        let (table, col, s) = self.proof(schema, e)?;
        Some(show_test(
            schema,
            &Test {
                table,
                col,
                accept: Accept::Only(s),
            },
        ))
    }
}

/// Un `exists` dont la présence d'une ligne ne prouve rien : groupé (un
/// agrégat sans `group by` rend toujours une ligne), borné ou mené par une
/// suite.
fn loose(q: &Query) -> bool {
    q.grouped
        || !q.aggs.is_empty()
        || q.limit.is_some()
        || q.series.is_some()
        || top_terms(q)
            .iter()
            .any(|t| matches!(t, CExpr::Exists { query, negated: false } if loose(query)))
}

/// Comme `requires` sans ancre, au plus strict : un `exists` groupé ou
/// borné n'exige rien.
fn global_requires(schema: &Schema, e: &CExpr, m: usize, r: usize) -> Option<Accept> {
    match e {
        CExpr::And(v) => v
            .iter()
            .filter_map(|x| global_requires(schema, x, m, r))
            .reduce(Accept::meet),
        CExpr::Or(v) => {
            let mut acc: Option<Accept> = None;
            for x in v {
                let a = global_requires(schema, x, m, r)?;
                acc = Some(match acc {
                    None => a,
                    Some(b) => b.join(a),
                });
            }
            acc
        }
        CExpr::Exists { query, negated: false } if !loose(query) => cluster(query).requires(schema, m, r, None),
        _ => None,
    }
}

/// Les colonnes de rôle global de l'application et leurs écritures (voir
/// `Globals`).
/// `reads` : la règle et la requête de chaque vue (rapport n° 66 : une vue
/// « mes lignes » réservée à un rôle dit qui la colonne de compte désigne).
pub fn globals(schema: &Schema, policies: &[&Policy], sites: &[Site], reads: &[(&Policy, &Query)]) -> Globals {
    let mut tests: Vec<Test> = Vec::new();
    for p in policies {
        if let Policy::Expr(e) = p {
            tests_of(schema, e, &mut tests, None);
        }
    }
    let mut cols: Vec<GlobalCol> = Vec::new();
    for t in &tests {
        if cols.iter().any(|g| g.table == t.table && g.col == t.col) {
            continue;
        }
        let (m, r) = (t.table, t.col);
        let tb = &schema.tables[m];
        let accounts: Vec<usize> = (1..tb.cols.len())
            .filter(|c| id_domain(schema, m, *c) == Some(TABLE_AUTH_USER))
            .collect();
        let default = match &tb.cols[r].default {
            DefaultKind::Const(v) if !v.is_null() => Some(v.clone()),
            _ => None,
        };
        let mut writes = Vec::new();
        for s in sites {
            let act = s.action;
            // L'opérateur, appelé par son seul jeton, écrit ce qu'il veut.
            if act.policy == Policy::Operator && s.launches.is_empty() {
                continue;
            }
            let req = match &act.policy {
                Policy::Expr(e) => global_requires(schema, e, m, r),
                _ => None,
            };
            for (k, st) in act.stmts.iter().enumerate() {
                let values = |excluded| Values {
                    schema,
                    act,
                    before: &act.stmts[..k],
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
                    } if *table == m => {
                        let q = match st {
                            CStmt::InsertSelect { query, .. } => Some(query),
                            _ => None,
                        };
                        // Une colonne sans valeur reçoit son défaut, jugé
                        // par la condition 3.
                        match vals.get(r) {
                            None => {}
                            Some(InsertValue::Expr(_) | InsertValue::FromSelect(_)) => {
                                let v = inserted(vals, q, r).and_then(|e| values(None).of(e));
                                writes.push((v, req.clone(), act.name.clone()));
                            }
                            Some(_) => writes.push((None, req.clone(), act.name.clone())),
                        }
                        if let Some(u) = upsert {
                            for (c, e) in &u.sets {
                                if *c == r {
                                    writes.push((
                                        values(Some((u.excluded, vals.as_slice(), q))).of(e),
                                        req.clone(),
                                        act.name.clone(),
                                    ));
                                } else if accounts.contains(c) {
                                    writes.push((None, req.clone(), act.name.clone()));
                                }
                            }
                        }
                    }
                    CStmt::Update { table, sets, .. } if *table == m => {
                        for (c, e) in sets {
                            if *c == r {
                                writes.push((values(None).of(e), req.clone(), act.name.clone()));
                            } else if accounts.contains(c) {
                                writes.push((None, req.clone(), act.name.clone()));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        cols.push(GlobalCol {
            table: m,
            col: r,
            // Une seule colonne de compte, et une ligne par compte (`unique
            // (compte)`) : le rôle est un attribut du compte, pas une ligne
            // de données parmi d'autres.
            sound: accounts.len() == 1
                && tb
                    .indexes
                    .iter()
                    .any(|ix| ix.unique && ix.cols.len() == 1 && ix.cols[0].col == accounts[0]),
            default,
            writes,
        });
    }
    // Rapport n° 66 : à qui sont les lignes, et qui s'y inscrit.
    let mut owned: Vec<(usize, usize)> = Vec::new();
    fn owners(schema: &Schema, e: &CExpr, out: &mut Vec<(usize, usize)>, depth: u8) {
        match e {
            CExpr::And(v) | CExpr::Or(v) => v.iter().for_each(|x| owners(schema, x, out, depth)),
            CExpr::Exists { query, negated: false } if depth < 4 => {
                for q in top_eqs(query).iter().filter(|q| q.col != 0 && is_session_eq(schema, q)) {
                    if !out.contains(&(q.table, q.col)) {
                        out.push((q.table, q.col));
                    }
                }
                top_terms(query)
                    .into_iter()
                    .for_each(|x| owners(schema, x, out, depth + 1));
            }
            _ => {}
        }
    }
    for p in policies {
        if let Policy::Expr(e) = p {
            owners(schema, e, &mut owned, 0);
        }
    }
    let mut held: Vec<(usize, usize, usize, usize, Vec<Value>)> = Vec::new();
    // Une vue que sa règle réserve à un rôle global et qui lit « mes
    // lignes » (`where c.staff_id = session.user_id`) : la colonne désigne
    // des porteurs de ce rôle.
    for (policy, query) in reads {
        let Policy::Expr(e) = policy else { continue };
        for g in &cols {
            let Some(Accept::Only(v)) = global_requires(schema, e, g.table, g.col) else {
                continue;
            };
            if v.is_empty() {
                continue;
            }
            for q in top_eqs(query)
                .iter()
                .filter(|q| q.col != 0 && q.table != g.table && is_session_eq(schema, q))
            {
                let h = (q.table, q.col, g.table, g.col, v.clone());
                if !held.contains(&h) {
                    held.push(h);
                }
            }
        }
    }
    for s in sites {
        let act = s.action;
        if act.policy == Policy::Operator {
            continue;
        }
        let roles: Vec<(usize, usize, Vec<Value>)> = match &act.policy {
            Policy::Expr(e) => cols
                .iter()
                .filter_map(|g| match global_requires(schema, e, g.table, g.col) {
                    Some(Accept::Only(v)) if !v.is_empty() => Some((g.table, g.col, v)),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        for st in &act.stmts {
            let mut takes: Vec<(usize, usize)> = Vec::new();
            let account = |t: usize, c: usize| c != 0 && id_domain(schema, t, c) == Some(TABLE_AUTH_USER);
            match st {
                CStmt::Update { table, sets, query, .. } => {
                    let slot = query.steps[0].slot;
                    for q in top_eqs(query)
                        .iter()
                        .filter(|q| q.slot == slot && q.col != 0 && is_session_eq(schema, q))
                    {
                        if !owned.contains(&(q.table, q.col)) {
                            owned.push((q.table, q.col));
                        }
                    }
                    for (c, e) in sets {
                        if account(*table, *c) && matches!(e, CExpr::SessionUser) {
                            takes.push((*table, *c));
                        }
                    }
                }
                CStmt::Delete { query, .. } => {
                    let slot = query.steps[0].slot;
                    for q in top_eqs(query)
                        .iter()
                        .filter(|q| q.slot == slot && q.col != 0 && is_session_eq(schema, q))
                    {
                        if !owned.contains(&(q.table, q.col)) {
                            owned.push((q.table, q.col));
                        }
                    }
                }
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
                    for c in 1..schema.tables[*table].cols.len() {
                        if account(*table, c)
                            && (matches!(vals.get(c), Some(InsertValue::SessionUser))
                                || matches!(inserted(vals, q, c), Some(CExpr::SessionUser)))
                        {
                            takes.push((*table, c));
                        }
                    }
                    for (c, e) in upsert.iter().flat_map(|u| &u.sets) {
                        if account(*table, *c) && matches!(e, CExpr::SessionUser) {
                            takes.push((*table, *c));
                        }
                    }
                }
                _ => {}
            }
            for (t, c) in takes {
                for (m, r, v) in &roles {
                    let h = (t, c, *m, *r, v.clone());
                    if !held.contains(&h) {
                        held.push(h);
                    }
                }
            }
        }
    }
    Globals { cols, owned, held }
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

/// La ligne fondatrice (rapport n° 40) : l'`insert` est-il fondateur pour
/// **chaque** épreuve que passe une valeur écrite ? Pour une épreuve `E` :
/// chaque colonne de compte de `E` reçoit `session.user_id` ou un compte
/// créé par l'action ; chaque autre colonne clé de `E` est un `id` qui
/// `references T(id)` et reçoit une ligne de `T` créée par l'action ; sans
/// autre clé que le compte (un rôle global), `E` accepte la valeur par
/// défaut de la colonne de rôle. Sinon : (pourquoi, corrections), à ajouter
/// au message d'une écriture qui n'est pas sûre autrement.
fn founded(
    schema: &Schema,
    proofs: &[&Proof],
    w: &Write,
    vals: &Option<Vec<Value>>,
    default: &Option<Value>,
) -> Result<(), (Vec<String>, Vec<String>)> {
    if !w.insert || w.row.is_empty() {
        return Err((Vec::new(), Vec::new()));
    }
    let tb = &schema.tables[w.table];
    let (tn, cn) = (&tb.name, &tb.cols[w.col].name);
    let ty = tb.cols[w.col].ty;
    let mut why: Vec<String> = Vec::new();
    let mut fix: Vec<String> = Vec::new();
    let add = |v: &mut Vec<String>, s: String| {
        if !v.contains(&s) {
            v.push(s);
        }
    };
    let new_account = w.row.contains(&Fill::Made(TABLE_AUTH_USER));
    let passed = proofs.iter().filter(|p| match vals {
        None => true,
        Some(vs) => vs.iter().any(|v| p.accept.has(v)),
    });
    for p in passed {
        let test = show_test(
            schema,
            &Test {
                table: p.table,
                col: p.col,
                accept: p.accept.clone(),
            },
        );
        for &a in &p.accounts {
            if !matches!(w.row[a], Fill::Session | Fill::Made(TABLE_AUTH_USER)) {
                add(
                    &mut why,
                    format!(
                        "`{tn}.{}` receives neither `session.user_id` nor an account the action creates, so the row founds no role for the account it names",
                        tb.cols[a].name
                    ),
                );
            }
        }
        let keys: Vec<usize> = p.keys.iter().filter(|k| !p.accounts.contains(k)).copied().collect();
        if keys.is_empty() {
            if default.as_ref().is_some_and(|d| p.accept.has(d)) {
                continue;
            }
            let lead = if new_account {
                "the account it creates founds only the rights of".to_string()
            } else {
                format!(
                    "the test `{test}` reads of its row only the account, so a row created by the action founds none of its rights: only"
                )
            };
            match default {
                Some(d) => {
                    add(
                        &mut why,
                        format!("{lead} the default role `{}` of `{tn}.{cn}`", show(schema, ty, d)),
                    );
                    add(
                        &mut fix,
                        format!(
                            "or write into `{tn}.{cn}` only its default `{}`, the role of an ordinary account",
                            show(schema, ty, d)
                        ),
                    );
                }
                None if new_account => add(
                    &mut why,
                    format!("the account it creates founds no role, `{tn}.{cn}` having no default"),
                ),
                None => add(
                    &mut why,
                    format!(
                        "the test `{test}` reads of its row only the account, so a row created by the action founds none of its rights, `{tn}.{cn}` having no default"
                    ),
                ),
            }
            continue;
        }
        for k in keys {
            let col = &tb.cols[k];
            let kn = &col.name;
            let target = col.references.filter(|_| k != 0 && col.ty == ColType::Id).map(|r| r.0);
            match (target, w.row[k]) {
                (Some(t), Fill::Made(m)) if m == t => {}
                (Some(t), _) => add(
                    &mut why,
                    format!(
                        "`{tn}.{kn}`, which its role tests compare, does not receive a `{}` row the action creates, so the row written founds no role",
                        schema.tables[t].name
                    ),
                ),
                (None, _) if k == 0 => add(
                    &mut why,
                    format!(
                        "the test `{test}` compares the key of the row itself, so a row created by the action founds none of its rights"
                    ),
                ),
                (None, f) if col.ty == ColType::Id => {
                    add(
                        &mut why,
                        format!(
                            "`{tn}.{kn}` is an `id` without `references`, so the row it designates is unknown and a row created by the action founds no role through it"
                        ),
                    );
                    if let Fill::Made(t) = f
                        && t != w.table
                    {
                        let target = &schema.tables[t].name;
                        let nn = if col.not_null { " not null" } else { "" };
                        add(
                            &mut fix,
                            format!(
                                "or declare `{kn} id{nn} references {target}(id) on delete cascade` in table `{tn}`, so that the `{target}` row the action creates founds the role"
                            ),
                        );
                    }
                }
                (None, _) => add(
                    &mut why,
                    format!(
                        "`{tn}.{kn}`, which its role tests compare, is not an `id` that `references` a table, so a row created by the action founds no role through it"
                    ),
                ),
            }
        }
    }
    if why.is_empty() { Ok(()) } else { Err((why, fix)) }
}

/// Juge une écriture de colonne de rôle : `None` si elle est sûre.
#[allow(clippy::too_many_arguments)]
fn judge(
    schema: &Schema,
    units: &[Unit],
    all: &[Test],
    proofs: &[Proof],
    sites: &[Site],
    i: usize,
    w: &Write,
    files: &[String],
    trust: &Trust,
) -> Result<How, Bad> {
    let act = sites[i].action;
    let tests: Vec<&Test> = all.iter().filter(|t| t.table == w.table && t.col == w.col).collect();
    let vals = w.values.of(w.value);
    let need = rights(&tests, &vals);
    if need.is_empty() {
        return Ok(How::Free);
    }
    // La ligne fondatrice (rapport n° 40), jugée par les épreuves : voir
    // `founded`.
    let default = match &schema.tables[w.table].cols[w.col].default {
        DefaultKind::Const(v) if !v.is_null() => Some(v.clone()),
        _ => None,
    };
    let mine: Vec<&Proof> = proofs.iter().filter(|p| p.table == w.table && p.col == w.col).collect();
    let (why_not, fix_not) = match founded(schema, &mine, w, &vals, &default) {
        Ok(()) => return Ok(How::Founding),
        // L'explication ne vaut que pour une ligne qui tente de fonder :
        // elle reçoit une ligne créée par l'action.
        Err(x) if w.row.iter().any(|f| matches!(f, Fill::Made(_))) => x,
        Err(_) => (Vec::new(), Vec::new()),
    };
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
        founding: None,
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
            return Ok(How::Traced);
        }
    } else {
        for &(p, d) in &w.anchors {
            if grant.owner(&act.policy, p, d) {
                return Ok(How::Founding);
            }
        }
        let mut covering = Vec::new();
        for anchor in w.anchors.iter().map(|a| Some(*a)).chain([None]) {
            if let Some(s) = policy_requires(schema, &act.policy, w.table, w.col, anchor) {
                if covers(&tests, &s, &need).is_ok() {
                    covering.push((anchor, s));
                    continue;
                }
                asked.get_or_insert(s);
            }
        }
        if !covering.is_empty() {
            return Ok(How::Requires(covering));
        }
        // Un rôle global prouvé, à côté de chaque épreuve de la valeur.
        if let Policy::Expr(e) = &act.policy
            && let Some(g) = trust.global.proof(schema, e)
            && (g.0, g.1) != (w.table, w.col)
            && beside_global(schema, units, &tests, &need, (w.table, w.col), &g)
        {
            return Ok(How::Global);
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
    let why_not_founding: String = why_not.iter().map(|s| format!("; {s}")).collect();
    let fix_founding: String = fix_not.iter().map(|s| format!("; {s}")).collect();
    let text = format!(
        "action `{an}`{at} writes {v}{possible} into `{tn}.{cn}`, a role that passes {}, while {required}{why_not_founding}",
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
    let fix = fix + &fix_founding;
    // Banc n° 4 : la règle exige déjà un rôle global prouvé. Exiger en plus
    // le rôle écrit interdirait l'action à son porteur : la correction qui
    // mène au but est la dérogation, ou l'épreuve ouverte à ce rôle.
    let fix = match &act.policy {
        Policy::Expr(e) if !launched && !by_unscoped => {
            match (trust.global.proof(schema, e), trust.global.shown(schema, e)) {
                (Some(_), Some(role)) => {
                    let mut exempt: Vec<&str> = act.unscoped.iter().map(|t| schema.tables[*t].name.as_str()).collect();
                    exempt.push(tn);
                    let rule = act.policy_text.split(" unscoped (").next().unwrap_or(&act.policy_text);
                    format!(
                        "the policy already requires the proven global role `{role}`, whose holder gives this role without holding it: say so, `policy {an}: {rule} unscoped ({});` (`lingot access` lists it); no `unscoped` is needed once every rule that tests `{tn}.{cn}` for this value also admits the global role in the same `or`, for example `exists (...) or <the predicate of the global role>`; otherwise: {fix}",
                        exempt.join(", ")
                    )
                }
                _ => fix,
            }
        }
        _ => fix,
    };
    Err(Bad {
        site: i,
        table: w.table,
        col: w.col,
        by_unscoped,
        kind: Kind::Climb,
        text,
        fix,
        passes: Some(need.iter().map(|&k| tests[k].accept.clone()).collect()),
    })
}

/// Un rôle exigé qu'aucun membre ne donne : aucune de ses valeurs n'est
/// parmi celles données autrement que par la ligne créatrice ou la
/// propriété du conteneur (`nf`, `None` : toutes).
fn founding(s: &Accept, nf: &Option<Vec<Value>>) -> bool {
    match (s, nf) {
        (Accept::Only(ws), Some(nf)) => ws.iter().all(|w| !nf.contains(w)),
        _ => false,
    }
}

/// La colonne qui lie une ligne de `m` à la ligne de celui qui l'a donnée :
/// `references m(id) on delete cascade`.
fn giver_col(schema: &Schema, m: usize) -> Option<usize> {
    schema.tables[m]
        .cols
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, c)| c.references == Some((m, OnDelete::Cascade)))
        .map(|x| x.0)
}

/// La valeur qu'un `insert` met dans la colonne `c`, si elle est écrite.
fn inserted<'a>(vals: &'a [InsertValue], q: Option<&'a Query>, c: usize) -> Option<&'a CExpr> {
    match vals.get(c)? {
        InsertValue::Expr(x) => Some(x),
        InsertValue::FromSelect(j) => q?.project.get(*j),
        _ => None,
    }
}

/// `e` est-elle la clé de la ligne de `m` de l'utilisateur dans le
/// conteneur désigné par `anchor` ? Une étape de l'`insert ... select`
/// (`x.id`), une variable `let g = select x.id from m x where ...` qui
/// précède, ou un paramètre que la règle désigne (`y.id = :g` dans un
/// `exists` en conjonction).
#[allow(clippy::too_many_arguments)]
fn author_row(
    schema: &Schema,
    trust: &Trust,
    act: &Action,
    before: &[CStmt],
    e: &CExpr,
    q: Option<&Query>,
    anchor: Option<(usize, usize)>,
    m: usize,
) -> bool {
    let row = |q: &Query, y: usize| {
        let cl = cluster(q);
        cl.table_of(y) == Some(m) && cl.giver(schema, trust, y, anchor)
    };
    match e {
        CExpr::Col { slot, col: 0 } => q.is_some_and(|q| row(q, *slot)),
        CExpr::Param(p) => {
            let by_let = before
                .iter()
                .rev()
                .find_map(|st| match st {
                    CStmt::LetSelect { param, query } if param == p => Some(query),
                    _ => None,
                })
                .is_some_and(|lq| matches!(lq.project.first(), Some(CExpr::Col { slot, col: 0 }) if row(lq, *slot)));
            let mut terms = Vec::new();
            if let Policy::Expr(e) = &act.policy {
                conj(e, &mut terms);
            }
            by_let
                || terms.iter().any(|t| match t {
                    CExpr::Exists { query, negated: false } => {
                        let cl = cluster(query);
                        cl.eqs.iter().any(|z| {
                            z.table == m
                                && z.col == 0
                                && matches!(z.rhs, CExpr::Param(x) if x == p)
                                && cl.giver(schema, trust, z.slot, anchor)
                        })
                    }
                    _ => false,
                })
        }
        _ => false,
    }
}

/// L'écriture d'un rôle donné le lie-t-elle à la ligne de son donneur ?
/// Rend la colonne qui l'y lie.
fn tracks(schema: &Schema, trust: &Trust, act: &Action, w: &Write, anchor: Option<(usize, usize)>) -> Option<usize> {
    let m = w.table;
    let g = giver_col(schema, m)?;
    let before = w.values.before;
    let ok = match w.stmt {
        CStmt::InsertValues { values, upsert, .. }
        | CStmt::InsertSelect {
            defaults: values,
            upsert,
            ..
        } => {
            let q = match w.stmt {
                CStmt::InsertSelect { query, .. } => Some(query),
                _ => None,
            };
            let ins = inserted(values, q, g).is_some_and(|e| author_row(schema, trust, act, before, e, q, anchor, m));
            // Une mise à jour sur conflit reprend le donneur proposé.
            ins && (w.insert
                || upsert.as_ref().is_some_and(|u| {
                    u.sets.iter().any(|(c, e)| {
                        *c == g && matches!(e, CExpr::Col { slot, col } if *slot == u.excluded && *col == g)
                    })
                }))
        }
        CStmt::Update { sets, .. } => sets
            .iter()
            .find(|x| x.0 == g)
            .is_some_and(|x| author_row(schema, trust, act, before, &x.1, None, anchor, m)),
        _ => false,
    };
    ok.then_some(g)
}

/// Une écriture qui peut retirer des droits à la ligne : une valeur
/// d'avant (`old`) a une épreuve qu'une valeur écrite (`new`) ne passe pas.
fn lowers(tests: &[&Test], all: Option<Vec<Value>>, old: &Option<Vec<Value>>, new: &Option<Vec<Value>>) -> bool {
    let r = |v: &Value| -> Vec<usize> { (0..tests.len()).filter(|&k| tests[k].accept.has(v)).collect() };
    match (old.clone().or(all.clone()), new.clone().or(all)) {
        (Some(o), Some(n)) => o.iter().any(|o| {
            let ro = r(o);
            n.iter().any(|v| {
                let rv = r(v);
                ro.iter().any(|k| !rv.contains(k))
            })
        }),
        (Some(o), None) => o.iter().any(|o| !r(o).is_empty()),
        (None, Some(n)) => n.iter().any(|v| r(v).len() < tests.len()),
        (None, None) => true,
    }
}

/// « (app.lingot:12) » : la ligne de l'écriture de rang `nth`.
fn at(sites: &[Site], files: &[String], i: usize, nth: usize) -> String {
    sites[i]
        .spans
        .get(nth)
        .map(|sp| {
            format!(
                " ({}:{})",
                files.get(sp.file as usize).map_or("?", |f| f.as_str()),
                sp.line
            )
        })
        .unwrap_or_default()
}

/// La valeur écrite, lisible : « `:role` (any of `'reader'` or `'editor'`) ».
fn shown_value(schema: &Schema, act: &Action, ty: ColType, value: &CExpr, vals: &Option<Vec<Value>>) -> String {
    let names: Vec<&str> = act.params.iter().chain(&act.lets).map(|p| p.name.as_str()).collect();
    let v = match value {
        CExpr::Param(p) => format!("`:{}`", names.get(*p).unwrap_or(&"?")),
        CExpr::Const(c) => format!("`{}`", show(schema, ty, c)),
        CExpr::Col { .. } => "a value read by the statement".to_string(),
        _ => "a computed value".to_string(),
    };
    let possible = match (vals, value) {
        (Some(vs), CExpr::Param(_)) if vs.len() > 1 => {
            let shown: Vec<String> = vs.iter().map(|v| format!("`{}`", show(schema, ty, v))).collect();
            let (last, first) = shown.split_last().map_or(("", &[][..]), |(l, f)| (l.as_str(), f));
            format!(" (any of {} or {last})", first.join(", "))
        }
        (None, CExpr::Param(_)) => " (any value)".to_string(),
        _ => String::new(),
    };
    format!("{v}{possible}")
}

/// La variable à lire avant l'écriture : la ligne de l'utilisateur dans le
/// conteneur désigné par `anchor`.
fn giver_let(schema: &Schema, m: usize, anchor: Option<(usize, usize)>, names: &[&str]) -> String {
    let tb = &schema.tables[m];
    let acct = owner_col(schema, m).unwrap_or("user_id");
    let col_of = |d: usize| {
        (1..tb.cols.len())
            .find(|c| domain(schema, m, *c) == Some(d))
            .map(|c| tb.cols[c].name.as_str())
    };
    let tn = &tb.name;
    match anchor {
        Some((p, d)) if d == m => {
            // La ligne écrite désignée par sa clé : le conteneur est le sien.
            let cc = (1..tb.cols.len())
                .find(|c| domain(schema, m, *c).is_some_and(|x| x != m && x != TABLE_AUTH_USER))
                .map_or("list_id", |c| tb.cols[c].name.as_str());
            format!(
                "let giver = select x.id from {tn} x join {tn} t on t.{cc} = x.{cc} where t.id = :{} and x.{acct} = session.user_id;",
                names.get(p).unwrap_or(&"?")
            )
        }
        Some((p, d)) => format!(
            "let giver = select x.id from {tn} x where x.{} = :{} and x.{acct} = session.user_id;",
            col_of(d).unwrap_or("?"),
            names.get(p).unwrap_or(&"?")
        ),
        None => format!("let giver = select x.id from {tn} x where x.{acct} = session.user_id;"),
    }
}

/// La correction commune : lier la ligne donnée à celle du donneur, ou dire
/// que le rôle survit.
fn tie_fix(schema: &Schema, act: &Action, m: usize, anchor: Option<(usize, usize)>, how: &str) -> String {
    let tb = &schema.tables[m];
    let tn = &tb.name;
    let names: Vec<&str> = act.params.iter().chain(&act.lets).map(|p| p.name.as_str()).collect();
    let g = giver_col(schema, m).map_or("granted_by", |c| tb.cols[c].name.as_str());
    let decl = if giver_col(schema, m).is_none() {
        format!("declare `{g} id references {tn}(id) on delete cascade` in `table {tn}`; then, ")
    } else {
        String::new()
    };
    let write = how.replace("{g}", g);
    let rule = act.policy_text.split(" unscoped (").next().unwrap_or(&act.policy_text);
    format!(
        "in action `{}`, tie the role given to the row of the member who gives it, so that removing that member removes it: {decl}read that row before the write, `{}`, and {write} (the row must be the only one of its user there: a `unique` on its columns); or, if the role must outlive its giver, say so: `policy {}: {};`",
        act.name,
        giver_let(schema, m, anchor, &names),
        act.name,
        crate::writes::unscoped_with(schema, rule, &act.unscoped, m)
    )
}

/// Un rôle donné par un membre suit la ligne de ce membre (8 décembre 2026,
/// voir l'en-tête) : les écritures qui ne l'y lient pas, les rétrogradations
/// qui laisseraient ce qu'elle a donné, et les écritures de la colonne du
/// donneur qui l'en détachent.
#[allow(clippy::too_many_arguments)]
fn given(
    schema: &Schema,
    tests: &[Test],
    sites: &[Site],
    files: &[String],
    trust: &Trust,
    judged: &[(usize, Write, Result<How, Bad>)],
    bad: &mut Vec<Bad>,
) {
    // Les valeurs que donne autre chose que la ligne créatrice ou la
    // propriété du conteneur. Ne comptent ni une écriture déjà refusée (son
    // erreur suffit), ni celle qu'un membre fait sur sa propre ligne sous un
    // rôle au moins égal (elle ne lui donne rien qu'il n'ait).
    let mut nf: HashMap<(usize, usize), Option<Vec<Value>>> = HashMap::new();
    for (_, w, how) in judged {
        match how {
            // Le porteur d'un rôle global prouvé n'est pas un membre : ce
            // qu'il donne ne suit la ligne d'aucun membre.
            Ok(How::Founding) | Ok(How::Global) | Err(_) => continue,
            Ok(How::Requires(_)) if w.own => continue,
            _ => {}
        }
        let e = nf.entry((w.table, w.col)).or_insert_with(|| Some(Vec::new()));
        *e = union(e.take(), w.values.of(w.value));
    }
    let none: Option<Vec<Value>> = Some(Vec::new());
    let mut tracked: Vec<(usize, usize)> = Vec::new();
    let add = |bad: &mut Vec<Bad>, i: usize, table: usize, col: usize, text: String, fix: String| {
        let by_unscoped = sites[i].action.unscoped.contains(&table);
        bad.push(Bad {
            site: i,
            table,
            col,
            by_unscoped,
            kind: Kind::Given,
            text,
            fix,
            passes: None,
        });
    };
    for (i, w, how) in judged {
        let act = sites[*i].action;
        let nfv = nf.get(&(w.table, w.col)).unwrap_or(&none);
        let mine: Vec<&Test> = tests.iter().filter(|t| t.table == w.table && t.col == w.col).collect();
        let tb = &schema.tables[w.table];
        let ty = tb.cols[w.col].ty;
        let vals = w.values.of(w.value);
        let where_ = format!(
            "action `{}`{} writes {} into `{}.{}`",
            act.name,
            at(sites, files, *i, w.nth),
            shown_value(schema, act, ty, w.value, &vals),
            tb.name,
            tb.cols[w.col].name
        );
        match how {
            Ok(How::Requires(cov)) if !w.own && !cov.iter().any(|(_, s)| founding(s, nfv)) => {
                match cov.iter().find_map(|(a, _)| tracks(schema, trust, act, w, *a)) {
                    Some(g) => {
                        if !tracked.contains(&(w.table, g)) {
                            tracked.push((w.table, g));
                        }
                    }
                    None => {
                        let roles: Vec<String> = cov
                            .iter()
                            .filter_map(|(_, s)| match s {
                                Accept::Only(ws) => Some(show_list(schema, ty, ws)),
                                _ => None,
                            })
                            .collect();
                        let anchor = cov.iter().find_map(|c| c.0.filter(|a| a.0 < act.params.len()));
                        let how = match w.stmt {
                            CStmt::Update { .. } => "add `{g} = :giver` to that `update`",
                            _ if !w.insert => {
                                "write `:giver` into `{g}` in that `insert`, and `{g} = excluded.{g}` in its `do update`"
                            }
                            _ => "write `:giver` into `{g}` in that `insert`",
                        };
                        let text = format!(
                            "{where_} under its policy `{}`, whose required role ({}) is itself given by members, without tying the row written to the row of the member who gives it (a column `references {}(id) on delete cascade` filled with that row): when the giver is removed or demoted, the role given stays",
                            act.policy_text,
                            roles.join("; "),
                            tb.name
                        );
                        let fix = tie_fix(schema, act, w.table, anchor, how);
                        add(bad, *i, w.table, w.col, text, fix);
                    }
                }
            }
            Ok(How::Traced) => {
                let need = rights(&mine, &vals);
                let grant = Grant {
                    schema,
                    sites,
                    tests: &mine,
                    need: &need,
                    table: w.table,
                    col: w.col,
                    trust,
                    memo: RefCell::new(HashMap::new()),
                    founding: Some(nfv),
                };
                if !w
                    .anchors
                    .iter()
                    .any(|&(p, d)| p < act.params.len() && grant.traced(*i, p, d, 0))
                {
                    let text = format!(
                        "{where_}; it is launched by the code, from a `perform` made under a role that members give, and the row of the member who gives it cannot be carried through an effect: when the giver is removed or demoted, the role given stays"
                    );
                    let fix = format!(
                        "make that write in the action that performs the effect, tied to the row of the member who gives it (a column `references {}(id) on delete cascade`); or, if the role must outlive its giver, say so: `policy {}: operator unscoped ({});`",
                        tb.name, act.name, tb.name
                    );
                    add(bad, *i, w.table, w.col, text, fix);
                }
            }
            _ => {}
        }
    }
    for &(m, g) in &tracked {
        let tb = &schema.tables[m];
        let gn = &tb.cols[g].name;
        let mut role_cols: Vec<usize> = Vec::new();
        for t in tests.iter().filter(|t| t.table == m) {
            if !role_cols.contains(&t.col) {
                role_cols.push(t.col);
            }
        }
        // Rétrograder ne lance pas la cascade : ce que la ligne a donné
        // resterait.
        for (i, w, how) in judged {
            let act = sites[*i].action;
            if w.table != m || w.insert || how.is_err() {
                continue;
            }
            let mine: Vec<&Test> = tests.iter().filter(|t| t.table == m && t.col == w.col).collect();
            let ty = tb.cols[w.col].ty;
            let vals = w.values.of(w.value);
            if !lowers(&mine, universe(schema, ty), &w.old, &vals) {
                continue;
            }
            let cn = &tb.cols[w.col].name;
            let text = format!(
                "action `{}`{} writes {} into `{}.{cn}` of a row whose role may grant more, in a table where a role given by a member goes with the giver's row (`{}.{gn}`): the cascade runs only when that row is deleted, so the roles it gave would outlive its demotion",
                act.name,
                at(sites, files, *i, w.nth),
                shown_value(schema, act, ty, w.value, &vals),
                tb.name,
                tb.name
            );
            // Les rôles qu'on peut remplacer sans rien retirer.
            let r = |v: &Value| -> Vec<usize> { (0..mine.len()).filter(|&k| mine[k].accept.has(v)).collect() };
            let all = universe(schema, ty).unwrap_or_default();
            let news = vals.clone().unwrap_or_else(|| all.clone());
            let low: Vec<Value> = all
                .iter()
                .filter(|o| {
                    let ro = r(o);
                    news.iter().all(|v| {
                        let rv = r(v);
                        ro.iter().all(|k| rv.contains(k))
                    })
                })
                .cloned()
                .collect();
            let mut ways = Vec::new();
            // Borner l'ancien rôle n'a de sens que s'il reste une valeur à
            // changer (rétrograder à `'reader'` ne garderait que `'reader'`).
            if matches!(w.stmt, CStmt::Update { .. })
                && !(news.len() == 1 && low.iter().all(|o| news.contains(o)))
                && !low.is_empty()
            {
                ways.push(format!(
                    "in action `{}`, change only a role that grants no more than the new one: add `and {cn} in ({})` to the `where` of that `update`",
                    act.name,
                    show_list(schema, ty, &low)
                ));
            }
            let rule = act.policy_text.split(" unscoped (").next().unwrap_or(&act.policy_text);
            ways.push(format!(
                "in action `{}`, delete the row instead (`delete from {} where ...;`), so that the cascade on `{}.{gn}` removes the roles it gave, then insert its new role; or, if those roles must outlive the demotion, say so: `policy {}: {};`",
                act.name,
                tb.name,
                tb.name,
                act.name,
                crate::writes::unscoped_with(schema, rule, &act.unscoped, m)
            ));
            add(bad, *i, m, w.col, text, ways.join("; or "));
        }
        // La colonne du donneur ne reçoit que la ligne de l'auteur (ou rien) :
        // sinon un rôle se détache de son donneur.
        for (i, s) in sites.iter().enumerate() {
            let act = s.action;
            if act.policy == Policy::Operator && s.launches.is_empty() {
                continue;
            }
            let mut nth = 0;
            for (k, st) in act.stmts.iter().enumerate() {
                let before = &act.stmts[..k];
                let ok = match st {
                    CStmt::InsertValues {
                        table, values, upsert, ..
                    }
                    | CStmt::InsertSelect {
                        table,
                        defaults: values,
                        upsert,
                        ..
                    } if *table == m => {
                        let q = match st {
                            CStmt::InsertSelect { query, .. } => Some(query),
                            _ => None,
                        };
                        let mut anchors: Vec<Option<(usize, usize)>> = (1..tb.cols.len())
                            .filter_map(|c| match (inserted(values, q, c), id_domain(schema, m, c)) {
                                (Some(CExpr::Param(p)), Some(d)) if d != TABLE_AUTH_USER && c != g => {
                                    Some(Some((*p, d)))
                                }
                                _ => None,
                            })
                            .collect();
                        if anchors.is_empty() {
                            anchors.push(None);
                        }
                        let ins = match inserted(values, q, g) {
                            None | Some(CExpr::Const(Value::Null)) => true,
                            Some(e) => anchors
                                .iter()
                                .any(|a| author_row(schema, trust, act, before, e, q, *a, m)),
                        };
                        ins && upsert.as_ref().is_none_or(|u| {
                            u.sets
                                .iter()
                                .filter(|x| x.0 == g)
                                .all(|(_, e)| matches!(e, CExpr::Col { slot, col } if *slot == u.excluded && *col == g))
                        })
                    }
                    CStmt::Update { table, query, sets, .. } if *table == m => match sets.iter().find(|x| x.0 == g) {
                        None => true,
                        Some((_, e)) => {
                            let slot = query.steps[0].slot;
                            let mut anchors: Vec<Option<(usize, usize)>> = top_eqs(query)
                                .iter()
                                .filter(|e| e.slot == slot)
                                .filter_map(|e| match (e.rhs, domain(schema, e.table, e.col)) {
                                    (CExpr::Param(p), Some(d)) if d != TABLE_AUTH_USER => Some(Some((*p, d))),
                                    _ => None,
                                })
                                .collect();
                            if anchors.is_empty() {
                                anchors.push(None);
                            }
                            anchors
                                .iter()
                                .any(|a| author_row(schema, trust, act, before, e, None, *a, m))
                        }
                    },
                    _ => true,
                };
                let this = nth;
                if matches!(
                    st,
                    CStmt::InsertValues { .. }
                        | CStmt::InsertSelect { .. }
                        | CStmt::Update { .. }
                        | CStmt::Delete { .. }
                ) {
                    nth += 1;
                }
                if ok {
                    continue;
                }
                let text = format!(
                    "action `{}`{} writes into `{}.{gn}`, which ties a role given by a member to the giver's row, a value that is not the row of its own user in the same container: a role given could be detached from its giver, or tied to another",
                    act.name,
                    at(sites, files, i, this),
                    tb.name
                );
                let rule = act.policy_text.split(" unscoped (").next().unwrap_or(&act.policy_text);
                let fix = format!(
                    "write into `{}.{gn}` only the row of the user who gives the role, read in that statement or just before it (`{}`), and never change it afterwards; or, if roles may be detached from their giver, say so: `policy {}: {};`",
                    tb.name,
                    giver_let(schema, m, None, &[]),
                    act.name,
                    crate::writes::unscoped_with(schema, rule, &act.unscoped, m)
                );
                for &r in &role_cols {
                    add(bad, i, m, r, text.clone(), fix.clone());
                }
            }
        }
        // Déplacer une ligne (rapport n° 38) : écrire la colonne de son
        // conteneur ou de son compte la retire de son conteneur d'origine
        // sans cascade, comme une rétrogradation.
        let moved = |c: usize| c != g && id_domain(schema, m, c).is_some_and(|d| d != m);
        for (i, s) in sites.iter().enumerate() {
            let act = s.action;
            if act.policy == Policy::Operator && s.launches.is_empty() {
                continue;
            }
            let mut nth = 0;
            for st in &act.stmts {
                let cols: Vec<usize> = match st {
                    CStmt::Update { table, sets, query, .. } if *table == m => {
                        let slot = query.steps[0].slot;
                        sets.iter()
                            .filter(|(c, e)| {
                                moved(*c) && !matches!(e, CExpr::Col { slot: s2, col } if *s2 == slot && col == c)
                            })
                            .map(|x| x.0)
                            .collect()
                    }
                    CStmt::InsertValues {
                        table, upsert: Some(u), ..
                    }
                    | CStmt::InsertSelect {
                        table, upsert: Some(u), ..
                    } if *table == m => u
                        .sets
                        .iter()
                        .filter(|(c, e)| {
                            moved(*c)
                                && !matches!(e, CExpr::Col { slot, col } if col == c
                                    && (*slot == u.cur
                                        || (*slot == u.excluded
                                            && schema.tables[m].indexes[u.index].cols.iter().any(|k| k.col == *c))))
                        })
                        .map(|x| x.0)
                        .collect(),
                    _ => Vec::new(),
                };
                let this = nth;
                if matches!(
                    st,
                    CStmt::InsertValues { .. }
                        | CStmt::InsertSelect { .. }
                        | CStmt::Update { .. }
                        | CStmt::Delete { .. }
                ) {
                    nth += 1;
                }
                let Some(&c) = cols.first() else { continue };
                let cn = &tb.cols[c].name;
                let text = format!(
                    "action `{}`{} writes into `{}.{cn}` of an existing row, in a table where a role given by a member goes with the giver's row (`{}.{gn}`): moving the row takes it out of its container without deleting it, so the cascade does not run and the roles it gave there would outlive its removal",
                    act.name,
                    at(sites, files, i, this),
                    tb.name,
                    tb.name
                );
                let rule = act.policy_text.split(" unscoped (").next().unwrap_or(&act.policy_text);
                let fix = format!(
                    "in action `{}`, delete the row instead (`delete from {} where ...;`), so that the cascade on `{}.{gn}` removes the roles it gave, then insert the new row; or, if those roles must outlive the move, say so: `policy {}: {};`",
                    act.name,
                    tb.name,
                    tb.name,
                    act.name,
                    crate::writes::unscoped_with(schema, rule, &act.unscoped, m)
                );
                for &r in &role_cols {
                    add(bad, i, m, r, text.clone(), fix.clone());
                }
            }
        }
    }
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
    /// Si présent : seul compte un rôle exigé qu'aucun membre ne donne (les
    /// valeurs données par délégation ; `None` : toutes).
    founding: Option<&'a Option<Vec<Value>>>,
}

impl Grant<'_> {
    /// La règle exige, pour la ligne de `d` désignée par `:p`, un rôle qui a
    /// au moins les droits écrits, ou elle prouve que l'utilisateur possède
    /// cette ligne par sa colonne de compte (le propriétaire d'une liste
    /// donne tout rôle dans sa liste).
    fn policy_grants(&self, policy: &Policy, p: usize, d: usize) -> bool {
        self.owner(policy, p, d)
            || policy_requires(self.schema, policy, self.table, self.col, Some((p, d))).is_some_and(|s| {
                covers(self.tests, &s, self.need).is_ok() && self.founding.is_none_or(|nf| founding(&s, nf))
            })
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
        // `else not_found` clôt la règle : la condition ajoutée va avant
        // lui (agent neuf de Notes, 26 décembre 2026 : le correctif
        // `x else not_found and y` ne compilait pas).
        let (cond, tail) = match rule_text.strip_suffix(" else not_found") {
            Some(c) => (c, " else not_found"),
            None => (rule_text, ""),
        };
        let rule = match &act.policy {
            Policy::Expr(_) if cond.contains(" or ") => format!("({cond}) and {c}{tail}"),
            Policy::Expr(_) => format!("{cond} and {c}{tail}"),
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

//! Droits dérivés (7 décembre 2026) : un droit tiré d'un contenu ne doit
//! pas survivre au retrait de l'appartenance qui l'a fait naître.
//!
//! **Défaut corrigé.** `pins (owner default session.user_id, list_id
//! references lists)`, rempli par `pin` sous `is_member(:list_id)` : la
//! colonne `pins.list_id` est de confiance (chaque valeur était contrôlée
//! quand elle a été écrite), et une règle `exists (select 1 from pins p
//! where p.list_id = :list_id and p.owner = session.user_id)` donnait encore
//! lecture et écriture à l'ancienne membre, tant que l'épingle restait.
//!
//! **Table de preuve.** Dans une règle d'accès (vue ou action, prédicats
//! développés), une ligne `y` atteinte depuis l'utilisateur (colonne de
//! compte de confiance égale à `session.user_id`, puis de proche en proche
//! par des colonnes de confiance) *affirme* par une colonne identifiante
//! autre que la clé et de domaine autre qu'`auth_user` (`y.c = :p`, ou
//! `y.c = z.k` qui atteint `z`) : la table `T` de `y` sert de preuve
//! d'appartenance. Toute la règle est lue (8 décembre 2026, `writes::pool`)
//! : chaque `exists` à toute profondeur, sous `or`, `case`, `not` (au plus
//! strict : une ligne restée décide encore de l'accès), dans une autre
//! requête, et chaque égalité où qu'elle soit ; `y` affirme `z` si elle est
//! atteinte sans passer par `z`.
//!
//! **Table primaire.** Chaque écriture de ces colonnes (et de la colonne de
//! compte qui lie `y`) dans l'application reste sûre quand, parmi les
//! références des autres tables, ne sont de confiance que celles qui ne
//! tiennent que de la propriété (`authority::owned` : plus petit point fixe,
//! jamais une référence d'une table de preuve) et celles de `T` elle-même
//! (`Trust::with_table`) : la ligne créatrice (clé créée), une règle qui
//! prouve la propriété du conteneur par sa colonne de compte (ou d'un de ses
//! ancêtres), une règle qui lit `T` elle-même (un membre, un propriétaire en
//! invite un autre), une valeur recopiée d'une ligne écrite sous la
//! propriété. Une écriture qui n'est sûre que grâce à une autre table de
//! preuve (`pin` sous `is_member`, qui lit `members`), directement ou par une
//! table intermédiaire, est **dérivée**.
//!
//! **Dérivée retenue.** Une table dont une écriture est dérivée ne sert de
//! preuve que si une de ses colonnes `r references A(id) on delete cascade`,
//! `A` table primaire, reçoit dans **chaque** écriture dérivée la clé de la
//! ligne de `A` de l'utilisateur qui la justifie, et que les colonnes de
//! preuve viennent de cette même ligne : `insert into pins (member_id,
//! list_id) select m.id, m.list_id from members m where m.list_id = :l and
//! m.user_id = session.user_id`, ou `values (:m, :l)` sous une règle dont un
//! `exists` porte `m.id = :m and m.list_id = :l and m.user_id =
//! session.user_id`. Aucune action (hors l'opérateur appelé par son jeton)
//! ne réécrit `r`. Retirer le membre retire alors l'épingle, par cascade.
//!
//! Sinon, **toute règle qui s'appuie sur la table est refusée** (E0305, vue
//! comme action) ; l'erreur nomme la table, l'écriture dérivée et la table
//! dont elle tire son droit, et propose de lire la table primaire dans la
//! règle, ou d'ajouter la colonne en cascade.

use crate::authority::{Site, Trust, id_domain, owned, unsafe_of};
use crate::ir::*;
use crate::roles::{Unit, cluster};
use crate::writes::{Pol, TopEq, domain, is_session_eq, pool, same_row, top_eqs};
use lingot_store::schema::{OnDelete, TABLE_AUTH_USER};

/// Une colonne par laquelle une règle affirme : la ligne atteinte depuis
/// l'utilisateur désigne une autre ligne.
#[derive(Clone, Debug)]
struct Aff {
    table: usize,
    col: usize,
    /// `y.c = :p`, ou `y.c = z.k` et `z.k = :p` : le paramètre de l'unité.
    param: Option<usize>,
    /// Lue seulement sous une négation (`not exists`) : la règle n'accorde
    /// pas par elle, mais en décide encore.
    neg: bool,
}

/// Une colonne identifiante qui désigne une ligne d'une table autre
/// qu'`auth_user`, hors clé.
fn link_col(schema: &Schema, t: usize, c: usize) -> bool {
    c != 0 && domain(schema, t, c).is_some_and(|d| d != TABLE_AUTH_USER)
}

/// Ce qu'une règle affirme, et les colonnes de compte qui lient ses lignes
/// à l'utilisateur. Toute la règle est lue (8 décembre 2026,
/// `writes::pool`) : chaque `exists` à toute profondeur (sous `or`, `case`,
/// `not`, dans une autre requête, sous-requête de valeur), chaque égalité où
/// qu'elle soit, les corrélations suivies dans les deux sens. Une ligne liée
/// à l'utilisateur dans une branche d'un `or` et une ligne qui affirme dans
/// une autre comptent ensemble : au plus strict.
fn affirmations(schema: &Schema, trust: &Trust, e: &CExpr) -> (Vec<Aff>, Vec<(usize, usize)>) {
    let pl = pool(e);
    let mut out: Vec<Aff> = Vec::new();
    let mut ties: Vec<(usize, usize)> = Vec::new();
    let mut reached: Vec<usize> = Vec::new();
    for (e, _) in &pl.eqs {
        if is_session_eq(schema, e) && trust.is_ok(e.table, e.col) {
            reached.push(e.slot);
            if !ties.contains(&(e.table, e.col)) {
                ties.push((e.table, e.col));
            }
        }
    }
    // Le paramètre qui désigne la ligne `z` par une colonne de domaine `d`
    // (`x.id = :list_id` pour `p.list_id = x.id`), de proche en proche par
    // des égalités entre colonnes de ce domaine (`p.list_id = e.list_id`,
    // `e.list_id = x.id`, `x.id = :list_id`).
    let param_of = |z: usize, d: Option<usize>| {
        let d = d?;
        let of = |slot: usize, t: usize, c: usize| (read_domain(schema, t, c) == Some(d)).then_some(slot);
        let mut seen = vec![z];
        let mut i = 0;
        while i < seen.len() {
            let y = seen[i];
            i += 1;
            for (e, _) in &pl.eqs {
                if e.slot != y || of(y, e.table, e.col).is_none() {
                    continue;
                }
                match *e.rhs {
                    CExpr::Param(p) => return Some(p),
                    CExpr::Col { slot, col } => {
                        if let Some(w) = pl.table_of(slot).and_then(|t| of(slot, t, col))
                            && !seen.contains(&w)
                        {
                            seen.push(w);
                        }
                    }
                    _ => {}
                }
            }
            // L'égalité écrite dans l'autre sens (`x.id = e.list_id`).
            for (e, _) in &pl.eqs {
                if let CExpr::Col { slot, col } = *e.rhs
                    && slot == y
                    && pl.table_of(slot).is_some_and(|t| of(slot, t, col).is_some())
                    && of(e.slot, e.table, e.col).is_some()
                    && !seen.contains(&e.slot)
                {
                    seen.push(e.slot);
                }
            }
        }
        None
    };
    let push = |out: &mut Vec<Aff>, table: usize, col: usize, param: Option<usize>, pol: Pol| {
        let neg = pol == Pol::Neg;
        match out
            .iter_mut()
            .find(|a| a.table == table && a.col == col && a.param == param)
        {
            Some(a) => a.neg &= neg,
            None => out.push(Aff { table, col, param, neg }),
        }
    };
    // Les égalités entre deux lignes de la règle, dans les deux sens : (de,
    // sa colonne, vers, sa colonne, polarité).
    type Edge = (usize, (usize, usize), usize, (usize, usize), Pol);
    let mut edges: Vec<Edge> = Vec::new();
    for (e, pol) in &pl.eqs {
        let CExpr::Col { slot, col } = *e.rhs else { continue };
        if slot == e.slot {
            continue;
        }
        let Some(t) = pl.table_of(slot) else { continue };
        if same_row(schema, (e.table, e.col), (t, col)) {
            edges.push((e.slot, (e.table, e.col), slot, (t, col), *pol));
            edges.push((slot, (t, col), e.slot, (e.table, e.col), *pol));
        }
    }
    // Les lignes atteintes sans passer par la ligne `skip`, de proche en
    // proche par des colonnes de confiance.
    let reach = |skip: Option<usize>| {
        let mut r: Vec<usize> = reached.iter().copied().filter(|y| Some(*y) != skip).collect();
        let mut grown = true;
        while grown {
            grown = false;
            for &(a, ac, b, _, _) in &edges {
                if Some(b) != skip && r.contains(&a) && !r.contains(&b) && trust.is_ok(ac.0, ac.1) {
                    r.push(b);
                    grown = true;
                }
            }
        }
        r
    };
    // La ligne `a` affirme `b` par `a.c` si elle est atteinte sans passer
    // par `b` : `t` atteinte depuis `m` par `m.list_id = t.list_id`
    // n'affirme rien de `m` ; une épingle liée à l'utilisateur affirme la
    // liste qu'elle désigne même si cette liste l'est aussi, par une autre
    // branche d'un `or`.
    for &(a, ac, b, bc, pol) in &edges {
        if ac.1 != 0 && trust.is_ok(ac.0, ac.1) && reach(Some(b)).contains(&a) {
            push(&mut out, ac.0, ac.1, param_of(b, read_domain(schema, bc.0, bc.1)), pol);
        }
    }
    let reached = reach(None);
    for (e, pol) in &pl.eqs {
        // Une ligne hors de la règle : on ne la suit pas, mais la ligne
        // atteinte affirme.
        if let CExpr::Col { slot, .. } = *e.rhs
            && pl.table_of(slot).is_none()
            && reached.contains(&e.slot)
            && link_col(schema, e.table, e.col)
            && trust.is_ok(e.table, e.col)
        {
            push(&mut out, e.table, e.col, None, *pol);
        }
    }
    for (e, pol) in &pl.eqs {
        if let CExpr::Param(p) = e.rhs
            && reached.contains(&e.slot)
            && link_col(schema, e.table, e.col)
            && trust.is_ok(e.table, e.col)
        {
            push(&mut out, e.table, e.col, Some(*p), *pol);
        }
    }
    (out, ties)
}

/// Une table de preuve dont une écriture est dérivée.
pub struct DTable {
    pub table: usize,
    /// Retenue : la colonne en cascade et la table primaire.
    pub kept: Option<(usize, usize)>,
    /// La colonne de preuve que l'écriture dérivée remplit (pour `lingot
    /// access`).
    col: usize,
    /// Les écritures dérivées qui ne passent pas par la cascade, lisibles.
    bad: Vec<String>,
    /// Une règle de l'application qui lit la table primaire : (texte,
    /// paramètre, domaine) pour la correction.
    rule: Option<(String, String, usize)>,
    /// Ajouter la colonne en cascade : la correction.
    cascade_fix: String,
    /// Les écritures dérivées retenues par la cascade, lisibles.
    why_kept: String,
}

/// Les tables de preuve dérivées de l'application.
pub struct Derived {
    tables: Vec<DTable>,
    /// Ce qu'affirme la règle de chaque unité.
    affs: Vec<Vec<Aff>>,
}

/// L'écriture de rang `nth` d'une action (même décompte que
/// `authority::unsafe_writes`).
fn nth_write(act: &Action, nth: usize) -> Option<&CStmt> {
    act.stmts
        .iter()
        .filter(|st| {
            matches!(
                st,
                CStmt::InsertValues { .. } | CStmt::InsertSelect { .. } | CStmt::Update { .. } | CStmt::Delete { .. }
            )
        })
        .nth(nth)
}

/// La valeur qu'une instruction met dans la colonne `col`.
#[derive(Clone, Copy)]
enum V<'a> {
    E(&'a CExpr),
    Session,
    Other,
}

fn from_vals<'a>(vals: &'a [InsertValue], q: Option<&'a Query>, col: usize) -> V<'a> {
    match vals.get(col) {
        Some(InsertValue::Expr(e)) => V::E(e),
        Some(InsertValue::SessionUser) => V::Session,
        Some(InsertValue::FromSelect(i)) => q.and_then(|q| q.project.get(*i)).map_or(V::Other, V::E),
        _ => V::Other,
    }
}

fn written(st: &CStmt, col: usize) -> V<'_> {
    match st {
        CStmt::InsertValues { values, .. } => from_vals(values, None, col),
        CStmt::InsertSelect { defaults, query, .. } => from_vals(defaults, Some(query), col),
        CStmt::Update { sets, .. } => sets.iter().find(|s| s.0 == col).map_or(V::Other, |s| V::E(&s.1)),
        _ => V::Other,
    }
}

/// Domaine désigné par une colonne lue : la table pour la clé.
fn read_domain(schema: &Schema, t: usize, c: usize) -> Option<usize> {
    if c == 0 { Some(t) } else { id_domain(schema, t, c) }
}

/// Les termes de premier niveau d'une règle : ses `exists` non niés en
/// conjonction.
fn policy_clusters(p: &Policy) -> Vec<crate::roles::Cluster<'_>> {
    fn conj<'a>(e: &'a CExpr, out: &mut Vec<&'a Query>) {
        match e {
            CExpr::And(v) => v.iter().for_each(|x| conj(x, out)),
            CExpr::Exists { query, negated: false } => out.push(query),
            _ => {}
        }
    }
    let mut qs = Vec::new();
    if let Policy::Expr(e) = p {
        conj(e, &mut qs);
    }
    qs.into_iter().map(cluster).collect()
}

/// Une écriture : (action, rang de l'écriture, colonne).
type W = (usize, usize, usize);

/// L'écriture dérivée `st` de `t` vient-elle de la ligne de `a` de
/// l'utilisateur dont la clé va dans `r`, colonnes de preuve `cols` comprises ?
/// `link` : (`t`, `r`, `a`).
fn from_row(
    schema: &Schema,
    trust: &Trust,
    act: &Action,
    st: &CStmt,
    link: (usize, usize, usize),
    cols: &[usize],
) -> bool {
    let (t, r, a) = link;
    let upsert = match st {
        CStmt::InsertValues { upsert, .. } | CStmt::InsertSelect { upsert, .. } => upsert.as_deref(),
        _ => return false,
    };
    // Une mise à jour sur conflit qui réécrit une colonne identifiante
    // déplacerait la ligne.
    if upsert.is_some_and(|u| u.sets.iter().any(|s| id_domain(schema, t, s.0).is_some())) {
        return false;
    }
    // La ligne source : (ses égalités de premier niveau, son emplacement).
    let tied = |eqs: &[TopEq], y: usize| {
        eqs.iter()
            .any(|e| e.slot == y && is_session_eq(schema, e) && trust.is_ok(e.table, e.col))
    };
    let query = match st {
        CStmt::InsertSelect { query, .. } => Some(query),
        _ => None,
    };
    let qeqs: Vec<TopEq> = query.map(top_eqs).unwrap_or_default();
    let clusters = policy_clusters(&act.policy);
    let source: Option<(&[TopEq], usize, bool)> = match written(st, r) {
        V::E(CExpr::Col { slot, col: 0 }) => query
            .and_then(|q| q.steps.iter().find(|s| s.slot == *slot))
            .filter(|s| s.table == a && tied(&qeqs, *slot))
            .map(|_| (qeqs.as_slice(), *slot, true)),
        V::E(CExpr::Param(p)) => clusters.iter().find_map(|cl| {
            cl.eqs
                .iter()
                .find(|e| {
                    e.table == a && e.col == 0 && matches!(e.rhs, CExpr::Param(q) if q == p) && tied(&cl.eqs, e.slot)
                })
                .map(|e| (cl.eqs.as_slice(), e.slot, false))
        }),
        _ => None,
    };
    let Some((eqs, y, in_query)) = source else { return false };
    cols.iter().filter(|c| **c != r).all(|&c| {
        let Some(d) = id_domain(schema, t, c) else { return true };
        let same = |c2: usize| read_domain(schema, a, c2) == Some(d);
        match written(st, c) {
            V::E(CExpr::Const(Value::Null)) => true,
            V::Session | V::E(CExpr::SessionUser) => d == TABLE_AUTH_USER,
            V::E(CExpr::Col { slot, col }) => in_query && *slot == y && same(*col),
            V::E(CExpr::Param(q)) => eqs
                .iter()
                .any(|e| e.slot == y && same(e.col) && matches!(e.rhs, CExpr::Param(x) if x == q)),
            _ => false,
        }
    })
}

/// Une action que seul le jeton de l'opérateur appelle : neutre.
fn neutral(s: &Site) -> bool {
    s.action.policy == Policy::Operator && s.launches.is_empty()
}

/// Une action réécrit-elle la colonne `r` de `t` d'une ligne existante ?
fn rewrites(sites: &[Site], t: usize, r: usize) -> bool {
    sites.iter().filter(|s| !neutral(s)).any(|s| {
        s.action.stmts.iter().any(|st| match st {
            CStmt::Update { table, sets, .. } => *table == t && sets.iter().any(|x| x.0 == r),
            CStmt::InsertValues { table, upsert, .. } | CStmt::InsertSelect { table, upsert, .. } => {
                *table == t && upsert.as_ref().is_some_and(|u| u.sets.iter().any(|x| x.0 == r))
            }
            _ => false,
        })
    })
}

/// Le nom singulier d'une table, pour proposer une colonne : `members` →
/// `member`.
fn singular(name: &str) -> &str {
    name.strip_suffix('s').filter(|s| !s.is_empty()).unwrap_or(name)
}

pub fn compute(schema: &Schema, units: &[Unit], sites: &[Site], files: &[String], trust: &Trust) -> Derived {
    let mut affs: Vec<Vec<Aff>> = Vec::new();
    let mut ties: Vec<(usize, usize)> = Vec::new();
    for u in units {
        match u.policy {
            Policy::Expr(e) => {
                let (a, t) = affirmations(schema, trust, e);
                affs.push(a);
                for x in t {
                    if !ties.contains(&x) {
                        ties.push(x);
                    }
                }
            }
            _ => affs.push(Vec::new()),
        }
    }
    // Les tables de preuve et leurs colonnes de preuve.
    let mut proof: Vec<(usize, Vec<usize>)> = Vec::new();
    for a in affs.iter().flatten() {
        match proof.iter_mut().find(|p| p.0 == a.table) {
            Some(p) => {
                if !p.1.contains(&a.col) {
                    p.1.push(a.col);
                }
            }
            None => proof.push((a.table, vec![a.col])),
        }
    }
    for p in &mut proof {
        for &(t, c) in &ties {
            if t == p.0 && !p.1.contains(&c) {
                p.1.push(c);
            }
        }
    }
    // Écritures dérivées d'une table : non sûres quand seules ses propres
    // références (et les clés, et les colonnes de compte) sont de confiance.
    let proofs: Vec<usize> = proof.iter().map(|p| p.0).collect();
    let base = owned(schema, sites, trust, &proofs);
    let derived_of = |t: usize, cols: &[usize]| -> Vec<(usize, usize, usize)> {
        unsafe_of(schema, sites, t, &base.with_table(schema, trust, t))
            .into_iter()
            .filter(|w| cols.contains(&w.2) && trust.is_ok(t, w.2))
            .collect()
    };
    // Une table primaire : des colonnes identifiantes toutes de confiance,
    // une colonne de compte, aucune écriture dérivée.
    let primary = |a: usize| -> bool {
        let n = schema.tables[a].cols.len();
        let ids: Vec<usize> = (1..n).filter(|c| id_domain(schema, a, *c).is_some()).collect();
        ids.iter().all(|c| trust.is_ok(a, *c))
            && ids.iter().any(|c| id_domain(schema, a, *c) == Some(TABLE_AUTH_USER))
            && ids.iter().any(|c| link_col(schema, a, *c))
            && derived_of(a, &ids).is_empty()
    };
    let mut tables: Vec<DTable> = Vec::new();
    for (t, cols) in &proof {
        let (t, cols) = (*t, cols.as_slice());
        let ders = derived_of(t, cols);
        if ders.is_empty() {
            continue;
        }
        let tb = &schema.tables[t];
        // La colonne en cascade qui laisse passer le plus d'écritures.
        let mut best: Option<(usize, usize, Vec<W>)> = None;
        for (r, col) in tb.cols.iter().enumerate().skip(1) {
            let Some((a, OnDelete::Cascade)) = col.references else {
                continue;
            };
            if a == t || a == TABLE_AUTH_USER || rewrites(sites, t, r) || !primary(a) {
                continue;
            }
            let failing: Vec<(usize, usize, usize)> = ders
                .iter()
                .copied()
                .filter(|&(i, nth, _)| {
                    let act = sites[i].action;
                    !nth_write(act, nth).is_some_and(|st| from_row(schema, trust, act, st, (t, r, a), cols))
                })
                .collect();
            if best.as_ref().is_none_or(|b| failing.len() < b.2.len()) {
                best = Some((r, a, failing));
            }
        }
        let failing = best.as_ref().map_or_else(|| ders.clone(), |b| b.2.clone());
        // La table dont chaque écriture dérivée tire son droit : celle dont
        // les seules références suffisent à la rendre sûre.
        let mut sources: Vec<(usize, Vec<W>)> = Vec::new();
        for (k, ktb) in schema.tables.iter().enumerate() {
            if k == t || !(1..ktb.cols.len()).any(|c| link_col(schema, k, c)) {
                continue;
            }
            sources.push((k, unsafe_of(schema, sites, t, &base.with_table(schema, trust, k))));
        }
        let source_of = |w: (usize, usize, usize)| sources.iter().find(|s| !s.1.contains(&w)).map(|s| s.0);
        let describe = |w: (usize, usize, usize)| -> String {
            let (i, nth, c) = w;
            let s = &sites[i];
            let act = s.action;
            let at = s
                .spans
                .get(nth)
                .map(|sp| {
                    format!(
                        " ({}:{})",
                        files.get(sp.file as usize).map_or("?", |f| f.as_str()),
                        sp.line
                    )
                })
                .unwrap_or_default();
            let names: Vec<&str> = act.params.iter().chain(&act.lets).map(|p| p.name.as_str()).collect();
            let v = match nth_write(act, nth).map(|st| written(st, c)) {
                Some(V::E(CExpr::Param(p))) => format!("`:{}`", names.get(*p).unwrap_or(&"?")),
                Some(V::E(CExpr::Col { .. })) => "a value read by the statement".to_string(),
                Some(V::Session) | Some(V::E(CExpr::SessionUser)) => "`session.user_id`".to_string(),
                _ => "a value".to_string(),
            };
            let cn = &tb.cols[c].name;
            let from = match source_of(w) {
                Some(a) => format!(", which draws that right from `{}`", schema.tables[a].name),
                None => String::new(),
            };
            if s.launched() {
                format!(
                    "action `{}`{at} writes {v} into `{}.{cn}`; it is launched by the code, and the value holds only through the authority of another table{from}",
                    act.name, tb.name
                )
            } else {
                format!(
                    "action `{}`{at} writes {v} into `{}.{cn}` under its policy `{}`{from}",
                    act.name, tb.name, act.policy_text
                )
            }
        };
        let main_source = failing.iter().chain(&ders).find_map(|w| source_of(*w));
        // Une règle d'une action dérivée, à un seul paramètre, qui lit la
        // table primaire : la correction la plus simple.
        let rule = failing.iter().find_map(|&(i, nth, c)| {
            let act = sites[i].action;
            let V::E(CExpr::Param(p)) = nth_write(act, nth).map(|st| written(st, c))? else {
                return None;
            };
            let Policy::Expr(e) = &act.policy else { return None };
            let mut params: Vec<usize> = Vec::new();
            crate::compile::visit_expr(e, &mut |x| {
                if let CExpr::Param(q) = x
                    && !params.contains(q)
                {
                    params.push(*q);
                }
            });
            if params != [*p] || *p >= act.params.len() {
                return None;
            }
            let text = act.policy_text.split(" unscoped (").next().unwrap_or(&act.policy_text);
            Some((text.to_string(), act.params[*p].name.clone(), id_domain(schema, t, c)?))
        });
        let cascade_fix = match main_source {
            Some(a) => {
                let an = &schema.tables[a].name;
                let r = format!("{}_id", singular(an));
                let acc = schema.tables[a]
                    .cols
                    .iter()
                    .enumerate()
                    .find(|(c, _)| id_domain(schema, a, *c) == Some(TABLE_AUTH_USER))
                    .map_or("user_id", |x| x.1.name.as_str());
                let mut into = vec![r.clone()];
                let mut sel = vec!["x.id".to_string()];
                let mut cond = Vec::new();
                for &c in cols {
                    let Some(d) = id_domain(schema, t, c) else { continue };
                    let cn = tb.cols[c].name.clone();
                    if d == TABLE_AUTH_USER {
                        into.push(cn);
                        sel.push(format!("x.{acc}"));
                        continue;
                    }
                    if let Some((_, col2)) = schema.tables[a]
                        .cols
                        .iter()
                        .enumerate()
                        .find(|(c2, _)| *c2 != 0 && read_domain(schema, a, *c2) == Some(d))
                    {
                        into.push(cn.clone());
                        sel.push(format!("x.{}", col2.name));
                        cond.push(format!("x.{} = :{cn}", col2.name));
                    }
                }
                cond.push(format!("x.{acc} = session.user_id"));
                format!(
                    "keep `{tn}` and tie each of its rows to the row of `{an}` it comes from, so that removing that row removes it: declare `{r} id not null references {an}(id) on delete cascade` in `table {tn}`, and in each action that fills `{tn}` write it from the user's own row of `{an}`, in the same statement: `insert into {tn} ({}, ...) select {}, ... from {an} x where {}`",
                    into.join(", "),
                    sel.join(", "),
                    cond.join(" and "),
                    tn = tb.name
                )
            }
            None => format!(
                "tie each row of `{}` to the row of the table that carries the authority, by a column `references ... on delete cascade` filled from the user's own row of that table",
                tb.name
            ),
        };
        let mut bad: Vec<String> = failing.iter().take(3).map(|w| describe(*w)).collect();
        if failing.len() > 3 {
            bad.push(format!("and {} more such writes", failing.len() - 3));
        }
        let why_kept = match &best {
            Some((r, a, f)) if f.is_empty() => format!(
                "{}; each row goes with the row of `{}` it comes from (`{}.{}` references `{}` on delete cascade)",
                ders.iter().take(3).map(|w| describe(*w)).collect::<Vec<_>>().join("; "),
                schema.tables[*a].name,
                tb.name,
                tb.cols[*r].name,
                schema.tables[*a].name
            ),
            _ => String::new(),
        };
        tables.push(DTable {
            table: t,
            kept: best.as_ref().filter(|b| b.2.is_empty()).map(|b| (b.0, b.1)),
            col: failing.first().or(ders.first()).map_or(cols[0], |w| w.2),
            bad,
            rule,
            cascade_fix,
            why_kept,
        });
    }
    Derived { tables, affs }
}

impl Derived {
    /// La règle de l'unité `k` s'appuie-t-elle sur une table dérivée non
    /// retenue ? (message, correction) de l'erreur.
    pub fn refusal(&self, schema: &Schema, k: usize, unit: &Unit) -> Option<(String, String)> {
        let affs = self.affs.get(k)?;
        let mut msgs = Vec::new();
        let mut fixes = Vec::new();
        for d in self.tables.iter().filter(|d| d.kept.is_none()) {
            let Some(a) = affs.iter().find(|a| a.table == d.table) else {
                continue;
            };
            let tb = &schema.tables[d.table];
            // Lue seulement sous une négation : la ligne restée décide
            // encore de l'accès, sans l'accorder.
            let neg = affs.iter().filter(|x| x.table == d.table).all(|x| x.neg);
            msgs.push(format!(
                "`{}` (through `{}.{}`), whose rows are derived from the authority of another table and outlive it: {}; when that right is withdrawn (the member removed), the row of `{}` stays, and this policy would still {}",
                tb.name,
                tb.name,
                tb.cols[a.col].name,
                d.bad.join("; "),
                tb.name,
                if neg {
                    "decide access by it (it reads that table under `not`)"
                } else {
                    "grant access through it"
                }
            ));
            let name = unit.by.split('`').nth(1).unwrap_or("?");
            // Lire la table primaire : la règle de l'action dérivée,
            // paramètre renommé.
            let read = affs
                .iter()
                .filter(|x| x.table == d.table)
                .find_map(|x| {
                    let (text, from, dom) = d.rule.as_ref()?;
                    let q = x.param?;
                    (domain(schema, x.table, x.col) == Some(*dom))
                        .then(|| unit.names.get(q).map(|to| crate::rename_param(text, from, to)))
                        .flatten()
                })
                .map(|r| format!("rely on the table that carries the authority instead of `{}`: `policy {name}: {r};`", tb.name))
                .unwrap_or_else(|| {
                    format!(
                        "rely in the policy of {} on the table that carries the authority (the members), not on `{}`, which is filled thanks to it",
                        unit.by, tb.name
                    )
                });
            fixes.push(format!("{read}; or {}", d.cascade_fix));
        }
        if msgs.is_empty() {
            return None;
        }
        Some((
            format!(
                "the policy `{}` of {} relies on {}",
                unit.rule,
                unit.by,
                msgs.join("; and on ")
            ),
            fixes.join("; "),
        ))
    }

    /// Les tables dérivées, retenues et écartées, pour `lingot access`.
    pub fn columns(&self, schema: &Schema) -> Vec<AuthorityCol> {
        self.tables
            .iter()
            .map(|d| {
                let tb = &schema.tables[d.table];
                match d.kept {
                    Some((r, _)) => AuthorityCol {
                        table: tb.name.clone(),
                        column: tb.cols[r].name.clone(),
                        trusted: true,
                        why: Some(d.why_kept.clone()),
                        role: false,
                        derived: true,
                    },
                    None => AuthorityCol {
                        table: tb.name.clone(),
                        column: tb.cols[d.col].name.clone(),
                        trusted: false,
                        why: Some(d.bad.join("; ")),
                        role: false,
                        derived: true,
                    },
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_name_is_made_singular_for_a_column() {
        assert_eq!(singular("members"), "member");
        assert_eq!(singular("staff"), "staff");
        assert_eq!(singular("s"), "s");
    }
}

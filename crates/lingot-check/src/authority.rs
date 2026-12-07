//! Tables d'autorité (7 décembre 2026, après le rapport n° 33) : sur quelles
//! colonnes une règle d'accès peut s'appuyer pour dire qu'une ligne est à
//! l'utilisateur.
//!
//! **Défaut corrigé.** `exists (select 1 from lists mine where mine.parent =
//! :list_id and mine.owner = session.user_id)` « contrôlait » `:list_id` :
//! mais chacun écrit `parent` librement. L'attaquant crée une liste à lui
//! dont `parent` désigne la liste d'un autre, puis écrit chez l'autre. Une
//! ligne de l'utilisateur ne prouve rien par une colonne que n'importe qui
//! peut remplir.
//!
//! **Colonne identifiante** : une colonne autre que `id` qui a un domaine
//! (`references T(id)`), ou une colonne de compte (`id` de défaut
//! `session.user_id`, domaine `auth_user`). La clé `id` d'une table est
//! toujours de confiance : Lingot l'attribue.
//!
//! **Colonne de confiance.** La colonne `M.c`, de domaine `D`, est de
//! confiance si **chaque** écriture de `M.c` dans l'application (`insert ...
//! values`, `insert ... select` y compris sous `json_each`, `update ... set`,
//! `set` d'une mise à jour sur conflit ; un `insert` écrit toutes les
//! colonnes, défauts compris) met une valeur *sûre pour `D`* :
//!
//! - `null` ;
//! - `:x` d'un `let x = insert into D ... returning id` de la même action
//!   (`auth_signup` pour `auth_user`) ;
//! - un `:p` que la règle de l'action contrôle pour `D` (au sens de
//!   `writes.rs`, avec les colonnes de confiance du moment) ;
//! - `session.user_id`, si `D` est `auth_user` ;
//! - une colonne `x.c` d'une ligne que l'utilisateur atteint dans la requête
//!   de l'instruction (`writes::reach`), `c` étant `id` ou une colonne de
//!   confiance ; dans un `update` ou un `do update`, une colonne de confiance
//!   (ou `id`) de la ligne écrite elle-même ; `excluded.c`, la valeur
//!   proposée ;
//! - `coalesce` ou `case` dont chaque valeur est sûre ;
//!
//! ou bien l'action est `operator` (`lingot import` aussi : il ne passe par
//! aucune action). **Colonne de compte** (`D = auth_user`) : une autre valeur
//! (`:other`) est admise si l'instruction est *ancrée* : dans un `insert`
//! (ou la clé d'un `do update`), une autre colonne identifiante de la même
//! ligne, de domaine autre qu'`auth_user`, reçoit une valeur sûre non nulle
//! (le propriétaire du carnet ajoute un membre : `insert into members
//! (notebook_id, user_id) values (:nb, :other)`, `:nb` contrôlé) ; dans un
//! `update`, la ligne écrite est désignée par `colonne = :p` sur une colonne
//! de domaine autre qu'`auth_user`, `:p` contrôlé ou créé, ou liée par un
//! `exists` (B).
//!
//! Une écriture faite dans une action qui porte `unscoped (M)` n'est jamais
//! sûre : l'auteur a renoncé au contrôle de `M`.
//!
//! **Point fixe.** « Sûre » dépend des colonnes de confiance (une règle
//! contrôle `:p` à travers elles). On calcule le **plus petit** point fixe :
//! d'abord aucune colonne de confiance, puis on ajoute à chaque tour celles
//! dont toutes les écritures sont sûres avec les colonnes du tour
//! précédent, jusqu'à stabilité. Une colonne ne se justifie pas par
//! elle-même : `lists.parent` écrit avec un `:p` que la règle ne contrôle
//! qu'à travers `lists.parent` reste hors de confiance. Le plus grand point
//! fixe l'aurait admise (raisonnement par récurrence sur l'historique de la
//! base, juste tant que tout passe par les actions) ; le plus petit est plus
//! strict et garde les applications de référence compilables.
//!
//! **Emploi** (`writes.rs`, `ingest.rs`). Dans la règle (bras `exists`), dans
//! (B) et pour le lien d'une ingestion ou d'un upsert par un `exists` : une
//! égalité `colonne = :p`, `colonne = session.user_id` ou une corrélation
//! ne compte que si la colonne du côté de l'utilisateur est de confiance.
//! (A), `colonne = session.user_id` sur la ligne écrite elle-même, reste
//! admise sans condition : on n'y affirme rien d'une autre ligne.

use crate::ir::*;
use crate::writes::{created, domain, policy_controls, reach, tied_steps, top_eqs};
use lingot_store::schema::{DefaultKind, TABLE_AUTH_USER};
use lingot_syntax::Span;
use std::cell::RefCell;

/// Les colonnes de confiance d'une application.
pub struct Trust {
    /// `ok[t][c]` : la colonne `c` de la table `t` est de confiance (vrai
    /// pour toute colonne qui n'est pas identifiante).
    ok: Vec<Vec<bool>>,
    /// Pour une colonne écartée, l'écriture qui l'écarte, et comment la
    /// contrôler.
    blame: Vec<((usize, usize), String, String)>,
    /// Colonnes consultées et trouvées hors de confiance, pour nommer la
    /// cause d'un refus.
    missed: RefCell<Vec<(usize, usize)>>,
}

/// Une action compilée et la position de chacune de ses écritures.
pub struct Site<'a> {
    pub action: &'a Action,
    pub spans: Vec<Span>,
}

/// Domaine d'une colonne identifiante : celui de sa référence, ou
/// `auth_user` pour une colonne `id` remplie par `default session.user_id`.
fn id_domain(schema: &Schema, table: usize, col: usize) -> Option<usize> {
    if col == 0 {
        return None;
    }
    let c = &schema.tables[table].cols[col];
    domain(schema, table, col)
        .or((c.ty == ColType::Id && c.default == DefaultKind::SessionUser).then_some(TABLE_AUTH_USER))
}

impl Trust {
    fn with(schema: &Schema, value: bool) -> Trust {
        Trust {
            ok: schema
                .tables
                .iter()
                .enumerate()
                .map(|(t, tb)| {
                    (0..tb.cols.len())
                        .map(|c| value || id_domain(schema, t, c).is_none())
                        .collect()
                })
                .collect(),
            blame: Vec::new(),
            missed: RefCell::new(Vec::new()),
        }
    }

    /// Toutes les colonnes de confiance : pour savoir si un refus tient aux
    /// colonnes écartées.
    pub fn all(schema: &Schema) -> Trust {
        Trust::with(schema, true)
    }

    /// La colonne est-elle de confiance ? `id` l'est toujours.
    pub fn trusted(&self, table: usize, col: usize) -> bool {
        let ok = self.ok.get(table).and_then(|t| t.get(col)).copied().unwrap_or(true);
        if !ok {
            self.missed.borrow_mut().push((table, col));
        }
        ok
    }

    /// L'écriture qui écarte la colonne, lisible.
    pub fn why(&self, table: usize, col: usize) -> Option<&str> {
        self.blame.iter().find(|b| b.0 == (table, col)).map(|b| b.1.as_str())
    }

    /// Ce qu'un refus doit aux colonnes écartées `culprits` : la suite du
    /// message (les colonnes et l'écriture qui écarte chacune) et le début de
    /// la correction (contrôler ces écritures). `None` sans coupable.
    pub fn note(&self, schema: &Schema, culprits: &[(usize, usize)]) -> Option<(String, String)> {
        if culprits.is_empty() {
            return None;
        }
        let name = |&(t, c): &(usize, usize)| format!("`{}.{}`", schema.tables[t].name, schema.tables[t].cols[c].name);
        let cols: Vec<String> = culprits.iter().map(name).collect();
        let whys: Vec<String> = culprits
            .iter()
            .filter_map(|k| self.blame.iter().find(|b| b.0 == *k).map(|b| b.1.clone()))
            .collect();
        let fixes: Vec<String> = culprits
            .iter()
            .filter_map(|k| self.blame.iter().find(|b| b.0 == *k).map(|b| b.2.clone()))
            .collect();
        Some((
            format!(
                "; the row is tied to the user only through {}, which any user may write freely, so it proves nothing: {}",
                cols.join(", "),
                whys.join("; ")
            ),
            format!(
                "control every write of {} ({}): the policy then holds as written; or ",
                cols.join(", "),
                fixes.join("; ")
            ),
        ))
    }

    /// Colonnes hors de confiance dont dépend l'échec de `pass` : celles qui,
    /// rendues de confiance une à une, le feraient réussir ; toutes celles
    /// consultées si aucune ne suffit seule mais que toutes ensemble
    /// suffisent ; rien si le refus ne tient pas aux colonnes.
    pub fn culprits(&self, schema: &Schema, pass: impl Fn(&Trust) -> bool) -> Vec<(usize, usize)> {
        self.missed.borrow_mut().clear();
        if pass(self) {
            return Vec::new();
        }
        let mut seen: Vec<(usize, usize)> = self.missed.borrow().clone();
        seen.sort_unstable();
        seen.dedup();
        if seen.is_empty() || !pass(&Trust::all(schema)) {
            return Vec::new();
        }
        let single: Vec<(usize, usize)> = seen
            .iter()
            .copied()
            .filter(|&(t, c)| {
                let mut one = Trust::with(schema, false);
                one.ok = self.ok.clone();
                one.ok[t][c] = true;
                pass(&one)
            })
            .collect();
        if single.is_empty() { seen } else { single }
    }

    /// Les colonnes identifiantes, pour `lingot access`.
    pub fn columns(&self, schema: &Schema) -> Vec<AuthorityCol> {
        let mut out = Vec::new();
        for (t, tb) in schema.tables.iter().enumerate() {
            if t == TABLE_AUTH_USER {
                continue;
            }
            for (c, col) in tb.cols.iter().enumerate() {
                if id_domain(schema, t, c).is_none() {
                    continue;
                }
                out.push(AuthorityCol {
                    table: tb.name.clone(),
                    column: col.name.clone(),
                    trusted: self.ok[t][c],
                    why: self.why(t, c).map(str::to_string),
                });
            }
        }
        out
    }
}

/// Valeur écrite dans une colonne.
#[derive(Clone, Copy)]
enum Val<'a> {
    E(&'a CExpr),
    Session,
    Clock,
}

impl<'a> Val<'a> {
    fn of(v: &'a InsertValue, q: Option<&'a Query>) -> Val<'a> {
        match v {
            InsertValue::Expr(e) => Val::E(e),
            InsertValue::SessionUser => Val::Session,
            InsertValue::Now | InsertValue::Today => Val::Clock,
            InsertValue::FromSelect(i) => match q.and_then(|q| q.project.get(*i)) {
                Some(e) => Val::E(e),
                None => Val::Clock,
            },
        }
    }

    fn is_null(&self) -> bool {
        matches!(self, Val::E(CExpr::Const(lingot_store::Value::Null)))
    }
}

/// Ce qu'on sait de l'instruction qui écrit.
struct Ctx<'a> {
    schema: &'a Schema,
    trust: &'a Trust,
    policy: &'a Policy,
    created: &'a [(usize, usize)],
    table: usize,
    query: Option<&'a Query>,
    /// Étapes de `query` que l'utilisateur atteint.
    reached: Vec<usize>,
    /// Emplacement de la ligne écrite (`update`, ligne présente d'un `do
    /// update`).
    cur: Option<usize>,
    /// Emplacement de `excluded` et valeurs proposées, colonne par colonne.
    excluded: Option<usize>,
    inserted: Vec<Val<'a>>,
}

impl Ctx<'_> {
    fn safe(&self, v: Val, d: usize) -> bool {
        match v {
            Val::Session => d == TABLE_AUTH_USER,
            Val::Clock => false,
            Val::E(e) => self.safe_expr(e, d),
        }
    }

    fn safe_expr(&self, e: &CExpr, d: usize) -> bool {
        match e {
            CExpr::Const(lingot_store::Value::Null) => true,
            CExpr::SessionUser => d == TABLE_AUTH_USER,
            CExpr::Param(p) => {
                self.created.contains(&(*p, d))
                    || policy_controls(self.schema, self.policy, *p, self.trust)
                        .iter()
                        .any(|c| c.domain == d)
            }
            CExpr::Coalesce(a, b) => self.safe_expr(a, d) && self.safe_expr(b, d),
            CExpr::Case(arms, other) => arms.iter().all(|(_, v)| self.safe_expr(v, d)) && self.safe_expr(other, d),
            CExpr::Col { slot, col } => {
                if Some(*slot) == self.excluded {
                    return match self.inserted.get(*col) {
                        Some(Val::E(x)) if !matches!(x, CExpr::Col { slot, .. } if Some(*slot) == self.excluded) => {
                            self.safe_expr(x, d)
                        }
                        Some(v @ Val::Session) => self.safe(*v, d),
                        _ => false,
                    };
                }
                if Some(*slot) == self.cur {
                    return *col == 0 || self.trust.trusted(self.table, *col);
                }
                let Some(step) = self.query.and_then(|q| q.steps.iter().find(|s| s.slot == *slot)) else {
                    return false;
                };
                self.reached.contains(slot) && (*col == 0 || self.trust.trusted(step.table, *col))
            }
            _ => false,
        }
    }

    /// Une autre colonne identifiante de la ligne, de domaine autre
    /// qu'`auth_user`, reçoit une valeur sûre et non nulle.
    fn anchored_insert(&self, cols: &[usize]) -> bool {
        cols.iter().any(|&c| {
            let v = self.inserted[c];
            id_domain(self.schema, self.table, c)
                .is_some_and(|d| d != TABLE_AUTH_USER && !v.is_null() && self.safe(v, d))
        })
    }

    /// La ligne d'un `update` est désignée par `colonne = :p`, colonne de
    /// domaine autre qu'`auth_user`, `:p` contrôlé ou créé ; ou liée par un
    /// `exists` (B).
    fn anchored_update(&self, q: &Query) -> bool {
        let slot = q.steps[0].slot;
        let eqs = top_eqs(q);
        // Par un `exists` seulement : `compte = session.user_id` sur la ligne
        // écrite elle-même ne dit rien de la référence (un membre qui cède
        // sa place à un autre compte).
        let by_exists: Vec<_> = top_eqs(q)
            .into_iter()
            .filter(|e| !(e.slot == slot && crate::writes::is_session_eq(self.schema, e)))
            .collect();
        if tied_steps(self.schema, q, &by_exists, self.trust, false).contains(&slot) {
            return true;
        }
        eqs.iter().any(|e| {
            e.slot == slot
                && matches!(e.rhs, CExpr::Param(_))
                && id_domain(self.schema, e.table, e.col)
                    .or((e.col == 0).then_some(e.table))
                    .is_some_and(|d| d != TABLE_AUTH_USER && self.safe_expr(e.rhs, d))
        })
    }
}

/// Ce qu'écrit une instruction : table, requête, valeurs insérées (une par
/// colonne), mise à jour sur conflit, colonnes d'un `update`.
type Parts<'a> = (
    usize,
    Option<&'a Query>,
    Option<Vec<Val<'a>>>,
    Option<&'a Upsert>,
    &'a [(usize, CExpr)],
);

/// Une écriture qui n'est pas sûre : (table, colonne, numéro de l'écriture
/// dans l'action, valeur, sous `unscoped`).
struct Unsafe<'a> {
    table: usize,
    col: usize,
    nth: usize,
    value: Option<&'a CExpr>,
    unscoped: bool,
}

/// Écritures de l'action qui ne sont pas sûres avec les colonnes de
/// confiance `trust`.
fn unsafe_writes<'a>(schema: &Schema, act: &'a Action, trust: &Trust) -> Vec<Unsafe<'a>> {
    let mut out = Vec::new();
    if act.policy == Policy::Operator {
        return out;
    }
    let made = created(&act.stmts);
    let mut nth = 0;
    for st in &act.stmts {
        let (table, query, values, upsert, sets): Parts = match st {
            CStmt::InsertValues {
                table, values, upsert, ..
            } => (
                *table,
                None,
                Some(values.iter().map(|v| Val::of(v, None)).collect()),
                upsert.as_deref(),
                &[],
            ),
            CStmt::InsertSelect {
                table,
                defaults,
                query,
                upsert,
                ..
            } => (
                *table,
                Some(query),
                Some(defaults.iter().map(|v| Val::of(v, Some(query))).collect()),
                upsert.as_deref(),
                &[],
            ),
            CStmt::Update { table, query, sets, .. } => (*table, Some(query), None, None, sets.as_slice()),
            CStmt::Delete { .. } => {
                nth += 1;
                continue;
            }
            _ => continue,
        };
        let k = nth;
        nth += 1;
        let ncols = schema.tables[table].cols.len();
        let idcols: Vec<usize> = (1..ncols).filter(|c| id_domain(schema, table, *c).is_some()).collect();
        // Une ligne écrite sous la dérogation `unscoped (M)` n'est pas
        // contrôlée : ce qu'on y écrit n'est jamais sûr. Seuls `update` et
        // `do update` en relèvent (un `insert` crée sa ligne et n'est pas
        // soumis à E0305) ; on suppose la dérogation employée, comme le
        // rapport de `lingot access`.
        if act.unscoped.contains(&table) && (values.is_none() || upsert.is_some()) {
            let written: Vec<usize> = match &values {
                Some(_) => upsert.iter().flat_map(|u| u.sets.iter().map(|s| s.0)).collect(),
                None => sets.iter().map(|s| s.0).collect(),
            };
            let written = written.into_iter().filter(|c| idcols.contains(c));
            for col in written {
                out.push(Unsafe {
                    table,
                    col,
                    nth: k,
                    value: None,
                    unscoped: true,
                });
            }
            if values.is_none() {
                continue;
            }
        }
        let reached = query
            .map(|q| {
                let eqs = top_eqs(q);
                // Une étape que la règle contrôle (`t.id = :task_id`, ou une
                // clé étrangère égale à un paramètre contrôlé) est atteinte,
                // comme une ligne de l'utilisateur.
                let seeds: Vec<usize> = eqs
                    .iter()
                    .filter(|e| {
                        let d = if e.col == 0 {
                            Some(e.table)
                        } else {
                            domain(schema, e.table, e.col)
                        };
                        matches!(e.rhs, CExpr::Param(_))
                            && d.is_some_and(|d| {
                                d != TABLE_AUTH_USER
                                    && match e.rhs {
                                        CExpr::Param(p) => {
                                            made.contains(&(*p, d))
                                                || policy_controls(schema, &act.policy, *p, trust)
                                                    .iter()
                                                    .any(|c| c.domain == d)
                                        }
                                        _ => false,
                                    }
                            })
                    })
                    .map(|e| e.slot)
                    .collect();
                reach(schema, q, &eqs, trust, &seeds)
            })
            .unwrap_or_default();
        let mut ctx = Ctx {
            schema,
            trust,
            policy: &act.policy,
            created: &made,
            table,
            query,
            reached,
            cur: None,
            excluded: None,
            inserted: values.clone().unwrap_or_default(),
        };
        let mut judge = |ctx: &Ctx, col: usize, v: Val<'a>, anchored: &dyn Fn(&Ctx) -> bool| {
            let Some(d) = id_domain(schema, table, col) else { return };
            if ctx.safe(v, d) || (d == TABLE_AUTH_USER && anchored(ctx)) {
                return;
            }
            out.push(Unsafe {
                table,
                col,
                nth: k,
                value: match v {
                    Val::E(e) => Some(e),
                    _ => None,
                },
                unscoped: false,
            });
        };
        match (&values, query) {
            (Some(vals), _) => {
                for &col in &idcols {
                    let others: Vec<usize> = idcols.iter().copied().filter(|c| *c != col).collect();
                    judge(&ctx, col, vals[col], &|cx: &Ctx| cx.anchored_insert(&others));
                }
                if let Some(u) = upsert {
                    let key: Vec<usize> = schema.tables[table].indexes[u.index]
                        .cols
                        .iter()
                        .map(|k| k.col)
                        .collect();
                    ctx.cur = Some(u.cur);
                    ctx.excluded = Some(u.excluded);
                    for (col, e) in &u.sets {
                        let others: Vec<usize> = key.iter().copied().filter(|c| c != col).collect();
                        judge(&ctx, *col, Val::E(e), &|cx: &Ctx| cx.anchored_insert(&others));
                    }
                }
            }
            (None, Some(q)) => {
                ctx.cur = Some(q.steps[0].slot);
                for (col, e) in sets {
                    judge(&ctx, *col, Val::E(e), &|cx: &Ctx| cx.anchored_update(q));
                }
            }
            (None, None) => {}
        }
    }
    out
}

/// Calcule les colonnes de confiance de l'application (plus petit point
/// fixe), et pour chaque colonne écartée l'écriture qui l'écarte.
pub fn compute(schema: &Schema, sites: &[Site], files: &[String]) -> Trust {
    let mut trust = Trust::with(schema, true);
    loop {
        let mut next = trust.ok.clone();
        for s in sites {
            for u in unsafe_writes(schema, s.action, &trust) {
                next[u.table][u.col] = false;
            }
        }
        // On ne fait que retirer : la suite décroît et s'arrête.
        if next == trust.ok {
            break;
        }
        trust.ok = next;
    }
    let mut blame: Vec<((usize, usize), String, String)> = Vec::new();
    for s in sites {
        let act = s.action;
        let names: Vec<&str> = act.params.iter().chain(&act.lets).map(|p| p.name.as_str()).collect();
        for u in unsafe_writes(schema, act, &trust) {
            if blame.iter().any(|b| b.0 == (u.table, u.col)) {
                continue;
            }
            let at = s
                .spans
                .get(u.nth)
                .map(|sp| {
                    let f = files.get(sp.file as usize).map_or("?", |f| f.as_str());
                    format!(" ({f}:{})", sp.line)
                })
                .unwrap_or_default();
            let tn = &schema.tables[u.table].name;
            let cn = &schema.tables[u.table].cols[u.col].name;
            let d = id_domain(schema, u.table, u.col).unwrap_or(u.table);
            let dn = &schema.tables[d].name;
            let an = &act.name;
            let (text, fix) = if u.unscoped {
                (
                    format!(
                        "action `{an}`{at} writes `{tn}.{cn}` under `unscoped ({tn})`: its author answers for that write, Lingot does not"
                    ),
                    format!("in action `{an}`, do not write `{tn}.{cn}` in a statement that `unscoped ({tn})` exempts"),
                )
            } else {
                let p = match u.value {
                    Some(CExpr::Param(p)) => names.get(*p).copied(),
                    _ => None,
                };
                let v = match (p, u.value) {
                    (Some(p), _) => format!("`:{p}`"),
                    (None, Some(CExpr::Col { .. })) => "a value read by the statement".to_string(),
                    (None, Some(_)) => "a computed value".to_string(),
                    (None, None) => "a default".to_string(),
                };
                let example = match (p, d == TABLE_AUTH_USER, crate::writes::owner_col(schema, d)) {
                    (Some(p), true, _) => format!(
                        "`policy {an}: :{p} = session.user_id;`, or write `session.user_id`; another account is written only next to a reference the policy controls (the owner of a list adds a member)"
                    ),
                    (Some(p), false, Some(o)) => format!(
                        "for example `policy {an}: exists (select 1 from {dn} x where x.id = :{p} and x.{o} = session.user_id);`"
                    ),
                    (Some(p), false, None) => format!(
                        "for example `policy {an}: exists (...)` comparing `:{p}` to a trusted column of a row of the user"
                    ),
                    (None, _, _) => format!(
                        "write a parameter the policy controls for `{dn}`, the `id` of a row the action creates, or a column of a row of the user"
                    ),
                };
                (
                    format!(
                        "action `{an}`{at} writes {v} into `{tn}.{cn}`, a value its policy `{}` does not control for `{dn}`",
                        act.policy_text
                    ),
                    format!("in action `{an}`, check the value written into `{tn}.{cn}`: {example}"),
                )
            };
            blame.push(((u.table, u.col), text, fix));
        }
    }
    trust.blame = blame;
    trust
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn val_null_is_recognised() {
        let e = CExpr::Const(lingot_store::Value::Null);
        assert!(Val::E(&e).is_null());
        assert!(!Val::Session.is_null());
    }
}

//! Jeton = capacité (13 décembre 2026, après le banc n° 3) : une écriture
//! dont la ligne est désignée par un jeton secret, à usage unique, est
//! couverte sans `unscoped`. C'est la forme (T) d'E0305 ; `writes.rs` énonce
//! les autres.
//!
//! **Le cas.** Un praticien invite un client : `invite` tire un jeton, le
//! range sur le dossier et le remet (un lien). L'invité, sans compte,
//! s'inscrit avec le jeton et le dossier lui est rattaché. Rien ne relie
//! l'invité à la ligne, sinon le jeton : aucune des formes (A) à (G) ne
//! couvre son écriture.
//!
//! **La forme.** `update T set ..., K = null where K = :p and E > now()`
//! (ou `delete from T where K = :p and E > now()`) est couverte quand :
//!
//! 1. *Désignation.* `K = :p` est une égalité de premier niveau du `where`,
//!    sur la ligne écrite ; `:p` est un paramètre `text` déclaré de l'action
//!    (ni variable `let`, ni calcul).
//! 2. *Une valeur, une ligne.* `K` est une colonne `text` sans défaut, sans
//!    `references`, `unique` à elle seule ; `T` n'est ni `auth_user` ni un
//!    historique.
//! 3. *Source.* Chaque écriture de `K` dans l'application y met `null`, ou
//!    la variable d'un `let t = random_token();` de la même action (256 bits
//!    d'aléa) : jamais un paramètre, un `random_code`, une autre colonne, un
//!    calcul, ni un `insert ... select` ou un `do update`. L'opérateur appelé
//!    par son jeton, et `lingot import`, écrivent ce qu'ils veulent.
//! 4. *Émission contrôlée.* L'écriture qui pose un jeton est elle-même
//!    couverte par une forme ordinaire (A à G) et son action ne porte pas
//!    `unscoped (T)` ; elle n'est ni `in batches` ni lancée par le code.
//! 5. *Le jeton ne se copie pas.* Dans l'action qui le tire, la variable ne
//!    sert qu'à remplir `K`, dans `return` et en argument de `perform` (le
//!    remettre à qui de droit).
//! 6. *Le jeton ne se lit pas.* Aucune vue, règle ou action ne lit `K` (ni
//!    la copie de `K` dans l'historique de `T`), sauf par `K = :paramètre
//!    déclaré` et `K is [not] null` : ni projection, ni tri, ni `like`, ni
//!    comparaison d'ordre, ni recherche, ni `returning`, ni jointure. Le
//!    jeton ne sort que par l'action qui le tire.
//! 7. *Usage unique.* L'écriture couverte efface le jeton dans la même
//!    instruction : `K = null` dans son `set`, ou c'est un `delete`. Elle
//!    n'est pas `in batches`.
//! 8. *Échéance.* Son `where` porte au premier niveau `E > now()` (ou `>=`;
//!    `E` `timestamp` de la ligne écrite ; ou une `date` et `today()`), et
//!    chaque écriture qui pose un jeton écrit aussi `E`.
//!
//! **Pourquoi c'est sûr.** Par 3 et 6, la valeur de `K` n'est connue que de
//! l'exécution qui l'a tirée, et de ceux à qui elle l'a remise (5) ; par 4,
//! cette exécution contrôlait la ligne. Qui présente le jeton tient donc sa
//! permission de quelqu'un qui pouvait écrire la ligne, pour ce que l'action
//! écrit, une fois (7), avant l'échéance (8). Deviner 256 bits n'est pas une
//! voie. La règle de l'action est toujours jugée à l'exécution.
//!
//! En cas de doute, plus strict : une forme non prouvée garde `unscoped`.
//! `auth_set_password` par un jeton de réinitialisation n'est pas couvert.

use crate::authority::{Launch, Site, SuiteArg, Trust};
use crate::compile::{any_child, any_expr_all, any_query_all, visit_expr_ref, visit_own_exprs};
use crate::ir::*;
use crate::writes;
use lingot_store::Value;
use lingot_store::schema::{DefaultKind, TABLE_AUTH_USER, history_base, history_name};

/// Une colonne candidate et ce que vaut sa preuve.
struct TokenCol {
    table: usize,
    col: usize,
    /// La première condition qui manque : (pourquoi, correction).
    flaw: Option<(String, String)>,
    /// Chaque écriture qui pose un jeton : (action, colonnes qu'elle écrit
    /// non nulles dans la même instruction).
    emits: Vec<(String, Vec<usize>)>,
}

/// Les colonnes de jeton de l'application, jugées une fois.
#[derive(Default)]
pub struct Tokens {
    cols: Vec<TokenCol>,
    /// Seconde passe : les index sont figés, l'échéance prise par un accès
    /// à l'index se lit dans cet index.
    frozen: bool,
}

/// Ce que la forme (T) dit d'une écriture.
pub enum Verdict {
    /// L'écriture ne désigne pas sa ligne par un jeton.
    None,
    /// La ligne est trouvée par un jeton dans un `let ... = select` puis
    /// écrite par `id = :x` : la forme prouvée s'écrit autrement.
    Hint(String),
    /// La ligne est désignée par un jeton, mais la preuve ne tient pas.
    Refused { why: String, fix: String },
    /// Couverte. `label` : ce que `lingot access` en dit.
    Covered { label: String },
}

fn is_null(e: &CExpr) -> bool {
    matches!(e, CExpr::Const(Value::Null))
}

/// La variable d'un `let t = random_token();` de l'action.
fn token_let(act: &Action, e: &CExpr) -> Option<usize> {
    let CExpr::Param(p) = e else { return None };
    act.stmts
        .iter()
        .any(|st| matches!(st, CStmt::LetToken { param } if param == p))
        .then_some(*p)
}

fn uses(e: &CExpr, p: usize) -> bool {
    any_expr_all(e, &|x| matches!(x, CExpr::Param(q) if *q == p))
}

fn query_uses(q: &Query, p: usize) -> bool {
    any_query_all(q, &|x| matches!(x, CExpr::Param(q) if *q == p))
}

/// L'égalité `K = :p` qui désigne la ligne écrite par `q` : (colonne,
/// paramètre). `K` est un `text` sans `references`, `:p` un paramètre `text`
/// déclaré.
fn designation(schema: &Schema, act: &Action, table: usize, q: &Query) -> Option<(usize, usize)> {
    let slot = q.steps.first()?.slot;
    writes::top_eqs(q).iter().find_map(|e| {
        let CExpr::Param(p) = e.rhs else { return None };
        let c = schema.tables[table].cols.get(e.col)?;
        (e.slot == slot
            && e.table == table
            && e.col != 0
            && c.ty == ColType::Text
            && c.references.is_none()
            && act.params.get(*p).is_some_and(|d| d.ty == ColType::Text))
        .then_some((e.col, *p))
    })
}

/// Les requêtes et expressions d'une unité, pour la lecture du jeton.
struct Unit<'a> {
    by: String,
    nparams: usize,
    queries: Vec<&'a Query>,
    exprs: Vec<&'a CExpr>,
    /// Emplacements liés hors d'une requête (`do update`) : (emplacement,
    /// table).
    slots: Vec<(usize, usize)>,
    /// `returning <colonne>` d'un `insert` : (table, colonne).
    returning: Vec<(usize, usize)>,
}

fn view_unit(v: &View) -> Unit<'_> {
    let mut u = Unit {
        by: format!("view `{}`", v.name),
        nparams: v.params.len(),
        queries: vec![&v.query],
        exprs: v.checks.iter().map(|c| &c.cond).collect(),
        slots: Vec::new(),
        returning: Vec::new(),
    };
    if let Policy::Expr(e) = &v.policy {
        u.exprs.push(e);
    }
    // Les tris offerts au lecteur (`sort by`) : autant de requêtes.
    u.queries.extend(v.sorts.iter().map(|s| &s.1.query));
    u
}

fn action_unit(act: &Action) -> Unit<'_> {
    let mut u = Unit {
        by: format!("action `{}`", act.name),
        nparams: act.params.len(),
        queries: Vec::new(),
        exprs: Vec::new(),
        slots: Vec::new(),
        returning: Vec::new(),
    };
    if let Policy::Expr(e) = &act.policy {
        u.exprs.push(e);
    }
    let upsert = |u: &mut Unit<'_>, table: usize, up: &'_ Option<Box<Upsert>>| {
        if let Some(up) = up {
            u.slots.push((up.cur, table));
            u.slots.push((up.excluded, table));
        }
    };
    for st in &act.stmts {
        match st {
            CStmt::Check { cond, .. } => u.exprs.push(cond),
            CStmt::InsertValues {
                table,
                values,
                upsert: up,
                let_param,
                ..
            } => {
                for v in values {
                    if let InsertValue::Expr(e) = v {
                        u.exprs.push(e);
                    }
                }
                if let Some((_, col)) = let_param {
                    u.returning.push((*table, *col));
                }
                upsert(&mut u, *table, up);
                if let Some(up) = up {
                    u.exprs.extend(up.sets.iter().map(|s| &s.1).chain(&up.cond));
                }
            }
            CStmt::LetSelect { query, .. } => u.queries.push(query),
            CStmt::InsertSelect {
                table,
                defaults,
                query,
                upsert: up,
                ..
            } => {
                u.queries.push(query);
                for v in defaults {
                    if let InsertValue::Expr(e) = v {
                        u.exprs.push(e);
                    }
                }
                upsert(&mut u, *table, up);
                if let Some(up) = up {
                    u.exprs.extend(up.sets.iter().map(|s| &s.1).chain(&up.cond));
                }
            }
            CStmt::Update { query, sets, .. } => {
                u.queries.push(query);
                u.exprs.extend(sets.iter().map(|s| &s.1));
            }
            CStmt::Delete { query, .. } => u.queries.push(query),
            CStmt::Return { items } => u.exprs.extend(items.iter().map(|i| &i.1)),
            CStmt::Let { expr, .. } => u.exprs.push(expr),
            CStmt::LetExtern { args, .. } | CStmt::Perform { args, .. } => u.exprs.extend(args),
            CStmt::SetPassword { user } => u.exprs.push(user),
            CStmt::RevokeTokens { user, label } => u.exprs.extend([user, label]),
            CStmt::LetToken { .. } | CStmt::LetCode { .. } | CStmt::Signup { .. } | CStmt::Login { .. } => {}
        }
    }
    u
}

/// Lecture de la colonne de jeton dans une unité.
struct Leak<'a> {
    schema: &'a Schema,
    /// La colonne, et sa copie dans l'historique de la table.
    tok: Vec<(usize, usize)>,
    nparams: usize,
    slots: Vec<(usize, usize)>,
    /// Index figés (seconde passe) : les accès se jugent par leur index.
    frozen: bool,
}

/// Les sous-requêtes d'une expression, à toute profondeur de l'expression
/// (pas des requêtes : l'appelant y descend).
fn subqueries<'q>(e: &'q CExpr, out: &mut Vec<&'q Query>) {
    visit_expr_ref(e, &mut |x| {
        if let CExpr::Exists { query, .. } | CExpr::Array(query) | CExpr::Scalar(query) = x {
            out.push(query);
        }
    });
}

fn collect_slots(q: &Query, out: &mut Vec<(usize, usize)>) {
    for s in &q.steps {
        out.push((s.slot, s.table));
    }
    let mut subs = Vec::new();
    visit_own_exprs(q, &mut |e| subqueries(e, &mut subs));
    for s in subs {
        collect_slots(s, out);
    }
}

impl Leak<'_> {
    fn is_tok(&self, e: &CExpr) -> bool {
        let CExpr::Col { slot, col } = e else { return false };
        match self.slots.iter().find(|s| s.0 == *slot) {
            Some((_, table)) => self.tok.contains(&(*table, *col)),
            // Emplacement inconnu : dans le doute, une lecture.
            None => true,
        }
    }

    fn declared(&self, e: &CExpr) -> bool {
        matches!(e, CExpr::Param(p) if *p < self.nparams)
    }

    /// `e` lit-elle le jeton autrement que par `K = :p` et `K is [not] null` ?
    fn expr(&self, e: &CExpr) -> bool {
        match e {
            CExpr::Cmp(CmpOp::Eq, a, b)
                if (self.is_tok(a) && self.declared(b)) || (self.is_tok(b) && self.declared(a)) =>
            {
                false
            }
            CExpr::IsNull(a, _) if self.is_tok(a) => false,
            CExpr::Col { .. } => self.is_tok(e),
            other => any_child(other, &|x| self.expr(x), &|q| self.query(q)),
        }
    }

    fn query(&self, q: &Query) -> bool {
        for s in &q.steps {
            let tb = &self.schema.tables[s.table];
            let tok = |c: usize| self.tok.contains(&(s.table, c));
            match &s.access {
                Access::Point { .. } | Access::Scan => {}
                Access::Range { index, eq, eq_cols, .. } => {
                    // Une égalité d'index sur le jeton : avec un paramètre
                    // déclaré seulement.
                    if eq.iter().zip(eq_cols).any(|(rhs, c)| tok(*c) && !self.declared(rhs)) {
                        return true;
                    }
                    // L'index du jeton parcouru hors de son égalité : un
                    // ordre, une borne ou un préfixe sur le jeton.
                    if self.frozen
                        && tb
                            .indexes
                            .get(*index)
                            .is_none_or(|ix| ix.cols.iter().enumerate().any(|(j, k)| tok(k.col) && j >= eq.len()))
                    {
                        return true;
                    }
                }
                Access::Search {
                    search, eq, eq_cols, ..
                } => {
                    if eq.iter().zip(eq_cols).any(|(rhs, c)| tok(*c) && !self.declared(rhs)) {
                        return true;
                    }
                    if self.frozen
                        && tb
                            .searches
                            .get(*search)
                            .is_none_or(|sd| sd.cols.iter().any(|c| tok(*c)))
                    {
                        return true;
                    }
                }
            }
        }
        let mut leak = false;
        visit_own_exprs(q, &mut |e| leak |= self.expr(e));
        leak
    }
}

/// La première unité qui lit le jeton `(table, col)`.
fn reader(schema: &Schema, units: &[Unit], table: usize, col: usize, frozen: bool) -> Option<String> {
    let mut tok = vec![(table, col)];
    let name = &schema.tables[table].cols[col].name;
    if let Some(h) = schema.table(&history_name(&schema.tables[table].name))
        && let Some(hc) = schema.tables[h].col(name)
    {
        tok.push((h, hc));
    }
    for u in units {
        if u.returning.contains(&(table, col)) {
            return Some(format!("{} returns it by `returning {name}`", u.by));
        }
        let mut slots = u.slots.clone();
        let mut subs: Vec<&Query> = Vec::new();
        for q in &u.queries {
            collect_slots(q, &mut slots);
        }
        for e in &u.exprs {
            subqueries(e, &mut subs);
        }
        for q in subs {
            collect_slots(q, &mut slots);
        }
        let leak = Leak {
            schema,
            tok: tok.clone(),
            nparams: u.nparams,
            slots,
            frozen,
        };
        if u.queries.iter().any(|q| leak.query(q)) || u.exprs.iter().any(|e| leak.expr(e)) {
            return Some(format!("{} reads it", u.by));
        }
    }
    None
}

/// Juge chaque colonne par laquelle une écriture de l'application désigne
/// sa ligne (`designation`). `frozen` : seconde passe, index figés.
pub fn compute(schema: &Schema, views: &[&View], sites: &[Site], trust: &Trust, frozen: bool) -> Tokens {
    let mut cols: Vec<(usize, usize)> = Vec::new();
    for s in sites.iter().filter(|s| s.action.policy != Policy::Operator) {
        for st in &s.action.stmts {
            let (CStmt::Update { table, query, .. } | CStmt::Delete { table, query, .. }) = st else {
                continue;
            };
            if let Some((c, _)) = designation(schema, s.action, *table, query)
                && !cols.contains(&(*table, c))
            {
                cols.push((*table, c));
            }
        }
    }
    if cols.is_empty() {
        return Tokens::default();
    }
    let units: Vec<Unit> = views
        .iter()
        .map(|v| view_unit(v))
        .chain(sites.iter().map(|s| action_unit(s.action)))
        .collect();
    Tokens {
        frozen,
        cols: cols
            .into_iter()
            .map(|(table, col)| {
                let mut emits = Vec::new();
                let flaw = prove(schema, &units, sites, trust, frozen, table, col, &mut emits);
                TokenCol {
                    table,
                    col,
                    flaw,
                    emits,
                }
            })
            .collect(),
    }
}

/// La première condition (2 à 6) qui manque à la colonne, sinon `None`.
#[allow(clippy::too_many_arguments)]
fn prove(
    schema: &Schema,
    units: &[Unit],
    sites: &[Site],
    trust: &Trust,
    frozen: bool,
    table: usize,
    col: usize,
    emits: &mut Vec<(String, Vec<usize>)>,
) -> Option<(String, String)> {
    let tb = &schema.tables[table];
    let (tn, kn) = (&tb.name, &tb.cols[col].name);
    let k = format!("`{tn}.{kn}`");
    // 2. Une valeur, une ligne.
    if table == TABLE_AUTH_USER || history_base(tn).is_some() {
        return Some((
            format!("{k} is not a column of a table of the application"),
            String::new(),
        ));
    }
    if tb.cols[col].default != DefaultKind::None {
        return Some((
            format!("{k} has a default value: a row would be born with a known token"),
            format!("remove the `default` of `{kn}`"),
        ));
    }
    if !tb
        .indexes
        .iter()
        .any(|ix| ix.unique && ix.cols.len() == 1 && ix.cols[0].col == col)
    {
        return Some((
            format!("{k} is not `unique` by itself: one token could name several rows"),
            format!("declare `unique ({kn})` in `table {tn}`"),
        ));
    }
    // 3, 4, 5. Ce qui écrit la colonne.
    let source = |an: &str, what: &str| {
        Some((
            format!("action `{an}` writes {k} {what}: a token someone chose or can guess opens the row"),
            format!(
                "in `{an}`, write `let t = random_token();` and put `:t` in `{kn}` (or `null`); `random_code`, a parameter, a computed value and a copied column are refused"
            ),
        ))
    };
    for s in sites {
        let act = s.action;
        let an = act.name.as_str();
        // L'opérateur, appelé par son seul jeton, écrit ce qu'il veut.
        if act.policy == Policy::Operator && s.launches.is_empty() {
            continue;
        }
        let exempt = act.unscoped.contains(&table) && !writes::policy_global(schema, &act.policy, trust);
        let created = writes::created(&act.stmts);
        // Une émission : la variable du jeton, les colonnes écrites avec lui.
        // `covered` : l'émission est un `update` qu'une forme ordinaire
        // couvre ; la dérogation n'y est alors qu'une déclaration (rapport
        // n° 67, M1 : la ligne de silence de la note « pair »).
        let mut emit = |p: usize, wrote: Vec<usize>, covered: bool| -> Option<(String, String)> {
            if act.policy == Policy::Operator {
                return Some((
                    format!(
                        "action `{an}`, launched by the code (`schedule`, `then`), issues the token of {k}: nobody controls the row it names"
                    ),
                    format!("issue the token in an action a user calls, whose policy controls the row of `{tn}`"),
                ));
            }
            if exempt && !covered {
                return Some((
                    format!(
                        "action `{an}` issues the token of {k} under `unscoped ({tn})`: whoever may call it gets a token for any row"
                    ),
                    format!(
                        "make the policy of `{an}` control the row it updates, and remove `{tn}` from its `unscoped`"
                    ),
                ));
            }
            // 5. La variable ne sert qu'à remplir la colonne, dans
            // `return` et en argument de `perform`.
            let elsewhere = act.stmts.iter().any(|st| match st {
                CStmt::Check { cond, .. } => uses(cond, p),
                CStmt::InsertValues {
                    table: t,
                    values,
                    upsert,
                    ..
                } => {
                    values
                        .iter()
                        .enumerate()
                        .any(|(c, v)| !(*t == table && c == col) && matches!(v, InsertValue::Expr(e) if uses(e, p)))
                        || upsert
                            .iter()
                            .any(|u| u.sets.iter().map(|s| &s.1).chain(&u.cond).any(|e| uses(e, p)))
                }
                CStmt::LetSelect { query, .. } | CStmt::Delete { query, .. } => query_uses(query, p),
                CStmt::InsertSelect {
                    defaults,
                    query,
                    upsert,
                    ..
                } => {
                    query_uses(query, p)
                        || defaults.iter().any(|v| matches!(v, InsertValue::Expr(e) if uses(e, p)))
                        || upsert
                            .iter()
                            .any(|u| u.sets.iter().map(|s| &s.1).chain(&u.cond).any(|e| uses(e, p)))
                }
                CStmt::Update {
                    table: t, query, sets, ..
                } => query_uses(query, p) || sets.iter().any(|(c, e)| !(*t == table && *c == col) && uses(e, p)),
                CStmt::Let { expr, .. } => uses(expr, p),
                CStmt::LetExtern { args, .. } => args.iter().any(|e| uses(e, p)),
                CStmt::SetPassword { user } => uses(user, p),
                CStmt::RevokeTokens { user, label } => uses(user, p) || uses(label, p),
                CStmt::Return { .. }
                | CStmt::Perform { .. }
                | CStmt::LetToken { .. }
                | CStmt::LetCode { .. }
                | CStmt::Signup { .. }
                | CStmt::Login { .. } => false,
            });
            if elsewhere {
                let t = &act.lets[p - act.params.len()].name;
                return Some((
                    format!(
                        "action `{an}` uses the token `:{t}` of {k} elsewhere than in `{kn}`, `return` and `perform`: a copy could be read"
                    ),
                    format!("in `{an}`, keep `:{t}` for `{kn}`, `return :{t} as ...` and the arguments of `perform`"),
                ));
            }
            // Un effet garde ses paramètres et peut les rendre à sa suite
            // (`then a(t => :token)`), une action `operator` qui écrit ce
            // qu'elle veut : le jeton n'y passe pas.
            for st in &act.stmts {
                let CStmt::Perform { name, names, args, .. } = st else {
                    continue;
                };
                for (i, _) in args.iter().enumerate().filter(|(_, e)| uses(e, p)) {
                    let handed = sites.iter().find(|s| {
                        s.launches.iter().any(|l| {
                            matches!(l, Launch::Suite { effect, args, .. }
                                if effect == name
                                    && args.iter().any(|a| matches!(&a.1, SuiteArg::Effect(n) if names.get(i) == Some(n))))
                        })
                    });
                    if let Some(s) = handed {
                        let t = &act.lets[p - act.params.len()].name;
                        return Some((
                            format!(
                                "action `{an}` gives the token `:{t}` of {k} to effect `{name}`, which hands it to action `{}`: a copy could be kept and read",
                                s.action.name
                            ),
                            format!(
                                "in `effect {name}`, do not pass `:{}` to `then` or `else`: pass the `id` of the row",
                                names[i]
                            ),
                        ));
                    }
                }
            }
            emits.push((an.to_string(), wrote));
            None
        };
        for st in &act.stmts {
            match st {
                CStmt::InsertValues {
                    table: t,
                    values,
                    upsert,
                    ..
                }
                | CStmt::InsertSelect {
                    table: t,
                    defaults: values,
                    upsert,
                    ..
                } if *t == table => {
                    let select = matches!(st, CStmt::InsertSelect { .. });
                    match values.get(col) {
                        None => {}
                        Some(InsertValue::Expr(e)) if is_null(e) => {}
                        Some(InsertValue::Expr(e)) if !select && token_let(act, e).is_some() => {
                            let wrote = (1..values.len())
                                .filter(|c| !matches!(&values[*c], InsertValue::Expr(e) if is_null(e)))
                                .collect();
                            if let Some(f) = token_let(act, e).and_then(|p| emit(p, wrote, false)) {
                                return Some(f);
                            }
                        }
                        Some(_) => return source(an, "from something else than a fresh `random_token()`"),
                    }
                    if upsert
                        .iter()
                        .any(|u| u.sets.iter().any(|(c, e)| *c == col && !is_null(e)))
                    {
                        return source(an, "in an `on conflict ... do update`");
                    }
                }
                CStmt::Update {
                    table: t,
                    query,
                    sets,
                    batch,
                    ..
                } if *t == table => {
                    // Rapport n° 67 (m9) : sous `unscoped`, l'action nomme
                    // la ligne par ce jeton sans le consommer. Le même lien
                    // resservirait : « usage unique » ne vaut plus pour la
                    // colonne, la preuve tombe.
                    if exempt
                        && designation(schema, act, table, query).is_some_and(|d| d.0 == col)
                        && !sets.iter().any(|(c, e)| *c == col && is_null(e))
                        && writes::write_covered(schema, &act.policy, &created, act.params.len(), query, trust, true)
                            .is_err()
                    {
                        return Some((
                            format!(
                                "action `{an}` names a row by {k} under `unscoped ({tn})` without consuming the token: the same link works again there, so the token is not single use"
                            ),
                            format!(
                                "in `{an}`, consume and bound the token as the other action does (`set ..., {kn} = null where {kn} = :<token> and <expiry> > now()`) and remove `{tn}` from its `unscoped`; or name the row otherwise there"
                            ),
                        ));
                    }
                    let Some((_, e)) = sets.iter().find(|s| s.0 == col) else {
                        continue;
                    };
                    if is_null(e) {
                        continue;
                    }
                    let Some(p) = token_let(act, e) else {
                        return source(an, "from something else than a fresh `random_token()`");
                    };
                    if batch.is_some() {
                        return source(an, "`in batches`");
                    }
                    // 4. L'émission est couverte par une forme ordinaire.
                    // Une colonne de compte libre ne la couvre pas (rapport
                    // n° 67, M2).
                    let covered =
                        writes::write_covered(schema, &act.policy, &created, act.params.len(), query, trust, true)
                            .is_ok();
                    if !exempt && !covered {
                        return Some((
                            format!("action `{an}` issues the token of {k} on a row its policy does not control"),
                            format!("make the policy of `{an}` control the row it updates"),
                        ));
                    }
                    let wrote = sets.iter().filter(|s| !is_null(&s.1)).map(|s| s.0).collect();
                    if let Some(f) = emit(p, wrote, covered) {
                        return Some(f);
                    }
                }
                _ => {}
            }
        }
    }
    // 6. Le jeton ne se lit pas.
    if frozen && tb.searches.iter().any(|sd| !sd.tri && sd.cols.contains(&col)) {
        return Some((
            format!("{k} is searched by `matches(...)`: a search reveals the token word by word"),
            format!("remove `{kn}` from `matches(...)`"),
        ));
    }
    if let Some(who) = reader(schema, units, table, col, frozen) {
        return Some((
            format!("{k} must never be read, and {who}: whoever reads the token uses it"),
            format!(
                "remove `{kn}` from what it reads; allowed: `{kn} = :param` (a declared parameter) and `{kn} is [not] null` (to show that an invitation waits). The token leaves only by `return` in the action that draws it"
            ),
        ));
    }
    None
}

impl Tokens {
    /// La forme (T) pour l'écriture `st` (`update` ou `delete`) de `act`.
    pub fn judge(&self, schema: &Schema, act: &Action, st: &CStmt) -> Verdict {
        let (table, query, sets, batch) = match st {
            CStmt::Update {
                table,
                query,
                sets,
                batch,
                ..
            } => (*table, query, Some(sets), batch),
            CStmt::Delete {
                table, query, batch, ..
            } => (*table, query, None, batch),
            _ => return Verdict::None,
        };
        let tb = &schema.tables[table];
        let tn = &tb.name;
        let Some((col, p)) = designation(schema, act, table, query) else {
            return match found_by_token(schema, act, table, query) {
                Some((kn, pn)) => Verdict::Hint(format!(
                    "the row is found by the token `:{pn}` in a `let`, then written by its `id`: to have the token itself cover the write, name the row by it and clear it in the same statement, `update {tn} set ..., {kn} = null where {kn} = :{pn} and <expiry column> > now()` (then `let n = update ...; check :n = 1 else 'bad_token' status 404;`), see `lingot://ref/acces`"
                )),
                None => Verdict::None,
            };
        };
        let (kn, pn) = (&tb.cols[col].name, &act.params[p].name);
        let Some(tc) = self.cols.iter().find(|c| c.table == table && c.col == col) else {
            return Verdict::None;
        };
        let refused = |why: String, fix: String| Verdict::Refused {
            why: format!("the row is named by the token `{kn} = :{pn}`, which does not cover the write: {why}"),
            fix,
        };
        if let Some((why, fix)) = &tc.flaw {
            return refused(why.clone(), fix.clone());
        }
        // 7. Usage unique.
        if batch.is_some() {
            return refused(
                "the write is `in batches`".into(),
                "write it without `in batches`: one token names one row".into(),
            );
        }
        if sets.is_some_and(|s| !s.iter().any(|(c, e)| *c == col && is_null(e))) {
            return refused(
                "the token is not consumed, so the same link works again".into(),
                format!("add `{kn} = null` to the `set` of this `update`"),
            );
        }
        // 8. Échéance.
        let slot = query.steps[0].slot;
        let clock = |c: usize, e: &CExpr| match (tb.cols[c].ty, e) {
            (ColType::Timestamp, CExpr::Now) | (ColType::Date, CExpr::Today) => Some(c),
            _ => None,
        };
        let mine = |e: &CExpr| match e {
            CExpr::Col { slot: s, col: c } if *s == slot => Some(*c),
            _ => None,
        };
        let mut expiry = writes::top_terms(query).into_iter().find_map(|t| match t {
            CExpr::Cmp(CmpOp::Gt | CmpOp::Ge, a, b) => mine(a).and_then(|c| clock(c, b)),
            CExpr::Cmp(CmpOp::Lt | CmpOp::Le, a, b) => mine(b).and_then(|c| clock(c, a)),
            _ => None,
        });
        // La borne peut avoir été prise par l'accès à l'index.
        if expiry.is_none()
            && let Access::Range {
                index,
                eq,
                lo: Some((lo, _)),
                ..
            } = &query.steps[0].access
        {
            if !self.frozen {
                // Première passe : l'index n'existe pas encore, la colonne
                // bornée ne se lit nulle part. La seconde passe, qui suit
                // toujours une première sans erreur, juge l'échéance ; ce
                // verdict-ci est jeté avec elle (`lib.rs`).
                if matches!(lo, CExpr::Now | CExpr::Today) {
                    return Verdict::Covered { label: String::new() };
                }
            } else if let Some(ix) = tb.indexes.get(*index)
                && let Access::Range { eq_cols, .. } = &query.steps[0].access
                && ix.cols.len() > eq.len()
                && ix.cols[..eq.len()].iter().all(|k| eq_cols.contains(&k.col))
            {
                expiry = clock(ix.cols[eq.len()].col, lo);
            }
        }
        let Some(exp) = expiry else {
            return refused(
                "nothing ends the life of the token".into(),
                format!(
                    "add `and <expiry> > now()` to the `where`, `<expiry>` being a `timestamp` column of `{tn}` that the action issuing the token sets (`{kn} = :t, <expiry> = now() + interval '7 days'`)"
                ),
            );
        };
        let en = &tb.cols[exp].name;
        if let Some((an, _)) = tc.emits.iter().find(|e| !e.1.contains(&exp)) {
            return refused(
                format!("action `{an}` issues the token without setting `{en}`, so an older date would keep it alive"),
                format!(
                    "in `{an}`, set `{en}` in the statement that writes `{kn}`: `{en} = now() + interval '7 days'`"
                ),
            );
        }
        let mut by: Vec<&str> = tc.emits.iter().map(|e| e.0.as_str()).collect();
        by.dedup();
        Verdict::Covered {
            label: format!(
                "{tn}.{kn} (random_token(), never read, single use, until {tn}.{en}; issued by {})",
                if by.is_empty() {
                    "`lingot import` or an `operator` action".to_string()
                } else {
                    by.join(", ")
                }
            ),
        }
    }
}

/// `where id = :x`, `:x` venant d'un `let x = select ... where K = :p` sur la
/// même table : (colonne du jeton, paramètre), par leur nom.
fn found_by_token<'a>(schema: &'a Schema, act: &'a Action, table: usize, q: &Query) -> Option<(&'a str, &'a str)> {
    let slot = q.steps.first()?.slot;
    let x = writes::top_eqs(q).iter().find_map(|e| match e.rhs {
        CExpr::Param(x) if e.slot == slot && e.col == 0 && *x >= act.params.len() => Some(*x),
        _ => None,
    })?;
    act.stmts.iter().find_map(|st| match st {
        CStmt::LetSelect { param, query } if *param == x && query.steps.first().is_some_and(|s| s.table == table) => {
            let (c, p) = designation(schema, act, table, query)?;
            let unique = schema.tables[table]
                .indexes
                .iter()
                .any(|ix| ix.unique && ix.cols.len() == 1 && ix.cols[0].col == c);
            unique.then(|| (schema.tables[table].cols[c].name.as_str(), act.params[p].name.as_str()))
        }
        _ => None,
    })
}

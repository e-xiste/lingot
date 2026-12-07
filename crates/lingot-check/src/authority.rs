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
//! ou bien l'action est `operator` **et seul le jeton de l'opérateur
//! l'appelle** (`lingot import` aussi : il ne passe par aucune action). Une
//! action `operator` que le code lance (suite `then`/`else` d'un effet,
//! action planifiée) n'est pas l'opérateur (rapport n° 35, H1) : ses valeurs
//! viennent des utilisateurs. Elle n'atteint aucune ligne ; une colonne lue
//! n'y est sûre que de confiance (ou `id`), un paramètre d'une suite que si
//! **chaque** `perform` de l'effet lui passe une valeur sûre dans l'action
//! qui l'inscrit (suivie à travers les suites, `MAX_DEPTH` étapes), un
//! paramètre d'une action planifiée jamais. Appelée aussi par le jeton : la
//! règle stricte vaut. **Colonne de compte** (`D = auth_user`) : une autre valeur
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
//! contrôle `:p` à travers elles). On calcule le **plus grand** point fixe :
//! toutes les colonnes de confiance au départ, puis on retire à chaque tour
//! celles qu'une écriture non sûre écarte, jusqu'à stabilité. Juste par
//! récurrence sur l'histoire de la base : toute écriture passe par une
//! action contrôlée au moment où elle a lieu, par une action lancée par le
//! code dont chaque valeur vient d'une écriture contrôlée, ou par
//! l'opérateur (son jeton, `lingot import`). Voir `docs/08`.
//!
//! **Causes** (rapport n° 35, M3). Une écriture non sûre dès le premier
//! tour (toutes colonnes de confiance) est une cause première ; une autre
//! l'est devenue parce qu'une colonne écartée à un tour précédent ne
//! l'ancre plus. Les erreurs nomment toutes les écritures d'une colonne,
//! remontent aux causes premières, et leur correction ne vise que celles-ci
//! (et une action lancée par le code qui recopie), jamais l'écriture
//! légitime écartée par contrecoup.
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

/// Une écriture qui écarte une colonne, lisible.
struct Bad {
    col: (usize, usize),
    /// L'écriture, son action, sa position et ce qui la rend non sûre.
    text: String,
    /// Comment la contrôler.
    fix: String,
    /// Non sûre même si toutes les colonnes étaient de confiance : c'est
    /// une cause première, pas une suite d'une autre colonne écartée.
    root: bool,
    /// L'action est lancée par le code (suite d'effet, planification) :
    /// recopier une colonne écartée y est la faute elle-même.
    launched: bool,
    /// Colonnes écartées consultées pour la juger.
    deps: Vec<(usize, usize)>,
}

/// Les colonnes de confiance d'une application.
pub struct Trust {
    /// `ok[t][c]` : la colonne `c` de la table `t` est de confiance (vrai
    /// pour toute colonne qui n'est pas identifiante).
    ok: Vec<Vec<bool>>,
    /// Chaque écriture non sûre, colonne par colonne.
    bad: Vec<Bad>,
    /// Colonnes consultées et trouvées hors de confiance, pour nommer la
    /// cause d'un refus.
    missed: RefCell<Vec<(usize, usize)>>,
}

/// Comment une action `operator` est lancée par le code, sans le jeton de
/// l'opérateur (rapport n° 35, H1). Elle n'est alors pas neutre : ses
/// valeurs viennent des utilisateurs.
#[derive(Clone, Debug)]
pub enum Launch {
    /// `schedule <action> every ...`.
    Schedule,
    /// Suite `then` (ou `else`) de l'effet nommé. `args` : (paramètre de
    /// l'action, ce qu'on lui passe).
    Suite {
        effect: String,
        then: bool,
        args: Vec<(String, SuiteArg)>,
    },
}

/// Valeur passée à une suite d'effet.
#[derive(Clone, Debug)]
pub enum SuiteArg {
    /// Un paramètre de l'effet, par son nom : la valeur passée par chaque
    /// `perform`.
    Effect(String),
    Null,
    /// Un autre littéral, `response.status`, `response.body`, `response.json`.
    Other,
}

/// Une action compilée, la position de chacune de ses écritures, et les
/// voies par lesquelles le code la lance (vide : seulement par une requête).
pub struct Site<'a> {
    pub action: &'a Action,
    pub spans: Vec<Span>,
    pub launches: Vec<Launch>,
}

impl Site<'_> {
    /// Une action `operator` que le code lance (suite d'effet, action
    /// planifiée). Si le jeton l'appelle aussi, la règle stricte vaut.
    fn launched(&self) -> bool {
        self.action.policy == Policy::Operator && !self.launches.is_empty()
    }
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
            bad: Vec::new(),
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

    /// Les écritures non sûres qui sont les causes premières de l'écart de
    /// `col` : les siennes si elles le sont, puis, en remontant les colonnes
    /// écartées dont dépendent les autres, celles de ces colonnes ; et, en
    /// chemin, chaque action lancée par le code qui recopie une colonne
    /// écartée.
    fn roots_of(&self, col: (usize, usize)) -> Vec<&Bad> {
        let mut todo = vec![col];
        let mut seen: Vec<(usize, usize)> = Vec::new();
        let mut out: Vec<&Bad> = Vec::new();
        while let Some(k) = todo.pop() {
            if seen.contains(&k) {
                continue;
            }
            seen.push(k);
            for b in self.bad.iter().filter(|b| b.col == k) {
                // Une action lancée par le code qui recopie une colonne
                // écartée est un maillon fautif de la chaîne : nommée aussi.
                if (b.root || (b.launched && k != col)) && !out.iter().any(|o| std::ptr::eq(*o, b)) {
                    out.push(b);
                }
                if !b.root {
                    todo.extend(b.deps.iter().copied());
                }
            }
        }
        out
    }

    /// Pourquoi la colonne est écartée : toutes ses écritures non sûres (les
    /// trois premières, puis leur nombre), et, si aucune n'est une cause
    /// première, les causes premières dont elles découlent.
    pub fn why(&self, table: usize, col: usize) -> Option<String> {
        let own: Vec<&Bad> = self.bad.iter().filter(|b| b.col == (table, col)).collect();
        let first = own.first()?;
        let mut text = first.text.clone();
        for b in own.iter().skip(1).take(2) {
            text.push_str("; ");
            text.push_str(&b.text);
        }
        if own.len() > 3 {
            text.push_str(&format!("; and {} more such writes", own.len() - 3));
        }
        if !own.iter().any(|b| b.root) {
            let roots: Vec<&str> = self
                .roots_of((table, col))
                .into_iter()
                .map(|b| b.text.as_str())
                .collect();
            if !roots.is_empty() {
                text.push_str(&format!(
                    "; that is unsafe only because another column is not trusted, and the cause is: {}",
                    roots.join("; ")
                ));
            }
        }
        Some(text)
    }

    /// Ce qu'un refus doit aux colonnes écartées `culprits` : la suite du
    /// message (les colonnes et les écritures qui écartent chacune, causes
    /// premières comprises) et le début de la correction, qui vise les
    /// causes premières seulement (rapport n° 35, M3 : jamais l'écriture
    /// légitime qui n'est écartée que par contrecoup). `None` sans coupable.
    pub fn note(&self, schema: &Schema, culprits: &[(usize, usize)]) -> Option<(String, String)> {
        if culprits.is_empty() {
            return None;
        }
        let name = |&(t, c): &(usize, usize)| format!("`{}.{}`", schema.tables[t].name, schema.tables[t].cols[c].name);
        let cols: Vec<String> = culprits.iter().map(name).collect();
        // Les autres colonnes identifiantes écartées des mêmes tables : un
        // compte n'est admis qu'ancré par une référence contrôlée de la même
        // ligne, la cause est souvent dans la colonne voisine.
        let mut related: Vec<(usize, usize)> = culprits.to_vec();
        for &(t, _) in culprits {
            for c in 1..schema.tables[t].cols.len() {
                if id_domain(schema, t, c).is_some() && !self.ok[t][c] && !related.contains(&(t, c)) {
                    related.push((t, c));
                }
            }
        }
        let whys: Vec<String> = related
            .iter()
            .filter_map(|k| self.why(k.0, k.1).map(|w| format!("{} is not trusted: {w}", name(k))))
            .collect();
        let culprits = &related[..];
        let mut roots: Vec<&Bad> = Vec::new();
        for k in culprits {
            for b in self.roots_of(*k) {
                if !roots.iter().any(|o| std::ptr::eq(*o, b)) {
                    roots.push(b);
                }
            }
        }
        // Une action lancée par le code qui recopie une colonne écartée est
        // fautive elle-même : sa correction s'ajoute.
        let mut fixes: Vec<&str> = Vec::new();
        for b in roots.iter().copied().chain(
            self.bad
                .iter()
                .filter(|b| culprits.contains(&b.col) && b.launched && !b.root),
        ) {
            if !fixes.contains(&b.fix.as_str()) {
                fixes.push(&b.fix);
            }
        }
        if fixes.is_empty() {
            for k in culprits {
                for b in self.bad.iter().filter(|b| b.col == *k) {
                    if !fixes.contains(&b.fix.as_str()) {
                        fixes.push(&b.fix);
                    }
                }
            }
        }
        let mut root_cols: Vec<(usize, usize)> = Vec::new();
        for b in &roots {
            if !root_cols.contains(&b.col) {
                root_cols.push(b.col);
            }
        }
        if root_cols.is_empty() {
            root_cols = culprits.to_vec();
        }
        let fix_cols: Vec<String> = root_cols.iter().map(name).collect();
        Some((
            format!(
                "; the row is tied to the user only through {}, which any user may write freely (directly or through another column), so it proves nothing: {}",
                cols.join(", "),
                whys.join("; ")
            ),
            format!(
                "control every write of {} ({}): the policy then holds as written; or ",
                fix_cols.join(", "),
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
                    why: self.why(t, c),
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

/// Profondeur au-delà de laquelle on ne suit plus une valeur d'une suite
/// d'effet à l'action qui a lancé l'effet (une suite peut elle-même lancer un
/// effet) : non sûre.
const MAX_DEPTH: u8 = 8;

/// Ce qu'on sait de l'instruction qui écrit.
struct Ctx<'a> {
    schema: &'a Schema,
    trust: &'a Trust,
    sites: &'a [Site<'a>],
    /// L'action qui écrit (indice dans `sites`).
    site: usize,
    depth: u8,
    policy: &'a Policy,
    created: Vec<(usize, usize)>,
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

/// Les `perform <effect>(...)` de l'application et la valeur que chacun passe
/// au paramètre `param` de l'effet : (action, valeur).
fn performs<'a>(
    sites: &'a [Site<'a>],
    effect: &'a str,
    param: &'a str,
) -> impl Iterator<Item = (usize, &'a CExpr)> + 'a {
    sites.iter().enumerate().flat_map(move |(j, s)| {
        s.action.stmts.iter().filter_map(move |st| match st {
            CStmt::Perform { name, names, args, .. } if name == effect => names
                .iter()
                .position(|n| n == param)
                .and_then(|i| args.get(i))
                .map(|e| (j, e)),
            _ => None,
        })
    })
}

impl<'a> Ctx<'a> {
    /// Le contexte d'une action qui lance un effet, pour juger la valeur
    /// qu'elle passe à un paramètre (une expression sans requête).
    fn performer(&self, j: usize) -> Ctx<'a> {
        let s = &self.sites[j];
        Ctx {
            schema: self.schema,
            trust: self.trust,
            sites: self.sites,
            site: j,
            depth: self.depth + 1,
            policy: &s.action.policy,
            created: created(&s.action.stmts),
            table: 0,
            query: None,
            reached: Vec::new(),
            cur: None,
            excluded: None,
            inserted: Vec::new(),
        }
    }

    fn launched(&self) -> bool {
        self.sites[self.site].launched()
    }

    /// Une action `operator` que seul le jeton appelle : neutre,
    /// l'opérateur répond de ce qu'il passe. N'arrive qu'en remontant d'une
    /// suite d'effet à l'action qui a lancé l'effet.
    fn neutral(&self) -> bool {
        self.policy == &Policy::Operator && !self.launched()
    }

    /// Le paramètre `p` d'une action lancée par le code est-il sûr pour
    /// `d` ? Seulement si chaque voie qui la lance lui passe une valeur sûre :
    /// une planification n'en passe aucune (le défaut) ; une suite d'effet,
    /// `null` ou un paramètre de l'effet que **chaque** `perform` remplit
    /// d'une valeur sûre dans l'action qui l'inscrit.
    fn launched_param_safe(&self, p: usize, d: usize) -> bool {
        let s = &self.sites[self.site];
        let Some(name) = s.action.params.get(p).map(|x| x.name.as_str()) else {
            return false;
        };
        if self.depth >= MAX_DEPTH {
            return false;
        }
        s.launches.iter().all(|l| match l {
            Launch::Schedule => false,
            Launch::Suite { effect, args, .. } => match args.iter().find(|a| a.0 == name).map(|a| &a.1) {
                Some(SuiteArg::Null) => true,
                Some(SuiteArg::Effect(ep)) => {
                    performs(self.sites, effect, ep).all(|(j, e)| self.performer(j).safe_expr(e, d))
                }
                _ => false,
            },
        })
    }

    fn safe(&self, v: Val, d: usize) -> bool {
        match v {
            Val::Session => d == TABLE_AUTH_USER,
            Val::Clock => false,
            Val::E(e) => self.safe_expr(e, d),
        }
    }

    fn safe_expr(&self, e: &CExpr, d: usize) -> bool {
        if self.neutral() {
            return true;
        }
        match e {
            CExpr::Const(lingot_store::Value::Null) => true,
            CExpr::SessionUser => d == TABLE_AUTH_USER,
            CExpr::Param(p) => {
                self.created.contains(&(*p, d))
                    || if self.launched() {
                        self.launched_param_safe(*p, d)
                    } else {
                        policy_controls(self.schema, self.policy, *p, self.trust)
                            .iter()
                            .any(|c| c.domain == d)
                    }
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
                // Sans utilisateur (action lancée par le code), aucune ligne
                // n'est « atteinte » : seule une colonne de confiance (ou la
                // clé, que Lingot attribue) se recopie.
                (self.launched() || self.reached.contains(slot)) && (*col == 0 || self.trust.trusted(step.table, *col))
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
    /// `exists` (B). Sans utilisateur (action lancée par le code), seul le
    /// premier cas.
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
        if !self.launched() && tied_steps(self.schema, q, &by_exists, self.trust, false).contains(&slot) {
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

    /// Comment l'action est lancée sans le jeton et, pour son paramètre `p`
    /// (domaine `d`), la première action qui lui passe une valeur non sûre :
    /// (texte, correction).
    fn launch_story(&self, p: Option<usize>, d: usize) -> (String, Option<String>) {
        let s = &self.sites[self.site];
        let an = &s.action.name;
        let dn = &self.schema.tables[d].name;
        let mut texts = Vec::new();
        let mut fix: Option<String> = None;
        let pname = p.and_then(|p| s.action.params.get(p)).map(|x| x.name.as_str());
        for l in &s.launches {
            match l {
                Launch::Schedule => {
                    texts.push(format!(
                        "action `{an}` runs on its `schedule`, without the operator token, so it vouches for nothing (only `null`, the `id` of a row it creates or a trusted column is safe there)"
                    ));
                    fix.get_or_insert_with(|| {
                        format!(
                            "in action `{an}` (scheduled), write there only `null`, the `id` of a row it creates or a trusted column"
                        )
                    });
                }
                Launch::Suite { effect, then, args } => {
                    let kw = if *then { "then" } else { "else" };
                    let mut t = format!(
                        "action `{an}` runs as the `{kw}` of effect `{effect}`, without the operator token, so it vouches for nothing"
                    );
                    if let Some(pn) = pname {
                        match args.iter().find(|a| a.0 == pn).map(|a| &a.1) {
                            Some(SuiteArg::Effect(ep)) => {
                                let bad = performs(self.sites, effect, ep)
                                    .find(|(j, e)| !self.performer(*j).safe_expr(e, d));
                                if let Some((j, e)) = bad {
                                    let pa = &self.sites[j].action;
                                    let pnames: Vec<&str> =
                                        pa.params.iter().chain(&pa.lets).map(|x| x.name.as_str()).collect();
                                    let v = match e {
                                        CExpr::Param(q) => pnames.get(*q).map(|n| format!(":{n}")),
                                        _ => None,
                                    };
                                    t.push_str(&format!(
                                        ": `:{pn}` is `{ep}` of the effect, and action `{}` performs `{effect}` with `{ep} => {}`, a value its policy `{}` does not control for `{dn}`",
                                        pa.name,
                                        v.clone().unwrap_or_else(|| "...".to_string()),
                                        pa.policy_text
                                    ));
                                    let owner = crate::writes::owner_col(self.schema, d);
                                    let example = match (v, owner, d == TABLE_AUTH_USER) {
                                        (Some(_), _, true) => "for example pass `session.user_id`".to_string(),
                                        (Some(v), Some(o), false) => format!(
                                            "for example `policy {}: exists (select 1 from {dn} x where x.id = {v} and x.{o} = session.user_id);`",
                                            pa.name
                                        ),
                                        _ => format!("pass a value its policy controls for `{dn}`"),
                                    };
                                    fix.get_or_insert_with(|| {
                                        format!(
                                            "in action `{}`, check the value it passes to `{effect}` as `{ep}`: {example}; or do not write it in action `{an}`",
                                            pa.name
                                        )
                                    });
                                }
                            }
                            Some(SuiteArg::Null) => {}
                            _ => t.push_str(&format!(
                                ": `:{pn}` receives a literal, a part of the response or its default, which designates no row of the user"
                            )),
                        }
                    }
                    fix.get_or_insert_with(|| {
                        format!(
                            "in action `{an}` (the `{kw}` of `{effect}`), write there only `null`, the `id` of a row it creates, a trusted column, or a parameter of the effect that every `perform {effect}` fills with a value its policy controls"
                        )
                    });
                    texts.push(t);
                }
            }
        }
        (texts.join("; "), fix)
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

/// Une écriture qui n'est pas sûre.
struct Unsafe<'a> {
    table: usize,
    col: usize,
    /// Numéro de l'écriture dans l'action.
    nth: usize,
    value: Option<&'a CExpr>,
    /// Sous `unscoped`.
    unscoped: bool,
    /// Colonnes écartées consultées pour la juger.
    deps: Vec<(usize, usize)>,
    /// Pour une action lancée par le code : comment, et la correction.
    story: Option<(String, Option<String>)>,
}

/// Écritures de l'action `sites[i]` qui ne sont pas sûres avec les colonnes
/// de confiance `trust`.
fn unsafe_writes<'a>(schema: &'a Schema, sites: &'a [Site<'a>], i: usize, trust: &'a Trust) -> Vec<Unsafe<'a>> {
    let mut out = Vec::new();
    let act = sites[i].action;
    // L'opérateur, appelé par son jeton, écrit ce qu'il veut. Une action
    // `operator` que le code lance (suite d'effet, planification) n'est pas
    // l'opérateur : ses valeurs viennent des utilisateurs (rapport n° 35).
    if act.policy == Policy::Operator && !sites[i].launched() {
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
                    deps: Vec::new(),
                    story: None,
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
            sites,
            site: i,
            depth: 0,
            policy: &act.policy,
            created: made.clone(),
            table,
            query,
            reached,
            cur: None,
            excluded: None,
            inserted: values.clone().unwrap_or_default(),
        };
        let mut judge = |ctx: &Ctx, col: usize, v: Val<'a>, anchored: &dyn Fn(&Ctx) -> bool| {
            let Some(d) = id_domain(schema, table, col) else { return };
            trust.missed.borrow_mut().clear();
            if ctx.safe(v, d) || (d == TABLE_AUTH_USER && anchored(ctx)) {
                return;
            }
            let mut deps = trust.missed.borrow().clone();
            deps.sort_unstable();
            deps.dedup();
            let value = match v {
                Val::E(e) => Some(e),
                _ => None,
            };
            let story = sites[i].launched().then(|| {
                let p = match value {
                    Some(CExpr::Param(p)) if *p < act.params.len() => Some(*p),
                    _ => None,
                };
                ctx.launch_story(p, d)
            });
            out.push(Unsafe {
                table,
                col,
                nth: k,
                value,
                unscoped: false,
                deps,
                story,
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

/// Une écriture : (action, rang de l'écriture, table, colonne).
type WriteKey = (usize, usize, usize, usize);

/// Une écriture, le tour du point fixe où elle est devenue non sûre, et les
/// colonnes écartées consultées à ce tour.
type FirstSeen = (WriteKey, usize, Vec<(usize, usize)>);

/// Calcule les colonnes de confiance de l'application (plus grand point
/// fixe), et pour chaque colonne écartée les écritures qui l'écartent.
pub fn compute<'a>(schema: &'a Schema, sites: &'a [Site<'a>], files: &[String]) -> Trust {
    let mut trust = Trust::with(schema, true);
    // Pour chaque écriture non sûre, le tour où elle l'est devenue et les
    // colonnes écartées qu'on a consultées à ce tour-là : seules celles des
    // tours précédents peuvent y figurer, ce qui donne la chaîne des causes
    // (rapport n° 35, M3). Au premier tour toutes les colonnes sont de
    // confiance : une écriture non sûre dès ce tour est une cause première.
    let mut first: Vec<FirstSeen> = Vec::new();
    let mut round = 0;
    loop {
        let mut next = trust.ok.clone();
        for i in 0..sites.len() {
            for u in unsafe_writes(schema, sites, i, &trust) {
                next[u.table][u.col] = false;
                let key = (i, u.nth, u.table, u.col);
                if !first.iter().any(|f| f.0 == key) {
                    first.push((key, round, u.deps));
                }
            }
        }
        round += 1;
        // On ne fait que retirer : la suite décroît et s'arrête.
        if next == trust.ok {
            break;
        }
        trust.ok = next;
    }
    let mut bad: Vec<Bad> = Vec::new();
    for (i, s) in sites.iter().enumerate() {
        let act = s.action;
        let names: Vec<&str> = act.params.iter().chain(&act.lets).map(|p| p.name.as_str()).collect();
        for u in unsafe_writes(schema, sites, i, &trust) {
            let key = (i, u.nth, u.table, u.col);
            let (root, deps) = first
                .iter()
                .find(|f| f.0 == key)
                .map_or((true, Vec::new()), |f| (f.1 == 0, f.2.clone()));
            bad.push(Bad {
                root,
                launched: s.launched(),
                deps,
                ..describe(schema, s, &names, &u, files)
            });
        }
    }
    trust.bad = bad;
    trust
}

/// Texte et correction d'une écriture non sûre.
fn describe(schema: &Schema, s: &Site, names: &[&str], u: &Unsafe, files: &[String]) -> Bad {
    let act = s.action;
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
    // La colonne lue que l'instruction recopie, nommée.
    let col_name = |e: &CExpr| -> Option<String> {
        let CExpr::Col { slot, col } = e else { return None };
        let t = act.stmts.iter().find_map(|st| match st {
            CStmt::InsertSelect { query, .. } | CStmt::Update { query, .. } => {
                query.steps.iter().find(|x| x.slot == *slot).map(|x| x.table)
            }
            _ => None,
        })?;
        let t = &schema.tables[t];
        Some(format!("`{}.{}`", t.name, t.cols.get(*col)?.name))
    };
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
            (None, Some(e @ CExpr::Col { .. })) => match col_name(e) {
                Some(c) => format!("the value of {c}"),
                None => "a value read by the statement".to_string(),
            },
            (None, Some(_)) => "a computed value".to_string(),
            (None, None) => "a default".to_string(),
        };
        match &u.story {
            Some((story, fix)) => (
                format!("action `{an}`{at} writes {v} into `{tn}.{cn}`: {story}"),
                fix.clone().unwrap_or_else(|| {
                    format!("in action `{an}`, write only a value safe for `{dn}` into `{tn}.{cn}`")
                }),
            ),
            None => {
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
            }
        }
    };
    Bad {
        col: (u.table, u.col),
        text,
        fix,
        root: false,
        launched: false,
        deps: Vec::new(),
    }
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

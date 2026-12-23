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
//! - `x.id` (`x` étant une ligne de `D`), ou une colonne de confiance `x.c`
//!   de domaine `D` (`references D(id)`), d'une ligne `x` **atteinte** dans
//!   la requête de l'instruction (`Ctx::reach_of`) ; dans un `update` ou un
//!   `do update`, de même pour la ligne écrite ; `excluded.c`, la valeur
//!   proposée. Une colonne `id` sans `references` n'a pas de domaine : elle
//!   n'est jamais sûre (rapport n° 36, HA) ;
//! - `coalesce` ou `case` dont chaque valeur est sûre ;
//!
//! ou bien l'action est `operator` **et seul le jeton de l'opérateur
//! l'appelle** (`lingot import` aussi : il ne passe par aucune action).
//!
//! **Ligne atteinte** (une seule notion, rapport n° 36) : désignée par une
//! égalité de premier niveau `x.id = :p` ou `x.fk = :p`, `:p` sûr pour ce
//! domaine (autre qu'`auth_user`) ; avec un utilisateur, aussi liée à
//! `session.user_id` par une colonne de compte de confiance ; puis, de
//! proche en proche, par des égalités entre colonnes de même domaine dont
//! le côté atteint est de confiance (`writes::grow`).
//!
//! Une action `operator` que le code lance (suite `then`/`else` d'un effet,
//! action planifiée) n'est pas l'opérateur (rapport n° 35, H1) : ses valeurs
//! viennent des utilisateurs, et elle n'a pas d'utilisateur. Ses racines sont
//! ses clés créées et ses paramètres de suite sûrs : un paramètre l'est si
//! **chaque** `perform` de l'effet lui passe une valeur sûre dans l'action
//! qui l'inscrit (suivie à travers les suites, `MAX_DEPTH` étapes, mémoïsé) ;
//! un paramètre d'une action planifiée jamais. Une ligne choisie librement
//! (`from requests r`, `join lists l on l.id = r.list_id` avec `r.list_id`
//! écrit librement, `json_id` d'une réponse) n'y est pas atteinte (rapport
//! n° 36, H1 contourné). Appelée aussi par le jeton : la règle stricte vaut.
//!
//! **Colonne de compte** (`D = auth_user`) : dans un `insert`, une autre
//! valeur (`:other`) est admise si l'instruction est *ancrée* : une autre
//! colonne identifiante de la même ligne, de domaine autre qu'`auth_user`,
//! reçoit une valeur sûre non nulle (le propriétaire du carnet ajoute un
//! membre : `insert into members (notebook_id, user_id) values (:nb,
//! :other)`, `:nb` contrôlé). Un `update` ou un `do update` qui l'écrit
//! réattribue une ligne existante : seuls `session.user_id` (ou un `:p` que
//! la règle lui égale, ou le compte créé) et `null` y sont sûrs (rapport
//! n° 36, MA).
//!
//! Une écriture faite dans une action qui porte `unscoped (M)` n'est jamais
//! sûre : l'auteur a renoncé au contrôle de `M`. Exception (rapport n° 66) :
//! une règle qui exige d'un bout à l'autre un rôle global prouvé contrôle
//! déjà la ligne ; la dérogation n'y est qu'une déclaration (« les porteurs
//! du rôle écrivent les lignes les uns des autres ») et la valeur est jugée
//! comme sans elle.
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
//! admise même si la colonne n'est pas de confiance (un compte désigné par
//! celui qui contrôlait la ligne) : on n'y affirme rien d'une autre ligne.
//! Sauf colonne **libre** (rapport n° 67, M2) : un `update` ou un `do
//! update` y met un compte sous `unscoped (M)` sans rôle global prouvé.
//! Quiconque appelle cette action s'inscrit dans la ligne d'un autre ; la
//! colonne ne couvre alors aucune écriture, sinon l'inscrit réécrivait par
//! (A) une autre colonne de compte (`set staff_id = session.user_id where
//! client_id = session.user_id`), restée de confiance, et prenait la ligne.
//!
//! **Référence libre** (rapport n° 68, M1). La même chose vaut pour toute
//! colonne identifiante : `update cases set client_ref = :client where id =
//! :case_id` sous `unscoped (cases)` range le dossier d'un autre sous le
//! client de l'appelant. Une référence libre ne relie donc rien, nulle part
//! (`Trust::holds`) : ni la corrélation d'un `exists` vers la ligne qui la
//! porte, ni le passage d'une ligne atteinte à celle qui la porte
//! (`writes::grow`, donc toute chaîne de références et toute règle), ni
//! `colonne = :p` sur elle (formes (C) et (E), racines de `reach_of`).
//! Contrairement à la colonne de compte libre, elle ne couvre aucune
//! écriture, pas même celle d'un titre : rien ne s'y « inscrit », on y
//! déplace la ligne d'un autre.

use crate::ir::*;
use crate::roles::Globals;
use crate::writes::{created, domain, grow, policy_controls, reach, top_eqs};
use lingot_store::schema::{DefaultKind, TABLE_AUTH_USER};
use lingot_syntax::Span;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Une écriture qui écarte une colonne, lisible.
struct Bad {
    /// L'action qui écrit.
    action: String,
    /// Un `insert` (valeurs proposées d'une mise à jour sur conflit
    /// comprises) : une ligne nouvelle, déposée par l'action.
    insert: bool,
    /// Un `update` ou un `do update` qui met une valeur non sûre dans une
    /// ligne existante (hors dérogation) : la ligne est déplacée.
    moved: bool,
    /// Le paramètre déclaré de l'action que l'écriture met dans la colonne.
    param: Option<String>,
    /// L'action porte `unscoped (D)`, `D` étant le domaine de la colonne.
    exempt: bool,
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
    /// Suivi des suites déjà fait (rapport n° 36, BB) : (action, paramètre,
    /// domaine, profondeur) → (sûr, colonnes écartées consultées). Vidé à
    /// chaque tour du point fixe : le suivi reste linéaire.
    memo: Memo,
    /// Rôles globaux prouvés (12 décembre 2026, `roles::Globals`) : une
    /// branche de règle qui en exige un couvre toute écriture.
    pub(crate) global: Rc<Globals>,
    /// Colonnes identifiantes *libres* (rapport n° 67, M2 ; toute référence
    /// depuis le rapport n° 68, M1) : (table, colonne, action). L'action y
    /// met une valeur dans une ligne existante sous `unscoped (table)`, sans
    /// rôle global prouvé : `colonne = session.user_id` ne dit plus à qui
    /// est la ligne, et une référence libre ne dit plus à quoi elle tient.
    free: Vec<(usize, usize, String)>,
}

type Memo = RefCell<HashMap<(usize, usize, usize, u8), (bool, Vec<(usize, usize)>)>>;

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
    pub(crate) fn launched(&self) -> bool {
        self.action.policy == Policy::Operator && !self.launches.is_empty()
    }
}

/// Domaine d'une colonne identifiante : celui de sa référence, ou
/// `auth_user` pour une colonne `id` remplie par `default session.user_id`.
pub(crate) fn id_domain(schema: &Schema, table: usize, col: usize) -> Option<usize> {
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
            memo: RefCell::new(HashMap::new()),
            global: Rc::default(),
            free: Vec::new(),
        }
    }

    /// Comme `with`, avec les rôles globaux de `self`.
    fn like(&self, schema: &Schema, value: bool) -> Trust {
        Trust {
            global: self.global.clone(),
            free: self.free.clone(),
            ..Trust::with(schema, value)
        }
    }

    /// Les mêmes colonnes de confiance, sans aucun rôle global : pour savoir
    /// si une écriture n'est couverte **que** par le rôle (rapport n° 66).
    pub(crate) fn without_roles(&self) -> Trust {
        Trust {
            ok: self.ok.clone(),
            bad: Vec::new(),
            missed: RefCell::new(Vec::new()),
            memo: RefCell::new(HashMap::new()),
            global: Rc::default(),
            free: self.free.clone(),
        }
    }

    /// L'action qui rend la colonne identifiante *libre* : elle y met une
    /// valeur dans une ligne qu'elle ne contrôle pas (`unscoped`), sans rôle
    /// global.
    pub fn free_by(&self, table: usize, col: usize) -> Option<&str> {
        self.free
            .iter()
            .find(|f| f.0 == table && f.1 == col)
            .map(|f| f.2.as_str())
    }

    /// Rapport n° 68 (M1) : la colonne `col` d'une ligne dit-elle à quoi la
    /// ligne tient ? Non si elle est libre : n'importe qui a pu ranger la
    /// ligne d'un autre sous la sienne (`update cases set client_ref =
    /// :mine` sous `unscoped (cases)`). La clé `id` le dit toujours. Une
    /// colonne libre consultée est notée, pour nommer la cause du refus.
    pub(crate) fn holds(&self, table: usize, col: usize) -> bool {
        if col == 0 || self.free_by(table, col).is_none() {
            return true;
        }
        self.missed.borrow_mut().push((table, col));
        false
    }

    /// Comme `self`, la référence libre `only` (toutes si `None`) tenue pour
    /// de confiance : pour chercher la colonne dont dépend un refus. Les
    /// colonnes de compte libres restent libres (leur refus a son propre
    /// message, `writes::free_note`).
    fn freed(mut self, schema: &Schema, only: Option<(usize, usize)>) -> Trust {
        self.free
            .retain(|f| id_domain(schema, f.0, f.1) == Some(TABLE_AUTH_USER) || only.is_some_and(|o| o != (f.0, f.1)));
        self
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
            // `c` indexe trois structures à la fois : la boucle par rang reste la plus lisible.
            #[allow(clippy::needless_range_loop)]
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
        if seen.is_empty() || !pass(&self.like(schema, true).freed(schema, None)) {
            return Vec::new();
        }
        let single: Vec<(usize, usize)> = seen
            .iter()
            .copied()
            .filter(|&(t, c)| {
                let mut one = self.like(schema, false).freed(schema, Some((t, c)));
                one.ok = self.ok.clone();
                one.ok[t][c] = true;
                pass(&one)
            })
            .collect();
        if single.is_empty() { seen } else { single }
    }

    /// Les colonnes de confiance `self` (celles qui ne tiennent que de la
    /// propriété, `owned`), plus les colonnes identifiantes de `keep` telles
    /// que `full` les juge : une règle qui lit `keep` elle-même, ou la
    /// propriété d'une ligne, justifie l'écriture ; l'appartenance à une
    /// autre table non (droits dérivés, `derived.rs`).
    pub(crate) fn with_table(&self, schema: &Schema, full: &Trust, keep: usize) -> Trust {
        let mut t = self.like(schema, true);
        t.ok = self.ok.clone();
        t.ok[keep] = full.ok[keep].clone();
        t
    }

    /// La colonne est-elle de confiance, sans la noter parmi les colonnes
    /// consultées ?
    pub(crate) fn is_ok(&self, table: usize, col: usize) -> bool {
        col == 0 || self.ok.get(table).and_then(|t| t.get(col)).copied().unwrap_or(true)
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
                    role: false,
                    derived: false,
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

/// `session.visitor` comme expression, pour une valeur insérée par défaut.
static SESSION_VISITOR: CExpr = CExpr::SessionVisitor;

impl<'a> Val<'a> {
    fn of(v: &'a InsertValue, q: Option<&'a Query>) -> Val<'a> {
        match v {
            InsertValue::Expr(e) => Val::E(e),
            InsertValue::SessionUser => Val::Session,
            InsertValue::SessionVisitor => Val::E(&SESSION_VISITOR),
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
/// effet) : non sûre, et l'erreur le dit.
pub const MAX_DEPTH: u8 = 8;

/// Les `perform` de l'application, par effet : (action, noms des paramètres
/// de l'effet, valeurs passées). Calculé une fois (rapport n° 36, BB).
type Performs<'a> = HashMap<&'a str, Vec<(usize, &'a [String], &'a [CExpr])>>;

fn index_performs<'a>(sites: &'a [Site<'a>]) -> Performs<'a> {
    let mut out: Performs<'a> = HashMap::new();
    for (j, s) in sites.iter().enumerate() {
        for st in &s.action.stmts {
            if let CStmt::Perform { name, names, args, .. } = st {
                out.entry(name.as_str())
                    .or_default()
                    .push((j, names.as_slice(), args.as_slice()));
            }
        }
    }
    out
}

/// Ce qu'on sait de l'instruction qui écrit.
struct Ctx<'a> {
    schema: &'a Schema,
    trust: &'a Trust,
    sites: &'a [Site<'a>],
    perf: &'a Performs<'a>,
    /// L'action qui écrit (indice dans `sites`).
    site: usize,
    depth: u8,
    policy: &'a Policy,
    created: Vec<(usize, usize)>,
    table: usize,
    query: Option<&'a Query>,
    /// Étapes de `query` atteintes depuis une racine sûre (`reach_of`).
    reached: Vec<usize>,
    /// Emplacement de la ligne écrite (`update`, ligne présente d'un `do
    /// update`).
    cur: Option<usize>,
    /// Emplacement de `excluded` et valeurs proposées, colonne par colonne.
    excluded: Option<usize>,
    inserted: Vec<Val<'a>>,
}

/// Domaine désigné par une colonne lue : la table elle-même pour `id`, la
/// cible de `references` (ou `auth_user` pour une colonne de compte) ;
/// aucun pour une colonne `id` sans `references` (rapport n° 36, HA).
fn read_domain(schema: &Schema, table: usize, col: usize) -> Option<usize> {
    if col == 0 {
        Some(table)
    } else {
        id_domain(schema, table, col)
    }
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
            perf: self.perf,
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

    /// Les `perform <effect>(...)` de l'application et la valeur que chacun
    /// passe au paramètre `param` de l'effet : (action, valeur).
    fn performs(&self, effect: &str, param: &str) -> Vec<(usize, &'a CExpr)> {
        self.perf
            .get(effect)
            .into_iter()
            .flatten()
            .filter_map(|(j, names, args)| {
                names
                    .iter()
                    .position(|n| n == param)
                    .and_then(|i| args.get(i))
                    .map(|e| (*j, e))
            })
            .collect()
    }

    /// Le paramètre `p` d'une action lancée par le code est-il sûr pour
    /// `d` ? Seulement si chaque voie qui la lance lui passe une valeur sûre :
    /// une planification n'en passe aucune (le défaut) ; une suite d'effet,
    /// `null` ou un paramètre de l'effet que **chaque** `perform` remplit
    /// d'une valeur sûre dans l'action qui l'inscrit. Mémoïsé par tour du
    /// point fixe (rapport n° 36, BB) : sans mémo, chaque niveau d'une chaîne
    /// de suites refaisait tout le suivi des niveaux suivants.
    fn launched_param_safe(&self, p: usize, d: usize) -> bool {
        let key = (self.site, p, d, self.depth);
        let hit = self.trust.memo.borrow().get(&key).cloned();
        if let Some((ok, seen)) = hit {
            self.trust.missed.borrow_mut().extend_from_slice(&seen);
            return ok;
        }
        let start = self.trust.missed.borrow().len();
        let ok = self.launched_param_safe_now(p, d);
        let mut seen = self
            .trust
            .missed
            .borrow()
            .get(start..)
            .map(<[_]>::to_vec)
            .unwrap_or_default();
        seen.sort_unstable();
        seen.dedup();
        self.trust.memo.borrow_mut().insert(key, (ok, seen));
        ok
    }

    fn launched_param_safe_now(&self, p: usize, d: usize) -> bool {
        let s = &self.sites[self.site];
        let Some(name) = s.action.params.get(p).map(|x| x.name.as_str()) else {
            return false;
        };
        if self.depth >= MAX_DEPTH {
            return false;
        }
        s.launches.iter().all(|l| self.launch_safe(l, name, d))
    }

    /// La voie `l` passe-t-elle au paramètre `name` une valeur sûre pour `d` ?
    fn launch_safe(&self, l: &Launch, name: &str, d: usize) -> bool {
        if self.depth >= MAX_DEPTH {
            return false;
        }
        match l {
            Launch::Schedule => false,
            Launch::Suite { effect, args, .. } => match args.iter().find(|a| a.0 == name).map(|a| &a.1) {
                Some(SuiteArg::Null) => true,
                Some(SuiteArg::Effect(ep)) => self
                    .performs(effect, ep)
                    .into_iter()
                    .all(|(j, e)| self.performer(j).safe_expr(e, d)),
                _ => false,
            },
        }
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
                            .any(|c| c.covers(d))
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
                // Une valeur n'est sûre pour `d` que si elle désigne une
                // ligne de `d` : la clé de `d`, ou une colonne `references
                // d(id)`. Une colonne `id` sans `references` ne désigne rien
                // (rapport n° 36, HA).
                if Some(*slot) == self.cur {
                    // Sans utilisateur, la ligne écrite elle-même n'est sûre
                    // que si une racine sûre la désigne.
                    return read_domain(self.schema, self.table, *col) == Some(d)
                        && (!self.launched() || self.reached.contains(slot))
                        && (*col == 0 || self.trust.trusted(self.table, *col));
                }
                let Some(step) = self.query.and_then(|q| q.steps.iter().find(|s| s.slot == *slot)) else {
                    return false;
                };
                read_domain(self.schema, step.table, *col) == Some(d)
                    && ((self.reached.contains(slot) && (*col == 0 || self.trust.trusted(step.table, *col)))
                        || self.row_proven(*slot, step.table, *col, d))
            }
            _ => false,
        }
    }

    /// Forme (R), rapport n° 69 (B-m1) : la valeur `x.c` lue sur la ligne
    /// que l'instruction désigne par sa clé (`x.id = :p`), quand la règle de
    /// l'action prouve, pour cette même ligne, que `x.c` désigne une ligne
    /// de `d` que l'utilisateur atteint (`writes::policy_row_controls`).
    /// La colonne n'a pas à être de confiance : la règle juge la valeur
    /// qu'elle porte au moment de l'écriture, dans la même transaction
    /// (`policy approve: exists (select 1 from requests r where r.id = :req
    /// and owns(r.board_id))`, puis `insert into members (board_id, ...)
    /// select r.board_id, ... from requests r where r.id = :req`).
    fn row_proven(&self, slot: usize, table: usize, col: usize, d: usize) -> bool {
        if self.launched() || col == 0 {
            return false;
        }
        let Some(q) = self.query else { return false };
        top_eqs(q).iter().any(|e| {
            e.slot == slot
                && e.col == 0
                && matches!(e.rhs, CExpr::Param(p) if crate::writes::policy_row_controls(self.schema, self.policy, table, *p, col, d, self.trust))
        })
    }

    /// Étapes de la requête atteintes depuis une racine sûre (rapport
    /// n° 36, une seule notion pour toutes les actions) : une égalité de
    /// premier niveau `x.id = :p` ou `x.fk = :p` (domaine autre
    /// qu'`auth_user`), `:p` sûr pour ce domaine (paramètre que la règle
    /// contrôle, clé créée, paramètre de suite suivi jusqu'à un `perform`
    /// contrôlé) ; avec un utilisateur, aussi les étapes liées à
    /// `session.user_id` ; puis de proche en proche par des colonnes de
    /// confiance (`writes::grow`). Sans utilisateur (action lancée par le
    /// code), une ligne choisie librement (`from requests r`, `join lists l
    /// on l.id = r.list_id` avec `r.list_id` écrit librement, une ligne
    /// désignée par `json_id`) n'est pas atteinte.
    fn reach_of(&self, q: &Query) -> Vec<usize> {
        let eqs = top_eqs(q);
        let seeds: Vec<usize> = eqs
            .iter()
            .filter(|e| {
                matches!(e.rhs, CExpr::Param(_))
                    // Rapport n° 68 (M1) : une ligne rangée librement sous
                    // la ligne désignée n'est pas atteinte.
                    && self.trust.holds(e.table, e.col)
                    && domain(self.schema, e.table, e.col)
                        .is_some_and(|d| d != TABLE_AUTH_USER && self.safe_expr(e.rhs, d))
            })
            .map(|e| e.slot)
            .collect();
        if self.launched() {
            grow(self.schema, q, &eqs, self.trust, seeds)
        } else {
            reach(self.schema, q, &eqs, self.trust, &seeds)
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

    /// Une colonne de compte écrite par un `update` ou un `do update`
    /// (rapport n° 36, MA) : réattribuer une ligne existante n'est jamais une
    /// preuve. Seuls `session.user_id` (ou un `:p` que la règle égale à
    /// `session.user_id`, ou le compte créé par l'action) et `null` sont
    /// sûrs ; l'ancrage par une autre colonne ne vaut que pour un `insert`.
    fn reassign_safe(&self, v: Val) -> bool {
        match v {
            Val::Session => true,
            Val::Clock => false,
            Val::E(e) => match e {
                CExpr::SessionUser | CExpr::Const(lingot_store::Value::Null) => true,
                CExpr::Param(p) => {
                    self.created.contains(&(*p, TABLE_AUTH_USER))
                        || (!self.launched()
                            && policy_controls(self.schema, self.policy, *p, self.trust)
                                .iter()
                                .any(|c| c.covers(TABLE_AUTH_USER)))
                }
                _ => false,
            },
        }
    }

    /// Comment l'action est lancée sans le jeton et, pour son paramètre `p`
    /// (domaine `d`), l'action qui fait le premier `perform` avec une valeur
    /// non sûre, en redescendant les suites jusqu'à elle (rapport n° 36,
    /// MB) : (texte, correction). La correction vise cette action.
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
                        "action `{an}` runs on its `schedule`, without the operator token and without a user, so it vouches for nothing{}",
                        if pname.is_some() {
                            " (its parameters take their defaults)"
                        } else {
                            ""
                        }
                    ));
                    fix.get_or_insert_with(|| {
                        format!(
                            "in action `{an}` (scheduled), do not write a value that designates a row of `{dn}`: without a user, only `null`, the `id` of a row it creates, or a trusted column of a row designated by that `id`, is safe there; let the user's own action write it, where its policy controls the value"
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
                                let (more, f) = self.trace(effect, ep, d);
                                t.push_str(&format!(": `:{pn}` is `{ep}` of the effect{more}"));
                                if let Some(f) = f {
                                    fix.get_or_insert(f);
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
                            "in action `{an}` (the `{kw}` of `{effect}`), write there only `null`, the `id` of a row it creates, a parameter of the effect that every `perform {effect}` fills with a value its policy controls, or a trusted column of a row designated by such a value (`where x.id = :p`)"
                        )
                    });
                    texts.push(t);
                }
            }
        }
        (texts.join("; "), fix)
    }

    /// Suit vers l'amont le paramètre `ep` de l'effet `effect` qui lance
    /// cette action : l'action qui fait le premier `perform` avec une valeur
    /// non sûre, en traversant les suites qui la passent telle quelle, jusqu'à
    /// l'action qui l'a choisie (rapport n° 36, MB), ou jusqu'à la profondeur
    /// maximale. (suite du texte, correction visant cette action).
    fn trace(&self, effect: &str, ep: &str, d: usize) -> (String, Option<String>) {
        let dn = &self.schema.tables[d].name;
        if self.depth >= MAX_DEPTH {
            return (
                format!(
                    ", which comes through more than {MAX_DEPTH} effects that launch one another: Lingot follows a value through {MAX_DEPTH} at most, so it is not safe"
                ),
                Some(format!(
                    "pass the value through at most {MAX_DEPTH} effects from the action whose policy controls it (shorten the chain of `then`), or write it in an action nearer to that one"
                )),
            );
        }
        let Some((j, e)) = self
            .performs(effect, ep)
            .into_iter()
            .find(|(j, e)| !self.performer(*j).safe_expr(e, d))
        else {
            return (String::new(), None);
        };
        let pc = self.performer(j);
        let pa = &self.sites[j].action;
        let pnames: Vec<&str> = pa.params.iter().chain(&pa.lets).map(|x| x.name.as_str()).collect();
        let v = match e {
            CExpr::Param(q) => pnames.get(*q).map(|n| format!(":{n}")),
            _ => None,
        };
        let shown = v.clone().unwrap_or_else(|| "...".to_string());
        if pc.launched() {
            // Une suite qui passe un de ses paramètres : on remonte à la voie
            // qui le lui donne non sûr.
            if let CExpr::Param(q) = e
                && let Some(qn) = pa.params.get(*q).map(|x| x.name.as_str())
                && !pc.created.iter().any(|c| c.0 == *q)
            {
                for l in &self.sites[j].launches {
                    if pc.launch_safe(l, qn, d) {
                        continue;
                    }
                    let hop = format!(", passed on by action `{}`", pa.name);
                    return match l {
                        Launch::Schedule => (
                            format!("{hop}, which runs on its `schedule`, so `:{qn}` takes its default"),
                            Some(format!(
                                "in action `{}` (scheduled), do not pass `:{qn}` to `{effect}`: a scheduled action has no user",
                                pa.name
                            )),
                        ),
                        Launch::Suite {
                            effect: e2, then, args, ..
                        } => {
                            let kw = if *then { "then" } else { "else" };
                            match args.iter().find(|a| a.0 == qn).map(|a| &a.1) {
                                Some(SuiteArg::Effect(ep2)) => {
                                    let (more, f) = pc.trace(e2, ep2, d);
                                    (format!("{hop}{more}"), f)
                                }
                                _ => (
                                    format!(
                                        "{hop}, the `{kw}` of effect `{e2}`, where `:{qn}` receives a literal, a part of the response or its default, which designates no row of the user"
                                    ),
                                    Some(format!(
                                        "in action `{}`, pass as `{ep}` only `null`, the `id` of a row it creates, or a parameter it receives from an action whose policy controls it",
                                        pa.name
                                    )),
                                ),
                            }
                        }
                    };
                }
            }
            return (
                format!(
                    ", and action `{}` performs `{effect}` with `{ep} => {shown}`, a value it does not vouch for (it is launched by the code)",
                    pa.name
                ),
                Some(format!(
                    "in action `{}`, pass as `{ep}` only `null`, the `id` of a row it creates, or a parameter it receives from an action whose policy controls it",
                    pa.name
                )),
            );
        }
        let owner = crate::writes::owner_col(self.schema, d);
        let example = match (v, owner, d == TABLE_AUTH_USER) {
            (Some(_), _, true) => "for example pass `session.user_id`".to_string(),
            (Some(v), Some(o), false) => format!(
                "for example `policy {}: exists (select 1 from {dn} x where x.id = {v} and x.{o} = session.user_id);`",
                pa.name
            ),
            _ => format!("pass a value its policy controls for `{dn}`"),
        };
        (
            format!(
                ", and action `{}` performs `{effect}` with `{ep} => {shown}`, a value its policy `{}` does not control for `{dn}`",
                pa.name, pa.policy_text
            ),
            Some(format!(
                "in action `{}`, check the value it passes to `{effect}` as `{ep}`: {example}; or do not write it in the action the effect launches",
                pa.name
            )),
        )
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
    /// Une valeur non nulle écrite dans une colonne identifiante d'une ligne
    /// existante sous une dérogation `unscoped (M)` que le rôle ne couvre
    /// pas : la colonne est *libre* (rapports n° 67, M2, et n° 68, M1).
    free: bool,
    /// Un `update` ou un `do update` qui réattribue une ligne à un autre
    /// compte (rapport n° 36, MA).
    reassign: bool,
    /// Un `insert` : la ligne est nouvelle.
    insert: bool,
    /// La colonne lue que l'écriture recopie : (table, colonne, la ligne est
    /// atteinte).
    read: Option<(usize, usize, bool)>,
    /// Colonnes écartées consultées pour la juger.
    deps: Vec<(usize, usize)>,
    /// Pour une action lancée par le code : comment, et la correction.
    story: Option<(String, Option<String>)>,
}

/// Écritures de l'action `sites[i]` qui ne sont pas sûres avec les colonnes
/// de confiance `trust`.
fn unsafe_writes<'a>(
    schema: &'a Schema,
    sites: &'a [Site<'a>],
    perf: &'a Performs<'a>,
    i: usize,
    trust: &'a Trust,
) -> Vec<Unsafe<'a>> {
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
        // rapport de `lingot access`. La valeur écrite par un `update` reste
        // jugée : non sûre, c'est une ligne déplacée (conteneur gardé), et
        // l'écriture est décrite par sa valeur.
        //
        // Rapport n° 66 : sauf si la règle exige d'un bout à l'autre un rôle
        // global prouvé. La ligne est alors contrôlée par le rôle (forme
        // G), dérogation ou non ; `unscoped (M)` n'y dit qu'une chose : les
        // porteurs du rôle écrivent les lignes les uns des autres. La valeur
        // écrite est jugée comme sans dérogation.
        //
        // Rapport n° 67 (M1) : de même pour un `update` qu'une forme
        // ordinaire couvre déjà (au sens strict : pas par une colonne
        // libre). La note « pair » propose `unscoped (M)` à une règle « le
        // propriétaire, `or` un rôle » ; l'écrire ne doit rien retirer.
        let exempt = act.unscoped.contains(&table)
            && !crate::writes::policy_global(schema, &act.policy, trust)
            && !(values.is_none()
                && query.is_some_and(|q| {
                    crate::writes::write_covered(schema, &act.policy, &made, act.params.len(), q, trust, true).is_ok()
                }));
        let unscoped_update = values.is_none() && exempt;
        if let Some(u) = upsert.filter(|_| exempt) {
            for (col, e) in u.sets.iter().filter(|s| idcols.contains(&s.0)) {
                let col = *col;
                out.push(Unsafe {
                    table,
                    col,
                    nth: k,
                    value: None,
                    unscoped: true,
                    // Un compte mis dans la ligne trouvée, non contrôlée :
                    // la colonne est libre (rapport n° 67, M2).
                    free: !Val::E(e).is_null(),
                    reassign: false,
                    insert: false,
                    read: None,
                    deps: Vec::new(),
                    story: None,
                });
            }
        }
        let mut ctx = Ctx {
            schema,
            trust,
            sites,
            perf,
            site: i,
            depth: 0,
            policy: &act.policy,
            created: made.clone(),
            table,
            query,
            reached: Vec::new(),
            cur: None,
            excluded: None,
            inserted: values.clone().unwrap_or_default(),
        };
        if let Some(q) = query {
            ctx.reached = ctx.reach_of(q);
        }
        // `others` : pour un `insert`, les autres colonnes identifiantes (un
        // compte y est admis ancré par l'une d'elles) ; `None` pour une ligne
        // existante réécrite (`update`, `do update`).
        let mut judge = |ctx: &Ctx, col: usize, v: Val<'a>, others: Option<&[usize]>| {
            let Some(d) = id_domain(schema, table, col) else { return };
            trust.missed.borrow_mut().clear();
            let reassign = others.is_none() && d == TABLE_AUTH_USER;
            // Rapport n° 67 (M2) : la ligne n'est pas contrôlée et l'action y
            // met un compte. Quiconque appelle l'action s'y inscrit (ou y
            // inscrit qui il veut) : la colonne ne prouve plus rien, pas même
            // par la forme (A) de `writes.rs`.
            // Rapport n° 68 (M1) : de même pour une référence. La ligne d'un
            // autre est rangée sous celle de l'appelant.
            let free = exempt && others.is_none() && !v.is_null();
            let ok = if reassign {
                ctx.reassign_safe(v)
            } else {
                ctx.safe(v, d) || (d == TABLE_AUTH_USER && others.is_some_and(|o| ctx.anchored_insert(o)))
            };
            if ok {
                if unscoped_update && others.is_none() {
                    out.push(Unsafe {
                        table,
                        col,
                        nth: k,
                        value: None,
                        unscoped: true,
                        free,
                        reassign: false,
                        insert: false,
                        read: None,
                        deps: Vec::new(),
                        story: None,
                    });
                }
                return;
            }
            let mut deps = trust.missed.borrow().clone();
            deps.sort_unstable();
            deps.dedup();
            let value = match v {
                Val::E(e) => Some(e),
                _ => None,
            };
            let read = match value {
                Some(CExpr::Col { slot, col: c }) if Some(*slot) != ctx.excluded => {
                    let t = if Some(*slot) == ctx.cur {
                        Some(table)
                    } else {
                        ctx.query
                            .and_then(|q| q.steps.iter().find(|s| s.slot == *slot))
                            .map(|s| s.table)
                    };
                    t.map(|t| (t, *c, ctx.reached.contains(slot)))
                }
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
                free,
                reassign,
                insert: others.is_some(),
                read,
                deps,
                story,
            });
        };
        match (&values, query) {
            (Some(vals), _) => {
                for &col in &idcols {
                    let others: Vec<usize> = idcols.iter().copied().filter(|c| *c != col).collect();
                    judge(&ctx, col, vals[col], Some(&others));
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
                        // `set c = excluded.c`, `c` dans la clé : la valeur
                        // ne change pas.
                        if key.contains(col)
                            && matches!(e, CExpr::Col { slot, col: c } if Some(*slot) == ctx.excluded && c == col)
                        {
                            continue;
                        }
                        judge(&ctx, *col, Val::E(e), None);
                    }
                }
            }
            (None, Some(q)) => {
                ctx.cur = Some(q.steps[0].slot);
                for (col, e) in sets {
                    judge(&ctx, *col, Val::E(e), None);
                }
            }
            (None, None) => {}
        }
    }
    out
}

/// Les écritures de `table` qui ne sont pas sûres avec les colonnes de
/// confiance `trust` : (action, rang de l'écriture, colonne). Sert aux
/// droits dérivés (`derived.rs`), avec `Trust::only_from`.
pub(crate) fn unsafe_of(schema: &Schema, sites: &[Site], table: usize, trust: &Trust) -> Vec<(usize, usize, usize)> {
    let perf = index_performs(sites);
    let mut out = Vec::new();
    for i in 0..sites.len() {
        for u in unsafe_writes(schema, sites, &perf, i, trust) {
            if u.table == table && !out.contains(&(i, u.nth, u.col)) {
                out.push((i, u.nth, u.col));
            }
        }
    }
    out
}

/// Les colonnes identifiantes qui ne tiennent que de la **propriété** :
/// le plus petit point fixe, en partant d'aucune référence de confiance
/// (hors clé et colonnes de compte), puis en ajoutant à chaque tour celles
/// dont chaque écriture est sûre avec les colonnes déjà retenues. Les
/// références des tables de preuve `proofs` (une ligne qui lie un compte à
/// un conteneur, et qu'on retire) n'y entrent jamais, ni ce qui est écrit
/// grâce à elles ; une référence écrite sous la propriété du conteneur
/// (`x.owner = session.user_id`) ou par la ligne créatrice, oui (droits
/// dérivés, `derived.rs`).
pub(crate) fn owned(schema: &Schema, sites: &[Site], trust: &Trust, proofs: &[usize]) -> Trust {
    let link = |t: usize, c: usize| id_domain(schema, t, c).is_some_and(|d| d != TABLE_AUTH_USER);
    let mut o = trust.like(schema, true);
    o.ok = trust.ok.clone();
    for (t, cols) in o.ok.iter_mut().enumerate() {
        for (c, ok) in cols.iter_mut().enumerate() {
            if link(t, c) {
                *ok = false;
            }
        }
    }
    let perf = index_performs(sites);
    loop {
        let mut bad: Vec<(usize, usize)> = Vec::new();
        for i in 0..sites.len() {
            for u in unsafe_writes(schema, sites, &perf, i, &o) {
                bad.push((u.table, u.col));
            }
        }
        let mut next = o.ok.clone();
        for (t, cols) in next.iter_mut().enumerate() {
            for (c, ok) in cols.iter_mut().enumerate() {
                if link(t, c) && trust.ok[t][c] && !proofs.contains(&t) && !bad.contains(&(t, c)) {
                    *ok = true;
                }
            }
        }
        // On ne fait qu'ajouter : la suite croît et s'arrête.
        if next == o.ok {
            break;
        }
        o.ok = next;
        o.memo.borrow_mut().clear();
    }
    o
}

/// Une écriture : (action, rang de l'écriture, table, colonne).
type WriteKey = (usize, usize, usize, usize);
/// Colonne d'une ligne lue : (emplacement, table, colonne).
type SlotCol = (usize, usize, usize);

/// Une écriture, le tour du point fixe où elle est devenue non sûre, et les
/// colonnes écartées consultées à ce tour.
type FirstSeen = (WriteKey, usize, Vec<(usize, usize)>);

/// Calcule les colonnes de confiance de l'application (plus grand point
/// fixe), et pour chaque colonne écartée les écritures qui l'écartent.
pub fn compute<'a>(schema: &'a Schema, sites: &'a [Site<'a>], files: &[String], global: Globals) -> Trust {
    let mut trust = Trust::with(schema, true);
    trust.global = Rc::new(global);
    let perf = index_performs(sites);
    // Pour chaque écriture non sûre, le tour où elle l'est devenue et les
    // colonnes écartées qu'on a consultées à ce tour-là : seules celles des
    // tours précédents peuvent y figurer, ce qui donne la chaîne des causes
    // (rapport n° 35, M3). Au premier tour toutes les colonnes sont de
    // confiance : une écriture non sûre dès ce tour est une cause première.
    let mut first: Vec<FirstSeen> = Vec::new();
    let mut round = 0;
    loop {
        let mut next = trust.ok.clone();
        let mut free = trust.free.clone();
        for i in 0..sites.len() {
            for u in unsafe_writes(schema, sites, &perf, i, &trust) {
                if u.free && !free.iter().any(|f| f.0 == u.table && f.1 == u.col) {
                    free.push((u.table, u.col, sites[i].action.name.clone()));
                }
                next[u.table][u.col] = false;
                let key = (i, u.nth, u.table, u.col);
                if !first.iter().any(|f| f.0 == key) {
                    first.push((key, round, u.deps));
                }
            }
        }
        round += 1;
        // On ne fait que retirer des colonnes de confiance et ajouter des
        // colonnes libres : la suite est monotone et s'arrête.
        if next == trust.ok && free.len() == trust.free.len() {
            break;
        }
        trust.free = free;
        trust.ok = next;
        trust.memo.borrow_mut().clear();
    }
    let mut bad: Vec<Bad> = Vec::new();
    for (i, s) in sites.iter().enumerate() {
        let act = s.action;
        let names: Vec<&str> = act.params.iter().chain(&act.lets).map(|p| p.name.as_str()).collect();
        for u in unsafe_writes(schema, sites, &perf, i, &trust) {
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

/// Marque, dans le message, d'une ligne trouvée par un jeton puis recopiée
/// dans une autre table : `lib.rs` y reconnaît la cause, et retire les
/// erreurs qui n'en sont que la conséquence.
/// Début et fin de la forme prouvée que la correction montre (`lib.rs` la
/// reprend quand il ne garde qu'une erreur).
pub(crate) const SEAT_FIX: &str = "keep the invitation in `";
pub(crate) const SEAT_FIX_END: &str = "(`lingot://recettes/roles`)";
pub(crate) const COPIED_BY_TOKEN: &str = "a row found by a token and copied elsewhere is not a proven form";

/// L'`insert ... select` de `act` dans `into` lit-il la table `from` par un
/// jeton (`K = :p` au premier niveau, `K` un `text` sans `references`,
/// `unique` à lui seul, `:p` un paramètre `text` déclaré) ? (colonne,
/// paramètre), par leur nom.
fn copied_by_token<'a>(schema: &'a Schema, act: &'a Action, into: usize, from: usize) -> Option<(&'a str, &'a str)> {
    act.stmts.iter().find_map(|st| {
        let CStmt::InsertSelect { table, query, .. } = st else {
            return None;
        };
        if *table != into {
            return None;
        }
        crate::writes::top_eqs(query).iter().find_map(|e| {
            let CExpr::Param(p) = e.rhs else { return None };
            let tb = &schema.tables[from];
            let c = tb.cols.get(e.col)?;
            (e.table == from
                && e.col != 0
                && c.ty == ColType::Text
                && c.references.is_none()
                && act.params.get(*p).is_some_and(|d| d.ty == ColType::Text)
                && tb
                    .indexes
                    .iter()
                    .any(|ix| ix.unique && ix.cols.len() == 1 && ix.cols[0].col == e.col))
            .then(|| (c.name.as_str(), act.params[*p].name.as_str()))
        })
    })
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
    let read = u.read.map(|(t, c, reached)| {
        let tb = &schema.tables[t];
        (
            t,
            c,
            tb.name.as_str(),
            tb.cols.get(c).map_or("?", |x| x.name.as_str()),
            reached,
        )
    });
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
        let v = match (p, u.value, read) {
            (Some(p), _, _) => format!("`:{p}`"),
            (None, _, Some((_, _, rt, rc, _))) => format!("the value of `{rt}.{rc}`"),
            (None, Some(CExpr::Col { .. }), None) => "a value read by the statement".to_string(),
            (None, Some(_), None) => "a computed value".to_string(),
            (None, None, None) => "a default".to_string(),
        };
        // Pourquoi une colonne lue ne vaut rien ici (rapport n° 36).
        let read_why = match read {
            // HA : une colonne `id` sans `references` ne désigne aucune ligne.
            Some((t, c, rt, rc, _)) if c != 0 && id_domain(schema, t, c).is_none() => Some((
                format!(
                    "`{rt}.{rc}` has no `references`, so it designates no row of `{dn}` and Lingot does not follow its writes"
                ),
                format!(
                    "declare `{rc} id references {dn}(id) on delete cascade` in `table {rt}` (each write of it is then checked), and control the value written there"
                ),
            )),
            Some((_, _, rt, _, false)) if s.launched() => Some((
                format!(
                    "the row of `{rt}` it reads is chosen freely: without a user, a row counts only when `x.id = :p` (or a foreign key `= :p`) designates it, `:p` being the key of a row the action creates or a parameter of the effect that every `perform` fills with a value its policy controls, and then only through trusted columns"
                ),
                String::new(),
            )),
            Some((_, _, rt, _, false)) => Some((
                format!(
                    "the row of `{rt}` it reads is not reached from the user (by `session.user_id` or a parameter the policy controls, then through trusted columns)"
                ),
                String::new(),
            )),
            _ => None,
        };
        let (text, fix) = match &u.story {
            Some((story, fix)) => (
                format!("action `{an}`{at} writes {v} into `{tn}.{cn}`: {story}"),
                fix.clone().unwrap_or_else(|| {
                    format!("in action `{an}`, write only a value safe for `{dn}` into `{tn}.{cn}`")
                }),
            ),
            None if u.reassign => (
                format!(
                    "action `{an}`{at} writes {v} into `{tn}.{cn}` of a row that exists: an `update` that gives a row to another account proves nothing, only `session.user_id` may be written there"
                ),
                format!(
                    "in action `{an}`, do not reassign the row: write only `session.user_id` into `{tn}.{cn}`; to give access to another account, insert a new row from an action whose policy controls the other reference of the row (the owner adds a member)"
                ),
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
        };
        let (text, fix) = match read_why {
            Some((why, f)) if f.is_empty() => (format!("{text} ({why})"), fix),
            Some((why, f)) => (format!("{text} ({why})"), format!("in action `{an}`, {f}; or {fix}")),
            None => (text, fix),
        };
        // Banc n° 4 (14 décembre 2026) : la ligne lue est trouvée par un
        // jeton, puis recopiée dans une autre table (table d'invitations
        // recopiée dans la table des membres). La forme prouvée garde la
        // place dans la table écrite : la correction la montre, avec les
        // noms de l'application.
        match read.and_then(|(t, _, rt, _, _)| Some((rt, copied_by_token(schema, act, u.table, t)?))) {
            Some((rt, (k, p))) if u.insert && !s.launched() => {
                let owner = crate::writes::owner_col(schema, u.table).unwrap_or("<account>");
                (
                    format!(
                        "{text}; the row of `{rt}` is found by the token `{k} = :{p}` and copied into `{tn}`: {COPIED_BY_TOKEN}"
                    ),
                    format!(
                        "keep the invitation in `{tn}` itself: the seat is the row of `{tn}` without an account. In `table {tn}`: `{owner}` nullable, `invite text`, `invite_until timestamp`, `unique (invite)`. Issue it under the inviter's rule: `let t = random_token(); insert into {tn} ({cn}, invite, invite_until) values (:{cn}, :t, now() + interval '7 days'); return :t as token;` (plus the role the invitation carries). Accept it in one statement, which the token proves: `let n = update {tn} set {owner} = session.user_id, invite = null, invite_until = null where invite = :{p} and invite_until > now(); check :n = 1 else 'bad_invite' status 404;` (`:uid` of `let uid = auth_signup(...)` for a new account). Then remove `table {rt}`; views read `{owner} is null` for pending seats and never read `invite` (`lingot://recettes/roles`). Or: {fix}"
                    ),
                )
            }
            _ => (text, fix),
        }
    };
    // Rapport n° 68 (M1) : une référence libre. L'erreur nomme l'action et
    // sa dérogation, et la correction vise la ligne, pas seulement la valeur.
    let (text, fix) = if u.free && d != TABLE_AUTH_USER {
        (
            format!(
                "{text}; `{an}` does so under `unscoped ({tn})`, on a row it does not control, so whoever may call `{an}` files any row of `{tn}` under a row of `{dn}` of their own"
            ),
            format!(
                "make the policy of `{an}` control the row of `{tn}` it updates and remove `{tn}` from its `unscoped` (a proven global role does: `lingot://recettes/roles`), or let only an `insert` write `{tn}.{cn}`"
            ),
        )
    } else {
        (text, fix)
    };
    Bad {
        action: act.name.clone(),
        insert: u.insert,
        moved: !u.insert && !u.unscoped,
        param: match u.value {
            Some(CExpr::Param(p)) if *p < act.params.len() => names.get(*p).map(|n| n.to_string()),
            _ => None,
        },
        exempt: act.unscoped.contains(&d),
        col: (u.table, u.col),
        text,
        fix,
        root: false,
        launched: false,
        deps: Vec::new(),
    }
}

/// Un `insert` de l'action qui met une valeur non sûre dans une colonne
/// identifiante (rapport n° 37), ou un `update` (`set` d'un `do update`
/// compris) qui en met une dans une ligne existante : de quoi juger s'il
/// dépose ou déplace une ligne dans un conteneur gardé.
pub struct Deposit<'t> {
    pub table: usize,
    pub col: usize,
    /// Une ligne existante déplacée (`update`, `do update`), pas une ligne
    /// nouvelle.
    pub moved: bool,
    /// L'écriture, son action, sa position et ce qui la rend non sûre.
    pub text: &'t str,
    /// Comment la contrôler (correction de l'écriture elle-même).
    pub fix: &'t str,
    /// Le paramètre déclaré écrit, s'il y en a un.
    pub param: Option<&'t str>,
    /// Non sûre même si toutes les colonnes étaient de confiance.
    pub root: bool,
    /// Colonnes écartées dont dépend son jugement (si elle n'est pas une
    /// cause première).
    pub deps: &'t [(usize, usize)],
}

impl Trust {
    /// Les causes premières de l'écart des colonnes `deps` sont toutes des
    /// `insert` refusés pour eux-mêmes (`flagged`) : l'écriture qui n'en est
    /// que la conséquence n'a pas à être nommée (rapport n° 35, M3 : jamais
    /// l'écriture légitime écartée par contrecoup).
    pub fn causes_flagged(&self, deps: &[(usize, usize)], flagged: impl Fn(usize, usize) -> bool) -> bool {
        let mut roots: Vec<&Bad> = Vec::new();
        for k in deps {
            for b in self.roots_of(*k) {
                if !roots.iter().any(|o| std::ptr::eq(*o, b)) {
                    roots.push(b);
                }
            }
        }
        !roots.is_empty()
            && roots
                .iter()
                .all(|b| (b.insert || b.moved) && !b.exempt && flagged(b.col.0, b.col.1))
    }

    /// Les `insert` et les `set` non sûrs de l'action, colonne par colonne.
    pub fn deposits(&self, action: &str) -> Vec<Deposit<'_>> {
        self.bad
            .iter()
            .filter(|b| (b.insert || b.moved) && b.action == action)
            .map(|b| Deposit {
                table: b.col.0,
                col: b.col.1,
                moved: b.moved,
                text: &b.text,
                fix: &b.fix,
                param: b.param.as_deref(),
                root: b.root,
                deps: &b.deps,
            })
            .collect()
    }
}

/// Domaine d'une colonne pour la règle du conteneur gardé : celui d'une
/// colonne identifiante, pourvu qu'il ne soit pas `auth_user`, ou
/// `auth_user` pour une colonne de compte `default session.user_id`
/// (rapport n° 37). Une colonne `references auth_user(id)` sans ce défaut
/// adresse un compte (notification, message, invitation) : son flot relève
/// d'une limite de débit.
pub fn guarded_domain(schema: &Schema, table: usize, col: usize) -> Option<usize> {
    let d = id_domain(schema, table, col)?;
    (d != TABLE_AUTH_USER || schema.tables[table].cols[col].default == DefaultKind::SessionUser).then_some(d)
}

/// Une lecture faite derrière une règle : vue (une page et une mise en page
/// ne lisent que par des vues), règle d'accès d'une vue ou d'une action
/// (prédicats développés), `select` d'une action.
pub struct Read<'a> {
    pub query: &'a Query,
    pub policy: &'a Policy,
    pub policy_text: &'a str,
    /// Paramètres et variables de l'unité, par rang.
    pub names: Vec<&'a str>,
    /// Qui lit : « view `entries_of` », « the policy of action `x` ».
    pub by: String,
}

/// Une colonne qui range les lignes de sa table derrière une règle : une
/// lecture atteint une ligne de la table **par cette colonne**, depuis une
/// racine sûre de sa règle.
#[derive(Clone, Debug)]
pub struct Guard {
    pub table: usize,
    pub col: usize,
    pub by: String,
    pub rule: String,
    /// Le paramètre que la règle contrôle et que la lecture compare à la
    /// colonne, s'il y en a un.
    pub param: Option<String>,
    /// Les paramètres que nomme la règle.
    pub rule_params: Vec<String>,
}

/// Les requêtes qu'une lecture parcourt : la sienne, ses `exists` non niés
/// de premier niveau, ses `array(...)` et sous-requêtes de valeur, de
/// proche en proche.
fn queries_of<'q>(q: &'q Query, out: &mut Vec<&'q Query>) {
    out.push(q);
    let mut subs: Vec<&'q Query> = Vec::new();
    for t in crate::writes::top_terms(q) {
        if let CExpr::Exists { query, negated: false } = t {
            subs.push(query);
        }
    }
    for e in &q.project {
        crate::compile::visit_expr_ref(e, &mut |x| {
            if let CExpr::Array(s) | CExpr::Scalar(s) = x {
                subs.push(s);
            }
        });
    }
    for s in subs {
        queries_of(s, out);
    }
}

/// Toutes les requêtes d'une lecture, à toute profondeur (8 décembre 2026) :
/// en plus de `queries_of`, chaque `exists` (nié ou non) et chaque
/// sous-requête de ses conditions, sous `or`, `case`, `not`, et de proche en
/// proche dans les requêtes imbriquées.
fn queries_deep<'q>(q: &'q Query, out: &mut Vec<&'q Query>) {
    out.push(q);
    let mut subs: Vec<&'q Query> = Vec::new();
    crate::compile::visit_own_exprs(q, &mut |e| {
        crate::compile::visit_expr_ref(e, &mut |x| {
            if let CExpr::Exists { query, .. } | CExpr::Array(query) | CExpr::Scalar(query) = x {
                subs.push(query);
            }
        })
    });
    for s in subs {
        queries_deep(s, out);
    }
}

/// Les requêtes d'une règle d'accès lues au premier niveau de son
/// expression, où qu'elles soient (sous `or`, `case`, `not`) : `exists`, nié
/// ou non (8 décembre 2026 : un `not exists` décide aussi de l'accès),
/// sous-requêtes de valeur.
pub fn policy_reads(e: &CExpr) -> Vec<&Query> {
    let mut out = Vec::new();
    crate::compile::visit_expr_ref(e, &mut |x| {
        if let CExpr::Exists { query, .. } | CExpr::Array(query) | CExpr::Scalar(query) = x {
            out.push(&**query);
        }
    });
    out
}

/// Les colonnes gardées de l'application (rapport n° 37). Le contrôle d'un
/// paramètre par la règle de la lecture se juge sur l'intention de l'auteur,
/// toutes colonnes de confiance (sinon une table de membres écrite
/// librement ferait disparaître la garde même qu'elle devait porter). Une
/// chaîne d'égalités, elle, ne passe que par des colonnes de confiance (ou
/// des clés) : un conteneur atteint par une colonne que chacun écrit
/// librement (`b.service_id` d'une réservation à soi) est choisi librement,
/// il ne garde rien. Une règle `public` ou `operator` ne garde rien. Depuis
/// le 8 décembre 2026, une lecture est lue à toute profondeur
/// (`queries_deep` : `exists` sous `or`, `case`, `not`, imbriqués), en plus
/// de la lecture de premier niveau.
pub fn guards(schema: &Schema, reads: &[Read], trust: &Trust) -> Vec<Guard> {
    let all = trust.like(schema, true);
    // Une colonne de confiance, sans la noter parmi les colonnes consultées.
    let sure = |t: usize, c: usize| c == 0 || trust.ok.get(t).and_then(|x| x.get(c)).copied().unwrap_or(true);
    let mut out: Vec<Guard> = Vec::new();
    for r in reads {
        if !matches!(r.policy, Policy::Expr(_) | Policy::Authenticated) {
            continue;
        }
        let rule_params: Vec<String> = {
            let mut v: Vec<String> = Vec::new();
            if let Policy::Expr(e) = r.policy {
                crate::compile::visit_expr(e, &mut |x| {
                    if let CExpr::Param(p) = x
                        && let Some(n) = r.names.get(*p)
                        && !v.iter().any(|m| m == n)
                    {
                        v.push(n.to_string());
                    }
                });
            }
            v
        };
        // Deux passes (8 décembre 2026) : les requêtes de premier niveau,
        // puis toutes, à toute profondeur. On réunit leurs colonnes gardées :
        // une requête de plus ajoute des chemins qui pourraient faire croire
        // une ligne déjà atteinte autrement (`only_by`) ; la réunion ne fait
        // qu'ajouter des gardes.
        for deep in [false, true] {
            let mut qs = Vec::new();
            if deep {
                queries_deep(r.query, &mut qs);
            } else {
                queries_of(r.query, &mut qs);
            }
            let steps: Vec<(usize, usize)> = qs
                .iter()
                .flat_map(|q| q.steps.iter().map(|s| (s.slot, s.table)))
                .collect();
            let table_of = |slot: usize| steps.iter().find(|s| s.0 == slot).map(|s| s.1);
            let eqs: Vec<crate::writes::TopEq> = qs.iter().flat_map(|q| top_eqs(q)).collect();
            let controlled =
                |p: usize, d: usize| policy_controls(schema, r.policy, p, &all).iter().any(|c| c.covers(d));
            // Égalités entre deux colonnes de lignes de la lecture : (a, b).
            let pairs: Vec<(SlotCol, SlotCol)> = eqs
                .iter()
                .filter_map(|e| match *e.rhs {
                    CExpr::Col { slot, col } => table_of(slot).map(|t| ((e.slot, e.table, e.col), (slot, t, col))),
                    _ => None,
                })
                .collect();
            // Racines : une ligne désignée par un paramètre que la règle
            // contrôle, ou une colonne de compte égale à `session.user_id`.
            let roots: Vec<(usize, usize)> = eqs
                .iter()
                .filter(|e| match e.rhs {
                    CExpr::Param(p) => {
                        domain(schema, e.table, e.col).is_some_and(|d| d != TABLE_AUTH_USER && controlled(*p, d))
                    }
                    CExpr::SessionUser | CExpr::SessionVisitor => crate::writes::is_session_eq(schema, e),
                    _ => false,
                })
                .map(|e| (e.slot, e.col))
                .collect();
            // Lignes atteintes sans passer par l'étape `skip` ni par la colonne
            // `cut` (emplacement, colonne).
            let reach = |skip: Option<usize>, cut: Option<(usize, usize)>| {
                let mut reached: Vec<usize> = roots
                    .iter()
                    .filter(|r| Some(r.0) != skip && Some(**r) != cut)
                    .map(|r| r.0)
                    .collect();
                let mut grown = true;
                while grown {
                    grown = false;
                    for (a, b) in &pairs {
                        if Some(a.0) == skip
                            || Some(b.0) == skip
                            || Some((a.0, a.2)) == cut
                            || Some((b.0, b.2)) == cut
                            || !crate::writes::same_row(schema, (a.1, a.2), (b.1, b.2))
                        {
                            continue;
                        }
                        for (x, xc, y) in [(a.0, (a.1, a.2), b.0), (b.0, (b.1, b.2), a.0)] {
                            if reached.contains(&x) && !reached.contains(&y) && sure(xc.0, xc.1) {
                                reached.push(y);
                                grown = true;
                            }
                        }
                    }
                }
                reached
            };
            // La ligne de `M` n'est atteinte que par `c` : sinon `c` ne la range
            // pas (une ligne déjà à l'utilisateur par son propre compte).
            let only_by = |slot: usize, col: usize| !reach(None, Some((slot, col))).contains(&slot);
            let mut add = |table: usize, col: usize, param: Option<String>| {
                if !out.iter().any(|g| g.table == table && g.col == col) {
                    out.push(Guard {
                        table,
                        col,
                        by: r.by.clone(),
                        rule: r.policy_text.to_string(),
                        param,
                        rule_params: rule_params.clone(),
                    });
                }
            };
            for e in &eqs {
                let Some(d) = guarded_domain(schema, e.table, e.col) else {
                    continue;
                };
                if !only_by(e.slot, e.col) {
                    continue;
                }
                match e.rhs {
                    CExpr::Param(p) if controlled(*p, d) => add(e.table, e.col, r.names.get(*p).map(|n| n.to_string())),
                    CExpr::SessionUser if d == TABLE_AUTH_USER => add(e.table, e.col, None),
                    _ => {}
                }
            }
            for (a, b) in &pairs {
                for (m, u) in [(a, b), (b, a)] {
                    let Some(d) = guarded_domain(schema, m.1, m.2) else {
                        continue;
                    };
                    if d != TABLE_AUTH_USER
                        && m.0 != u.0
                        && read_domain(schema, u.1, u.2) == Some(d)
                        && sure(u.1, u.2)
                        && reach(Some(m.0), None).contains(&u.0)
                        && only_by(m.0, m.2)
                    {
                        add(m.1, m.2, None);
                    }
                }
            }
        }
    }
    out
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

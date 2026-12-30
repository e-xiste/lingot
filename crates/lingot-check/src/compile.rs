//! Compilation des expressions, des requêtes et des actions : résolution des
//! noms, typage, choix des index, ordre des jointures.

use crate::ir::*;
use lingot_store::schema::{DefaultKind, IndexDef};
use lingot_store::{KeyCol, value};
use lingot_syntax::ast::{self, ArithOp, Expr, ExprKind, Ident, InsertSource, Select, Stmt};
use lingot_syntax::{Diagnostic, Span};
use std::collections::{BTreeSet, HashMap};

/// Expression typée.
#[derive(Clone, Debug)]
pub struct Typed {
    pub e: CExpr,
    /// `None` : littéral `null` sans type.
    pub ty: Option<ColType>,
    pub nullable: bool,
}

#[derive(Clone, Debug)]
pub struct Alias {
    pub name: String,
    pub table: usize,
    pub slot: usize,
    pub nullable: bool,
    /// L'alias d'une suite `generate_series` : une seule colonne, `value`.
    /// `table` ne désigne alors rien.
    pub series: bool,
    /// L'alias d'une source `json_each` (`series` est alors vrai aussi) :
    /// deux colonnes, `value` (un `json`) et `index` (un `int`).
    pub each: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Scope {
    pub aliases: Vec<Alias>,
    /// Cible d'un `update` ou d'un `delete` : colonnes sans qualificatif.
    pub bare: bool,
}

/// Plafond des appels recopiés dans une vue, une action ou une règle : une
/// fonction qui en appelle deux double la taille à chaque niveau.
pub const EXPANSIONS_MAX: usize = 500;

/// État d'une unité de compilation (vue, action ou règle).
#[derive(Clone, Debug, Default)]
pub struct Unit {
    /// Garde d'une règle `<garde> else not_found and <suite>` (issue #40),
    /// compilée par `compile_policy`.
    pub not_found_unless: Option<CExpr>,
    pub params: Vec<ParamDef>,
    pub nslots: usize,
    /// `session.user_id` ne peut pas être nul.
    pub authenticated: bool,
    pub pred_stack: Vec<String>,
    /// Appels de prédicats et de fonctions recopiés dans l'unité.
    pub expansions: usize,
    /// Variables `let` dont l'instruction est en erreur : leurs usages ne
    /// sont pas signalés une seconde fois.
    pub failed_lets: Vec<String>,
    /// L'unité calcule (nombres, dates ou texte) : elle peut échouer avec le
    /// code `overflow`.
    pub arith: bool,
    /// L'unité divise : elle peut échouer avec le code `division_by_zero`.
    pub div: bool,

    /// Unité `operator` : un accès peut n'être borné par aucune égalité.
    pub operator: bool,
    /// Appels `auth_*` de l'action.
    pub auth: AuthCalls,
    /// Noms des paramètres secrets de l'action : celui qui s'appelle
    /// `password`, et ceux passés comme mot de passe à un appel `auth_*`.
    pub secrets: Vec<String>,
    /// Statut de chaque code de `check` de l'action (400 par défaut).
    pub statuses: Vec<(String, u16)>,
    /// Paramètres et variables qu'un `check :x is not null else '...'` a
    /// déjà contrôlés : pour les instructions suivantes, ils ne sont plus
    /// « peut-être nuls ».
    pub not_null: Vec<usize>,
    /// Variables `let` de type `text` dont toutes les valeurs possibles sont
    /// des littéraux (`let r = case when ... then 'a' else 'b' end;`) : là
    /// où une énumération est attendue, la variable se convertit comme le
    /// ferait chacun de ses littéraux.
    pub text_lets: Vec<(usize, Vec<String>)>,
    /// Variables `let` qui tiennent le résultat d'un appel d'extension fait
    /// avant la transaction : connues avant elle, comme les paramètres.
    pub early_lets: Vec<usize>,
    /// Alias de chaque table lue par l'unité : (emplacement, alias). Pour
    /// les messages et `lingot explain` quand une table est lue deux fois.
    pub slot_names: Vec<(usize, String)>,
}

/// Ce qu'on fait de chaque expression d'un parcours.
type Visit<'a> = &'a mut dyn FnMut(&CExpr);

impl Unit {
    fn slot(&mut self) -> usize {
        self.nslots += 1;
        self.nslots - 1
    }
}

/// Environnement des paramètres : ceux de l'unité, ou les arguments d'un
/// prédicat en cours d'expansion.
pub enum PEnv<'e> {
    Unit,
    Pred(&'e HashMap<String, Typed>),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct IndexReq {
    pub table: usize,
    pub eq: Vec<usize>,
    /// (colonne, desc, nulls_first)
    pub tail: Vec<(usize, bool, bool)>,
    /// Colonnes que l'index ne doit pas porter après celles demandées : un
    /// `update ... in batches` les modifie, et une ligne modifiée ne doit pas
    /// changer de place dans l'index que ses lots suivent. Triées.
    pub avoid: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelMode {
    View,
    Exists,
    Array,
    InsertSelect,
}

/// Ce que la vue en cours de compilation dit du parcours de sa table
/// filtrée. Consommé par la requête de la vue ; jamais hérité par une
/// sous-requête.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ViewScan {
    /// Pas une vue, ou une vue où `scan (...)` n'a pas de sens.
    #[default]
    No,
    /// Une vue sans `scan (...)` : E0401 peut le proposer.
    Hint,
    /// La vue nomme sa table filtrée dans `scan (...)`.
    Declared,
}

pub struct Planned {
    pub query: Query,
    pub fields: Vec<Field>,
    /// Type et nullabilité de chaque colonne projetée.
    pub cols: Vec<(Option<ColType>, bool)>,
    /// Chaque étape lit une ligne au plus.
    pub single_row: bool,
}

pub struct Compiler<'a> {
    pub files: &'a [String],
    /// Une expression ou un défaut lit `session.visitor` (issue #5) : le
    /// serveur pose alors le cookie du navigateur dès la première page.
    pub uses_visitor: bool,
    /// L'action compilée remplit une colonne `not null default
    /// session.visitor` (issue #35) ; relevé et remis à zéro par action.
    pub no_browser: bool,
    /// `[server] max_rows_read` : relève la borne de `numbered k` (suite de
    /// #3, 26 décembre 2026).
    pub max_rows_read: u64,
    /// `[server] max_view_rows` : borne de `limit n` et de `page n max m`.
    pub max_view_rows: u64,
    /// Compilation d'une variante de filtre facultatif : pas de variante
    /// dans la variante (28 décembre 2026).
    pub in_optional: bool,
    /// `[server] max_export_rows` : borne de `max n` d'un export.
    pub max_export_rows: u64,
    /// Issue #11 : `= absent` admis (paramètres d'une action).
    pub allow_absent: bool,
    /// Rapport n° 84, M4 : les paramètres `= absent` écrits par `set` dans
    /// une colonne `not null` ; `null` envoyé y est refusé avant l'exécution.
    pub absent_not_null: Vec<String>,
    /// Noms des listes `columns` déclarées : pour dire où elles se
    /// reprennent quand l'une est appelée ailleurs.
    pub columns: Vec<String>,
    /// Langue dans le chemin (`[i18n] path = true`) : routes des pages
    /// (vrai) et des téléchargements (faux), segment `None` pour un
    /// paramètre. Un lien n'est préfixé de la langue que s'il peut mener à
    /// une page et à aucun téléchargement. Vide sans la langue dans le
    /// chemin.
    pub link_routes: Vec<(Vec<Option<String>>, bool)>,
    /// Routes des pages, toujours remplies, et les liens du `ui="steps"`
    /// en cours : (liens littéraux qui ne mènent à aucune page, un lien
    /// au moins peut être marqué). Rapport n° 65, n8.
    pub page_routes: Vec<Vec<Option<String>>>,
    pub step_links: (usize, bool),
    /// Langue dans le chemin : les codes de `[i18n] languages`, dans
    /// l'ordre. Vide sans elle.
    pub lang_codes: Vec<String>,
    /// Messages des catalogues, pour juger les `{{t ...}}` des gabarits.
    pub messages: crate::i18n::Keys,
    pub errs: Vec<Diagnostic>,
    pub schema: Schema,
    pub enum_vals: Vec<Vec<String>>,
    pub predicates: HashMap<String, &'a ast::PredicateDecl>,
    pub reqs: BTreeSet<IndexReq>,
    /// Seconde passe : les index sont figés, les accès les désignent.
    pub frozen: bool,
    /// `update ... in batches` en cours de compilation : l'emplacement de sa
    /// table et les colonnes qu'il modifie (voir `IndexReq::avoid`).
    pub moving: Option<(usize, Vec<usize>)>,
    /// La règle `operator` est admise : `lingot.toml` a une section
    /// `[operator]`.
    pub operator: bool,
    /// L'application déclare `[ui]` : `request.theme` existe (tranche 4).
    pub ui: bool,
    /// `[seo] origin` est déclaré : `request.url` existe (rapport n° 52).
    pub origin: bool,
    /// Valeur `redirect` d'une action en cours de compilation : `||` y
    /// accepte un `id`, pour écrire le chemin de la ligne créée.
    pub link: bool,
    /// La prochaine expression compilée peut être un `file` nu : l'argument
    /// de `file_name`, `file_size`, `file_type`, la valeur d'une colonne
    /// `file` dans un `insert` ou un `update`, la colonne d'une vue de
    /// téléchargement. Consommé à l'entrée de `expr` : jamais hérité par une
    /// sous-expression.
    pub file_ok: bool,
    /// La vue en cours de compilation est `returns one` : seule, une colonne
    /// `file` peut y être projetée. Consommé par la requête de la vue.
    pub file_view: bool,
    /// Profondeur de `where` et de `on` en cours de compilation : un `json`
    /// n'y entre qu'à travers une fonction `json_*` (E0223).
    pub in_where: u32,
    /// Parcours déclaré de la vue en cours de compilation.
    pub view_scan: ViewScan,
    /// Correction d'un `array(...)` mené par une suite dont une table n'est
    /// liée à la ligne extérieure par aucune égalité (rapport n° 70).
    /// Consommé par la requête de l'`array`.
    pub array_link: Option<String>,
    /// La vue en cours est `public` (ou sa règle est en erreur) : sa règle
    /// ne cloisonne rien, un `array(...)` mené par une suite y lit une table
    /// par la seule valeur de la suite, comme avant le rapport n° 70. Posé
    /// pour toute la requête de la vue.
    pub open_view: bool,
    /// La vue en cours de compilation est paginée (`page n`) : son tri vient
    /// de l'index de sa première table. Consommé par la requête de la vue.
    pub paged_view: bool,
    /// Signatures des effets déclarés : l'indice est celui que `perform`
    /// désigne.
    pub effects: Vec<crate::effects::Sig>,
    /// Fonctions d'extension déclarées (`extern function`), par nom.
    pub externs: HashMap<String, std::sync::Arc<crate::ir::ExtFn>>,
    /// La requête compilée ensuite est celle d'une vue : sa projection
    /// peut appeler une fonction d'extension, une fois par ligne rendue (13
    /// décembre 2026). Consommé par la requête ; jamais hérité par une
    /// sous-requête ni par la requête d'une action.
    pub ext_view: bool,
    /// La condition d'un `check` de vue se compile (26 décembre 2026) : elle
    /// s'évalue une fois par lecture, avant la requête, et peut appeler une
    /// fonction d'extension où elle veut.
    pub ext_check: bool,
    /// Fonctions d'extension déclarées et refusées (module ou signature),
    /// avec leur type de résultat s'il se lit : leurs appels ne sont pas
    /// signalés une seconde fois (rapport n° 61, m2).
    pub broken_externs: HashMap<String, Option<ColType>>,
    /// Positions des appels `json_id` admis : chacun est le membre d'une
    /// égalité `x.id = json_id(e.value, '/p')` de la condition `on` d'une
    /// table jointe sous `json_each` (voir `json_id_joins`). Tout autre appel
    /// est refusé (E0223).
    pub json_id_at: Vec<Span>,
    /// Table de l'`insert ... select` en cours : la correction d'un
    /// `json_id` mal placé la cite.
    pub insert_target: Option<usize>,
    /// Colonnes de confiance de l'application (`authority.rs`), calculées
    /// une fois toutes les actions compilées.
    pub authority: Vec<crate::ir::AuthorityCol>,
    /// Rôles globaux prouvés et les actions dont ils couvrent les écritures
    /// (`roles::Globals`), pour `lingot access`.
    pub global_roles: Vec<(String, Vec<String>)>,
    /// Écritures couvertes par un jeton (forme (T), `tokens.rs`) : (colonne
    /// du jeton et ce qui la prouve, actions), pour `lingot access`.
    pub token_writes: Vec<(String, Vec<String>)>,
    /// Actions qui fixent le mot de passe d'un autre compte sous `unscoped
    /// (auth_user)` (rapport n° 67, m1), voir `ir::Program`.
    pub password_setters: Vec<(String, Vec<String>)>,
    /// Écritures qu'un rôle global non prouvé aurait couvertes (banc n° 3) :
    /// une seule E0305 par cause. (rôle, pourquoi, correction, position,
    /// place touchée, table à déroger).
    pub role_misses: Vec<RoleMiss>,
    /// `unscoped` qu'un rôle global prouvé rend inutile : une note de
    /// `lingot check`, pas une erreur (les applications d'avant compilent).
    pub role_notes: Vec<String>,
    /// Rapport n° 66 : E0305 d'une écriture de la table de rôle, retenue
    /// tant que l'erreur « rôle testé » de la même cause n'est pas connue :
    /// (position, message, correction, action).
    pub role_dups: Vec<(lingot_syntax::Span, String, String, String)>,
    /// La prochaine requête planifiée est celle d'une vue : sa première
    /// table peut être un historique, `from history(t) h`. Consommé à
    /// l'entrée de `select` : jamais hérité par une jointure ou une
    /// sous-requête.
    pub history_from: bool,
    /// La prochaine requête planifiée est celle d'une vue : son `where` peut
    /// chercher par `matches(...)`. Consommé à l'entrée de `select`, comme
    /// `history_from`.
    pub search_view: bool,
    /// Relais de `search_view` entre `select` et `select_in_scope`.
    pub search_here: bool,
    /// Index de recherche demandés par les vues (première passe).
    pub search_reqs: BTreeSet<SearchReq>,
    /// Emplacement de la table cherchée par `within(...)`, pendant la
    /// compilation de la projection de sa vue : `distance` s'y lit.
    pub geo_distance: Option<usize>,
}

/// Index de recherche demandé : table, colonnes de partition (triées),
/// colonnes cherchées (dans l'ordre de `matches(...)`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SearchReq {
    pub table: usize,
    pub part: Vec<usize>,
    pub cols: Vec<usize>,
    /// Index géographique : `cols` est `[latitude, longitude]`.
    pub geo: bool,
    /// Index de trigrammes d'une colonne `text` (`contains`).
    pub tri: bool,
}

/// `matches(x.a, x.b, <texte>)`, `within(...)` ou `inside(...)` lu au premier
/// niveau du `where` d'une vue.
struct SearchSpec {
    slot: usize,
    cols: Vec<usize>,
    query: CExpr,
    span: Span,
    /// Recherche géographique : zone et arguments.
    geo: Option<GeoQuery>,
}

/// Formes admises d'une recherche géographique, pour les messages.
pub(crate) const GEO_FORM: &str = "`where within(x.lat, x.lon, :lat, :lon, :km) order by distance, x.id page 20` (nearest first) or `... order by x.id desc page 20` (newest first), or `where inside(x.lat, x.lon, :south, :west, :north, :east) order by x.id desc page 50`, with `x.lat` and `x.lon` two `decimal(6)` columns";

/// Formes admises d'une recherche, pour les messages.
pub(crate) const SEARCH_FORM: &str = "`where x.<partition column> = :<param> and matches(x.<text column>, ..., :q) order by rank desc, x.id desc page 20` (most relevant first) or `... order by x.id desc page 20` (newest first)";

/// Clé de tri demandée par `order by`.
struct OrderKey {
    /// `None` : l'alias d'un agrégat projeté, connu après la projection, ou
    /// `rank`.
    e: Option<CExpr>,
    /// `rank` : la pertinence d'une recherche.
    rank: bool,
    /// `distance` : la distance au centre d'un `within(...)`.
    distance: bool,
    /// Colonne projetée que la clé désigne par son alias.
    item: Option<usize>,
    desc: bool,
    nulls_first: bool,
    span: Span,
}

struct Conj {
    expr: CExpr,
    deps: Vec<usize>,
    used: bool,
    /// `Some(i)` : condition `on` de la source `i` ; `None` : `where`.
    on_of: Option<usize>,
}

struct Source {
    slot: usize,
    table: usize,
    left: bool,
    span: Span,
    alias: String,
}

fn lit_kind(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::Null | ExprKind::Bool(_) | ExprKind::Int(_) | ExprKind::Dec(..) | ExprKind::Str(_)
    )
}

/// Chiffres après la virgule d'un type numérique : 0 pour un `int`.
fn scale_of(ty: Option<ColType>) -> Option<u8> {
    match ty {
        Some(ColType::Int) => Some(0),
        Some(ColType::Decimal(s)) => Some(s),
        _ => None,
    }
}

/// Ce qu'on fait de deux décimaux d'échelles différentes.
const DECIMAL_FIX: &str = "decimals: `+`, `-` and comparisons need the same scale on both sides (an `int` is promoted): change a scale with `round(x, s)` (exact toward more digits, rounds half away from zero toward fewer; `round(x, 0)` is an `int`); `decimal * int` keeps the scale, `decimal * decimal` adds the scales (9 at most); a division is written `round(a / b, s)`";

pub fn type_name(schema: &Schema, ty: ColType) -> String {
    match ty {
        ColType::Id => "id".into(),
        ColType::Int => "int".into(),
        ColType::Bool => "bool".into(),
        ColType::Text => "text".into(),
        ColType::Date => "date".into(),
        ColType::Timestamp => "timestamp".into(),
        ColType::Enum(e) => schema.enums[e as usize].0.clone(),
        ColType::Interval => "interval".into(),
        ColType::File => "file".into(),
        ColType::Decimal(s) => format!("decimal({s})"),
        ColType::Json => "json".into(),
    }
}

/// Ce qu'on fait d'un `json` : le ranger, le passer, le rendre, ou le lire
/// par une fonction `json_*`.
pub const JSON_FIX: &str = "a `json` value is stored, passed and returned as is; read a part of it with a literal JSON Pointer (RFC 6901): `json_text(j, '/a/0/b')` (a `text`), `json_int(j, '/n')` (an `int`), `json_decimal(j, '/price', 2)` (a `decimal(2)`), `json_bool(j, '/ok')` (a `bool`), `json_get(j, '/items')` (a `json`); each gives `null` when the path is absent, holds JSON `null` or a value of another type, and the value it gives is compared, sorted or grouped like any other";

/// Ce qu'on fait d'un fichier, et rien d'autre.
pub const FILE_FIX: &str = "a `file` is read only by `f is [not] null` (is there a file?), `file_name(f)`, `file_size(f)` and `file_type(f)` (`'pdf'`, `'png'`, `'jpeg'`, `'gif'`, `'webp'` or null); it is stored as is from an action parameter (`insert into t (doc) values (:doc)`, `update t set doc = :doc`), and served by `view v(id id) returns one as select x.doc from t x where x.id = :id;` with `download \"/files/{id}\" (id id) from v(id => :id);`";

/// Correction proposée quand une durée arrive là où une valeur se stocke, se
/// rend ou se compare à un nombre.
/// Les seules formes des appels d'authentification.
const AUTH_FORMS: &str = "account calls are statements of an action: `let uid = auth_signup(:email, :password);`, `let uid = auth_login(:email, :password);`, `auth_set_password(<account id>, :password);` and `auth_revoke_tokens(<account id>, <label>);`; `auth_logout` and `auth_create_token` are built-in actions reached by a form (`<form lingot-action=\"auth_logout\">`)";

const INTERVAL_FIX: &str = "an `interval` only lives inside an expression: compare it with another interval (`now() - t.created_at >= interval '2 hours'`) or convert it to whole seconds with `extract(epoch from <interval>)`";

/// Correction d'un argument du mauvais type (rapport n° 68, m4). Un `id`
/// ne se convertit pas et ne se déclare pas (E0552) : « change the type
/// declared » ne s'appliquait pas.
fn ext_arg_fix(shape: &str, found: Option<ColType>) -> String {
    match found {
        Some(ColType::Id) => format!(
            "{shape}; an `id` never crosses into a module (a module never names a row) and converts to nothing: pass another column of the row, an `int` or a `text`"
        ),
        _ => format!("{shape}; change the argument or the type declared by the `extern function`"),
    }
}

/// E0553, appel d'extension hors de ses deux places.
fn ext_misplaced(name: &str) -> String {
    format!(
        "extension function `{name}` is called as the whole value of a `let` in an action, as a whole selected column of a view, or in the condition of a view's `check`"
    )
}

fn ext_misplaced_fix(name: &str) -> String {
    format!(
        "in an action, write `let v = {name}(...);` then use `:v`; in a view, write `select {name}(x.col) as v` (one call per rendered row), or judge a parameter before the query: `check {name}(:q) else 'invalid'` (one call per read). It is refused in `where`, `order by`, `group by`, subqueries, `values` and inside other expressions: there it would run once per row read, not per row rendered, and no index could serve it. To filter or sort on the result, store it: `let v = {name}(:x);` then `update ... set col = :v` in an action, and filter on `col`"
    )
}

/// Vrai si `pred` tient pour un nœud de l'expression, sous-requêtes
/// comprises : chaque sous-expression, à toute profondeur (rapport n° 38 :
/// `case`, calculs, `||`, fonctions, lectures `json_*` en étaient exclus, et
/// un `session.user_id` sous un `case` échappait au cache partagé).
pub fn any_expr(e: &CExpr, pred: &dyn Fn(&CExpr) -> bool) -> bool {
    pred(e) || any_child(e, &|x| any_expr(x, pred), &|q| any_query(q, pred))
}

/// Vrai si `f` tient pour une sous-expression directe de `e`, ou `fq` pour
/// une de ses sous-requêtes. Le `match` nomme chaque variante, sans `_ =>` :
/// une variante ajoutée à `CExpr` ne compile pas tant qu'elle n'est pas
/// rangée ici.
pub fn any_child(e: &CExpr, f: &dyn Fn(&CExpr) -> bool, fq: &dyn Fn(&Query) -> bool) -> bool {
    match e {
        CExpr::Lower(a)
        | CExpr::Length(a)
        | CExpr::Unary(_, a)
        | CExpr::Not(a)
        | CExpr::IsNull(a, _)
        | CExpr::InList(a, _)
        | CExpr::Json(_, a) => f(a),
        CExpr::Coalesce(a, b)
        | CExpr::Cmp(_, a, b)
        | CExpr::Arith(_, a, b)
        | CExpr::Round(_, a, b)
        | CExpr::Contains(a, b)
        | CExpr::ContainsAll(a, b)
        | CExpr::StartsWith(a, b)
        | CExpr::Only(a, b) => f(a) || f(b),
        CExpr::And(v) | CExpr::Or(v) | CExpr::Concat(v) | CExpr::Text(_, v) | CExpr::Ext(_, v) => v.iter().any(f),
        CExpr::Case(whens, els) => whens.iter().any(|(c, v)| f(c) || f(v)) || f(els),
        CExpr::Exists { query, .. } | CExpr::Array(query) | CExpr::Scalar(query) => fq(query),
        CExpr::Const(_)
        | CExpr::Param(_)
        | CExpr::SessionUser
        | CExpr::SessionVisitor
        | CExpr::Col { .. }
        | CExpr::Now
        | CExpr::Today
        | CExpr::SeriesValue(_)
        | CExpr::EachValue(_)
        | CExpr::EachIndex(_)
        | CExpr::Distance(_)
        | CExpr::Interval(_)
        | CExpr::Decimal(..)
        | CExpr::Agg(_)
        | CExpr::GroupKey(_) => false,
    }
}

/// Vrai si `pred` tient pour un nœud des conditions et des accès de la
/// requête (ce qui choisit les lignes), sous-requêtes comprises.
pub fn any_query(q: &Query, pred: &dyn Fn(&CExpr) -> bool) -> bool {
    each_query_cond(q, &|x| any_expr(x, pred))
}

/// Vrai si `pred` tient pour un nœud de toute la requête : conditions,
/// accès, projection, groupement, agrégats et tri (comme `query_slots`).
pub fn any_query_all(q: &Query, pred: &dyn Fn(&CExpr) -> bool) -> bool {
    each_query_expr(q, &|x| any_expr_all(x, pred))
}

/// `any_expr`, mais une sous-requête est lue en entier (`any_query_all`).
pub fn any_expr_all(e: &CExpr, pred: &dyn Fn(&CExpr) -> bool) -> bool {
    pred(e) || any_child(e, &|x| any_expr_all(x, pred), &|q| any_query_all(q, pred))
}

/// Vrai si `f` tient pour une expression de premier niveau de la requête
/// (sans descendre : `f` décide).
pub fn each_query_expr(q: &Query, f: &dyn Fn(&CExpr) -> bool) -> bool {
    each_query_cond(q, f)
        || q.group_by.iter().chain(&q.project).any(f)
        || q.aggs.iter().any(|a| a.arg.iter().chain(&a.filter).any(f))
        || q.sort.iter().any(|k| f(&k.expr))
}

/// Vrai si `f` tient pour une condition ou un accès de premier niveau de la
/// requête : ce qui choisit les lignes, pas ce qui en est rendu.
pub fn each_query_cond(q: &Query, f: &dyn Fn(&CExpr) -> bool) -> bool {
    q.pre.iter().any(f)
        || q.series_exprs().any(f)
        || q.steps.iter().any(|s| {
            (match &s.access {
                Access::Point { id } => f(id),
                Access::Scan => false,
                Access::Range { eq, lo, hi, prefix, .. } => {
                    eq.iter().chain(prefix).any(f) || [lo, hi].into_iter().flatten().any(|b| f(&b.0))
                }
                Access::Search { .. } => s.access.exprs().into_iter().any(f),
            }) || s.on.iter().chain(&s.post).any(f)
        })
}

/// Emplacements référencés par une expression, sous-requêtes comprises.
pub fn slots_of(e: &CExpr, out: &mut Vec<usize>) {
    match e {
        CExpr::Col { slot, .. }
        | CExpr::SeriesValue(slot)
        | CExpr::EachValue(slot)
        | CExpr::EachIndex(slot)
        | CExpr::Distance(slot) => {
            if !out.contains(slot) {
                out.push(*slot);
            }
        }
        CExpr::Lower(a)
        | CExpr::Length(a)
        | CExpr::Unary(_, a)
        | CExpr::Not(a)
        | CExpr::IsNull(a, _)
        | CExpr::InList(a, _)
        | CExpr::Json(_, a) => slots_of(a, out),
        CExpr::Coalesce(a, b)
        | CExpr::Cmp(_, a, b)
        | CExpr::Arith(_, a, b)
        | CExpr::Round(_, a, b)
        | CExpr::Contains(a, b)
        | CExpr::ContainsAll(a, b)
        | CExpr::StartsWith(a, b)
        | CExpr::Only(a, b) => {
            slots_of(a, out);
            slots_of(b, out);
        }
        CExpr::And(v) | CExpr::Or(v) | CExpr::Concat(v) | CExpr::Text(_, v) | CExpr::Ext(_, v) => {
            v.iter().for_each(|x| slots_of(x, out))
        }
        CExpr::Case(whens, els) => {
            for (c, v) in whens {
                slots_of(c, out);
                slots_of(v, out);
            }
            slots_of(els, out);
        }
        CExpr::Exists { query, .. } | CExpr::Array(query) | CExpr::Scalar(query) => query_slots(query, out),
        CExpr::Const(_)
        | CExpr::Interval(_)
        | CExpr::Decimal(..)
        | CExpr::Param(_)
        | CExpr::SessionUser
        | CExpr::SessionVisitor
        | CExpr::Now
        | CExpr::Today
        | CExpr::Agg(_)
        | CExpr::GroupKey(_) => {}
    }
}

fn query_slots(q: &Query, out: &mut Vec<usize>) {
    q.pre.iter().chain(q.series_exprs()).for_each(|x| slots_of(x, out));
    for s in &q.steps {
        match &s.access {
            Access::Point { id } => slots_of(id, out),
            Access::Scan => {}
            Access::Range { eq, lo, hi, prefix, .. } => {
                eq.iter().chain(prefix).for_each(|x| slots_of(x, out));
                for b in [lo, hi].into_iter().flatten() {
                    slots_of(&b.0, out);
                }
            }
            Access::Search { .. } => s.access.exprs().into_iter().for_each(|x| slots_of(x, out)),
        }
        s.on.iter().chain(&s.post).for_each(|x| slots_of(x, out));
    }
    q.group_by.iter().chain(&q.project).for_each(|x| slots_of(x, out));
    for a in &q.aggs {
        a.arg.iter().chain(&a.filter).for_each(|x| slots_of(x, out));
    }
    q.sort.iter().for_each(|k| slots_of(&k.expr, out));
}

/// Tables lues par une expression (sous-requêtes).
pub fn expr_tables(e: &CExpr, out: &mut BTreeSet<usize>) {
    match e {
        CExpr::Lower(a)
        | CExpr::Length(a)
        | CExpr::Unary(_, a)
        | CExpr::Not(a)
        | CExpr::IsNull(a, _)
        | CExpr::InList(a, _)
        | CExpr::Json(_, a) => expr_tables(a, out),
        CExpr::Coalesce(a, b)
        | CExpr::Cmp(_, a, b)
        | CExpr::Arith(_, a, b)
        | CExpr::Round(_, a, b)
        | CExpr::Contains(a, b)
        | CExpr::ContainsAll(a, b)
        | CExpr::StartsWith(a, b)
        | CExpr::Only(a, b) => {
            expr_tables(a, out);
            expr_tables(b, out);
        }
        CExpr::And(v) | CExpr::Or(v) | CExpr::Concat(v) | CExpr::Text(_, v) | CExpr::Ext(_, v) => {
            v.iter().for_each(|x| expr_tables(x, out))
        }
        CExpr::Case(whens, els) => {
            for (c, v) in whens {
                expr_tables(c, out);
                expr_tables(v, out);
            }
            expr_tables(els, out);
        }
        CExpr::Exists { query, .. } | CExpr::Array(query) | CExpr::Scalar(query) => query_tables(query, out),
        _ => {}
    }
}

pub fn query_tables(q: &Query, out: &mut BTreeSet<usize>) {
    q.pre.iter().chain(q.series_exprs()).for_each(|x| expr_tables(x, out));
    for s in &q.steps {
        out.insert(s.table);
        match &s.access {
            Access::Point { id } => expr_tables(id, out),
            Access::Scan => {}
            Access::Range { eq, lo, hi, prefix, .. } => {
                eq.iter().chain(prefix).for_each(|x| expr_tables(x, out));
                for b in [lo, hi].into_iter().flatten() {
                    expr_tables(&b.0, out);
                }
            }
            Access::Search { .. } => s.access.exprs().into_iter().for_each(|x| expr_tables(x, out)),
        }
        s.on.iter().chain(&s.post).for_each(|x| expr_tables(x, out));
    }
    q.group_by.iter().chain(&q.project).for_each(|x| expr_tables(x, out));
    for a in &q.aggs {
        a.arg.iter().chain(&a.filter).for_each(|x| expr_tables(x, out));
    }
    // Une clé de tri est une expression comme une autre.
    q.sort.iter().for_each(|k| expr_tables(&k.expr, out));
}

fn flatten_and(e: CExpr, out: &mut Vec<CExpr>) {
    match e {
        CExpr::And(v) => v.into_iter().for_each(|x| flatten_and(x, out)),
        other => out.push(other),
    }
}

fn flip(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Lt => CmpOp::Gt,
        CmpOp::Le => CmpOp::Ge,
        CmpOp::Gt => CmpOp::Lt,
        CmpOp::Ge => CmpOp::Le,
        o => o,
    }
}

impl<'a> Compiler<'a> {
    pub fn err(&mut self, code: &'static str, span: Span, msg: impl Into<String>, fix: impl Into<String>) {
        let file = self.files.get(span.file as usize).cloned().unwrap_or_default();
        self.errs.push(Diagnostic::new(code, &file, span, msg, fix));
    }

    fn tname(&self, ty: ColType) -> String {
        type_name(&self.schema, ty)
    }

    pub fn resolve_type(&mut self, id: &Ident) -> Option<ColType> {
        Some(match id.name.as_str() {
            "id" => ColType::Id,
            "int" => ColType::Int,
            "bool" => ColType::Bool,
            "text" => ColType::Text,
            "date" => ColType::Date,
            "timestamp" => ColType::Timestamp,
            "file" => ColType::File,
            "json" => ColType::Json,
            // L'analyseur rend `decimal(s)` d'un seul tenant, `s` de 1 à 9.
            other if other.starts_with("decimal(") => {
                let scale = other.strip_prefix("decimal(")?.strip_suffix(')')?.parse::<u8>().ok()?;
                if !(1..=value::DECIMAL_MAX_SCALE).contains(&scale) {
                    return None;
                }
                ColType::Decimal(scale)
            }
            other => {
                if let Some(i) = self.schema.enums.iter().position(|e| e.0 == other) {
                    ColType::Enum(i as u16)
                } else {
                    let hint = match other {
                        "integer" | "bigint" | "smallint" | "serial" | "number" => {
                            "use `int` (or `id` for an identifier)"
                        }
                        "boolean" => "use `bool`",
                        "varchar" | "string" | "char" | "uuid" => "use `text`",
                        "datetime" | "timestamptz" => "use `timestamp`",
                        "decimal" => {
                            "a decimal says how many digits follow the point: write `decimal(2)` (1 to 9); it is exact, never a floating-point number"
                        }
                        "float" | "double" | "real" | "numeric" | "money" => {
                            "there are no floating-point numbers; use `decimal(s)`, an exact number with `s` digits after the point (`price decimal(2)`), or `int`"
                        }
                        "jsonb" => {
                            "write `json`: a JSON document, stored compact, read with `json_text`, `json_int`, `json_decimal`, `json_bool` and `json_get`"
                        }
                        "interval" => {
                            "an `interval` exists only inside an expression, never as a column or a parameter: store or pass an `int` (a number of minutes, say) and write `:n * interval '1 minute'`"
                        }
                        "blob" | "bytea" | "binary" | "bytes" | "image" | "attachment" => {
                            "use `file`: an uploaded file, with its name, size and content"
                        }
                        _ => {
                            "types are `id`, `int`, `decimal(s)`, `bool`, `text`, `date`, `timestamp`, `file`, `json` or a declared `enum`"
                        }
                    };
                    self.err("E0208", id.span, format!("unknown type `{other}`"), hint);
                    return None;
                }
            }
        })
    }

    /// Convertit un littéral vers un type attendu.
    pub fn literal(&mut self, e: &Expr, hint: Option<ColType>) -> Option<Typed> {
        let (v, ty) = match (&e.kind, hint) {
            (ExprKind::Null, h) => {
                return Some(Typed {
                    e: CExpr::Const(Value::Null),
                    ty: h,
                    nullable: true,
                });
            }
            (ExprKind::Bool(b), _) => (Value::Bool(*b), ColType::Bool),
            (ExprKind::Int(n), Some(ColType::Id)) => {
                if *n < 0 {
                    self.err("E0205", e.span, "an `id` cannot be negative", "use a positive number");
                    return None;
                }
                (Value::Id(*n as u64), ColType::Id)
            }
            // Un nombre entier là où un décimal est attendu : la même valeur,
            // à son échelle.
            (ExprKind::Int(n), Some(ColType::Decimal(s))) => {
                match n.checked_mul(value::pow10(s)) {
                    Some(v) => (Value::Int(v), ColType::Decimal(s)),
                    None => {
                        self.err(
                        "E0205",
                        e.span,
                        format!("{n} does not fit in a `decimal({s})`"),
                        format!("a `decimal({s})` is stored on 64 bits with {s} digits after the point: use a smaller value"),
                    );
                        return None;
                    }
                }
            }
            (ExprKind::Int(n), _) => (Value::Int(*n), ColType::Int),
            // Un littéral décimal prend l'échelle attendue s'il a au plus
            // autant de décimales ; sans décimal attendu, la sienne.
            (ExprKind::Dec(n, k), h) => {
                let s = match h {
                    Some(ColType::Decimal(s)) => s,
                    _ => *k,
                };
                let mut shown = String::new();
                value::format_decimal(*n, *k, &mut shown);
                if *k > s {
                    let mut rounded = String::new();
                    if let Some(r) = value::round_div(i128::from(*n), i128::from(value::pow10(*k - s))) {
                        value::format_decimal(r, s, &mut rounded);
                    }
                    self.err(
                        "E0205",
                        e.span,
                        format!("`{shown}` has {k} digits after the point, but a `decimal({s})` is expected"),
                        format!("a `decimal({s})` holds at most {s} digit(s) after the point and nothing is rounded silently: write `{rounded}` only if that rounded value is what you mean; to keep `{shown}` exactly, give the receiving side {k} digits (declare it `decimal({k})`, or write `round(<value>, {k})` for a computed value)"),
                    );
                    return None;
                }
                match n.checked_mul(value::pow10(s - *k)) {
                    Some(v) => (Value::Int(v), ColType::Decimal(s)),
                    None => {
                        self.err(
                            "E0205",
                            e.span,
                            format!("`{shown}` does not fit in a `decimal({s})`"),
                            format!("a `decimal({s})` is stored on 64 bits with {s} digits after the point: use a smaller value"),
                        );
                        return None;
                    }
                }
            }
            (ExprKind::Str(s), Some(ColType::Enum(en))) => {
                let vals = &self.enum_vals[en as usize];
                match vals.iter().position(|v| v == s) {
                    Some(r) => (Value::Enum(r as u8), ColType::Enum(en)),
                    None => {
                        let name = self.schema.enums[en as usize].0.clone();
                        let list = vals.iter().map(|v| format!("'{v}'")).collect::<Vec<_>>().join(", ");
                        self.err(
                            "E0205",
                            e.span,
                            format!("'{s}' is not a value of enum `{name}`"),
                            format!("use one of {list}"),
                        );
                        return None;
                    }
                }
            }
            (ExprKind::Str(s), Some(ColType::Date)) => match value::parse_date(s) {
                Some(d) => (Value::Date(d), ColType::Date),
                None => {
                    self.err(
                        "E0205",
                        e.span,
                        format!("'{s}' is not a date"),
                        "write dates as 'YYYY-MM-DD'",
                    );
                    return None;
                }
            },
            (ExprKind::Str(s), Some(ColType::Timestamp)) => match value::parse_timestamp(s) {
                Some(t) => (Value::Ts(t), ColType::Timestamp),
                None => {
                    self.err(
                        "E0205",
                        e.span,
                        format!("'{s}' is not a timestamp"),
                        "write timestamps as RFC 3339: '2026-01-31T10:00:00Z'",
                    );
                    return None;
                }
            },
            // Un document écrit en littéral là où un `json` est attendu :
            // vérifié et rangé compact dès la compilation.
            (ExprKind::Str(s), Some(ColType::Json)) => match lingot_syntax::json::canonical(s) {
                // Le document `null` est la valeur nulle à toutes les entrées
                // (rapport n° 29, M3) : le littéral le dit en clair.
                Some(c) if c == "null" => {
                    self.err(
                        "E0205",
                        e.span,
                        format!("'{s}' is the JSON document `null`, which a `json` holds as the null value"),
                        "write `null` without quotes; a JSON `null` inside a document stays: `'{\"a\": null}'`, `'[null]'`",
                    );
                    return None;
                }
                Some(c) => (Value::Text(c.into()), ColType::Json),
                None => {
                    self.err(
                        "E0205",
                        e.span,
                        format!("'{s}' is not a valid `json` value"),
                        format!(
                            "write one JSON document (RFC 8259) in quotes, without a key twice in one object and at most {} bytes once compact: `'{{\"a\": [1, 2]}}'`, `'\"text\"'`, `'[]'`; an apostrophe inside is written `''`",
                            lingot_syntax::json::DOC_MAX_BYTES
                        ),
                    );
                    return None;
                }
            },
            (ExprKind::Str(s), _) => (Value::text(s), ColType::Text),
            _ => return None,
        };
        Some(Typed {
            e: CExpr::Const(v),
            ty: Some(ty),
            nullable: false,
        })
    }

    /// `lit` est un littéral décimal plus fin que l'autre côté (`other`, de
    /// type `ty`) d'un `+`, d'un `-` ou d'une comparaison : E0205, avec une
    /// correction qui garde la valeur (l'autre littéral réécrit à la plus
    /// grande échelle, ou `round` de l'autre côté). Rend `true` si refusé.
    fn scale_clash(&mut self, lit: &Expr, other: &Expr, ty: Option<ColType>) -> bool {
        let (ExprKind::Dec(n, k), Some(ColType::Decimal(s))) = (&lit.kind, ty) else {
            return false;
        };
        let k = *k;
        if k <= s {
            return false;
        }
        let mut shown = String::new();
        value::format_decimal(*n, k, &mut shown);
        let fix = match other.kind {
            ExprKind::Dec(m, j) => {
                let (mut before, mut after) = (String::new(), String::new());
                value::format_decimal(m, j, &mut before);
                match m.checked_mul(value::pow10(k - j)) {
                    Some(w) => {
                        value::format_decimal(w, k, &mut after);
                        format!(
                            "write `{after}` instead of `{before}`: both sides then have {k} digits after the point, and no value changes"
                        )
                    }
                    None => format!(
                        "`{before}` does not fit with {k} digits after the point: write `{shown}` with {j} digit(s), knowing that this changes its value"
                    ),
                }
            }
            _ => format!(
                "bring the other side to {k} digits: `round(<the decimal({s}) value>, {k})` is exact and keeps `{shown}` as written; {DECIMAL_FIX}"
            ),
        };
        self.err(
            "E0205",
            lit.span,
            format!("`{shown}` has {k} digits after the point, but a `decimal({s})` is expected"),
            fix,
        );
        true
    }

    fn mismatch(&mut self, span: Span, what: &str, want: ColType, got: Option<ColType>) {
        let w = self.tname(want);
        let g = got.map(|t| self.tname(t)).unwrap_or_else(|| "null".into());
        self.err(
            "E0205",
            span,
            format!("{what}: expected `{w}`, found `{g}`"),
            if got == Some(ColType::Interval) {
                INTERVAL_FIX.to_string()
            } else if got == Some(ColType::Json) {
                format!("a `json` value never becomes a `{w}` silently; {JSON_FIX}")
            } else if want == ColType::Json {
                "pass a `json` value: a `json` column or parameter, `json_get(j, '/path')`, or a document in quotes (`'{\"a\": 1}'`); a `text` never becomes `json` silently".to_string()
            } else if let (ColType::Decimal(s), Some(ColType::Decimal(_))) = (want, got) {
                format!("change the scale explicitly: `round(<value>, {s})`; {DECIMAL_FIX}")
            } else if let (ColType::Int, Some(ColType::Decimal(_))) = (want, got) {
                format!("a decimal never becomes an `int` silently: write `round(<value>, 0)`; {DECIMAL_FIX}")
            } else {
                format!("use a value of type `{w}`; types never convert implicitly")
            },
        );
    }

    /// Un `int` là où un `decimal(s)` est attendu : la même valeur, à cette
    /// échelle. Exact ; une valeur trop grande arrête l'exécution
    /// (`overflow`).
    fn promote(&mut self, unit: &mut Unit, t: Typed, s: u8) -> Typed {
        unit.arith = true;
        let e = match t.e {
            CExpr::Const(Value::Int(n)) if n.checked_mul(value::pow10(s)).is_some() => {
                CExpr::Decimal(n * value::pow10(s), s)
            }
            e => CExpr::Unary(UnOp::Scale(s), Box::new(e)),
        };
        Typed {
            e,
            ty: Some(ColType::Decimal(s)),
            nullable: t.nullable,
        }
    }

    pub(crate) fn want_bool(&mut self, t: &Typed, span: Span, what: &str) -> bool {
        if t.ty == Some(ColType::Bool) {
            true
        } else {
            let g = t.ty.map(|x| self.tname(x)).unwrap_or_else(|| "null".into());
            self.err(
                "E0205",
                span,
                format!("{what} must be a boolean, found `{g}`"),
                "write a condition, for example `col = value`, `col is not null` or `exists (...)`",
            );
            false
        }
    }

    /// Compile une expression scalaire.
    #[allow(clippy::too_many_arguments)]
    pub fn expr(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        e: &Expr,
        hint: Option<ColType>,
        aggs: &mut Option<&mut Vec<AggSpec>>,
    ) -> Option<Typed> {
        let file_ok = std::mem::take(&mut self.file_ok);
        let t = self.expr_inner(unit, scopes, penv, e, hint, aggs)?;
        // Un fichier ne se lit nu que là où l'appelant l'a prévu.
        if t.ty == Some(ColType::File) && !file_ok && matches!(e.kind, ExprKind::Param(_) | ExprKind::Column { .. }) {
            self.err(
                "E0219",
                e.span,
                "a `file` cannot be read, compared, computed or returned here",
                FILE_FIX,
            );
            return None;
        }
        // Un `int` là où un décimal est attendu est promu, sans perte.
        if let (Some(ColType::Decimal(s)), Some(ColType::Int)) = (hint, t.ty)
            && !matches!(t.e, CExpr::Const(Value::Null))
        {
            return Some(self.promote(unit, t, s));
        }
        Some(t)
    }

    #[allow(clippy::too_many_arguments)]
    fn expr_inner(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        e: &Expr,
        hint: Option<ColType>,
        aggs: &mut Option<&mut Vec<AggSpec>>,
    ) -> Option<Typed> {
        match &e.kind {
            ExprKind::Null | ExprKind::Bool(_) | ExprKind::Int(_) | ExprKind::Dec(..) | ExprKind::Str(_) => {
                let mut t = self.literal(e, hint)?;
                // Dans une expression, une constante décimale porte son
                // échelle : le plan l'affiche avec sa virgule.
                if let (CExpr::Const(Value::Int(n)), Some(ColType::Decimal(s))) = (&t.e, t.ty) {
                    t.e = CExpr::Decimal(*n, s);
                }
                Some(t)
            }
            ExprKind::Param(name) => match penv {
                PEnv::Pred(map) => match map.get(name) {
                    Some(t) => Some(t.clone()),
                    None => {
                        let known = map.keys().map(|k| format!("`:{k}`")).collect::<Vec<_>>().join(", ");
                        self.err(
                            "E0203",
                            e.span,
                            format!("unknown parameter `:{name}` in a predicate or a function"),
                            format!("a predicate or a function reads only its own parameters ({known}); add `{name} <type>` to its parameter list"),
                        );
                        None
                    }
                },
                PEnv::Unit => match unit.params.iter().position(|p| p.name == *name) {
                    Some(i) => {
                        let p = &unit.params[i];
                        let nullable = p.nullable && !unit.not_null.contains(&i);
                        // Une variable faite de littéraux, là où une
                        // énumération est attendue : chaque littéral devient
                        // la valeur de l'énumération, comme écrit sur place.
                        if let Some(ColType::Enum(en)) = hint
                            && p.ty == ColType::Text
                            && let Some((_, lits)) = unit.text_lets.iter().find(|l| l.0 == i)
                        {
                            let vals = &self.enum_vals[en as usize];
                            let ranks: Option<Vec<usize>> =
                                lits.iter().map(|l| vals.iter().position(|v| v == l)).collect();
                            if let Some(ranks) = ranks {
                                let whens = lits
                                    .iter()
                                    .zip(ranks)
                                    .map(|(l, r)| {
                                        let is = CExpr::Cmp(
                                            CmpOp::Eq,
                                            Box::new(CExpr::Param(i)),
                                            Box::new(CExpr::Const(Value::text(l))),
                                        );
                                        (is, CExpr::Const(Value::Enum(r as u8)))
                                    })
                                    .collect();
                                return Some(Typed {
                                    e: CExpr::Case(whens, Box::new(CExpr::Const(Value::Null))),
                                    ty: Some(ColType::Enum(en)),
                                    nullable,
                                });
                            }
                        }
                        Some(Typed {
                            e: CExpr::Param(i),
                            ty: Some(p.ty),
                            nullable,
                        })
                    }
                    None if unit.failed_lets.contains(name) => None,
                    None => {
                        let known = unit
                            .params
                            .iter()
                            .map(|p| format!("`:{}`", p.name))
                            .collect::<Vec<_>>()
                            .join(", ");
                        self.err(
                            "E0203",
                            e.span,
                            format!("unknown parameter `:{name}`"),
                            if known.is_empty() {
                                format!("declare it in the parameter list: `{name} <type>`")
                            } else {
                                format!("declare `{name} <type>` in the parameter list, or use one of {known}")
                            },
                        );
                        None
                    }
                },
            },
            ExprKind::SessionUserId => Some(Typed {
                e: CExpr::SessionUser,
                ty: Some(ColType::Id),
                nullable: !unit.authenticated,
            }),
            ExprKind::SessionVisitor => Some({
                self.uses_visitor = true;
                Typed {
                    e: CExpr::SessionVisitor,
                    ty: Some(ColType::Text),
                    nullable: true,
                }
            }),
            ExprKind::Column { table, name } => self.column(scopes, table.as_deref(), name, e.span),
            ExprKind::Call {
                name,
                args,
                star,
                filter,
            } => self.call(unit, scopes, penv, e, name, args, *star, filter.as_deref(), aggs),
            ExprKind::Not(inner) => {
                let t = self.expr(unit, scopes, penv, inner, Some(ColType::Bool), aggs)?;
                if !self.want_bool(&t, inner.span, "operand of `not`") {
                    return None;
                }
                Some(Typed {
                    e: CExpr::Not(Box::new(t.e)),
                    ty: Some(ColType::Bool),
                    nullable: t.nullable,
                })
            }
            ExprKind::And(l, r) | ExprKind::Or(l, r) => {
                let is_and = matches!(e.kind, ExprKind::And(..));
                let a = self.expr(unit, scopes, penv, l, Some(ColType::Bool), aggs);
                let b = self.expr(unit, scopes, penv, r, Some(ColType::Bool), aggs);
                let (a, b) = (a?, b?);
                let word = if is_and { "operand of `and`" } else { "operand of `or`" };
                if !self.want_bool(&a, l.span, word) | !self.want_bool(&b, r.span, word) {
                    return None;
                }
                let mut parts = Vec::new();
                for x in [a.e, b.e] {
                    match (is_and, x) {
                        (true, CExpr::And(v)) | (false, CExpr::Or(v)) => parts.extend(v),
                        (_, x) => parts.push(x),
                    }
                }
                Some(Typed {
                    e: if is_and { CExpr::And(parts) } else { CExpr::Or(parts) },
                    ty: Some(ColType::Bool),
                    nullable: a.nullable || b.nullable,
                })
            }
            ExprKind::Cmp(op, l, r) => {
                let (a, b) = self.pair(unit, scopes, penv, l, r, Some(*op), aggs)?;
                Some(Typed {
                    e: CExpr::Cmp(*op, Box::new(a.e), Box::new(b.e)),
                    ty: Some(ColType::Bool),
                    nullable: a.nullable || b.nullable,
                })
            }
            ExprKind::Arith(op, l, r) => self.arith(unit, scopes, penv, e.span, *op, l, r, aggs),
            ExprKind::Concat(l, r) => {
                let a = self.expr(unit, scopes, penv, l, None, aggs);
                let b = self.expr(unit, scopes, penv, r, None, aggs);
                let (a, b) = (a?, b?);
                if self.json_refused(a.ty, l.span, "operand of `||`")
                    | self.json_refused(b.ty, r.span, "operand of `||`")
                {
                    return None;
                }
                if a.ty != Some(ColType::Text) && b.ty != Some(ColType::Text) && a.ty.is_some() && b.ty.is_some() {
                    let (na, nb) = (self.tname(a.ty?), self.tname(b.ty?));
                    self.err(
                        "E0205",
                        e.span,
                        format!("cannot apply `||` to `{na}` and `{nb}`: one side must be a `text`"),
                        "`||` joins texts; start from a text, for example `'' || a || b`: an `int`, a decimal, a `date`, a `timestamp` or an enum next to a text is converted",
                    );
                    return None;
                }
                let (a, b) = (self.concat_part(a, l), self.concat_part(b, r));
                let (a, b) = (a?, b?);
                let mut parts = Vec::new();
                for x in [a.e, b.e] {
                    match x {
                        CExpr::Concat(v) => parts.extend(v),
                        x => parts.push(x),
                    }
                }
                unit.arith = true;
                Some(Typed {
                    e: CExpr::Concat(parts),
                    ty: Some(ColType::Text),
                    nullable: a.nullable || b.nullable,
                })
            }
            ExprKind::Interval { micros, .. } => Some(Typed {
                e: CExpr::Interval(*micros),
                ty: Some(ColType::Interval),
                nullable: false,
            }),
            ExprKind::Extract { field, expr } => {
                let t = self.expr(unit, scopes, penv, expr, None, aggs)?;
                // Champs admis pour ce type.
                let allowed: &[Part] = match t.ty {
                    Some(ColType::Timestamp) => &Part::ALL,
                    Some(ColType::Date) => &[Part::Year, Part::Month, Part::Day, Part::Dow],
                    Some(ColType::Interval) => &[Part::Epoch],
                    _ => &[],
                };
                let fix = "fields of a `timestamp`: `year`, `month`, `day`, `hour`, `minute`, `second`, `dow` (0 = Sunday), `epoch`; of a `date`: `year`, `month`, `day`, `dow`; of an `interval`: `epoch` (whole seconds)";
                let g = t.ty.map(|x| self.tname(x)).unwrap_or_else(|| "null".into());
                if allowed.is_empty() || matches!(t.e, CExpr::Const(Value::Null)) {
                    self.err(
                        "E0205",
                        expr.span,
                        format!("cannot `extract` from `{g}`: it reads a `timestamp`, a `date` or an `interval`"),
                        fix,
                    );
                    return None;
                }
                let Some(part) = allowed.iter().copied().find(|p| p.name() == field.name) else {
                    let list = allowed
                        .iter()
                        .map(|p| format!("`{}`", p.name()))
                        .collect::<Vec<_>>()
                        .join(", ");
                    self.err(
                        "E0205",
                        field.span,
                        format!("`extract` has no field `{}` for `{g}`", field.name),
                        format!("fields of `{g}`: {list}; {fix}"),
                    );
                    return None;
                };
                Some(Typed {
                    e: CExpr::Unary(UnOp::Extract(part), Box::new(t.e)),
                    ty: Some(ColType::Int),
                    nullable: t.nullable,
                })
            }
            ExprKind::Neg(inner) => {
                let t = self.expr(unit, scopes, penv, inner, None, aggs)?;
                if self.json_refused(t.ty, inner.span, "operand of unary `-`") {
                    return None;
                }
                if scale_of(t.ty).is_none() || matches!(t.e, CExpr::Const(Value::Null)) {
                    let g = t.ty.map(|x| self.tname(x)).unwrap_or_else(|| "null".into());
                    self.err(
                        "E0205",
                        inner.span,
                        format!("cannot negate `{g}`: unary `-` applies to an `int` or a decimal"),
                        "negate an `int` or a decimal value; to go back in time subtract days from a date: `today() - 7`",
                    );
                    return None;
                }
                unit.arith = true;
                Some(Typed {
                    e: CExpr::Arith(ArithOp::Sub, Box::new(CExpr::Const(Value::Int(0))), Box::new(t.e)),
                    ty: t.ty,
                    nullable: t.nullable,
                })
            }
            ExprKind::Between(x, lo, hi) => {
                let (a, l) = self.pair(unit, scopes, penv, x, lo, None, aggs)?;
                let (a2, h) = self.pair(unit, scopes, penv, x, hi, None, aggs)?;
                Some(Typed {
                    e: CExpr::And(vec![
                        CExpr::Cmp(CmpOp::Ge, Box::new(a.e), Box::new(l.e)),
                        CExpr::Cmp(CmpOp::Le, Box::new(a2.e), Box::new(h.e)),
                    ]),
                    ty: Some(ColType::Bool),
                    nullable: a.nullable || l.nullable || h.nullable,
                })
            }
            ExprKind::IsAbsent { expr, negated } => {
                // Issue #11 : le drapeau caché `<p> is absent`, rangé après
                // les paramètres déclarés d'une action.
                let found = match (&expr.kind, penv) {
                    (ExprKind::Param(p), PEnv::Unit) => unit.params.iter().position(|x| x.name == absent_flag(p)),
                    _ => None,
                };
                let Some(i) = found else {
                    self.err(
                        "E0203",
                        expr.span,
                        "`is absent` tests an action parameter declared `= absent`",
                        "declare the parameter `name type = absent` in the action and write `:name is absent` (or `is not absent`); elsewhere, test the value with `is null`",
                    );
                    return None;
                };
                let flag = CExpr::Param(i);
                Some(Typed {
                    e: if *negated { CExpr::Not(Box::new(flag)) } else { flag },
                    ty: Some(ColType::Bool),
                    nullable: false,
                })
            }
            ExprKind::IsNull { expr, negated } => {
                // « Ce fichier existe-t-il ? » (banc n° 1) : `f is [not]
                // null` sur une colonne ou un paramètre `file` se lit comme
                // `file_size(f) is [not] null`.
                self.file_ok = matches!(expr.kind, ExprKind::Param(_) | ExprKind::Column { .. });
                let t = self.expr(unit, scopes, penv, expr, None, aggs);
                self.file_ok = false;
                let mut t = t?;
                if t.ty == Some(ColType::File) {
                    t = Typed {
                        e: CExpr::Unary(UnOp::FileSize, Box::new(t.e)),
                        ty: Some(ColType::Int),
                        nullable: t.nullable,
                    };
                }
                // Dans un `where`, un `json` ne se lit qu'à travers une
                // fonction `json_*` : `json_get(x.data, '/a') is null`.
                if self.in_where > 0 && t.ty == Some(ColType::Json) && !matches!(t.e, CExpr::Json(..)) {
                    self.err(
                        "E0223",
                        expr.span,
                        "a `json` value is tested in a `where` or a join condition only through a `json_*` function",
                        format!("filter on a part of the document (`json_text(x.data, '/status') = 'ok'`, `json_get(x.data, '/items') is not null`), or keep the fact in its own column; {JSON_FIX}"),
                    );
                    return None;
                }
                Some(Typed {
                    e: CExpr::IsNull(Box::new(t.e), *negated),
                    ty: Some(ColType::Bool),
                    nullable: false,
                })
            }
            ExprKind::InList(x, items) => {
                let t = self.expr(unit, scopes, penv, x, None, aggs)?;
                if self.json_refused(t.ty, x.span, "operand of `in (...)`") {
                    return None;
                }
                let Some(ty) = t.ty else {
                    self.err(
                        "E0205",
                        x.span,
                        "`null in (...)` is never true",
                        "test a column or a parameter",
                    );
                    return None;
                };
                let mut vals = Vec::new();
                for it in items {
                    if !lit_kind(it) || matches!(it.kind, ExprKind::Null) {
                        self.err(
                            "E0205",
                            it.span,
                            "`in (...)` accepts only non-null literals",
                            "list literal values: `x in ('a', 'b')`; a parameter cannot be a list: call the view once per value",
                        );
                        return None;
                    }
                    let l = self.literal(it, Some(ty))?;
                    if l.ty != Some(ty) {
                        self.mismatch(it.span, "value in `in (...)`", ty, l.ty);
                        return None;
                    }
                    if let CExpr::Const(v) = l.e {
                        vals.push(v);
                    }
                }
                Some(Typed {
                    e: CExpr::InList(Box::new(t.e), vals),
                    ty: Some(ColType::Bool),
                    nullable: t.nullable,
                })
            }
            ExprKind::Exists { select, negated } => {
                let p = self.select(unit, scopes, penv, select, SelMode::Exists, &[])?;
                Some(Typed {
                    e: CExpr::Exists {
                        query: Box::new(p.query),
                        negated: *negated,
                    },
                    ty: Some(ColType::Bool),
                    nullable: false,
                })
            }
            ExprKind::Case { whens, els } => self.case(unit, scopes, penv, e, whens, els.as_deref(), hint, aggs),
            ExprKind::Scalar(_) => {
                self.err(
                    "E0404",
                    e.span,
                    "`(select ...)` must be a whole selected column of a view: it cannot be compared, combined or used in a condition",
                    "select it alone: `select t.id, (select count(*) from ...) as n from ...`; for a yes/no column select `exists (select 1 from ...) as liked`; in a condition use `exists (select 1 ...)`; in an action read it first: `let n = select count(*) from t x where ...;`",
                );
                None
            }
            ExprKind::Array(_) => {
                self.err(
                    "E0404",
                    e.span,
                    "`array(select ...)` is only allowed as a selected column of a view",
                    "move it to the select list: `select t.id, array(select ...) as items from ...`",
                );
                None
            }
        }
    }

    /// `case when <cond> then <valeur> ... [else <valeur>] end`. Chaque
    /// condition est un booléen, toutes les branches ont le même type ; sans
    /// `else`, la valeur peut être nulle. Les littéraux prennent le type des
    /// autres branches (ou celui qu'attend le contexte).
    #[allow(clippy::too_many_arguments)]
    fn case(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        e: &Expr,
        whens: &[(Expr, Expr)],
        els: Option<&Expr>,
        hint: Option<ColType>,
        aggs: &mut Option<&mut Vec<AggSpec>>,
    ) -> Option<Typed> {
        let mut ok = true;
        let mut conds = Vec::with_capacity(whens.len());
        for (c, _) in whens {
            match self.expr(unit, scopes, penv, c, Some(ColType::Bool), aggs) {
                Some(t) if self.want_bool(&t, c.span, "`when` condition") => conds.push(t.e),
                _ => ok = false,
            }
        }
        let branches: Vec<&Expr> = whens.iter().map(|w| &w.1).chain(els).collect();
        let mut typed: Vec<Option<Typed>> = vec![None; branches.len()];
        // D'abord les branches qui portent leur type, puis les littéraux.
        let mut ty = None;
        for literals in [false, true] {
            for (i, b) in branches.iter().enumerate() {
                if lit_kind(b) != literals {
                    continue;
                }
                match self.expr(unit, scopes, penv, b, ty.or(hint), aggs) {
                    Some(t) => {
                        if !matches!(t.e, CExpr::Const(Value::Null)) {
                            ty = ty.or(t.ty);
                        }
                        typed[i] = Some(t);
                    }
                    None => ok = false,
                }
            }
        }
        if !ok {
            return None;
        }
        let Some(ty) = ty else {
            self.err(
                "E0205",
                e.span,
                "every branch of this `case` is `null`: it has no type",
                "give at least one branch a value: `case when <condition> then 'a' else 'b' end`",
            );
            return None;
        };
        let mut nullable = els.is_none();
        let mut values = Vec::with_capacity(branches.len());
        for (t, b) in typed.into_iter().zip(&branches) {
            let t = t?;
            if t.ty.is_some_and(|x| x != ty) && !matches!(t.e, CExpr::Const(Value::Null)) {
                let (w, g) = (self.tname(ty), t.ty.map(|x| self.tname(x)).unwrap_or_default());
                self.err(
                    "E0205",
                    b.span,
                    format!("branches of `case` have different types: `{w}` and `{g}`"),
                    format!("give every `then` and the `else` a value of type `{w}`; types never convert implicitly (a text is built with `||`)"),
                );
                return None;
            }
            nullable |= t.nullable;
            values.push(t.e);
        }
        let els = if els.is_some() {
            values.pop()?
        } else {
            CExpr::Const(Value::Null)
        };
        Some(Typed {
            e: CExpr::Case(conds.into_iter().zip(values).collect(), Box::new(els)),
            ty: Some(ty),
            nullable,
        })
    }

    /// Opérande de `||` : un texte tel quel ; un `int`, une `date`, un
    /// `timestamp` ou une énumération par sa forme texte. Le reste est refusé.
    fn concat_part(&mut self, t: Typed, x: &Expr) -> Option<Typed> {
        if t.ty.is_none() || matches!(t.e, CExpr::Const(Value::Null)) {
            self.err(
                "E0205",
                x.span,
                "`||` with a literal `null` is always null",
                "remove the operand, or use `coalesce(value, '')` when a value may be null",
            );
            return None;
        }
        self.as_text(t, x.span, "operand of `||`")
    }

    /// Refuse (E0223) un `json` là où il serait comparé, calculé, joint, trié
    /// ou groupé : `what` dit où. Rend `true` si refusé.
    pub(crate) fn json_refused(&mut self, ty: Option<ColType>, span: Span, what: &str) -> bool {
        if ty != Some(ColType::Json) {
            return false;
        }
        self.err(
            "E0223",
            span,
            format!("{what}: a `json` value cannot be compared, computed, joined with `||`, sorted or grouped"),
            JSON_FIX,
        );
        true
    }

    /// Convertit une valeur en texte là où le langage le fait : `||` et le
    /// premier argument de `lpad`.
    fn as_text(&mut self, t: Typed, span: Span, what: &str) -> Option<Typed> {
        let ty = t.ty?;
        let fix = match ty {
            ColType::Text => return Some(t),
            ColType::Int | ColType::Date | ColType::Timestamp | ColType::Enum(_) | ColType::Decimal(_) => {
                return Some(Typed {
                    e: CExpr::Unary(UnOp::ToText(ty), Box::new(t.e)),
                    ty: Some(ColType::Text),
                    nullable: t.nullable,
                });
            }
            ColType::Bool => {
                "a `bool` has no text form: choose the words in the template with `{{#if}}`, or keep them in an enum or a `text` column".to_string()
            }
            ColType::Id if self.link => {
                return Some(Typed {
                    e: CExpr::Unary(UnOp::ToText(ty), Box::new(t.e)),
                    ty: Some(ColType::Text),
                    nullable: t.nullable,
                });
            }
            ColType::Id => {
                "an `id` names a row and is not shown as text here: build links in the template (`href=\"/items/{{x.id}}\"`), in the `redirect` value of an action (`return '/items/' || :id as redirect;`), or put a `text` or `int` reference in a column".to_string()
            }
            ColType::Interval => format!("write whole seconds instead: `extract(epoch from <interval>)`; {INTERVAL_FIX}"),
            ColType::File => FILE_FIX.to_string(),
            ColType::Json => {
                self.json_refused(Some(ty), span, what);
                return None;
            }
        };
        let g = self.tname(ty);
        self.err(
            "E0205",
            span,
            format!("{what}: `{g}` does not convert to `text`"),
            format!("{fix}; only `text`, `int`, decimal, `date`, `timestamp` and enum values are joined"),
        );
        None
    }

    /// Compile une opération arithmétique. Types admis :
    /// - `int op int` pour les cinq opérateurs ;
    /// - `date + int`, `date - int`, `int + date` (des jours), `date - date`
    ///   (un nombre de jours) ;
    /// - `int * interval`, `interval * int`, `interval ± interval` ;
    /// - `timestamp ± interval`, `interval + timestamp`,
    ///   `timestamp - timestamp` (une durée) ;
    /// - `date ± interval` : un instant, compté depuis minuit de ce jour.
    ///
    /// Tout autre mélange est une E0205.
    #[allow(clippy::too_many_arguments)]
    fn arith(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        span: Span,
        op: ArithOp,
        l: &Expr,
        r: &Expr,
        aggs: &mut Option<&mut Vec<AggSpec>>,
    ) -> Option<Typed> {
        // Un littéral texte à côté d'une date se lit comme une date :
        // `:d - '2026-01-01'`. Un nombre reste un `int`.
        // À côté d'un décimal, pour `+` et `-`, un nombre prend son échelle
        // (`x.price + 1`, `x.price - 0.5`) ; pour `*`, il garde la sienne.
        let date_hint = |t: &Typed| {
            t.ty.filter(|x| {
                *x == ColType::Date || (matches!(x, ColType::Decimal(_)) && matches!(op, ArithOp::Add | ArithOp::Sub))
            })
        };
        let (a, b) = if lit_kind(l) && !lit_kind(r) {
            let b = self.expr(unit, scopes, penv, r, None, aggs);
            let hint = b.as_ref().and_then(date_hint);
            if self.scale_clash(l, r, hint) {
                return None;
            }
            let a = self.expr(unit, scopes, penv, l, hint, aggs);
            (a, b)
        } else {
            let a = self.expr(unit, scopes, penv, l, None, aggs);
            let hint = a.as_ref().and_then(date_hint);
            if self.scale_clash(r, l, hint) {
                return None;
            }
            let b = self.expr(unit, scopes, penv, r, hint, aggs);
            (a, b)
        };
        let (mut a, mut b) = (a?, b?);
        let what = format!("operand of `{}`", op.symbol());
        if self.json_refused(a.ty, l.span, &what) | self.json_refused(b.ty, r.span, &what) {
            return None;
        }
        for (t, x) in [(&a, l), (&b, r)] {
            if t.ty.is_none() || matches!(t.e, CExpr::Const(Value::Null)) {
                self.err(
                    "E0205",
                    x.span,
                    format!("`{}` with a literal `null` is always null", op.symbol()),
                    "remove the operation, or use `coalesce(value, 0)` when a value may be null",
                );
                return None;
            }
        }
        use ArithOp::{Add, Mul, Sub};
        use ColType::{Date, Decimal, Int, Interval, Timestamp};
        let mut wall = false;
        let ty = match (op, a.ty?, b.ty?) {
            (_, Int, Int) => Int,
            (Add | Sub, Decimal(x), Decimal(y)) if x == y => Decimal(x),
            (Add | Sub, Decimal(x), Int) => {
                b = self.promote(unit, b, x);
                Decimal(x)
            }
            (Add | Sub, Int, Decimal(y)) => {
                a = self.promote(unit, a, y);
                Decimal(y)
            }
            (Mul, Decimal(x), Int) | (Mul, Int, Decimal(x)) => Decimal(x),
            (Mul, Decimal(x), Decimal(y)) if x + y <= value::DECIMAL_MAX_SCALE => Decimal(x + y),
            (_, ta @ (Decimal(_) | Int), tb @ (Decimal(_) | Int)) => {
                let (na, nb) = (self.tname(ta), self.tname(tb));
                let (msg, fix) = match (op, ta, tb) {
                    (Add | Sub, Decimal(x), Decimal(y)) => (
                        format!("cannot apply `{}` to `{na}` and `{nb}`: the scales differ", op.symbol()),
                        format!(
                            "bring one side to the scale of the other with `round`: `round(<the {} value>, {})` is exact; {DECIMAL_FIX}",
                            if x < y { &na } else { &nb },
                            x.max(y)
                        ),
                    ),
                    (Mul, Decimal(x), Decimal(y)) => (
                        format!(
                            "`{na} * {nb}` would have {} digits after the point; a decimal has 9 at most",
                            x + y
                        ),
                        format!(
                            "reduce one operand first with `round(<value>, s)` so that the two scales add up to 9 at most; {DECIMAL_FIX}"
                        ),
                    ),
                    (ArithOp::Div, ..) => (
                        format!("cannot apply `/` to `{na}` and `{nb}`: a division with a decimal says how it rounds"),
                        format!(
                            "write `round(a / b, s)`, `s` being the digits kept after the point: the exact quotient rounded half away from zero (`round(a / b, 0)` is an `int`); {DECIMAL_FIX}"
                        ),
                    ),
                    _ => (
                        format!("cannot apply `%` to `{na}` and `{nb}`"),
                        format!("`%` applies to two `int` values only; {DECIMAL_FIX}"),
                    ),
                };
                self.err("E0205", span, msg, fix);
                return None;
            }
            (Add | Sub, Date, Int) | (Add, Int, Date) => Date,
            (Sub, Date, Date) => Int,
            (Mul, Int, Interval) | (Mul, Interval, Int) => Interval,
            (Add | Sub, Interval, Interval) => Interval,
            (Add | Sub, Timestamp, Interval) | (Add, Interval, Timestamp) => Timestamp,
            (Sub, Timestamp, Timestamp) => Interval,
            (Add | Sub, Date, Interval) => {
                // Passage d'une date à un instant : l'heure locale de ce
                // jour, décalée de la durée (horloge murale), puis l'instant
                // qui lui correspond dans le fuseau de l'application.
                a.e = CExpr::Unary(UnOp::DayLocal, Box::new(a.e));
                wall = true;
                Timestamp
            }
            (_, ta, tb) => {
                let (na, nb) = (self.tname(ta), self.tname(tb));
                let fix = match (op, ta, tb) {
                    (ArithOp::Div | ArithOp::Mod, ..) => {
                        "`/` and `%` apply to two `int` values only: `/` truncates toward zero, `%` takes the sign of its left operand; to scale a duration multiply it: `:n * interval '1 minute'`"
                    }
                    (_, Timestamp | Interval, _) | (_, _, Timestamp | Interval) => {
                        "durations: `timestamp + interval`, `timestamp - interval`, `timestamp - timestamp` (an interval), `date + interval` and `date - interval` (a timestamp counted from local midnight), `interval + interval`, `interval - interval`, `int * interval`; write a duration as `interval '2 hours'` or `:n * interval '1 minute'`"
                    }
                    (_, Date, _) | (_, _, Date) => {
                        "with a date: `date + int` and `date - int` move it by days, `date - date` gives a number of days, `date + interval` gives a timestamp"
                    }
                    (_, ColType::Id, _) | (_, _, ColType::Id) => {
                        "an `id` names a row and is not a number: compute with `int` columns and parameters"
                    }
                    _ => {
                        "`+`, `-`, `*`, `/` and `%` apply to `int` values, `+`, `-` and `*` to decimals too; `date + int`, `date - int` and `date - date` count days; `timestamp ± interval` moves an instant"
                    }
                };
                self.err(
                    "E0205",
                    span,
                    format!("cannot apply `{}` to `{na}` and `{nb}`", op.symbol()),
                    fix,
                );
                return None;
            }
        };
        unit.arith = true;
        unit.div |= matches!(op, ArithOp::Div | ArithOp::Mod);
        let e = CExpr::Arith(op, Box::new(a.e), Box::new(b.e));
        Some(Typed {
            e: if wall {
                CExpr::Unary(UnOp::FromLocal, Box::new(e))
            } else {
                e
            },
            ty: Some(ty),
            nullable: a.nullable || b.nullable,
        })
    }

    /// Compile les deux côtés d'une comparaison et vérifie leurs types.
    ///
    /// Rapport n° 66 : un `timestamp` se compare à une `date` par `>=` et
    /// par `<` (`date <= timestamp`, `date > timestamp`), les deux seuls
    /// sens où « l'instant » et « le jour » disent la même chose : la date
    /// vaut minuit de ce jour à l'heure de l'application. `>`, `<=`, `=` et
    /// `between` restent refusés : « après ce jour » ou « jusqu'à ce jour »
    /// se lirait de deux façons. `op` : `None` pour `between`.
    #[allow(clippy::too_many_arguments)]
    fn pair(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        l: &Expr,
        r: &Expr,
        op: Option<CmpOp>,
        aggs: &mut Option<&mut Vec<AggSpec>>,
    ) -> Option<(Typed, Typed)> {
        let (mut a, mut b) = if lit_kind(l) && !lit_kind(r) {
            let b = self.expr(unit, scopes, penv, r, None, aggs)?;
            if self.json_refused(b.ty, r.span, "comparison") || self.scale_clash(l, r, b.ty) {
                return None;
            }
            let a = self.expr(unit, scopes, penv, l, b.ty, aggs)?;
            (a, b)
        } else {
            let a = self.expr(unit, scopes, penv, l, None, aggs)?;
            if self.json_refused(a.ty, l.span, "comparison") || self.scale_clash(r, l, a.ty) {
                return None;
            }
            let b = self.expr(unit, scopes, penv, r, a.ty, aggs)?;
            (a, b)
        };
        if self.json_refused(a.ty, l.span, "comparison") | self.json_refused(b.ty, r.span, "comparison") {
            return None;
        }
        for (t, x) in [(&a, l), (&b, r)] {
            if t.ty.is_none() || matches!(t.e, CExpr::Const(Value::Null)) {
                self.err(
                    "E0205",
                    x.span,
                    "a comparison with `null` is never true",
                    "write `is null` or `is not null`",
                );
                return None;
            }
        }
        // Un `int` comparé à un décimal est promu à son échelle (le côté
        // droit l'est déjà, par le type attendu).
        if let (Some(ColType::Int), Some(ColType::Decimal(s))) = (a.ty, b.ty) {
            a = self.promote(unit, a, s);
        }
        let midnight = |t: Typed| Typed {
            e: CExpr::Unary(UnOp::FromLocal, Box::new(CExpr::Unary(UnOp::DayLocal, Box::new(t.e)))),
            ty: Some(ColType::Timestamp),
            nullable: t.nullable,
        };
        match (a.ty, b.ty, op) {
            (Some(ColType::Timestamp), Some(ColType::Date), Some(CmpOp::Ge | CmpOp::Lt)) => {
                unit.arith = true;
                b = midnight(b);
            }
            (Some(ColType::Date), Some(ColType::Timestamp), Some(CmpOp::Le | CmpOp::Gt)) => {
                unit.arith = true;
                a = midnight(a);
            }
            _ => {}
        }
        if a.ty != b.ty {
            let (ta, tb) = (self.tname(a.ty?), self.tname(b.ty?));
            self.err(
                "E0205",
                r.span,
                format!("cannot compare `{ta}` with `{tb}`"),
                if a.ty == Some(ColType::Interval) || b.ty == Some(ColType::Interval) {
                    format!("write the other side as a duration too: `interval '2 hours'`; {INTERVAL_FIX}")
                } else if let (Some(ColType::Decimal(x)), Some(ColType::Decimal(y))) = (a.ty, b.ty) {
                    format!(
                        "bring one side to the scale of the other with `round`: `round(<the {} value>, {})` is exact; {DECIMAL_FIX}",
                        if x < y { &ta } else { &tb },
                        x.max(y)
                    )
                } else if matches!(
                    (a.ty, b.ty),
                    (Some(ColType::Timestamp), Some(ColType::Date)) | (Some(ColType::Date), Some(ColType::Timestamp))
                ) {
                    "a `timestamp` compares to a `date` by `>=` and `<` only (the date counts as its local midnight): the whole day `d` is `x >= d and x < d + 1`, a month `x >= date_trunc('month', d) and x < date_trunc('month', date_trunc('month', d) + 31)`; `>`, `<=`, `=` and `between` would read two ways (the instant or the day): write `date(x)` to compare days".to_string()
                } else if a.ty == Some(ColType::Bool) || b.ty == Some(ColType::Bool) {
                    // Banc n° 1 : `only(t, 'abc') = t`. Le côté `bool` est
                    // déjà la condition.
                    format!(
                        "the `bool` side is already a condition: write it alone, without the comparison (`only(:code, 'abc')`, `contains(a, b)`, `starts_with(a, b)`, `matches(a, b)` and a predicate give `true` or `false`, not a text), or compare it to `true` or `false`; the two sides of a comparison have the same type (here `{ta}` and `{tb}`)"
                    )
                } else {
                    format!(
                        "both sides must have the same type (here `{ta}` on the left, `{tb}` on the right): compare two `{ta}` values or two `{tb}` values; types never convert implicitly"
                    )
                },
            );
            return None;
        }
        Some((a, b))
    }

    /// `round(x, s)` : `x` à `s` chiffres après la virgule (`s` littéral, de
    /// 0 à 9 ; 0 rend un `int`). Vers plus de décimales : exact. Vers moins :
    /// au plus proche, la moitié loin de zéro. `round(a / b, s)` est la seule
    /// division d'un décimal : le quotient exact, arrondi de la même façon.
    /// `round(a * b, s)` arrondit le produit exact.
    /// `json_text(j, p)`, `json_int(j, p)`, `json_decimal(j, p, s)`,
    /// `json_bool(j, p)`, `json_get(j, p)` : la valeur au pointeur JSON
    /// littéral `p` (RFC 6901), ou `null` si elle manque, vaut `null` ou n'a
    /// pas le type demandé.
    #[allow(clippy::too_many_arguments)]
    fn json_read(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        e: &Expr,
        name: &str,
        args: &[Expr],
        aggs: &mut Option<&mut Vec<AggSpec>>,
    ) -> Option<Typed> {
        let sig = if name == "json_decimal" {
            "json_decimal(document, '/path', digits)".to_string()
        } else {
            format!("{name}(document, '/path')")
        };
        let n = if name == "json_decimal" { 3 } else { 2 };
        if args.len() != n {
            self.err(
                "E0204",
                e.span,
                format!("`{name}` takes {n} argument(s), found {}", args.len()),
                format!(
                    "write `{sig}`, the path being a JSON Pointer in quotes: `{name}(x.data, '/items/0/name'{})`",
                    if n == 3 { ", 2" } else { "" }
                ),
            );
            return None;
        }
        let doc = self.expr(unit, scopes, penv, &args[0], Some(ColType::Json), aggs);
        let pointer = match &args[1].kind {
            ExprKind::Str(p) => match lingot_syntax::json::pointer(p) {
                Some(tokens) => Some((p.clone(), tokens)),
                None => {
                    self.err(
                        "E0223",
                        args[1].span,
                        format!("'{p}' is not a JSON Pointer"),
                        "a JSON Pointer (RFC 6901) is empty (the whole document) or starts with `/`, one `/` before each key or array index: `'/items/0/name'`; inside a key write `~1` for `/` and `~0` for `~` (`'/a~1b'` reads the key `a/b`)",
                    );
                    None
                }
            },
            _ => {
                self.err(
                    "E0223",
                    args[1].span,
                    format!("the path of `{name}` must be a literal in quotes"),
                    format!("write the JSON Pointer itself: `{name}(x.data, '/items/0/name'{})`; a parameter or a computed path is not accepted: to choose among a few paths, write one call per path in a `case`", if n == 3 { ", 2" } else { "" }),
                );
                None
            }
        };
        let kind = match name {
            "json_text" => Some(JsonKind::Text),
            "json_int" => Some(JsonKind::Int),
            "json_bool" => Some(JsonKind::Bool),
            "json_get" => Some(JsonKind::Get),
            "json_id" => Some(JsonKind::Id),
            _ => match args[2].kind {
                ExprKind::Int(s) if (1..=i64::from(value::DECIMAL_MAX_SCALE)).contains(&s) => {
                    Some(JsonKind::Decimal(s as u8))
                }
                _ => {
                    self.err(
                        "E0205",
                        args[2].span,
                        "third argument of `json_decimal` must be a literal whole number between 1 and 9",
                        format!("write `{sig}` with the digits after the point as a number, the scale of the `decimal(s)` it gives: `json_decimal(x.data, '/price', 2)`; for a whole number use `json_int`"),
                    );
                    None
                }
            },
        };
        let doc = doc?;
        if doc.ty != Some(ColType::Json) || matches!(doc.e, CExpr::Const(Value::Null)) {
            let g = doc.ty.filter(|_| !matches!(doc.e, CExpr::Const(Value::Null)));
            self.mismatch(args[0].span, &format!("first argument of `{name}`"), ColType::Json, g);
            return None;
        }
        // `json_id` ne sert qu'à désigner la ligne d'une table jointe sous
        // `json_each` : une valeur lue d'un flux n'est jamais écrite comme
        // clé (un `insert` n'est pas soumis à E0305).
        if name == "json_id" && !self.json_id_at.contains(&e.span) {
            self.err(
                "E0223",
                e.span,
                "`json_id` is only allowed as `x.id = json_id(e.value, '/path')` in the `on` of a table joined under `json_each`",
                crate::ingest::json_id_fix(&self.schema, self.insert_target),
            );
            return None;
        }
        let ((pointer, tokens), kind) = (pointer?, kind?);
        Some(Typed {
            e: CExpr::Json(Box::new(JsonRead { kind, pointer, tokens }), Box::new(doc.e)),
            ty: Some(kind.ty()),
            nullable: true,
        })
    }

    fn round(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        e: &Expr,
        args: &[Expr],
        aggs: &mut Option<&mut Vec<AggSpec>>,
    ) -> Option<Typed> {
        let sig = "round(value, digits)";
        if args.len() != 2 {
            self.err(
                "E0204",
                e.span,
                format!("`round` takes 2 argument(s), found {}", args.len()),
                format!("write `{sig}`, for example `round(x.price * x.rate, 2)` or `round(:total / :n, 2)`"),
            );
            return None;
        }
        let to = match args[1].kind {
            ExprKind::Int(n) if (0..=i64::from(value::DECIMAL_MAX_SCALE)).contains(&n) => n as u8,
            _ => {
                self.err(
                    "E0205",
                    args[1].span,
                    "second argument of `round` must be a literal whole number between 0 and 9",
                    format!("write `{sig}` with the digits kept after the point as a number: `round(x, 2)`; `round(x, 0)` gives an `int`; a parameter or a computed number of digits is not accepted"),
                );
                return None;
            }
        };
        let out = if to == 0 { ColType::Int } else { ColType::Decimal(to) };
        let numeric = |this: &mut Self, t: &Typed, x: &Expr, what: &str| -> Option<u8> {
            match scale_of(t.ty).filter(|_| !matches!(t.e, CExpr::Const(Value::Null))) {
                Some(s) => Some(s),
                None => {
                    let g = t.ty.map(|x| this.tname(x)).unwrap_or_else(|| "null".into());
                    this.err(
                        "E0205",
                        x.span,
                        format!("{what} of `round`: expected a decimal or an `int`, found `{g}`"),
                        format!("write `{sig}` with a decimal or an `int` value; {DECIMAL_FIX}"),
                    );
                    None
                }
            }
        };
        unit.arith = true;
        if let ExprKind::Arith(ArithOp::Div, l, r) = &args[0].kind {
            let a = self.expr(unit, scopes, penv, l, None, aggs);
            let b = self.expr(unit, scopes, penv, r, None, aggs);
            let (a, b) = (a?, b?);
            let sa = numeric(self, &a, l, "dividend");
            let sb = numeric(self, &b, r, "divisor");
            let (sa, sb) = (sa?, sb?);
            unit.div = true;
            return Some(Typed {
                e: CExpr::Round(
                    RoundOp::Div {
                        shift: to as i8 + sb as i8 - sa as i8,
                        to,
                    },
                    Box::new(a.e),
                    Box::new(b.e),
                ),
                ty: Some(out),
                nullable: a.nullable || b.nullable,
            });
        }
        let t = self.expr(unit, scopes, penv, &args[0], None, aggs)?;
        let from = numeric(self, &t, &args[0], "first argument")?;
        let e = if to == from {
            t.e
        } else if to > from {
            CExpr::Unary(UnOp::Scale(to - from), Box::new(t.e))
        } else {
            let drop = from - to;
            match t.e {
                // Le produit exact, sur 128 bits, puis l'arrondi.
                CExpr::Arith(ArithOp::Mul, a, b) => CExpr::Round(RoundOp::Mul { drop, to }, a, b),
                x => CExpr::Unary(UnOp::Round { drop, to }, Box::new(x)),
            }
        };
        Some(Typed {
            e,
            ty: Some(out),
            nullable: t.nullable,
        })
    }

    fn column(&mut self, scopes: &[Scope], table: Option<&str>, name: &str, span: Span) -> Option<Typed> {
        match table {
            Some(q) => {
                for sc in scopes.iter().rev() {
                    if let Some(a) = sc.aliases.iter().find(|a| a.name == q) {
                        if a.each {
                            return match name {
                                "value" => Some(Typed {
                                    e: CExpr::EachValue(a.slot),
                                    ty: Some(ColType::Json),
                                    nullable: false,
                                }),
                                "index" => Some(Typed {
                                    e: CExpr::EachIndex(a.slot),
                                    ty: Some(ColType::Int),
                                    nullable: false,
                                }),
                                _ => {
                                    self.err(
                                        "E0202",
                                        span,
                                        format!("`json_each` has no column `{name}`"),
                                        format!("a `json_each` row has two columns: `{q}.value`, the element (a `json`: read its parts with `json_text({q}.value, '/key')`), and `{q}.index`, its rank from 0 (an `int`)"),
                                    );
                                    None
                                }
                            };
                        }
                        if a.series {
                            if name == "value" {
                                return Some(Typed {
                                    e: CExpr::SeriesValue(a.slot),
                                    ty: Some(ColType::Int),
                                    nullable: false,
                                });
                            }
                            self.err(
                                "E0202",
                                span,
                                format!("`generate_series` has no column `{name}`"),
                                format!("a series has one column, an `int`: write `{q}.value`"),
                            );
                            return None;
                        }
                        let t = &self.schema.tables[a.table];
                        return match t.col(name) {
                            Some(c) => Some(Typed {
                                e: CExpr::Col { slot: a.slot, col: c },
                                ty: Some(t.cols[c].ty),
                                nullable: a.nullable || !t.cols[c].not_null,
                            }),
                            None => {
                                let cols = t.cols.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
                                let tn = t.name.clone();
                                self.err(
                                    "E0202",
                                    span,
                                    format!("table `{tn}` has no column `{name}`"),
                                    format!("columns of `{tn}`: {cols}"),
                                );
                                None
                            }
                        };
                    }
                }
                let known: Vec<String> = scopes
                    .iter()
                    .flat_map(|s| s.aliases.iter().map(|a| format!("`{}`", a.name)))
                    .collect();
                self.err(
                    "E0201",
                    span,
                    format!("unknown table alias `{q}`"),
                    if known.is_empty() {
                        "no table is in scope here; read rows with `exists (select 1 from t x where ...)`".to_string()
                    } else {
                        format!("aliases in scope: {}", known.join(", "))
                    },
                );
                None
            }
            None => {
                if name == "distance"
                    && let Some(slot) = self.geo_distance
                {
                    return Some(Typed {
                        e: CExpr::Distance(slot),
                        ty: Some(ColType::Decimal(lingot_store::geo::DISTANCE_SCALE)),
                        nullable: false,
                    });
                }
                if let Some(sc) = scopes.last()
                    && sc.bare
                    && let Some(a) = sc.aliases.first()
                {
                    let t = &self.schema.tables[a.table];
                    return match t.col(name) {
                        Some(c) => Some(Typed {
                            e: CExpr::Col { slot: a.slot, col: c },
                            ty: Some(t.cols[c].ty),
                            nullable: !t.cols[c].not_null,
                        }),
                        None => {
                            let cols = t.cols.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
                            let tn = t.name.clone();
                            self.err(
                                "E0202",
                                span,
                                format!("table `{tn}` has no column `{name}`"),
                                format!("columns of `{tn}`: {cols}; parameters are written `:{name}`"),
                            );
                            None
                        }
                    };
                }
                let cands: Vec<String> = scopes
                    .iter()
                    .rev()
                    .flat_map(|s| s.aliases.iter())
                    .filter(|a| !a.series && self.schema.tables[a.table].col(name).is_some())
                    .map(|a| format!("`{}.{name}`", a.name))
                    .collect();
                self.err(
                    "E0210",
                    span,
                    format!("column `{name}` must be qualified with its table alias"),
                    if cands.is_empty() && name == "distance" {
                        "write `alias.distance` for a column; `distance` alone is the distance of a `within(...)` search, read in the select list and the `order by` of its view".to_string()
                    } else if cands.is_empty() {
                        format!("write `alias.{name}`; a parameter is written `:{name}`")
                    } else {
                        format!("write {}", cands.join(" or "))
                    },
                );
                None
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn call(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        e: &Expr,
        name: &str,
        args: &[Expr],
        star: bool,
        filter: Option<&Expr>,
        aggs: &mut Option<&mut Vec<AggSpec>>,
    ) -> Option<Typed> {
        let is_agg = matches!(name, "count" | "sum" | "min" | "max");
        if filter.is_some() && !is_agg {
            self.err(
                "E0214",
                e.span,
                format!("`filter` on `{name}`, which is not an aggregate"),
                "`filter (where ...)` follows `count`, `sum`, `min` or `max`",
            );
            return None;
        }
        if star && name != "count" {
            self.err(
                "E0204",
                e.span,
                format!("`{name}(*)` does not exist"),
                "only `count(*)` takes `*`",
            );
            return None;
        }
        let arity = |this: &mut Self, n: usize, sig: &str| -> bool {
            if args.len() == n {
                true
            } else {
                this.err(
                    "E0204",
                    e.span,
                    format!("`{name}` takes {n} argument(s), found {}", args.len()),
                    format!("write `{sig}`"),
                );
                false
            }
        };
        match name {
            "matches" => {
                self.err(
                    "E0225",
                    e.span,
                    "`matches(...)` is only a condition of its own in the `where` of a view, joined by `and`",
                    format!("search in a view: {SEARCH_FORM}; it is refused under `or`, `not`, `case`, in a projection, a join, a subquery, a policy, a predicate, a `check` and an action"),
                );
                None
            }
            "within" | "inside" => {
                self.err(
                    "E0226",
                    e.span,
                    format!("`{name}(...)` is only a condition of its own in the `where` of a view, joined by `and`"),
                    format!("search places in a view: {GEO_FORM}; it is refused under `or`, `not`, `case`, in a projection, a join, a subquery, a policy, a predicate, a `check` and an action"),
                );
                None
            }
            "secret" => {
                crate::effects::misplaced_secret(self, e.span);
                None
            }
            "now" => arity(self, 0, "now()").then_some(Typed {
                e: CExpr::Now,
                ty: Some(ColType::Timestamp),
                nullable: false,
            }),
            "today" => arity(self, 0, "today()").then_some(Typed {
                e: CExpr::Today,
                ty: Some(ColType::Date),
                nullable: false,
            }),
            "date" => {
                if !arity(self, 1, "date(timestamp)") {
                    return None;
                }
                let t = self.expr(unit, scopes, penv, &args[0], Some(ColType::Timestamp), aggs)?;
                if t.ty != Some(ColType::Timestamp) || matches!(t.e, CExpr::Const(Value::Null)) {
                    self.mismatch(args[0].span, "argument of `date`", ColType::Timestamp, t.ty);
                    return None;
                }
                Some(Typed {
                    e: CExpr::Unary(UnOp::DateOf, Box::new(t.e)),
                    ty: Some(ColType::Date),
                    nullable: t.nullable,
                })
            }
            "date_trunc" => {
                let sig = "date_trunc('month', date)";
                if !arity(self, 2, sig) {
                    return None;
                }
                let unit_of = match &args[0].kind {
                    ExprKind::Str(u) => match u.as_str() {
                        "week" => Some(Trunc::Week),
                        "month" => Some(Trunc::Month),
                        "year" => Some(Trunc::Year),
                        _ => None,
                    },
                    _ => None,
                };
                let Some(to) = unit_of else {
                    self.err(
                        "E0204",
                        args[0].span,
                        "the first argument of `date_trunc` is one of the literals 'week', 'month', 'year'",
                        "write `date_trunc('month', :day)`: the first day of that month, a `date` (`'week'`: its Monday); the day itself needs no call, and an hour is bounded by `interval`",
                    );
                    return None;
                };
                let t = self.expr(unit, scopes, penv, &args[1], Some(ColType::Date), aggs)?;
                // Un instant : son jour local d'abord.
                let (e, ok) = match t.ty {
                    Some(ColType::Date) => (t.e, true),
                    Some(ColType::Timestamp) => (CExpr::Unary(UnOp::DateOf, Box::new(t.e)), true),
                    _ => (t.e, false),
                };
                if !ok || matches!(e, CExpr::Const(Value::Null)) {
                    self.mismatch(args[1].span, "second argument of `date_trunc`", ColType::Date, t.ty);
                    return None;
                }
                Some(Typed {
                    e: CExpr::Unary(UnOp::Trunc(to), Box::new(e)),
                    ty: Some(ColType::Date),
                    nullable: t.nullable,
                })
            }
            "chr" => {
                // 30 décembre 2026 : seule voie pour un saut de ligne ou une
                // tabulation dans un texte calculé (corps d'e-mail en texte
                // brut, CSV) ; une chaîne littérale tient sur une ligne et
                // n'a pas d'échappement. Code littéral : constante à la
                // compilation, rien à l'exécution.
                let sig = "chr(n)";
                if !arity(self, 1, sig) {
                    return None;
                }
                let ch = match args[0].kind {
                    ExprKind::Int(n) if n != 0 => u32::try_from(n).ok().and_then(char::from_u32),
                    _ => None,
                };
                let Some(ch) = ch else {
                    self.err(
                        "E0205",
                        args[0].span,
                        "argument of `chr` must be a literal Unicode code point, not 0",
                        "write the code as a number, for example `chr(10)` for a line feed or `chr(9)` for a tab: `'line 1' || chr(10) || 'line 2'`",
                    );
                    return None;
                };
                Some(Typed {
                    e: CExpr::Const(Value::Text(ch.to_string().into())),
                    ty: Some(ColType::Text),
                    nullable: false,
                })
            }
            "lpad" => {
                let sig = "lpad(value, n, 'c')";
                if !arity(self, 3, sig) {
                    return None;
                }
                let t = self.expr(unit, scopes, penv, &args[0], None, aggs)?;
                if self.json_refused(t.ty, args[0].span, "first argument of `lpad`") {
                    return None;
                }
                if t.ty.is_none() || matches!(t.e, CExpr::Const(Value::Null)) {
                    self.mismatch(args[0].span, "first argument of `lpad`", ColType::Text, None);
                    return None;
                }
                if !matches!(t.ty, Some(ColType::Text | ColType::Int)) {
                    let g = t.ty.map(|x| self.tname(x)).unwrap_or_default();
                    self.err(
                        "E0205",
                        args[0].span,
                        format!("first argument of `lpad`: expected `text` or `int`, found `{g}`"),
                        format!(
                            "write `{sig}` with a `text` or an `int` to pad, for example `lpad(t.cents % 100, 2, '0')`"
                        ),
                    );
                    return None;
                }
                let width = match args[1].kind {
                    ExprKind::Int(n) if (1..=100).contains(&n) => n as u8,
                    _ => {
                        self.err(
                            "E0205",
                            args[1].span,
                            "second argument of `lpad` must be a literal whole number between 1 and 100",
                            format!("write `{sig}` with the width as a number, for example `lpad(t.cents % 100, 2, '0')`; a parameter or a computed width is not accepted"),
                        );
                        return None;
                    }
                };
                let pad = match &args[2].kind {
                    ExprKind::Str(s) if s.chars().count() == 1 => s.chars().next()?,
                    _ => {
                        self.err(
                            "E0205",
                            args[2].span,
                            "third argument of `lpad` must be a literal of exactly one character",
                            format!(
                                "write `{sig}` with one character in quotes, for example `lpad(t.cents % 100, 2, '0')`"
                            ),
                        );
                        return None;
                    }
                };
                let t = self.as_text(t, args[0].span, "first argument of `lpad`")?;
                unit.arith = true;
                Some(Typed {
                    e: CExpr::Unary(UnOp::Lpad(width, pad), Box::new(t.e)),
                    ty: Some(ColType::Text),
                    nullable: t.nullable,
                })
            }
            "file_name" | "file_size" | "file_type" => {
                if !arity(self, 1, &format!("{name}(file)")) {
                    return None;
                }
                self.file_ok = true;
                let t = self.expr(unit, scopes, penv, &args[0], Some(ColType::File), aggs);
                self.file_ok = false;
                let t = t?;
                if t.ty != Some(ColType::File) || matches!(t.e, CExpr::Const(Value::Null)) {
                    let g = t.ty.filter(|_| !matches!(t.e, CExpr::Const(_)));
                    self.mismatch(args[0].span, &format!("argument of `{name}`"), ColType::File, g);
                    return None;
                }
                let (op, ty, nullable) = match name {
                    "file_name" => (UnOp::FileName, ColType::Text, t.nullable),
                    "file_size" => (UnOp::FileSize, ColType::Int, t.nullable),
                    // Un contenu non reconnu n'a pas de type.
                    _ => (UnOp::FileType, ColType::Text, true),
                };
                Some(Typed {
                    e: CExpr::Unary(op, Box::new(t.e)),
                    ty: Some(ty),
                    nullable,
                })
            }
            "json_text" | "json_int" | "json_decimal" | "json_bool" | "json_get" | "json_id" => {
                self.json_read(unit, scopes, penv, e, name, args, aggs)
            }
            "lower" | "length" | "word_count" | "upper" | "trim" | "trim_ascii" | "unaccent" => {
                if !arity(self, 1, &format!("{name}(text)")) {
                    return None;
                }
                let t = self.expr(unit, scopes, penv, &args[0], Some(ColType::Text), aggs)?;
                if t.ty != Some(ColType::Text) {
                    self.mismatch(args[0].span, &format!("argument of `{name}`"), ColType::Text, t.ty);
                    return None;
                }
                Some(
                    if name == "upper" || name == "trim" || name == "trim_ascii" || name == "unaccent" {
                        unit.arith = true;
                        let op = match name {
                            "upper" => UnOp::Upper,
                            "trim" => UnOp::Trim,
                            "trim_ascii" => UnOp::TrimAscii,
                            _ => UnOp::Unaccent,
                        };
                        Typed {
                            e: CExpr::Unary(op, Box::new(t.e)),
                            ty: Some(ColType::Text),
                            nullable: t.nullable,
                        }
                    } else if name == "word_count" {
                        Typed {
                            e: CExpr::Unary(UnOp::WordCount, Box::new(t.e)),
                            ty: Some(ColType::Int),
                            nullable: t.nullable,
                        }
                    } else if name == "lower" {
                        Typed {
                            e: CExpr::Lower(Box::new(t.e)),
                            ty: Some(ColType::Text),
                            nullable: t.nullable,
                        }
                    } else {
                        Typed {
                            e: CExpr::Length(Box::new(t.e)),
                            ty: Some(ColType::Int),
                            nullable: t.nullable,
                        }
                    },
                )
            }
            "contains" | "contains_all" => {
                let all = name == "contains_all";
                let shape = if all {
                    "contains_all(text, words)"
                } else {
                    "contains(text, pattern)"
                };
                if !arity(self, 2, shape) {
                    return None;
                }
                let a = self.expr(unit, scopes, penv, &args[0], Some(ColType::Text), aggs);
                let b = self.expr(unit, scopes, penv, &args[1], Some(ColType::Text), aggs);
                let (a, b) = (a?, b?);
                for (t, x, what) in [(&a, &args[0], "first"), (&b, &args[1], "second")] {
                    if t.ty != Some(ColType::Text) || matches!(t.e, CExpr::Const(Value::Null)) {
                        let got = t.ty.filter(|_| !matches!(t.e, CExpr::Const(Value::Null)));
                        let f = if all { "contains_all" } else { "contains" };
                        self.mismatch(x.span, &format!("{what} argument of `{f}`"), ColType::Text, got);
                        return None;
                    }
                }
                // Rapport n° 84, m12 : un littéral de plus de seize mots
                // échouerait à chaque appel.
                if all
                    && let CExpr::Const(Value::Text(w)) = &b.e
                    && w.split_whitespace().count() > 16
                {
                    self.err(
                        "E0110",
                        args[1].span,
                        "`contains_all` searches at most 16 words, and this literal has more",
                        "keep at most 16 words in the literal, or pass the search as a parameter",
                    );
                    return None;
                }
                Some(Typed {
                    e: if all {
                        CExpr::ContainsAll(Box::new(a.e), Box::new(b.e))
                    } else {
                        CExpr::Contains(Box::new(a.e), Box::new(b.e))
                    },
                    ty: Some(ColType::Bool),
                    nullable: a.nullable || b.nullable,
                })
            }
            "replace" | "substring" | "split_part" | "strpos" => {
                use crate::ir::TextFn;
                let (f, sig, types): (TextFn, &str, &[ColType]) = match name {
                    "replace" => (
                        TextFn::Replace,
                        "replace(text, from, to)",
                        &[ColType::Text, ColType::Text, ColType::Text],
                    ),
                    "substring" if args.len() == 2 => (
                        TextFn::Substring,
                        "substring(text, start, count)",
                        &[ColType::Text, ColType::Int],
                    ),
                    "substring" => (
                        TextFn::Substring,
                        "substring(text, start, count)",
                        &[ColType::Text, ColType::Int, ColType::Int],
                    ),
                    "split_part" => (
                        TextFn::SplitPart,
                        "split_part(text, separator, n)",
                        &[ColType::Text, ColType::Text, ColType::Int],
                    ),
                    _ => (TextFn::Strpos, "strpos(text, part)", &[ColType::Text, ColType::Text]),
                };
                if !arity(self, types.len(), sig) {
                    return None;
                }
                let mut out = Vec::with_capacity(args.len());
                let mut nullable = false;
                let mut ok = true;
                for (n, (arg, want)) in args.iter().zip(types).enumerate() {
                    let Some(t) = self.expr(unit, scopes, penv, arg, Some(*want), aggs) else {
                        ok = false;
                        continue;
                    };
                    if t.ty != Some(*want) || matches!(t.e, CExpr::Const(Value::Null)) {
                        let got = t.ty.filter(|_| !matches!(t.e, CExpr::Const(Value::Null)));
                        let what = ["first", "second", "third"][n];
                        self.err(
                            "E0205",
                            arg.span,
                            format!(
                                "{what} argument of `{name}`: expected `{}`, found `{}`",
                                self.tname(*want),
                                got.map(|g| self.tname(g)).unwrap_or_else(|| "null".into())
                            ),
                            format!("write `{sig}`; convert a number with `'' || n`, keep a `null` out with `coalesce(x, '')`"),
                        );
                        ok = false;
                        continue;
                    }
                    nullable |= t.nullable;
                    out.push(t.e);
                }
                if !ok {
                    return None;
                }
                unit.arith = true;
                Some(Typed {
                    e: CExpr::Text(f, out),
                    ty: Some(if f == TextFn::Strpos {
                        ColType::Int
                    } else {
                        ColType::Text
                    }),
                    nullable,
                })
            }
            "starts_with" => {
                if !arity(self, 2, "starts_with(text, prefix)") {
                    return None;
                }
                let a = self.expr(unit, scopes, penv, &args[0], Some(ColType::Text), aggs);
                let b = self.expr(unit, scopes, penv, &args[1], Some(ColType::Text), aggs);
                let (a, b) = (a?, b?);
                for (t, x, what) in [(&a, &args[0], "first"), (&b, &args[1], "second")] {
                    if t.ty != Some(ColType::Text) || matches!(t.e, CExpr::Const(Value::Null)) {
                        let got = t.ty.filter(|_| !matches!(t.e, CExpr::Const(Value::Null)));
                        self.mismatch(x.span, &format!("{what} argument of `starts_with`"), ColType::Text, got);
                        return None;
                    }
                }
                Some(Typed {
                    e: CExpr::StartsWith(Box::new(a.e), Box::new(b.e)),
                    ty: Some(ColType::Bool),
                    nullable: a.nullable || b.nullable,
                })
            }
            "only" | "only_alnum" => {
                let alnum = name == "only_alnum";
                if !arity(
                    self,
                    2,
                    if alnum {
                        "only_alnum(text, other characters)"
                    } else {
                        "only(text, characters)"
                    },
                ) {
                    return None;
                }
                let a = self.expr(unit, scopes, penv, &args[0], Some(ColType::Text), aggs);
                let b = self.expr(unit, scopes, penv, &args[1], Some(ColType::Text), aggs);
                let (a, b) = (a?, b?);
                for (t, x, what) in [(&a, &args[0], "first"), (&b, &args[1], "second")] {
                    if t.ty != Some(ColType::Text) || matches!(t.e, CExpr::Const(Value::Null)) {
                        let got = t.ty.filter(|_| !matches!(t.e, CExpr::Const(Value::Null)));
                        self.mismatch(x.span, &format!("{what} argument of `{name}`"), ColType::Text, got);
                        return None;
                    }
                }
                let left = if alnum {
                    CExpr::Unary(UnOp::StripAlnum, Box::new(a.e))
                } else {
                    a.e
                };
                Some(Typed {
                    e: CExpr::Only(Box::new(left), Box::new(b.e)),
                    ty: Some(ColType::Bool),
                    nullable: a.nullable || b.nullable,
                })
            }
            "round" => self.round(unit, scopes, penv, e, args, aggs),
            "coalesce" => {
                if !arity(self, 2, "coalesce(a, b)") {
                    return None;
                }
                let a = self.expr(unit, scopes, penv, &args[0], hint_none(), aggs)?;
                let b = self.expr(unit, scopes, penv, &args[1], a.ty, aggs)?;
                let Some(ty) = a.ty else {
                    self.err(
                        "E0205",
                        args[0].span,
                        "first argument of `coalesce` is `null`",
                        "pass a column or a parameter first",
                    );
                    return None;
                };
                if b.ty != Some(ty) {
                    self.mismatch(args[1].span, "second argument of `coalesce`", ty, b.ty);
                    return None;
                }
                Some(Typed {
                    e: CExpr::Coalesce(Box::new(a.e), Box::new(b.e)),
                    ty: Some(ty),
                    nullable: b.nullable,
                })
            }
            "count" | "sum" | "min" | "max" => {
                if aggs.is_none() {
                    self.err(
                        "E0214",
                        e.span,
                        format!("aggregate `{name}` is not allowed here"),
                        "aggregates belong in the select list of a view; to test for rows use `exists (...)`; in an action read the value first: `let n = select count(*) from t x where ...;` then `check :n < 5 else 'code';`",
                    );
                    return None;
                }
                let mut none: Option<&mut Vec<AggSpec>> = None;
                let (func, arg, ty, nullable) = if star {
                    (AggFunc::CountStar, None, ColType::Int, false)
                } else {
                    if !arity(self, 1, &format!("{name}(column)")) {
                        return None;
                    }
                    let t = self.expr(unit, scopes, penv, &args[0], None, &mut none)?;
                    let Some(aty) = t.ty else {
                        self.err("E0205", args[0].span, "aggregate of `null`", "aggregate a column");
                        return None;
                    };
                    match name {
                        "count" => (AggFunc::Count, Some(t.e), ColType::Int, false),
                        "sum" => {
                            // La somme de décimaux garde leur échelle.
                            if scale_of(Some(aty)).is_none() {
                                self.mismatch(args[0].span, "argument of `sum`", ColType::Int, Some(aty));
                                return None;
                            }
                            (AggFunc::Sum, Some(t.e), aty, true)
                        }
                        "min" | "max"
                            if self.json_refused(Some(aty), args[0].span, &format!("argument of `{name}`")) =>
                        {
                            return None;
                        }
                        "min" => (AggFunc::Min, Some(t.e), aty, true),
                        _ => (AggFunc::Max, Some(t.e), aty, true),
                    }
                };
                let filter = match filter {
                    Some(f) => {
                        let t = self.expr(unit, scopes, penv, f, Some(ColType::Bool), &mut none)?;
                        if !self.want_bool(&t, f.span, "aggregate filter") {
                            return None;
                        }
                        Some(t.e)
                    }
                    None => None,
                };
                let list = aggs.as_mut()?;
                // Un agrégat écrit deux fois (`count(*)` dans une moyenne et
                // seul, 15 décembre 2026) n'est calculé qu'une fois.
                let spec = AggSpec { func, arg, filter };
                let at = match list.iter().position(|a| *a == spec) {
                    Some(at) => at,
                    None => {
                        list.push(spec);
                        list.len() - 1
                    }
                };
                Some(Typed {
                    e: CExpr::Agg(at),
                    ty: Some(ty),
                    nullable,
                })
            }
            "random_token" => {
                self.err(
                    "E0217",
                    e.span,
                    "`random_token()` is only allowed as the whole value of a `let` in an action",
                    "write `let token = random_token();` as a statement of an action, then use `:token`; it is refused in views, conditions, defaults and inside other expressions",
                );
                None
            }
            "random_code" => {
                self.err(
                    "E0217",
                    e.span,
                    "`random_code(n)` is only allowed as the whole value of a `let` in an action",
                    "write `let code = random_code(6);` as a statement of an action, then use `:code`; it is refused in views, conditions, defaults and inside other expressions",
                );
                None
            }
            _ if name.starts_with("auth_") => {
                self.err("E0217", e.span, format!("`{name}` is not a function"), AUTH_FORMS);
                None
            }
            _ if self.ext_check && self.externs.contains_key(name) => {
                let func = self.externs[name].clone();
                let mut local = Vec::new();
                self.view_extern(unit, scopes, penv, e, &func, args, star || filter.is_some(), &mut local)
            }
            _ if self.externs.contains_key(name) || self.broken_externs.contains_key(name) => {
                self.err("E0553", e.span, ext_misplaced(name), ext_misplaced_fix(name));
                None
            }
            _ => {
                if self.columns.iter().any(|c| c == name) {
                    self.err(
                        "E0204",
                        e.span,
                        format!("columns `{name}` used outside the column list of a view"),
                        format!("`{name}(...)` is taken alone in the `select` of a view, between its other columns: `view v() as select {name}(p), p.extra from posts p ...`; not in `where`, `order by`, a subquery, an `array(...)` or an action"),
                    );
                    return None;
                }
                let Some(pred) = self.predicates.get(name).copied() else {
                    let preds = self.predicates.keys().map(|k| format!("`{k}`")).collect::<Vec<_>>();
                    let mut preds = preds;
                    preds.sort();
                    self.err(
                        "E0204",
                        e.span,
                        format!("unknown function or predicate `{name}`"),
                        format!(
                            "functions: `now()`, `today()`, `date(timestamp)`, `extract(field from value)`, `lower(text)`, `upper(text)`, `trim(text)`, `lpad(value, n, 'c')`, `unaccent(text)`, `round(value, digits)`, `length(text)`, `word_count(text)`, `replace(text, from, to)`, `substring(text, start, count)`, `split_part(text, separator, n)`, `strpos(text, part)`, `contains(text, pattern)`, `contains_all(text, words)`, `starts_with(text, prefix)`, `only(text, characters)`, `date_trunc('month', date)`, `coalesce(a, b)`, `file_name(file)`, `file_size(file)`, `file_type(file)`, `json_text(j, '/path')` and its kin; aggregates: `count`, `sum`, `min`, `max`; predicates: {} (full list: `lingot://recettes/fonctions`)",
                            if preds.is_empty() { "none declared".to_string() } else { preds.join(", ") }
                        ),
                    );
                    return None;
                };
                unit.expansions += 1;
                if unit.expansions == EXPANSIONS_MAX + 1 {
                    self.err(
                        "E0213",
                        e.span,
                        format!("more than {EXPANSIONS_MAX} predicate and function calls are expanded here"),
                        "each call copies its body: call a function once and pass its result, or write the expression once in the view",
                    );
                }
                if unit.expansions > EXPANSIONS_MAX {
                    return None;
                }
                if unit.pred_stack.iter().any(|p| p == name) {
                    self.err(
                        "E0213",
                        e.span,
                        format!("`{name}` calls itself"),
                        "predicates and functions are not recursive; write the condition with `exists (...)`",
                    );
                    return None;
                }
                if args.len() != pred.params.len() {
                    let sig = pred
                        .params
                        .iter()
                        .map(|p| format!("{} {}", p.name.name, p.ty.name))
                        .collect::<Vec<_>>()
                        .join(", ");
                    self.err(
                        "E0204",
                        e.span,
                        format!("`{name}` takes {} argument(s), found {}", pred.params.len(), args.len()),
                        format!("call it as `{name}({sig})`"),
                    );
                    return None;
                }
                let mut map = HashMap::new();
                let mut none: Option<&mut Vec<AggSpec>> = None;
                for (p, a) in pred.params.iter().zip(args) {
                    let pty = self.resolve_type(&p.ty)?;
                    // Une fonction reçoit aussi un agrégat : `euros(sum(b.price))`.
                    let t = if pred.value {
                        self.expr(unit, scopes, penv, a, Some(pty), aggs)?
                    } else {
                        self.expr(unit, scopes, penv, a, Some(pty), &mut none)?
                    };
                    if t.ty.is_some() && t.ty != Some(pty) {
                        self.mismatch(a.span, &format!("argument `{}` of `{name}`", p.name.name), pty, t.ty);
                        return None;
                    }
                    map.insert(
                        p.name.name.clone(),
                        Typed {
                            e: t.e,
                            ty: Some(pty),
                            nullable: t.nullable,
                        },
                    );
                }
                unit.pred_stack.push(name.to_string());
                // Le corps du prédicat ne voit que ses paramètres : aucune
                // table de l'appelant.
                let mut inner: Vec<Scope> = Vec::new();
                let body = self.expr(
                    unit,
                    &mut inner,
                    &PEnv::Pred(&map),
                    &pred.body,
                    (!pred.value).then_some(ColType::Bool),
                    &mut none,
                );
                unit.pred_stack.pop();
                let body = body?;
                if !pred.value && !self.want_bool(&body, pred.body.span, &format!("body of predicate `{name}`")) {
                    return None;
                }
                Some(body)
            }
        }
    }

    // ---- Requêtes ----

    pub(crate) fn table_idx(&mut self, id: &Ident) -> Option<usize> {
        match self.schema.table(&id.name) {
            Some(t) => Some(t),
            None if lingot_store::schema::history_base(&id.name).is_some() => {
                let base = lingot_store::schema::history_base(&id.name).unwrap_or_default();
                let fix = match self.schema.table(base) {
                    Some(lingot_store::schema::TABLE_AUTH_USER) => {
                        "`auth_user` keeps no history: read the accounts by `auth_user`, and keep what an account changes in a table of yours declared `with history`".to_string()
                    }
                    Some(_) => format!(
                        "declare the table with its history: `table {base} (...) with history;`, then read `from history({base}) h where h.row_id = :id`"
                    ),
                    None => {
                        let mut names: Vec<&str> = self
                            .schema
                            .tables
                            .iter()
                            .map(|t| t.name.as_str())
                            .filter(|n| lingot_store::schema::history_base(n).is_some())
                            .collect();
                        names.sort();
                        if names.is_empty() {
                            format!("no table keeps a history: declare one `table {base} (...) with history;`")
                        } else {
                            format!("histories declared: {}", names.join(", "))
                        }
                    }
                };
                self.err("E0224", id.span, format!("table `{base}` has no history"), fix);
                None
            }
            None => {
                let mut names: Vec<&str> = self.schema.tables.iter().map(|t| t.name.as_str()).collect();
                names.sort();
                let list = names.join(", ");
                self.err(
                    "E0201",
                    id.span,
                    format!("unknown table `{}`", id.name),
                    format!("declared tables: {list}"),
                );
                None
            }
        }
    }

    /// Demande un index pour un accès. Rend l'indice de l'index et l'ordre
    /// des colonnes d'égalité dans sa clé.
    fn request_index(
        &mut self,
        table: usize,
        eq: &[usize],
        tail: &[(usize, bool, bool)],
        avoid: &[usize],
    ) -> (Option<usize>, Vec<usize>) {
        let mut eq_sorted = eq.to_vec();
        eq_sorted.sort();
        let t = &self.schema.tables[table];
        let tail: Vec<(usize, bool, bool)> = tail
            .iter()
            .map(|&(c, d, nf)| (c, d, nf && !t.cols[c].not_null))
            .collect();
        let req = IndexReq {
            table,
            eq: eq_sorted.clone(),
            tail,
            avoid: avoid.to_vec(),
        };
        let found = find_index(&self.schema, &req);
        if !self.frozen {
            self.reqs.insert(req);
        }
        match found {
            Some(i) => {
                let order = self.schema.tables[table].indexes[i].cols[..eq.len()]
                    .iter()
                    .map(|k| k.col)
                    .collect();
                (Some(i), order)
            }
            None => (None, eq_sorted),
        }
    }

    /// Demande l'index de recherche `(part, cols)` de `table` ; rend son rang
    /// dans `TableDef::searches` une fois les index figés.
    fn request_search(&mut self, table: usize, part: &[usize], cols: &[usize], geo: bool) -> Option<usize> {
        let req = SearchReq {
            table,
            part: part.to_vec(),
            cols: cols.to_vec(),
            geo,
            tri: false,
        };
        let found = find_search(&self.schema, &req);
        if !self.frozen {
            self.search_reqs.insert(req);
        }
        found
    }

    /// `matches(x.a, x.b, <texte>)` au premier niveau du `where` d'une vue :
    /// des colonnes `text` distinctes de la première table, puis le texte
    /// cherché, qui ne lit aucune colonne.
    fn search_spec(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        e: &Expr,
        sources: &[Source],
    ) -> Option<SearchSpec> {
        let ExprKind::Call { args, .. } = &e.kind else {
            return None;
        };
        let first = sources.first()?;
        let a = first.alias.clone();
        if args.len() < 2 {
            self.err(
                "E0204",
                e.span,
                format!(
                    "`matches` takes the searched columns, then the searched text; found {} argument(s)",
                    args.len()
                ),
                format!("write `matches({a}.title, :q)` or `matches({a}.title, {a}.body, :q)`"),
            );
            return None;
        }
        let (cols_e, q_e) = args.split_at(args.len() - 1);
        let q_e = &q_e[0];
        if cols_e.len() > lingot_store::search::SEARCH_COLS_MAX {
            self.err(
                "E0225",
                cols_e[lingot_store::search::SEARCH_COLS_MAX].span,
                format!(
                    "`matches` searches {} columns at most",
                    lingot_store::search::SEARCH_COLS_MAX
                ),
                "keep the columns people search in; each one adds to every write of the table",
            );
            return None;
        }
        let table = first.table;
        let tn = self.schema.tables[table].name.clone();
        if table == lingot_store::schema::TABLE_AUTH_USER || lingot_store::schema::history_base(&tn).is_some() {
            self.err(
                "E0225",
                e.span,
                format!("`matches` cannot search `{tn}`"),
                "search a table of the application: `auth_user` (e-mail addresses) and the histories `history(t)` have no search index",
            );
            return None;
        }
        let mut cols: Vec<usize> = Vec::new();
        let mut ok = true;
        for c in cols_e {
            if !matches!(c.kind, ExprKind::Column { .. }) {
                self.err(
                    "E0225",
                    c.span,
                    "every argument of `matches` but the last is a column of the searched table",
                    format!("write the columns first and the searched text last: `matches({a}.title, {a}.body, :q)`"),
                );
                ok = false;
                continue;
            }
            let t = self.expr(unit, scopes, penv, c, None, &mut None)?;
            let CExpr::Col { slot, col } = t.e else {
                ok = false;
                continue;
            };
            if slot != first.slot {
                self.err(
                    "E0225",
                    c.span,
                    format!("`matches` searches the first table of the view, `{a}`"),
                    format!("search columns of `{a}`, the table written after `from`; to search another table, write a view that starts from it"),
                );
                ok = false;
                continue;
            }
            let ct = self.schema.tables[table].cols[col].ty;
            if ct != ColType::Text {
                let cn = self.schema.tables[table].cols[col].name.clone();
                self.err(
                    "E0225",
                    c.span,
                    format!("column `{a}.{cn}` is not `text`: `matches` searches words in `text` columns"),
                    "search `text` columns only; compare other columns with `=` or a range, next to `matches`",
                );
                ok = false;
                continue;
            }
            if cols.contains(&col) {
                self.err(
                    "E0225",
                    c.span,
                    "this column is already searched by this `matches`",
                    "name each column once",
                );
                ok = false;
                continue;
            }
            cols.push(col);
        }
        let q = self.expr(unit, scopes, penv, q_e, Some(ColType::Text), &mut None);
        let q = q?;
        if q.ty != Some(ColType::Text) || matches!(q.e, CExpr::Const(Value::Null)) {
            let got = q.ty.filter(|_| !matches!(q.e, CExpr::Const(Value::Null)));
            self.mismatch(
                q_e.span,
                "searched text (last argument of `matches`)",
                ColType::Text,
                got,
            );
            return None;
        }
        let (mut slots, mut tables) = (Vec::new(), BTreeSet::new());
        slots_of(&q.e, &mut slots);
        expr_tables(&q.e, &mut tables);
        if !slots.is_empty() || !tables.is_empty() {
            self.err(
                "E0225",
                q_e.span,
                "the searched text of `matches` reads a column",
                "search for a parameter (`:q`) or an expression of parameters, never a column or a subquery",
            );
            return None;
        }
        ok.then_some(SearchSpec {
            slot: first.slot,
            cols,
            query: q.e,
            span: e.span,
            geo: None,
        })
    }

    /// `within(x.lat, x.lon, lat, lon, km)` ou `inside(x.lat, x.lon, south,
    /// west, north, east)` au premier niveau du `where` d'une vue : deux
    /// colonnes `decimal` distinctes de la première table, puis des valeurs
    /// `decimal` ou `int` qui ne lisent aucune colonne.
    fn geo_spec(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        e: &Expr,
        sources: &[Source],
    ) -> Option<SearchSpec> {
        let ExprKind::Call { name, args, .. } = &e.kind else {
            return None;
        };
        let first = sources.first()?;
        let a = first.alias.clone();
        let (shape, names, sig): (GeoShape, &[&str], String) = if name == "within" {
            (
                GeoShape::Within,
                &[
                    "latitude of the centre",
                    "longitude of the centre",
                    "radius in kilometres",
                ],
                format!("within({a}.lat, {a}.lon, :lat, :lon, :km)"),
            )
        } else {
            (
                GeoShape::Inside,
                &["south edge", "west edge", "north edge", "east edge"],
                format!("inside({a}.lat, {a}.lon, :south, :west, :north, :east)"),
            )
        };
        if args.len() != 2 + names.len() {
            self.err(
                "E0204",
                e.span,
                format!("`{name}` takes {} argument(s), found {}", 2 + names.len(), args.len()),
                format!("write `{sig}`: the latitude and longitude columns, then the area"),
            );
            return None;
        }
        let table = first.table;
        let tn = self.schema.tables[table].name.clone();
        if table == lingot_store::schema::TABLE_AUTH_USER || lingot_store::schema::history_base(&tn).is_some() {
            self.err(
                "E0226",
                e.span,
                format!("`{name}` cannot search `{tn}`"),
                "search a table of the application: `auth_user` and the histories `history(t)` have no geographic index",
            );
            return None;
        }
        let mut cols: Vec<usize> = Vec::new();
        let mut ok = true;
        for (k, c) in args[..2].iter().enumerate() {
            let what = if k == 0 { "latitude" } else { "longitude" };
            if !matches!(c.kind, ExprKind::Column { .. }) {
                self.err(
                    "E0226",
                    c.span,
                    format!("the {what} of `{name}` is a column of the searched table"),
                    format!("write the two columns first: `{sig}`"),
                );
                ok = false;
                continue;
            }
            let t = self.expr(unit, scopes, penv, c, None, &mut None)?;
            let CExpr::Col { slot, col } = t.e else {
                ok = false;
                continue;
            };
            if slot != first.slot {
                self.err(
                    "E0226",
                    c.span,
                    format!("`{name}` searches the first table of the view, `{a}`"),
                    format!("use the columns of `{a}`, the table written after `from`; to search another table, write a view that starts from it"),
                );
                ok = false;
                continue;
            }
            let col_def = &self.schema.tables[table].cols[col];
            if !matches!(col_def.ty, ColType::Decimal(_)) {
                let cn = col_def.name.clone();
                self.err(
                    "E0226",
                    c.span,
                    format!("column `{a}.{cn}` is not a `decimal`: `{name}` reads a {what} in degrees"),
                    format!(
                        "store the {what} in a `decimal(6)` column (about 0.1 m): `{what} decimal(6)`, then `{sig}`"
                    ),
                );
                ok = false;
                continue;
            }
            if cols.contains(&col) {
                self.err(
                    "E0226",
                    c.span,
                    "the latitude and the longitude are the same column",
                    format!("name two columns: `{sig}`"),
                );
                ok = false;
                continue;
            }
            cols.push(col);
        }
        let mut vals = Vec::new();
        let mut scales = Vec::new();
        for (arg, what) in args[2..].iter().zip(names) {
            let t = self.expr(unit, scopes, penv, arg, Some(ColType::Decimal(6)), &mut None)?;
            let scale = match t.ty {
                Some(ColType::Decimal(s)) if !matches!(t.e, CExpr::Const(Value::Null)) => s,
                Some(ColType::Int) if !matches!(t.e, CExpr::Const(Value::Null)) => 0,
                got => {
                    let got = got.filter(|_| !matches!(t.e, CExpr::Const(Value::Null)));
                    self.mismatch(
                        arg.span,
                        &format!("{what} (argument of `{name}`)"),
                        ColType::Decimal(6),
                        got,
                    );
                    ok = false;
                    continue;
                }
            };
            let (mut slots, mut tables) = (Vec::new(), BTreeSet::new());
            slots_of(&t.e, &mut slots);
            expr_tables(&t.e, &mut tables);
            if !slots.is_empty() || !tables.is_empty() {
                self.err(
                    "E0226",
                    arg.span,
                    format!("the {what} of `{name}` reads a column"),
                    "give the area by parameters (`:lat`, `:km`), the session or constants, never a column or a subquery",
                );
                ok = false;
                continue;
            }
            vals.push(t.e);
            scales.push(scale);
        }
        ok.then_some(SearchSpec {
            slot: first.slot,
            cols,
            query: CExpr::Const(Value::Null),
            span: e.span,
            geo: Some(GeoQuery {
                shape,
                args: vals,
                scales,
            }),
        })
    }

    /// Planifie un `select`. `distance` (d'un `within(...)` englobant) ne s'y
    /// lit pas : seulement dans la projection de la vue qui cherche.
    pub fn select(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        sel: &Select,
        mode: SelMode,
        hints: &[ColType],
    ) -> Option<Planned> {
        let outer = self.geo_distance.take();
        let planned = self.select_here(unit, scopes, penv, sel, mode, hints);
        self.geo_distance = outer;
        planned
    }

    fn select_here(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        sel: &Select,
        mode: SelMode,
        hints: &[ColType],
    ) -> Option<Planned> {
        let history_ok = std::mem::take(&mut self.history_from);
        let search_view = std::mem::take(&mut self.search_view);
        // Sources et portée.
        let mut scope = Scope::default();
        let mut sources: Vec<Source> = Vec::new();
        let mut ok = true;
        // Une suite mène la requête : compilée avant que ses propres alias
        // n'existent, elle ne peut lire aucune colonne.
        let mut series = None;
        if let Some(args) = &sel.series {
            let built = if sel.from.table.name == "json_each" {
                self.json_each(unit, scopes, penv, sel, args, mode)
            } else {
                self.series(unit, scopes, penv, sel, args, mode)
            };
            match built {
                Some(g) => {
                    scope.aliases.push(Alias {
                        name: sel.from.alias.name.clone(),
                        table: 0,
                        slot: g.slot,
                        nullable: false,
                        series: true,
                        each: g.each.is_some(),
                    });
                    series = Some(g);
                }
                None => ok = false,
            }
        }
        let from = (sel.series.is_none()).then_some((&sel.from, false));
        let refs = from.into_iter().chain(sel.joins.iter().map(|j| (&j.table, j.left)));
        for (k, (tr, left)) in refs.enumerate() {
            let Some(table) = self.table_idx(&tr.table) else {
                ok = false;
                continue;
            };
            if let Some(base) = lingot_store::schema::history_base(&self.schema.tables[table].name)
                && !(history_ok && k == 0 && sel.series.is_none())
            {
                self.err(
                    "E0224",
                    tr.table.span,
                    format!("the history of `{base}` is read only as the first table of a view"),
                    format!(
                        "write a view of its own: `view {base}_history(id id) as select h.at, h.author, h.kind from history({base}) h where h.row_id = :id order by h.id desc page 20;`, its policy controlling `:id` for `{base}`; a join, a subquery, a policy, a predicate or an action does not read a history"
                    ),
                );
                ok = false;
                continue;
            }
            if scope.aliases.iter().any(|a| a.name == tr.alias.name)
                || scopes.iter().any(|s| s.aliases.iter().any(|a| a.name == tr.alias.name))
            {
                self.err(
                    "E0207",
                    tr.alias.span,
                    format!("alias `{}` is already used", tr.alias.name),
                    "give each table a distinct alias, including in subqueries",
                );
                ok = false;
                continue;
            }
            let slot = unit.slot();
            unit.slot_names.push((slot, tr.alias.name.clone()));
            scope.aliases.push(Alias {
                name: tr.alias.name.clone(),
                table,
                slot,
                nullable: false,
                series: false,
                each: false,
            });
            sources.push(Source {
                slot,
                table,
                left,
                span: tr.table.span,
                alias: tr.alias.name.clone(),
            });
        }
        if !ok {
            return None;
        }
        let own: Vec<usize> = series
            .iter()
            .map(|g| g.slot)
            .chain(sources.iter().map(|s| s.slot))
            .collect();
        scopes.push(scope);
        self.search_here = search_view;
        let result = self.select_in_scope(unit, scopes, penv, sel, mode, hints, &sources, &own, series);
        scopes.pop();
        result
    }

    /// `from generate_series(first, last[, step]) g` : des `int` constants
    /// pour la requête, jamais nuls. Admis en tête d'une vue, de la
    /// sous-requête d'un `array(...)`, d'un `insert ... select` et d'un
    /// `let ... = select <agrégat>`.
    fn series(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        sel: &Select,
        args: &[Expr],
        mode: SelMode,
    ) -> Option<Series> {
        let span = sel.from.table.span;
        let form = "write `from generate_series(<first>, <last>) g` or `from generate_series(<first>, <last>, <step>) g`: both ends are included, the step defaults to 1, and `g.value` is an `int`";
        if mode == SelMode::Exists {
            self.err(
                "E0407",
                span,
                "`generate_series` is not allowed in a subquery, a policy or a `check`",
                "a series leads a view, an `array(select ... from generate_series(a, b) g ... order by g.value limit n)`, an `insert ... select` or a `let n = select <aggregate> ...`; inside it, `exists (...)` reads tables and may use `g.value`",
            );
            return None;
        }
        if !(2..=3).contains(&args.len()) {
            self.err(
                "E0407",
                span,
                format!("`generate_series` takes 2 or 3 arguments, found {}", args.len()),
                form,
            );
            return None;
        }
        let mut vals = Vec::with_capacity(3);
        let mut ok = true;
        for (a, what) in args.iter().zip(["first value", "last value", "step"]) {
            let Some(t) = self.expr(unit, scopes, penv, a, Some(ColType::Int), &mut None) else {
                ok = false;
                continue;
            };
            if t.ty != Some(ColType::Int) || matches!(t.e, CExpr::Const(Value::Null)) {
                let got = t.ty.filter(|_| !matches!(t.e, CExpr::Const(Value::Null)));
                self.mismatch(a.span, &format!("{what} of `generate_series`"), ColType::Int, got);
                ok = false;
                continue;
            }
            let (mut slots, mut tables) = (Vec::new(), BTreeSet::new());
            slots_of(&t.e, &mut slots);
            expr_tables(&t.e, &mut tables);
            if !slots.is_empty() || !tables.is_empty() {
                self.err(
                    "E0407",
                    a.span,
                    format!("the {what} of `generate_series` reads a row: it must be the same for the whole query"),
                    "use literals, parameters and computations on them (`generate_series(0, :n - 1)`); a column belongs in `where`, compared with `g.value`",
                );
                ok = false;
                continue;
            }
            if t.nullable {
                self.err(
                    "E0407",
                    a.span,
                    format!("the {what} of `generate_series` may be null"),
                    "pass a parameter without a `null` default, or give a fallback: `coalesce(:n, 0)`",
                );
                ok = false;
                continue;
            }
            vals.push(t.e);
        }
        if !ok {
            return None;
        }
        let step = (vals.len() == 3).then(|| vals.remove(2));
        let lit = |e: &CExpr| match e {
            CExpr::Const(Value::Int(n)) => Some(*n),
            _ => None,
        };
        let step_lit = step.as_ref().map_or(Some(1), lit);
        if step_lit.is_some_and(|n| n <= 0) {
            self.err(
                "E0407",
                args[2].span,
                "the step of `generate_series` must be positive",
                "use a step of 1 or more; for a descending list keep the series ascending and add `order by g.value desc`",
            );
            return None;
        }
        if let (Some(a), Some(b), Some(st)) = (lit(&vals[0]), lit(&vals[1]), step_lit)
            && a <= b
            && (i128::from(b) - i128::from(a)) / i128::from(st) >= i128::from(SERIES_MAX_VALUES)
        {
            self.err(
                "E0407",
                span,
                format!("this `generate_series` has more than {SERIES_MAX_VALUES} values"),
                format!("a series gives at most {SERIES_MAX_VALUES} values: narrow the bounds or raise the step"),
            );
            return None;
        }
        // Trop de valeurs ou un pas nul, à l'exécution : code `overflow`.
        unit.arith = true;
        let last = vals.pop()?;
        let first = vals.pop()?;
        Some(Series {
            slot: unit.slot(),
            first,
            last,
            step,
            filter: Vec::new(),
            each: None,
        })
    }

    /// `from json_each(j, '/p') e` : une ligne par élément du tableau que
    /// le pointeur littéral désigne. Admis seulement en tête du `select` d'un
    /// `insert ... select` : c'est une source d'écritures, pas de lectures.
    /// `j` est un `json` constant pour la requête (paramètre, variable,
    /// calcul sur eux) ; il est lu une fois.
    fn json_each(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        sel: &Select,
        args: &[Expr],
        mode: SelMode,
    ) -> Option<Series> {
        let span = sel.from.table.span;
        let form = "write `from json_each(<document>, '/path') e`: one row per element of the array at that JSON Pointer, `e.value` (a `json`) and `e.index` (an `int`, from 0)";
        if mode != SelMode::InsertSelect {
            self.err(
                "E0408",
                span,
                "`json_each` is only allowed as the source of an `insert ... select` in an action",
                "ingest the list in an action: `insert into t (a, b) select json_text(e.value, '/a'), json_int(e.value, '/b') from json_each(:doc, '/items') e on conflict do nothing;`; a view, a `let` or a subquery reads tables: store the elements first, or read one part of the document with `json_get`",
            );
            return None;
        }
        if args.len() != 2 {
            self.err(
                "E0408",
                span,
                format!("`json_each` takes 2 arguments, found {}", args.len()),
                form,
            );
            return None;
        }
        let doc = self.expr(unit, scopes, penv, &args[0], Some(ColType::Json), &mut None);
        let pointer = match &args[1].kind {
            ExprKind::Str(p) => match lingot_syntax::json::pointer(p) {
                Some(tokens) => Some((p.clone(), tokens)),
                None => {
                    self.err(
                        "E0223",
                        args[1].span,
                        format!("'{p}' is not a JSON Pointer"),
                        "a JSON Pointer (RFC 6901) is empty (the whole document) or starts with `/`, one `/` before each key or array index: `'/items'`; inside a key write `~1` for `/` and `~0` for `~` (`'/a~1b'` reads the key `a/b`)",
                    );
                    None
                }
            },
            _ => {
                self.err(
                    "E0223",
                    args[1].span,
                    "the path of `json_each` must be a literal in quotes",
                    "write the JSON Pointer itself: `json_each(:doc, '/items')`, or `''` for a document that is itself the array; a parameter or a computed path is not accepted",
                );
                None
            }
        };
        let doc = doc?;
        if doc.ty != Some(ColType::Json) || matches!(doc.e, CExpr::Const(Value::Null)) {
            let got = doc.ty.filter(|_| !matches!(doc.e, CExpr::Const(Value::Null)));
            self.mismatch(args[0].span, "first argument of `json_each`", ColType::Json, got);
            return None;
        }
        let (mut slots, mut tables) = (Vec::new(), BTreeSet::new());
        slots_of(&doc.e, &mut slots);
        expr_tables(&doc.e, &mut tables);
        if !slots.is_empty() || !tables.is_empty() {
            self.err(
                "E0408",
                args[0].span,
                "the document of `json_each` reads a row: it must be the same for the whole statement",
                "pass the document as a parameter of the action (`doc json = null`), or read it first into a variable: `let d = select x.data from t x where x.id = :id;` then `json_each(:d, '/items')`",
            );
            return None;
        }
        let (pointer, tokens) = pointer?;
        Some(Series {
            slot: unit.slot(),
            first: CExpr::Const(Value::Int(0)),
            last: CExpr::Const(Value::Int(0)),
            step: None,
            filter: Vec::new(),
            each: Some(Box::new(JsonEach {
                doc: doc.e,
                pointer,
                tokens,
            })),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn select_in_scope(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        sel: &Select,
        mode: SelMode,
        hints: &[ColType],
        sources: &[Source],
        own: &[usize],
        mut series: Option<Series>,
    ) -> Option<Planned> {
        let mut none: Option<&mut Vec<AggSpec>> = None;
        let view_scan = match std::mem::take(&mut self.view_scan) {
            v if mode == SelMode::View => v,
            _ => ViewScan::No,
        };
        let array_link = std::mem::take(&mut self.array_link).filter(|_| mode == SelMode::Array);
        // Dans l'`array` d'une vue dont la règle cloisonne, la valeur d'une
        // suite ne lie pas la table lue (rapport n° 70, A-M4).
        let tied = mode == SelMode::Array && !self.open_view && !unit.operator;
        let array_link = array_link.filter(|_| tied);
        let paged_view = std::mem::take(&mut self.paged_view) && mode == SelMode::View;
        let ext_view = std::mem::take(&mut self.ext_view) && mode == SelMode::View;
        // Vue de téléchargement : `returns one`, une colonne `file` seule.
        let file_view = std::mem::take(&mut self.file_view) && mode == SelMode::View && sel.items.len() == 1;
        let mut conjs: Vec<Conj> = Vec::new();
        let mut ok = true;
        let mut add_conjs = |this: &mut Self,
                             unit: &mut Unit,
                             scopes: &mut Vec<Scope>,
                             e: &Expr,
                             on_of: Option<usize>,
                             conjs: &mut Vec<Conj>|
         -> bool {
            this.in_where += 1;
            let t = this.expr(unit, scopes, penv, e, Some(ColType::Bool), &mut none);
            this.in_where -= 1;
            let Some(t) = t else {
                return false;
            };
            if !this.want_bool(
                &t,
                e.span,
                if on_of.is_some() {
                    "join condition"
                } else {
                    "`where` condition"
                },
            ) {
                return false;
            }
            let mut parts = Vec::new();
            flatten_and(t.e, &mut parts);
            for p in parts {
                let mut all = Vec::new();
                slots_of(&p, &mut all);
                let deps = all.into_iter().filter(|s| own.contains(s)).collect();
                conjs.push(Conj {
                    expr: p,
                    deps,
                    used: false,
                    on_of,
                });
            }
            true
        };
        // `x.id = json_id(e.value, '/p')` dans la condition `on` d'une table
        // jointe sous `json_each` : la seule place de `json_id`.
        if series.as_ref().is_some_and(|g| g.each.is_some()) {
            for j in &sel.joins {
                json_id_joins(&j.on, &j.table.alias.name, &sel.from.alias.name, &mut self.json_id_at);
            }
        }
        // Rang de la première table jointe parmi les sources : la suite n'en
        // est pas une.
        let first_join = usize::from(series.is_none());
        for (i, j) in sel.joins.iter().enumerate() {
            ok &= add_conjs(self, unit, scopes, &j.on, Some(i + first_join), &mut conjs);
        }
        // Dans `where` et la projection, une table jointe à gauche peut être
        // nulle. Appariement par emplacement : l'alias d'une suite
        // (`generate_series`, `json_each`) n'est pas une source, et un
        // appariement par rang décalerait la nullabilité d'un alias.
        if let Some(sc) = scopes.last_mut() {
            for a in sc.aliases.iter_mut() {
                if let Some(s) = sources.iter().find(|s| s.slot == a.slot && !a.series) {
                    a.nullable = s.left;
                }
            }
        }
        let search_ok = std::mem::take(&mut self.search_here) && mode == SelMode::View && series.is_none();
        let mut search: Option<SearchSpec> = None;
        if let Some(w) = &sel.where_ {
            let mut parts = Vec::new();
            and_parts(w, &mut parts);
            if search_ok && parts.iter().any(|p| is_search(p)) {
                // `matches(...)`, `within(...)` ou `inside(...)` au premier
                // niveau : l'accès de la vue, pas une condition. Le reste se
                // compile comme d'habitude.
                let mut seen = false;
                for p in parts {
                    if !is_search(p) {
                        ok &= add_conjs(self, unit, scopes, p, None, &mut conjs);
                        continue;
                    }
                    if seen {
                        if is_matches(p) && search.as_ref().is_none_or(|s| s.geo.is_none()) {
                            self.err(
                                "E0225",
                                p.span,
                                "a view searches once: this is a second `matches(...)`",
                                "name every searched column in one call: `matches(x.title, x.body, :q)`",
                            );
                        } else {
                            self.err(
                                "E0226",
                                p.span,
                                "a view searches once: this is a second search (`matches`, `within`, `inside`)",
                                "keep one search per view: `within(...)` for a distance, `inside(...)` for a map rectangle, `matches(...)` for words; filter the rest with ordinary conditions",
                            );
                        }
                        ok = false;
                        continue;
                    }
                    seen = true;
                    let spec = if is_matches(p) {
                        self.search_spec(unit, scopes, penv, p, sources)
                    } else {
                        self.geo_spec(unit, scopes, penv, p, sources)
                    };
                    match spec {
                        Some(sp) => search = Some(sp),
                        None => ok = false,
                    }
                }
            } else {
                ok &= add_conjs(self, unit, scopes, w, None, &mut conjs);
            }
        }
        let within = search
            .as_ref()
            .and_then(|sp| sp.geo.as_ref())
            .is_some_and(|g| g.shape == GeoShape::Within);
        if within
            && let Some(sp) = &search
            && let Some(item) = sel.items.iter().find(|i| {
                i.alias.as_ref().is_some_and(|a| a.name == "distance")
                    && !matches!(&i.expr.kind, ExprKind::Column { table: None, name } if name == "distance")
            })
        {
            self.err(
                "E0226",
                item.alias.as_ref().map_or(sp.span, |a| a.span),
                "`distance` names the distance of the search in this view: another selected column cannot take that name",
                "select `distance` itself, or rename the column: `... as km`",
            );
            ok = false;
        }
        if let Some(sp) = search.as_ref().filter(|sp| sp.geo.is_none())
            && let Some(item) = sel
                .items
                .iter()
                .find(|i| i.alias.as_ref().is_some_and(|a| a.name == "rank"))
        {
            self.err(
                "E0225",
                item.alias.as_ref().map_or(sp.span, |a| a.span),
                "`rank` names the relevance of the search in this view: a selected column cannot take that name",
                "rename the column: `... as score`",
            );
            ok = false;
        }

        // Tri demandé : une expression sans sous-requête, ou l'alias d'une
        // colonne projetée.
        let mut order: Vec<OrderKey> = Vec::new();
        for o in &sel.order_by {
            if search.as_ref().is_some_and(|sp| sp.geo.is_some())
                && matches!(&o.expr.kind, ExprKind::Column { table: None, name } if name == "distance")
            {
                order.push(OrderKey {
                    e: None,
                    rank: false,
                    distance: true,
                    item: None,
                    desc: o.desc,
                    nulls_first: o.nulls_first.unwrap_or(o.desc),
                    span: o.expr.span,
                });
                continue;
            }
            if search.as_ref().is_some_and(|sp| sp.geo.is_none())
                && matches!(&o.expr.kind, ExprKind::Column { table: None, name } if name == "rank")
            {
                order.push(OrderKey {
                    e: None,
                    rank: true,
                    distance: false,
                    item: None,
                    desc: o.desc,
                    nulls_first: o.nulls_first.unwrap_or(o.desc),
                    span: o.expr.span,
                });
                continue;
            }
            let item = match &o.expr.kind {
                ExprKind::Column { table: None, name } => sel
                    .items
                    .iter()
                    .position(|i| i.object.is_none() && i.alias.as_ref().is_some_and(|a| a.name == *name)),
                // Alias pointé `objet.clé` : jamais confondu avec une colonne,
                // un objet ne porte pas le nom d'un alias de table.
                ExprKind::Column { table: Some(t), name } => sel.items.iter().position(|i| {
                    i.object.as_ref().is_some_and(|o| o.name == *t) && i.alias.as_ref().is_some_and(|a| a.name == *name)
                }),
                _ => None,
            };
            let src = item.map_or(&o.expr, |i| &sel.items[i].expr);
            if let ExprKind::Call { name, .. } = &src.kind
                && self.externs.contains_key(name)
            {
                self.err("E0553", o.expr.span, ext_misplaced(name), ext_misplaced_fix(name));
                ok = false;
                continue;
            }
            let mut key = OrderKey {
                e: None,
                rank: false,
                distance: false,
                item,
                desc: o.desc,
                nulls_first: o.nulls_first.unwrap_or(o.desc),
                span: o.expr.span,
            };
            if has_aggregate(src) {
                // Un agrégat se trie par son alias, une fois projeté.
                if item.is_none() {
                    self.err(
                        "E0403",
                        o.expr.span,
                        "`order by` cannot compute an aggregate",
                        "select the aggregate and order by its alias: `select ..., sum(x.amount) as total ... order by total desc`",
                    );
                    ok = false;
                } else {
                    order.push(key);
                }
                continue;
            }
            let subquery = "order by an expression of the rows read (`order by lower(t.name)`, `order by t.qty * t.price desc`) or by the alias of a selected column; a subquery cannot be a sort key";
            if matches!(src.kind, ExprKind::Array(_) | ExprKind::Scalar(_)) {
                self.err("E0403", o.expr.span, "`order by` cannot read a subquery", subquery);
                ok = false;
                continue;
            }
            let Some(t) = self.expr(unit, scopes, penv, src, None, &mut None) else {
                ok = false;
                continue;
            };
            if self.json_refused(t.ty, o.expr.span, "`order by` key") {
                ok = false;
                continue;
            }
            let (mut slots, mut tables) = (Vec::new(), BTreeSet::new());
            slots_of(&t.e, &mut slots);
            expr_tables(&t.e, &mut tables);
            if !tables.is_empty() {
                self.err("E0403", o.expr.span, "`order by` cannot read a subquery", subquery);
                ok = false;
            } else if slots.is_empty() {
                self.err(
                    "E0403",
                    o.expr.span,
                    "this `order by` key reads no column: it sorts nothing",
                    "order by a column, an expression of columns or the alias of a selected column (`order by t.name`, `order by total desc`); a position such as `order by 1` does not exist",
                );
                ok = false;
            } else {
                // `0 - x.n` sur une colonne entière se lit `x.n desc`
                // (issue #32) : l'index de la colonne sert alors l'ordre.
                // Les nuls gardent leur place (`0 - null` est nul).
                let e = match t.e {
                    CExpr::Arith(ArithOp::Sub, z, x)
                        if matches!(*z, CExpr::Const(Value::Int(0)))
                            && matches!(*x, CExpr::Col { slot, col } if col != 0
                                && sources.iter().any(|s| s.slot == slot
                                    && self.schema.tables[s.table].cols[col].ty == ColType::Int)) =>
                    {
                        key.desc = !key.desc;
                        *x
                    }
                    e => e,
                };
                key.e = Some(e);
                order.push(key);
            }
        }
        if !ok {
            return None;
        }

        // Une recherche fixe l'ordre de ses lignes : par pertinence, ou des
        // plus récentes aux plus anciennes.
        let search_order = match &search {
            None => None,
            Some(sp) if sp.geo.is_some() => {
                let id_key = |k: &OrderKey| k.e == Some(CExpr::Col { slot: sp.slot, col: 0 });
                let got = match order.as_slice() {
                    [d, i] if within && d.distance && !d.desc && id_key(i) && !i.desc => Some(SearchOrder::Distance),
                    [i] if id_key(i) && i.desc => Some(SearchOrder::Recent),
                    _ => None,
                };
                if got.is_none() {
                    let span = order.first().map_or(sp.span, |k| k.span);
                    let a = &sources[0].alias;
                    let fix = if within {
                        format!(
                            "end the view with `order by distance, {a}.id` (nearest first, ties by `id`) or `order by {a}.id desc` (newest first); write {GEO_FORM}"
                        )
                    } else {
                        format!(
                            "end the view with `order by {a}.id desc`: a rectangle has no centre to measure from; to list the nearest first, search with `within(...)`; write {GEO_FORM}"
                        )
                    };
                    self.err(
                        "E0226",
                        span,
                        if within {
                            "a view that searches by distance orders its rows from the nearest or from the newest"
                        } else {
                            "a view that searches a rectangle orders its rows from the newest"
                        },
                        fix,
                    );
                    return None;
                }
                got
            }
            Some(sp) => {
                let id_desc = |k: &OrderKey| k.desc && k.e == Some(CExpr::Col { slot: sp.slot, col: 0 });
                let got = match order.as_slice() {
                    [r, i] if r.rank && r.desc && id_desc(i) => Some(SearchOrder::Rank),
                    [i] if id_desc(i) => Some(SearchOrder::Recent),
                    _ => None,
                };
                if got.is_none() {
                    let span = order.first().map_or(sp.span, |k| k.span);
                    self.err(
                        "E0225",
                        span,
                        "a view that searches orders its rows by relevance or from the newest",
                        format!(
                            "end the view with `order by rank desc, {a}.id desc` (most relevant first, ties newest first) or `order by {a}.id desc` (newest first); write {SEARCH_FORM}",
                            a = sources[0].alias
                        ),
                    );
                    return None;
                }
                got
            }
        };
        if let Some(sp) = &search
            && (!sel.group_by.is_empty() || sel.items.iter().any(|i| has_aggregate(&i.expr)))
        {
            let (code, form) = if sp.geo.is_some() {
                ("E0226", GEO_FORM)
            } else {
                ("E0225", SEARCH_FORM)
            };
            self.err(
                code,
                sel.span,
                "a view that searches cannot aggregate or group its rows",
                format!("list the rows found: {form}"),
            );
            return None;
        }

        // Ordre des jointures et accès.
        let first_left = sources.iter().position(|s| s.left).unwrap_or(sources.len());
        // La suite est liée avant toute table.
        let mut bound: Vec<usize> = series.iter().map(|g| g.slot).collect();
        let mut remaining: Vec<usize> = (0..sources.len()).collect();
        let mut steps: Vec<Step> = Vec::new();
        let mut step_of_slot: HashMap<usize, usize> = HashMap::new();
        let mut order_tail_used = false;
        // Page fusionnée (issue #12) : voir `Query::merge`.
        let mut merge = false;
        while !remaining.is_empty() {
            let pick = {
                let cand_score = |this: &Self, si: usize, bound: &[usize]| -> u8 {
                    let s = &sources[si];
                    let (cols, selective) = eq_cols(&conjs, s, si, bound, tied);
                    if cols.is_empty() {
                        0
                    } else if cols.contains(&0) {
                        3
                    } else if this.schema.tables[s.table]
                        .indexes
                        .iter()
                        .any(|ix| ix.unique && ix.cols.iter().all(|k| cols.contains(&k.col)))
                    {
                        2
                    } else {
                        // Une égalité avec un littéral seul ne borne rien.
                        selective as u8
                    }
                };
                let reorderable: Vec<usize> = remaining.iter().copied().filter(|&i| i < first_left).collect();
                // Sans égalité qui borne : refus, sauf dans une unité
                // `operator`, où la table est parcourue (`unbounded`).
                // Toutes les sources supposées liées : une table dont le
                // score reste nul n'est bornée par rien, quoi qu'on lise
                // avant elle.
                let all_slots: Vec<usize> = sources.iter().map(|s| s.slot).chain(bound.iter().copied()).collect();
                // La table filtrée d'une vue qui la déclare par `scan (...)`
                // mène la requête quand rien ne peut la borner : une table
                // jointe atteinte par un paramètre (`join services s on s.id
                // = :service_id`) ne prend pas sa place.
                let declared_lead = steps.is_empty()
                    && view_scan == ViewScan::Declared
                    && series.is_none()
                    && reorderable.contains(&0)
                    && cand_score(self, 0, &all_slots) == 0;
                let searching = steps.is_empty() && search.is_some();
                let (i, score) = if searching {
                    // La table cherchée mène : l'index de recherche la borne.
                    (0, 1)
                } else if declared_lead {
                    (0, 0)
                } else if steps.is_empty() && !reorderable.is_empty() {
                    let mut best = (0u8, reorderable[0]);
                    for &i in &reorderable {
                        let sc = cand_score(self, i, &bound);
                        if sc > best.0 {
                            best = (sc, i);
                        }
                    }
                    // Vue paginée : la première table, bornée par sa propre
                    // égalité, mène et donne le tri ; une table jointe lue
                    // par un paramètre (une ligne au plus) ne prend pas sa
                    // place. Sans cela la vue serait refusée (E0403).
                    if paged_view && best.1 != 0 && best.0 >= 2 && series.is_none() && reorderable.contains(&0) {
                        let sc = cand_score(self, 0, &bound);
                        if sc > 0 {
                            best = (sc, 0);
                        }
                    }
                    (best.1, best.0)
                } else if !reorderable.is_empty() {
                    match reorderable.iter().copied().find(|&i| cand_score(self, i, &bound) > 0) {
                        Some(i) => (i, 1),
                        // Aucune n'est atteignable : E0401 nomme celle que
                        // rien ne borne, pas celle qui attend une autre.
                        None if !unit.operator => (
                            reorderable
                                .iter()
                                .copied()
                                .find(|&i| cand_score(self, i, &all_slots) == 0)
                                .unwrap_or(reorderable[0]),
                            0,
                        ),
                        None => (reorderable[0], 0),
                    }
                } else {
                    let i = remaining[0];
                    (i, cand_score(self, i, &bound))
                };
                // Seule la table filtrée d'une vue se déclare par `scan (...)`.
                let filtered = steps.is_empty() && i == 0 && series.is_none();
                if score == 0 && !unit.operator && !(filtered && view_scan == ViewScan::Declared) {
                    if let Some(fix) = &array_link {
                        self.err(
                            "E0404",
                            sources[i].span,
                            format!(
                                "`array(select ...)` is not correlated with the outer row by an equality: table `{}` is reached by the value of the series alone, which reads the rows of every account",
                                self.schema.tables[sources[i].table].name
                            ),
                            fix.clone(),
                        );
                        return None;
                    }
                    // La première table d'une vue peut se déclarer, même si
                    // une table jointe par un paramètre a été lue avant elle.
                    let first_table = i == 0 && series.is_none();
                    self.full_scan(&sources[i], &conjs, first_table && view_scan == ViewScan::Hint);
                    return None;
                }
                (i, score == 0)
            };
            let (pick, unbounded) = pick;
            remaining.retain(|&i| i != pick);
            let src = &sources[pick];
            // Égalités utilisables : une par colonne.
            let mut eqs: Vec<(usize, usize, CExpr)> = Vec::new(); // (col, conj, rhs)
            let mut ranges: Vec<(usize, usize, CmpOp, CExpr)> = Vec::new();
            // `starts_with(colonne, préfixe)` : un intervalle sur la colonne.
            let mut prefixes: Vec<(usize, usize, CExpr)> = Vec::new(); // (col, conj, préfixe)
            for (ci, c) in conjs.iter().enumerate() {
                if c.used || !usable(c, src, pick, &bound) {
                    continue;
                }
                if let CExpr::StartsWith(x, y) = &c.expr
                    && let CExpr::Col { slot, col } = **x
                    && slot == src.slot
                    && col != 0
                {
                    let mut d = Vec::new();
                    slots_of(y, &mut d);
                    if !d.contains(&src.slot) && !prefixes.iter().any(|p| p.0 == col) {
                        prefixes.push((col, ci, (**y).clone()));
                    }
                }
                if let CExpr::Cmp(op, a, b) = &c.expr {
                    for (x, y, op) in [(a, b, *op), (b, a, flip(*op))] {
                        if let CExpr::Col { slot, col } = **x
                            && slot == src.slot
                        {
                            let mut d = Vec::new();
                            slots_of(y, &mut d);
                            if d.contains(&src.slot) {
                                continue;
                            }
                            if op == CmpOp::Eq {
                                if !eqs.iter().any(|e| e.0 == col) {
                                    eqs.push((col, ci, (**y).clone()));
                                }
                            } else if op != CmpOp::Ne && col != 0 {
                                // Une inégalité sur `id` reste un filtre : `id`
                                // n'est une colonne d'index qu'en suffixe.
                                ranges.push((col, ci, op, (**y).clone()));
                            }
                            break;
                        }
                    }
                }
            }
            let mut step_tail: Vec<(usize, bool, bool)> = Vec::new();
            let access = if let (Some(sp), true) = (&search, steps.is_empty()) {
                // Partition : les égalités de la table cherchée à un
                // paramètre, à la session ou à un calcul sur eux, sauf `id` ;
                // une égalité à un littéral reste un filtre (un index par
                // valeur filtrée multiplierait les écritures). Colonnes
                // triées.
                let mut part: Vec<usize> = eqs.iter().filter(|e| e.0 != 0 && varies(&e.2)).map(|e| e.0).collect();
                part.sort();
                part.dedup();
                let index = self.request_search(src.table, &part, &sp.cols, sp.geo.is_some());
                let mut eq_exprs = Vec::new();
                for col in &part {
                    if let Some(e) = eqs.iter().find(|e| e.0 == *col) {
                        conjs[e.1].used = true;
                        eq_exprs.push(e.2.clone());
                    }
                }
                Access::Search {
                    search: index.unwrap_or(0),
                    eq: eq_exprs,
                    eq_cols: part,
                    query: sp.query.clone(),
                    order: search_order.unwrap_or(SearchOrder::Recent),
                    geo: sp.geo.clone(),
                }
            } else if let Some(p) = eqs.iter().find(|e| e.0 == 0) {
                conjs[p.1].used = true;
                Access::Point { id: p.2.clone() }
            } else {
                let mut eq_set: Vec<usize> = eqs.iter().map(|e| e.0).collect();
                // Si les égalités couvrent un index `unique`, il suffit : une
                // ligne au plus, les autres égalités deviennent des filtres.
                let t = &self.schema.tables[src.table];
                if let Some(ix) = t.indexes.iter().find(|ix| {
                    ix.unique
                        && ix
                            .cols
                            .iter()
                            .all(|k| eq_set.contains(&k.col) && t.cols[k.col].not_null)
                }) {
                    eq_set = ix.cols.iter().map(|k| k.col).collect();
                }
                // Colonnes de tri servies par cette table, si elle mène la requête.
                let mut tail: Vec<(usize, bool, bool)> = Vec::new();
                // Elle la mène aussi quand tout ce qui est lu avant elle rend
                // une ligne au plus (`join profiles a on a.user_id =
                // p.author_id where a.handle = :handle`) : la valeur de
                // jointure est alors une égalité connue, comme un paramètre.
                // Jamais une table jointe à gauche : sans correspondance elle
                // rend une ligne nulle, qui n'a pas de clé d'index.
                let leads_order = steps.iter().all(|s| s.single() && !s.left)
                    && !src.left
                    && series.is_none()
                    && !order.is_empty()
                    && order
                        .iter()
                        .all(|o| matches!(o.e, Some(CExpr::Col { slot, .. }) if slot == src.slot));
                // Page fusionnée (issue #12) : une seule table lue avant
                // celle-ci rend plusieurs lignes, et chacune borne celle-ci
                // par une égalité. Ses intervalles d'index, rangés dans
                // l'ordre de la vue, se fusionnent : « les messages de ceux
                // que je suis », paginés sans fil écrit à la publication.
                let merges = !leads_order
                    && paged_view
                    && search.is_none()
                    && !src.left
                    && series.is_none()
                    && !order.is_empty()
                    && !eq_set.is_empty()
                    && !t
                        .indexes
                        .iter()
                        .any(|ix| ix.unique && ix.cols.iter().all(|k| eq_set.contains(&k.col)))
                    && steps.iter().all(|s| !s.left)
                    && steps.iter().filter(|s| !s.single()).count() == 1
                    && steps.last().is_some_and(|s| !s.single())
                    && eqs.iter().filter(|e| eq_set.contains(&e.0)).any(|e| {
                        any_expr_all(
                            &e.2,
                            &|x| matches!(x, CExpr::Col { slot, .. } if steps.last().is_some_and(|l| l.slot == *slot)),
                        )
                    })
                    && order
                        .iter()
                        .all(|o| matches!(o.e, Some(CExpr::Col { slot, .. }) if slot == src.slot));
                if merges {
                    merge = true;
                }
                if leads_order || merges {
                    for o in &order {
                        if let Some(CExpr::Col { col, .. }) = o.e
                            && !eq_set.contains(&col)
                        {
                            tail.push((col, o.desc, o.nulls_first));
                        }
                    }
                    order_tail_used = true;
                }
                let ranged = ranges.iter().map(|r| r.0).chain(prefixes.iter().map(|p| p.0));
                let range_col = match tail.first() {
                    Some(t) => Some(t.0).filter(|c| ranged.clone().any(|r| r == *c)),
                    None => ranged.clone().find(|c| !eq_set.contains(c)),
                };
                if tail.is_empty()
                    && let Some(rc) = range_col
                {
                    tail.push((rc, false, false));
                }
                // Ni égalité, ni borne, ni tri autre que `id` : aucun index
                // ne sert, la table est lue dans l'ordre de sa clé primaire.
                if eq_set.is_empty() && matches!(tail.as_slice(), [] | [(0, false, _)]) {
                    step_of_slot.insert(src.slot, steps.len());
                    bound.push(src.slot);
                    steps.push(Step {
                        slot: src.slot,
                        table: src.table,
                        access: Access::Scan,
                        index_only: false,
                        counted: false,
                        unbounded,
                        left: src.left,
                        on: Vec::new(),
                        post: Vec::new(),
                        prefilter: None,
                        tail: Vec::new(),
                    });
                    continue;
                }
                let avoid = match &self.moving {
                    Some((slot, cols)) if *slot == src.slot => cols.clone(),
                    _ => Vec::new(),
                };
                let (index, eq_order) = self.request_index(src.table, &eq_set, &tail, &avoid);
                if !self.frozen && avoid.is_empty() {
                    step_tail = tail.clone();
                }
                let mut eq_exprs = Vec::new();
                let mut eq_cols = Vec::new();
                for col in &eq_order {
                    if let Some(e) = eqs.iter().find(|e| e.0 == *col) {
                        conjs[e.1].used = true;
                        eq_exprs.push(e.2.clone());
                        eq_cols.push(*col);
                    }
                }
                let (mut lo, mut hi) = (None, None);
                // Le préfixe borne à lui seul les deux côtés ; d'autres
                // inégalités sur la même colonne restent des filtres.
                let prefix = range_col.and_then(|rc| prefixes.iter().find(|p| p.0 == rc)).map(|p| {
                    conjs[p.1].used = true;
                    p.2.clone()
                });
                if let Some(rc) = range_col.filter(|_| prefix.is_none()) {
                    for r in ranges.iter().filter(|r| r.0 == rc) {
                        match r.2 {
                            CmpOp::Gt | CmpOp::Ge if lo.is_none() => {
                                lo = Some((r.3.clone(), r.2 == CmpOp::Ge));
                                conjs[r.1].used = true;
                            }
                            CmpOp::Lt | CmpOp::Le if hi.is_none() => {
                                hi = Some((r.3.clone(), r.2 == CmpOp::Le));
                                conjs[r.1].used = true;
                            }
                            _ => {}
                        }
                    }
                }
                let at_most_one = self.schema.tables[src.table]
                    .indexes
                    .iter()
                    .any(|ix| ix.unique && ix.cols.iter().all(|k| eq_set.contains(&k.col)));
                Access::Range {
                    index: index.unwrap_or(0),
                    eq: eq_exprs,
                    eq_cols,
                    lo,
                    hi,
                    prefix,
                    at_most_one,
                }
            };
            step_of_slot.insert(src.slot, steps.len());
            bound.push(src.slot);
            steps.push(Step {
                slot: src.slot,
                table: src.table,
                access,
                index_only: false,
                counted: false,
                unbounded,
                left: src.left,
                on: Vec::new(),
                post: Vec::new(),
                prefilter: None,
                tail: step_tail,
            });
        }

        // Conditions restantes : au plus tôt, là où tout est lié.
        let mut pre = Vec::new();
        for c in conjs {
            if c.used {
                continue;
            }
            let last = c.deps.iter().filter_map(|s| step_of_slot.get(s)).max().copied();
            match (c.on_of, last) {
                (Some(si), _) if sources[si].left => {
                    let st = step_of_slot[&sources[si].slot];
                    steps[st].on.push(c.expr);
                }
                // Une condition qui ne lit que la suite la filtre, valeur par
                // valeur ; sans rien lire, elle est évaluée une fois.
                (_, None) => match &mut series {
                    Some(g) if !c.deps.is_empty() => g.filter.push(c.expr),
                    _ => pre.push(c.expr),
                },
                (_, Some(st)) => {
                    let touches_left = c.deps.iter().any(|s| sources.iter().any(|x| x.slot == *s && x.left));
                    if touches_left {
                        steps[st].post.push(c.expr);
                    } else {
                        steps[st].on.push(c.expr);
                    }
                }
            }
        }

        let single_row = series.is_none()
            && steps.iter().all(|s| match &s.access {
                Access::Point { .. } => true,
                Access::Scan => false,
                Access::Range { at_most_one, .. } => *at_most_one,
                Access::Search { .. } => false,
            });
        // Rapport n° 51 (C1) : un tri qui lit `session.user_id` reste dans la
        // requête même sur une ligne au plus, pour que l'analyse de la
        // dépendance à la session (E0523) le voie ; trier une ligne ne coûte
        // rien.
        let sort_reads_session = order.iter().any(|o| {
            o.e.as_ref()
                .is_some_and(|e| any_expr_all(e, &|x| matches!(x, CExpr::SessionUser | CExpr::SessionVisitor)))
        });
        // Une suite rend ses valeurs en ordre croissant.
        let order_served = order.is_empty()
            || search_order.is_some()
            || (single_row && !sort_reads_session)
            || match &series {
                Some(g) => {
                    let rank = match g.each {
                        Some(_) => CExpr::EachIndex(g.slot),
                        None => CExpr::SeriesValue(g.slot),
                    };
                    matches!(order.as_slice(), [k] if k.e.as_ref() == Some(&rank) && !k.desc)
                }
                None => order_tail_used,
            };

        // Projection. `distance` s'y lit dans une vue qui cherche par
        // `within(...)`.
        if within {
            self.geo_distance = Some(sources[0].slot);
        }
        let mut aggs: Vec<AggSpec> = Vec::new();
        let mut project: Vec<CExpr> = Vec::new();
        let mut fields: Vec<Field> = Vec::new();
        let mut cols: Vec<(Option<ColType>, bool)> = Vec::new();
        let mut ok = true;
        if mode == SelMode::Exists {
            ok &= self.flat_aliases(sel, "`exists (...)`");
            // `exists (select count(*) ...)` serait toujours vrai : refusé
            // plutôt qu'ignoré.
            for item in &sel.items {
                if let ExprKind::Call { name, .. } = &item.expr.kind
                    && matches!(name.as_str(), "count" | "sum" | "min" | "max")
                {
                    self.err(
                        "E0214",
                        item.expr.span,
                        format!("`{name}` has no effect inside `exists (...)`: `exists` only tests whether a row matches"),
                        "write `exists (select 1 from ... where ...)`; to compare a count in an action read it first: `let n = select count(*) from t x where ...;` then `check :n < 5 else 'code';`",
                    );
                    ok = false;
                }
            }
        }
        if mode == SelMode::InsertSelect {
            ok &= self.flat_aliases(sel, "`insert ... select`");
        }
        if mode != SelMode::Exists {
            for (i, item) in sel.items.iter().enumerate() {
                let (ce, ty, nullable): (CExpr, Ty, bool) = if let ExprKind::Array(sub) = &item.expr.kind {
                    if mode != SelMode::View {
                        self.err(
                            "E0404",
                            item.expr.span,
                            "`array(select ...)` is only allowed in the select list of a view",
                            "remove it here",
                        );
                        ok = false;
                        continue;
                    }
                    let Some(p) = self.array(unit, scopes, penv, sub, own) else {
                        ok = false;
                        continue;
                    };
                    // Une seule expression sans alias : une liste de valeurs
                    // nues. Avec un alias ou plusieurs colonnes : des objets.
                    let ty = match (sub.items.as_slice(), p.fields.first().map(|f| &f.ty)) {
                        ([one], Some(Ty::Scalar(t))) if one.alias.is_none() => Ty::Values(*t),
                        _ => Ty::List(p.fields),
                    };
                    (CExpr::Array(Box::new(p.query)), ty, false)
                } else if let ExprKind::Scalar(sub) = &item.expr.kind {
                    if mode != SelMode::View {
                        self.err(
                            "E0404",
                            item.expr.span,
                            "`(select ...)` is only allowed in the select list of a view",
                            "remove it here",
                        );
                        ok = false;
                        continue;
                    }
                    let Some((q, ty, nullable)) = self.scalar(unit, scopes, penv, sub, own) else {
                        ok = false;
                        continue;
                    };
                    (CExpr::Scalar(Box::new(q)), Ty::Scalar(ty), nullable)
                } else if let ExprKind::Call {
                    name,
                    args,
                    star,
                    filter,
                } = &item.expr.kind
                    && ext_view
                    && (self.externs.contains_key(name) || self.broken_externs.contains_key(name))
                {
                    // Une fonction dont le module ou la signature est déjà
                    // refusé : pas de seconde erreur.
                    let Some(func) = self.externs.get(name).cloned() else {
                        ok = false;
                        continue;
                    };
                    let odd = *star || filter.is_some();
                    let Some(t) = self.view_extern(unit, scopes, penv, &item.expr, &func, args, odd, &mut aggs) else {
                        ok = false;
                        continue;
                    };
                    cols.push((t.ty, t.nullable));
                    (t.e, Ty::Scalar(func.ret), t.nullable)
                } else {
                    let hint = if mode == SelMode::InsertSelect {
                        hints.get(i).copied()
                    } else {
                        None
                    };
                    let mut slot = Some(&mut aggs);
                    self.file_ok = file_view && matches!(item.expr.kind, ExprKind::Column { .. });
                    let t = self.expr(unit, scopes, penv, &item.expr, hint, &mut slot);
                    self.file_ok = false;
                    let Some(t) = t else {
                        ok = false;
                        continue;
                    };
                    if t.ty == Some(ColType::Interval) && mode != SelMode::InsertSelect {
                        self.err(
                            "E0205",
                            item.expr.span,
                            "a query cannot return an `interval`",
                            format!("select whole seconds instead: `extract(epoch from <interval>) as seconds`; {INTERVAL_FIX}"),
                        );
                        ok = false;
                        continue;
                    }
                    cols.push((t.ty, t.nullable));
                    let Some(ty) = t.ty else {
                        if mode == SelMode::InsertSelect {
                            project.push(t.e);
                            continue;
                        }
                        self.err(
                            "E0205",
                            item.expr.span,
                            "selected value `null` has no type",
                            "select a column or remove it",
                        );
                        ok = false;
                        continue;
                    };
                    (t.e, Ty::Scalar(ty), t.nullable)
                };
                let _ = nullable;
                if mode == SelMode::InsertSelect {
                    project.push(ce);
                    continue;
                }
                let name = match (&item.alias, &item.expr.kind) {
                    (Some(a), _) => a.name.clone(),
                    (None, ExprKind::Column { name, .. }) => name.clone(),
                    _ => {
                        self.err(
                            "E0206",
                            item.expr.span,
                            "selected expression has no name",
                            "name it with `as`: `count(*) as total`",
                        );
                        ok = false;
                        continue;
                    }
                };
                let Some(obj) = &item.object else {
                    if fields.iter().any(|f| f.object.is_none() && f.name == name) {
                        self.err(
                            "E0207",
                            item.alias.as_ref().map(|a| a.span).unwrap_or(item.expr.span),
                            format!("two selected columns are named `{name}`"),
                            format!("rename one with `as`: `... as other_{name}`"),
                        );
                        ok = false;
                        continue;
                    }
                    fields.push(Field { name, ty, object: None });
                    project.push(ce);
                    continue;
                };
                // Alias pointé `as objet.clé`.
                if scopes.iter().any(|s| s.aliases.iter().any(|a| a.name == obj.name)) {
                    self.err(
                        "E0220",
                        obj.span,
                        format!("nested object `{0}` has the name of the table alias `{0}`", obj.name),
                        format!("rename the object or the table alias, so that `{0}.{name}` names one thing: `as {0}_info.{name}`", obj.name),
                    );
                    ok = false;
                    continue;
                }
                if fields
                    .iter()
                    .any(|f| f.object.as_ref().is_some_and(|o| o.name == obj.name) && f.name == name)
                {
                    self.err(
                        "E0207",
                        obj.span,
                        format!("nested object `{}` has two keys named `{name}`", obj.name),
                        format!("rename one key: `... as {}.other_{name}`", obj.name),
                    );
                    ok = false;
                    continue;
                }
                fields.push(Field {
                    name,
                    ty,
                    object: Some(Nested {
                        name: obj.name.clone(),
                        keys: Vec::new(),
                    }),
                });
                project.push(ce);
            }
            // Un nom désigne une colonne ou un objet, jamais les deux. Puis la
            // forme de sortie : la première clé de chaque objet porte les
            // rangs de toutes, les lignes restent plates.
            let mut i = 0;
            while ok && i < fields.len() {
                let item = sel.items.get(i);
                let Some(obj) = fields[i].object.as_ref().map(|o| o.name.clone()) else {
                    i += 1;
                    continue;
                };
                if fields.iter().any(|f| f.object.is_none() && f.name == obj) {
                    self.err(
                        "E0207",
                        item.and_then(|it| it.object.as_ref()).map_or(sel.span, |o| o.span),
                        format!("`{obj}` names both a selected column and a nested object"),
                        format!("rename one of them: `... as {obj}_id` for the column, or `... as {obj}_info.<key>` for the object"),
                    );
                    ok = false;
                    break;
                }
                let of = |f: &Field| f.object.as_ref().is_some_and(|o| o.name == obj);
                if !fields[..i].iter().any(of) {
                    let keys = (i..fields.len()).filter(|&k| of(&fields[k])).collect();
                    if let Some(o) = &mut fields[i].object {
                        o.keys = keys;
                    }
                }
                i += 1;
            }
        }
        self.geo_distance = None;

        // Groupement.
        let grouped = !aggs.is_empty() || !sel.group_by.is_empty();
        let mut group_by = Vec::new();
        // Une clé de groupe refusée : les colonnes qui la répètent ne sont
        // pas signalées une seconde fois (rapport n° 29, B5).
        for g in &sel.group_by {
            let fix = "group by a column or an expression of the rows read, without aggregate or subquery: `group by t.col`, `group by date(t.created_at)`";
            if has_aggregate(g) || matches!(g.kind, ExprKind::Array(_) | ExprKind::Scalar(_)) {
                self.err(
                    "E0214",
                    g.span,
                    "`group by` cannot contain an aggregate or a subquery",
                    fix,
                );
                ok = false;
                continue;
            }
            let Some(t) = self.expr(unit, scopes, penv, g, None, &mut None) else {
                ok = false;
                continue;
            };
            if self.json_refused(t.ty, g.span, "`group by` key") {
                ok = false;
                continue;
            }
            let (mut slots, mut tables) = (Vec::new(), BTreeSet::new());
            slots_of(&t.e, &mut slots);
            expr_tables(&t.e, &mut tables);
            if !tables.is_empty() {
                self.err(
                    "E0214",
                    g.span,
                    "`group by` cannot contain an aggregate or a subquery",
                    fix,
                );
                ok = false;
            } else if slots.is_empty() {
                self.err(
                    "E0214",
                    g.span,
                    "this `group by` key reads no column: it groups nothing",
                    format!("{fix}; a position such as `group by 1` does not exist"),
                );
                ok = false;
            } else {
                group_by.push(t.e);
            }
        }
        let mut sort: Vec<SortKey> = Vec::new();
        if grouped {
            if mode == SelMode::Exists {
                self.err(
                    "E0214",
                    sel.span,
                    "`group by` in `exists (...)` has no effect",
                    "remove `group by`",
                );
                ok = false;
            }
            // Une seule erreur pour la requête, sur la première colonne fautive.
            let mut reported = group_by.len() < sel.group_by.len();
            for (p, item) in project.iter_mut().zip(&sel.items) {
                match regroup(p, &group_by) {
                    Some(e) => *p = e,
                    None if reported => {}
                    None => {
                        reported = true;
                        self.err(
                            "E0214",
                            item.expr.span,
                            "selected column is neither grouped nor aggregated",
                            "add the column to `group by`, or wrap it in `min(...)`, `max(...)` or `count(...)`; with `group by <expression>`, select the same expression",
                        );
                        ok = false;
                    }
                }
            }
            for o in &order {
                // L'alias d'un agrégat : la colonne projetée, déjà regroupée.
                let key = match &o.e {
                    Some(e) => regroup(e, &group_by),
                    None => o.item.and_then(|i| project.get(i)).cloned(),
                };
                match key {
                    Some(e) => sort.push(SortKey {
                        expr: e,
                        desc: o.desc,
                        nulls_first: o.nulls_first,
                    }),
                    None if !ok => {}
                    None => {
                        self.err(
                            "E0214",
                            o.span,
                            "`order by` key is neither a `group by` expression nor a selected aggregate",
                            "order a grouped view by an expression of its `group by`, or by the alias of a selected aggregate: `select ..., sum(x.amount) as total ... group by ... order by total desc`",
                        );
                        ok = false;
                    }
                }
            }
        } else if !order_served {
            for o in &order {
                sort.push(SortKey {
                    expr: o.e.clone()?,
                    desc: o.desc,
                    nulls_first: o.nulls_first,
                });
            }
            // Un tri en mémoire sur une valeur calculée porte sur un
            // résultat borné.
            if mode == SelMode::InsertSelect
                && sel.limit.is_none()
                && let Some(o) = order.iter().find(|o| !matches!(o.e, Some(CExpr::Col { .. })))
            {
                self.err(
                    "E0403",
                    o.span,
                    "this `order by` sorts in memory and needs a `limit`",
                    "add `limit n` after `order by`, or order by columns of the first table only",
                );
                ok = false;
            }
        }
        // Sous `json_each`, une table jointe rend une ligne au plus par
        // élément : l'ingestion écrit une ligne par élément, jamais plus.
        if series.as_ref().is_some_and(|g| g.each.is_some())
            && let Some(st) = steps.iter().find(|st| !st.single())
        {
            let span = sources
                .iter()
                .find(|x| x.slot == st.slot)
                .map_or(sel.from.table.span, |x| x.span);
            let tn = self.schema.tables[st.table].name.clone();
            self.err(
                "E0408",
                span,
                format!("`json_each` joins `{tn}`, which may give several rows per element"),
                {
                    let key = match crate::writes::owner_col(&self.schema, st.table) {
                        Some(o) => format!("`join {tn} x on x.id = json_id(e.value, '/{tn}_id') where x.{o} = session.user_id`"),
                        None => format!("`join {tn} x on x.id = json_id(e.value, '/{tn}_id')`, in an `operator` action or with a `where` that ties `x` to the user"),
                    };
                    format!("join a table under `json_each` only by equality on its `id` or on every column of a `unique` constraint, one row at most per element ({key}); to test other rows, write `exists (select 1 from {tn} x where ...)` in `where`")
                },
            );
            ok = false;
        }
        if !ok {
            return None;
        }
        let limit = sel.limit.map(|l| l.0);
        let query = Query {
            pre,
            series: series.map(Box::new),
            steps,
            grouped,
            group_by,
            aggs,
            project,
            sort,
            limit,
            limit_by: None,
            offset: None,
            page: None,
            page_max: None,
            numbered: None,
            merge,
        };
        Some(Planned {
            query,
            fields,
            cols,
            single_row,
        })
    }

    /// `(select <agrégat> from ...)` : une valeur calculée sur des agrégats
    /// (`sum(x.a)`, `coalesce((100 * sum(x.a) + 270) / 540, 0)`), corrélée
    /// par égalité.
    fn scalar(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        sub: &Select,
        outer: &[usize],
    ) -> Option<(Query, ColType, bool)> {
        let fix = "write `(select coalesce(sum(x.qty), 0) from t x where x.parent_id = p.id) as total`: one value made of aggregates (`count`, `sum`, `min`, `max`, with arithmetic, `coalesce` or `case` around them), an equality with the outer row, no `group by`, `order by` or `limit`";
        if sub.series.is_some() {
            self.series_in_subquery(sub);
            return None;
        }
        if !self.flat_aliases(sub, "`(select <aggregate> ...)`") {
            return None;
        }
        // Une seule valeur, calculée sur un ou plusieurs agrégats : ce que la
        // projection d'une vue groupée admet (une colonne hors agrégat y est
        // refusée, E0214).
        let one_agg = sub.items.len() == 1 && has_aggregate(&sub.items[0].expr);
        if !one_agg || !sub.group_by.is_empty() || !sub.order_by.is_empty() || sub.limit.is_some() {
            self.err(
                "E0404",
                sub.span,
                "`(select ...)` must select exactly one aggregate",
                fix,
            );
            return None;
        }
        // L'agrégat n'a pas besoin de nom : c'est la colonne externe qui le nomme.
        let mut named = sub.clone();
        if named.items[0].alias.is_none() {
            named.items[0].alias = Some(Ident {
                name: "value".into(),
                span: sub.span,
            });
        }
        let p = self.select(unit, scopes, penv, &named, SelMode::Array, &[])?;
        let correlated = p.query.steps.iter().any(|s| {
            let mut d = Vec::new();
            match &s.access {
                Access::Point { id } => slots_of(id, &mut d),
                Access::Scan => {}
                Access::Range { eq, .. } | Access::Search { eq, .. } => eq.iter().for_each(|x| slots_of(x, &mut d)),
            }
            d.iter().any(|x| outer.contains(x))
        });
        if !correlated {
            // Banc n° 3 : un total par valeur d'une suite n'a pas d'égalité
            // à écrire ; la forme admise est la jointure groupée.
            let series = scopes
                .iter()
                .flat_map(|s| &s.aliases)
                .find(|a| a.series && !a.each)
                .map(|a| a.name.clone());
            match series {
                Some(g) => self.err(
                    "E0404",
                    sub.span,
                    format!(
                        "`(select ...)` is not correlated with the outer row by an equality: a value of `generate_series` (`{g}.value`) is compared by inequalities, which bound nothing"
                    ),
                    format!(
                        "for a total per value of the series, join and group: `select {g}.value, count(x.id) as n from generate_series(0, 6) {g} left join t x on x.owner = session.user_id and x.at >= today() + {g}.value + interval '0 seconds' and x.at < today() + {g}.value + interval '1 day' group by {g}.value order by {g}.value limit 7`: the `on` carries one equality that bounds `t` (an account, a parameter), then the inequalities on `{g}.value`; `count(x.id)` gives 0 for a value without row"
                    ),
                ),
                None => self.err(
                    "E0404",
                    sub.span,
                    "`(select ...)` is not correlated with the outer row by an equality",
                    fix,
                ),
            }
            return None;
        }
        let (ty, nullable) = p.cols.first().copied()?;
        Some((p.query, ty?, nullable))
    }

    fn series_in_subquery(&mut self, sub: &Select) {
        self.err(
            "E0407",
            sub.from.table.span,
            "`generate_series` is not allowed in a subquery other than `array(...)`",
            "a series leads a view, an `array(select ... from generate_series(a, b) g ... order by g.value limit n)`, an `insert ... select` or a `let n = select <aggregate> ...`; apart from `array(...)`, a subquery reads tables, and may compare them with the `g.value` of the outer series",
        );
    }

    /// Refuse un alias pointé `as objet.clé` hors de la projection d'une vue
    /// ou d'un `array(select ...)`. Rend `false` s'il y en avait un.
    fn flat_aliases(&mut self, sel: &Select, place: &str) -> bool {
        let Some((obj, key)) = sel
            .items
            .iter()
            .find_map(|i| Some((i.object.as_ref()?, i.alias.as_ref()?)))
        else {
            return true;
        };
        self.err(
            "E0220",
            obj.span,
            format!("dotted alias `{}.{}` is not allowed in {place}", obj.name, key.name),
            format!("a nested object is built by the select list of a view or of an `array(select ...)` only; here name the value with one word: `as {}_{}`", obj.name, key.name),
        );
        false
    }

    /// `array(select ...)` : corrélé par égalité, trié, limité à 100.
    fn array(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        sub: &Select,
        outer: &[usize],
    ) -> Option<Planned> {
        // Dit d'abord, avant toute autre règle : un agrégat n'a pas sa place ici.
        let aggregates = !sub.group_by.is_empty()
            || sub.items.iter().any(|i| {
                matches!(&i.expr.kind, ExprKind::Call { name, .. } if matches!(name.as_str(), "count" | "sum" | "min" | "max"))
                    || matches!(&i.expr.kind, ExprKind::Call { name, args, .. } if name == "coalesce"
                        && args.iter().any(|a| matches!(&a.kind, ExprKind::Call { name, .. } if matches!(name.as_str(), "count" | "sum" | "min" | "max"))))
            });
        // Banc n° 4 (14 décembre 2026) : une série agrégée par ligne (un
        // total par semaine pour chaque ligne d'une liste) est admise avec
        // `group by`. Sans `group by`, l'agrégat rend une valeur : ce n'est
        // pas une liste.
        if aggregates && sub.group_by.is_empty() {
            self.err(
                "E0404",
                sub.span,
                "`array(select ...)` cannot aggregate without `group by`: that is one value, not a list",
                "for one total per row, drop `array`: `(select count(*) from t x where x.parent_id = p.id) as n`; for a series per row, group: `array(select g.value, count(x.id) as n from generate_series(0, 7) g left join t x on x.parent_id = p.id and x.day = today() - g.value group by g.value order by g.value limit 8) as series` (a value of the series without row gives 0)",
            );
            return None;
        }
        // Une seule expression sans alias : une liste de valeurs, que la
        // colonne externe nomme. Le nom interne ne sort jamais.
        let named;
        let sub = match sub.items.as_slice() {
            [one] if one.alias.is_none() && !matches!(one.expr.kind, ExprKind::Column { .. }) => {
                let mut n = sub.clone();
                n.items[0].alias = Some(Ident {
                    name: "value".into(),
                    span: sub.span,
                });
                named = n;
                &named
            }
            _ => sub,
        };
        // Rapport n° 70, A-M4 : une suite ne lie rien à la ligne extérieure.
        // Chaque `array` qui lit une table la lie par une égalité, suite ou
        // non : sans elle, la sous-requête lit hors de ce que la vue
        // extérieure cloisonne.
        let open = self.open_view || unit.operator;
        let link = sub.series.is_some().then(|| self.array_link_fix(scopes, sub));
        self.array_link = link.clone();
        let p = self.select(unit, scopes, penv, sub, SelMode::Array, &[]);
        self.array_link = None;
        let p = p?;
        let fix =
            "write `array(select x.a, x.b from t x where x.parent_id = p.id order by x.a, x.id limit 20) as items`";
        if sub.order_by.is_empty() {
            self.err("E0404", sub.span, "`array(select ...)` needs an `order by`", fix);
            return None;
        }
        match sub.limit {
            Some((n, _)) if (1..=100).contains(&n) => {}
            Some((n, sp)) => {
                self.err(
                    "E0404",
                    sp,
                    format!("`array(select ...)` limit {n} is out of range"),
                    "use a `limit` between 1 and 100",
                );
                return None;
            }
            None => {
                self.err(
                    "E0404",
                    sub.span,
                    "`array(select ...)` needs a `limit` of at most 100",
                    fix,
                );
                return None;
            }
        }
        // #39 : taille calculée et lignes sautées, jugées sur la ligne
        // extérieure (paramètres et colonnes de la vue), jamais sur celles
        // de la sous-requête.
        let mut p = p;
        for (e, what) in [(&sub.limit_by, "limit"), (&sub.offset, "offset")] {
            let Some(e) = e else { continue };
            let t = self.expr(unit, scopes, penv, e, Some(ColType::Int), &mut None)?;
            if t.ty.is_some_and(|ty| ty != ColType::Int) {
                self.err(
                    "E0404",
                    e.span,
                    format!("the `{what}` of `array(select ...)` is not an `int`"),
                    "compute it from integer parameters or columns of the outer row: `limit coalesce(:size, 25) max 100 offset (coalesce(:page, 1) - 1) * coalesce(:size, 25)`",
                );
                return None;
            }
            let ce = Box::new(t.e);
            if what == "limit" {
                p.query.limit_by = Some(ce);
            } else {
                p.query.offset = Some(ce);
            }
        }
        if (sub.offset.is_some() || sub.limit_by.is_some()) && p.query.grouped {
            self.err(
                "E0404",
                sub.limit_by
                    .as_ref()
                    .or(sub.offset.as_ref())
                    .map_or(sub.span, |e| e.span),
                "a grouped `array(select ...)` has a literal `limit` and no `offset`",
                "write `limit n` with a number from 1 to 100; to page a list, select rows of a table instead of groups",
            );
            return None;
        }
        if sub.offset.is_some() && !p.query.sort.is_empty() {
            self.err(
                "E0404",
                sub.offset.as_ref().map_or(sub.span, |o| o.span),
                "`offset` in `array(select ...)` needs an `order by` that an index serves: this one sorts in memory",
                "order by the columns of an index of the first table, after its equalities (`order by o.rank` with an index `(bucket, rank)`), or declare that index",
            );
            return None;
        }
        let correlated = p.query.steps.iter().any(|s| {
            let mut d = Vec::new();
            match &s.access {
                Access::Point { id } => slots_of(id, &mut d),
                Access::Scan => {}
                Access::Range { eq, .. } | Access::Search { eq, .. } => eq.iter().for_each(|x| slots_of(x, &mut d)),
            }
            d.iter().any(|x| outer.contains(x))
        });
        // Une suite seule (aucune table lue) se borne d'elle-même : 1 000
        // valeurs au plus, rien à lier. Sous une règle `public`, rien n'est
        // cloisonné : la suite suffit, comme avant le rapport n° 70.
        if !correlated && !(sub.series.is_some() && (open || p.query.steps.is_empty())) {
            self.err(
                "E0404",
                sub.span,
                "`array(select ...)` is not correlated with the outer row by an equality",
                link.as_deref().unwrap_or(fix),
            );
            return None;
        }
        Some(p)
    }

    /// La correction d'un `array(...)` mené par une suite dont la table
    /// jointe n'est pas liée à la ligne extérieure : la jointure récrite
    /// avec l'égalité, quand une clé étrangère relie les deux tables.
    fn array_link_fix(&self, scopes: &[Scope], sub: &Select) -> String {
        let tail = "a total that does not depend on the row is a view of its own, led by the series";
        let outer: Vec<&Alias> = scopes
            .iter()
            .rev()
            .flat_map(|s| &s.aliases)
            .filter(|a| !a.series)
            .collect();
        for j in &sub.joins {
            let Some(jt) = self.schema.tables.iter().position(|t| t.name == j.table.table.name) else {
                continue;
            };
            let a = &j.table.alias.name;
            let refs = |t: usize, to: usize| {
                self.schema.tables[t]
                    .cols
                    .iter()
                    .find(|c| c.references.map(|r| r.0) == Some(to))
                    .map(|c| c.name.clone())
            };
            let eq = outer.iter().find_map(|o| {
                refs(jt, o.table)
                    .map(|c| format!("{a}.{c} = {}.id", o.name))
                    .or_else(|| refs(o.table, jt).map(|c| format!("{a}.id = {}.{c}", o.name)))
            });
            if let Some(eq) = eq {
                return format!(
                    "link the joined table to the outer row, first in its `on`: `{}join {} {a} on {eq} and {}`; {tail}",
                    if j.left { "left " } else { "" },
                    j.table.table.name,
                    crate::report::fmt_expr(&j.on)
                );
            }
        }
        format!(
            "add to the `on` of the joined table an equality with a column of the outer row: `left join t x on x.parent_id = p.id and x.day = today() - g.value`; {tail}"
        )
    }

    /// Erreur E0401 : aucune égalité ne borne l'accès à une table.
    /// `scan_hint` : la table filtrée d'une vue, qui peut la déclarer.
    fn full_scan(&mut self, src: &Source, conjs: &[Conj], scan_hint: bool) {
        let t = &self.schema.tables[src.table];
        let tn = t.name.clone();
        let a = &src.alias;
        let has_range = conjs.iter().any(|c| c.deps.contains(&src.slot));
        let fk = t.cols.iter().find(|c| c.references.is_some()).map(|c| c.name.clone());
        let example = match fk {
            Some(col) => format!("`{a}.{col} = :{col}`"),
            None if lingot_store::schema::history_base(&tn).is_some() => format!("`{a}.row_id = :id`"),
            None => format!("`{a}.id = :id`"),
        };
        // Un historique ne se parcourt jamais, même déclaré (`history.rs`).
        let scan_hint = scan_hint && lingot_store::schema::history_base(&tn).is_none();
        let scan = if scan_hint {
            format!(
                "; or end the view with `scan ({tn})` if it really must read the whole table (a catalogue, an administration list)"
            )
        } else {
            String::new()
        };
        self.err(
            "E0401",
            src.span,
            format!("full scan of table `{tn}`: no equality bounds the rows read"),
            format!(
                "add an equality on a parameter, on `session.user_id` or on a joined column, for example {example}{}{scan}",
                if has_range {
                    "; an inequality, an `or` or an equality with a literal alone does not bound the scan"
                } else {
                    ""
                }
            ),
        );
    }

    /// Planifie l'accès d'un `update` ou d'un `delete` : une table, sans alias.
    /// Sans `where`, toutes les lignes : une unité `operator` seulement.
    /// `moving` : les colonnes qu'un `update ... in batches` modifie ; vide
    /// pour toute autre écriture.
    pub fn mutation(
        &mut self,
        unit: &mut Unit,
        table: &Ident,
        cond: Option<&Expr>,
        moving: &[usize],
    ) -> Option<(usize, Query)> {
        let ti = self.table_idx(table)?;
        if cond.is_none() && !unit.operator {
            self.err(
                "E0401",
                table.span,
                format!("write to every row of table `{}`: no `where` bounds it", table.name),
                "say which rows are written: add `where <condition>` with an equality on a parameter or on `session.user_id`; only an action whose policy is `operator` may write a whole table",
            );
            return None;
        }
        if ti == lingot_store::schema::TABLE_AUTH_USER {
            self.err(
                "E0216",
                table.span,
                "table `auth_user` is read-only",
                "accounts are created by the built-in action `auth_signup`",
            );
            return None;
        }
        let slot = unit.slot();
        let mut scopes = vec![Scope {
            aliases: vec![Alias {
                name: table.name.clone(),
                table: ti,
                slot,
                nullable: false,
                series: false,
                each: false,
            }],
            bare: true,
        }];
        let sources = [Source {
            slot,
            table: ti,
            left: false,
            span: table.span,
            alias: table.name.clone(),
        }];
        let fake = Select {
            items: Vec::new(),
            from: ast::TableRef {
                table: table.clone(),
                alias: table.clone(),
            },
            series: None,
            joins: Vec::new(),
            where_: cond.cloned(),
            group_by: Vec::new(),
            order_by: Vec::new(),
            limit: None,
            limit_by: None,
            offset: None,
            span: cond.map_or(table.span, |c| c.span),
        };
        self.moving = (!moving.is_empty()).then(|| (slot, moving.to_vec()));
        let p = self.select_in_scope(
            unit,
            &mut scopes,
            &PEnv::Unit,
            &fake,
            SelMode::Exists,
            &[],
            &sources,
            &[slot],
            None,
        );
        self.moving = None;
        Some((ti, p?.query))
    }

    // ---- Actions ----

    /// Valeur par défaut d'une colonne absente d'un `insert`.
    fn default_value(&mut self, unit: &Unit, ti: usize, c: usize, span: Span) -> Option<InsertValue> {
        let col = self.schema.tables[ti].cols[c].clone();
        Some(match &col.default {
            DefaultKind::Const(v) => InsertValue::Expr(CExpr::Const(v.clone())),
            DefaultKind::Now => InsertValue::Now,
            DefaultKind::Today => InsertValue::Today,
            DefaultKind::SessionUser => {
                if col.not_null && !unit.authenticated {
                    let (cn, tn) = (col.name.clone(), self.schema.tables[ti].name.clone());
                    self.err(
                        "E0205",
                        span,
                        format!(
                            "column `{tn}.{cn}` defaults to `session.user_id`, which may be null in a public action"
                        ),
                        "make the action's policy `authenticated` (or a predicate)",
                    );
                    return None;
                }
                InsertValue::SessionUser
            }
            // Issue #5 : `null` sans navigateur (API par jeton, opérateur,
            // planification) ; une colonne `not null` refuse alors l'écriture.
            DefaultKind::SessionVisitor => {
                self.uses_visitor = true;
                // Issue #35 : sans navigateur, l'action échoue avec
                // `no_browser` ; l'action le relève dans ses codes.
                self.no_browser |= col.not_null;
                InsertValue::SessionVisitor
            }
            DefaultKind::None => {
                if col.not_null {
                    let (cn, tn) = (col.name.clone(), self.schema.tables[ti].name.clone());
                    self.err(
                        "E0216",
                        span,
                        format!("insert into `{tn}` gives no value for column `{cn}`, which is `not null` and has no default"),
                        format!("add `{cn}` to the column list and give it a value"),
                    );
                    return None;
                }
                InsertValue::Expr(CExpr::Const(Value::Null))
            }
        })
    }

    fn assignable(&mut self, ti: usize, c: usize, t: &Typed, span: Span) -> bool {
        let col = self.schema.tables[ti].cols[c].clone();
        let tn = self.schema.tables[ti].name.clone();
        if let Some(ty) = t.ty
            && ty != col.ty
        {
            self.mismatch(span, &format!("value for column `{tn}.{}`", col.name), col.ty, Some(ty));
            return false;
        }
        if col.not_null && t.nullable {
            // Rapport n° 82, m5 : la colonne du navigateur ne reçoit que
            // `session.visitor` ; `coalesce` y serait refusé (E0305).
            let fix = if col.default == lingot_store::schema::DefaultKind::SessionVisitor {
                format!(
                    "`session.visitor` is null without a browser (API token, operator, `schedule`): leave `{}` out of the `insert` and of the `set`, its default fills it on insert; or declare the column without `not null`",
                    col.name
                )
            } else {
                "pass a parameter without a default, a non-null column, or `coalesce(value, <fallback>)`".to_string()
            };
            self.err(
                "E0205",
                span,
                format!(
                    "value for `{tn}.{}` may be null, but the column is `not null`",
                    col.name
                ),
                fix,
            );
            return false;
        }
        true
    }

    /// Une clé d'une table écrite dans une colonne qui en référence une
    /// autre (E0205) : `x.id` d'une ligne de `lists` dans `notes.book_id
    /// references books`. Les clés sont numérotées par table : la liste 1 et
    /// le carnet 1 ont le même numéro. `slots` : (emplacement, table) des
    /// colonnes lisibles ; `out` : instructions déjà compilées de l'action,
    /// d'où viennent les variables dont la ligne est connue.
    #[allow(clippy::too_many_arguments)]
    fn same_domain(
        &mut self,
        out: &[CStmt],
        slots: &[(usize, usize)],
        aggs: &[AggSpec],
        ti: usize,
        c: usize,
        e: &CExpr,
        span: Span,
    ) -> bool {
        let dom = |t: usize, col: usize| -> Option<usize> {
            if col == 0 {
                Some(t)
            } else {
                self.schema.tables[t].cols[col].references.map(|r| r.0)
            }
        };
        let Some(want) = dom(ti, c) else {
            return true;
        };
        let vars = crate::ingest::var_domains(&self.schema, out);
        let found = crate::ingest::value_domains(&self.schema, e, slots, aggs, &vars);
        let Some(got) = found.into_iter().find(|d| *d != want) else {
            return true;
        };
        let tn = self.schema.tables[ti].name.clone();
        let cn = self.schema.tables[ti].cols[c].name.clone();
        let (wn, gn) = (
            self.schema.tables[want].name.clone(),
            self.schema.tables[got].name.clone(),
        );
        let fix = if want == lingot_store::schema::TABLE_AUTH_USER {
            format!(
                "write `session.user_id` (the user's own account) or the `id` of a row of `{wn}`, never the key of a row of `{gn}`"
            )
        } else {
            format!(
                "write the `id` of a row of `{wn}`: join it, for example `join {wn} y on y.id = ...`, and select `y.id`; keys are numbered per table, so the key of a row of `{gn}` names an unrelated row of `{wn}`"
            )
        };
        self.err(
            "E0205",
            span,
            format!("value for `{tn}.{cn}` is the key of a row of `{gn}`, but the column references `{wn}`"),
            fix,
        );
        false
    }

    /// `let nom = select <expr> from ... where ...` : une valeur lue dans la
    /// transaction. Soit un agrégat seul (toujours une ligne), soit une
    /// expression d'une ligne désignée par `id` ou par une contrainte `unique`
    /// complète (`null` sans ligne). Bornée comme une vue.
    fn let_select(&mut self, unit: &mut Unit, name: &Ident, sel: &Select) -> Option<CStmt> {
        let form = "write `let n = select count(*) from t x where x.parent_id = :id;` (one aggregate) or `let v = select x.col from t x where x.id = :id;` (one row), then read `:n`";
        if sel.items.len() != 1 || sel.items[0].alias.is_some() {
            let (span, what) = match sel.items.get(1) {
                Some(second) => (second.expr.span, "selects several values"),
                None => (
                    sel.items[0].alias.as_ref().map_or(sel.span, |a| a.span),
                    "names its value with `as`",
                ),
            };
            self.err(
                "E0216",
                span,
                format!("`let {}` {what}: it reads exactly one unnamed value", name.name),
                format!("use one `let` per value, without `as`; {form}"),
            );
            return None;
        }
        if !sel.group_by.is_empty() || !sel.order_by.is_empty() || sel.limit.is_some() {
            let (span, clause) = if let Some(g) = sel.group_by.first() {
                (g.span, "group by")
            } else if let Some(o) = sel.order_by.first() {
                (o.expr.span, "order by")
            } else {
                (sel.limit.map_or(sel.span, |l| l.1), "limit")
            };
            self.err(
                "E0216",
                span,
                format!(
                    "`let {}` cannot use `{clause}`: it reads one value, not a list",
                    name.name
                ),
                format!("remove `{clause}`; for the first or the largest value use `min(...)` or `max(...)`; {form}"),
            );
            return None;
        }
        let is_agg = |e: &Expr| matches!(&e.kind, ExprKind::Call { name, .. } if matches!(name.as_str(), "count" | "sum" | "min" | "max"));
        let item = &sel.items[0].expr;
        let aggregate = is_agg(item)
            || matches!(&item.kind, ExprKind::Call { name, args, .. } if name == "coalesce" && args.first().is_some_and(is_agg));
        if !aggregate && has_aggregate(item) {
            self.err(
                "E0214",
                item.span,
                format!("`let {}` mixes an aggregate with other operations", name.name),
                "select the aggregate alone, `count(...)`, `sum(...)`, `min(...)`, `max(...)` or `coalesce(<aggregate>, <fallback>)`, then compute with the variable: `let n = select count(*) from t x where ...;` and `:n + 1`",
            );
            return None;
        }
        if sel.series.is_some() && !aggregate {
            self.err(
                "E0407",
                sel.from.table.span,
                format!("`let {}` over `generate_series` must read an aggregate", name.name),
                "a series gives several rows: read one value from it with an aggregate, for example `let n = select count(*) from generate_series(0, 35) g where ...;`",
            );
            return None;
        }
        // La projection d'une requête porte un nom ; celui-ci ne se voit pas.
        let mut named = sel.clone();
        named.items[0].alias = Some(Ident {
            name: "value".into(),
            span: sel.span,
        });
        let mut scopes = Vec::new();
        let p = self.select(unit, &mut scopes, &PEnv::Unit, &named, SelMode::Array, &[])?;
        if !aggregate && !p.single_row {
            let lead = &sel.from.alias.name;
            self.err(
                "E0216",
                sel.from.table.span,
                format!("`let {}` may read several rows of `{}`", name.name, sel.from.table.name),
                format!("name one row with an equality on its primary key, `{lead}.id = <value>`, or on every column of a `unique` constraint (joined tables too); or read an aggregate: `select count(*) ...`, `select max({lead}.col) ...`"),
            );
            return None;
        }
        let (ty, nullable) = p.cols.first().copied()?;
        if unit.params.iter().any(|x| x.name == name.name) {
            self.err(
                "E0207",
                name.span,
                format!("`{}` is already a parameter or a variable", name.name),
                "choose another name",
            );
            return None;
        }
        unit.params.push(ParamDef {
            name: name.name.clone(),
            ty: ty?,
            required: true,
            // Sans ligne, une valeur lue est nulle ; un agrégat a toujours sa
            // ligne, et sa nullabilité est celle de l'expression.
            nullable: nullable || !aggregate,
            default: Value::Null,
        });
        Some(CStmt::LetSelect {
            param: unit.params.len() - 1,
            query: p.query,
        })
    }

    /// `let n = update ...` ou `let n = delete ...` : déclare la variable qui
    /// reçoit le nombre de lignes touchées, un `int` jamais nul. Rend
    /// `Some(None)` sans `let`, `None` si le nom est pris.
    fn count_let(&mut self, unit: &mut Unit, name: Option<&Ident>) -> Option<Option<usize>> {
        let Some(name) = name else { return Some(None) };
        if unit.params.iter().any(|x| x.name == name.name) {
            self.err(
                "E0207",
                name.span,
                format!("`{}` is already a parameter or a variable", name.name),
                "choose another name",
            );
            return None;
        }
        unit.params.push(ParamDef {
            name: name.name.clone(),
            ty: ColType::Int,
            required: true,
            nullable: false,
            default: Value::Null,
        });
        Some(Some(unit.params.len() - 1))
    }

    /// Déclare une variable `let`. `None` si le nom est pris.
    fn declare_let(&mut self, unit: &mut Unit, name: &Ident, ty: ColType, nullable: bool) -> Option<usize> {
        if unit.params.iter().any(|x| x.name == name.name) {
            self.err(
                "E0207",
                name.span,
                format!("`{}` is already a parameter or a variable", name.name),
                "choose another name",
            );
            return None;
        }
        unit.params.push(ParamDef {
            name: name.name.clone(),
            ty,
            required: true,
            nullable,
            default: Value::Null,
        });
        Some(unit.params.len() - 1)
    }

    /// Argument d'un appel `auth_*` qui doit être un paramètre déclaré de
    /// l'action, de type `text`, passé tel quel : le serveur le lit avant
    /// d'entrer dans le fil d'écriture.
    fn plain_param(&mut self, unit: &Unit, nparams: usize, call: &str, what: &str, arg: &Expr) -> Option<usize> {
        if let ExprKind::Param(p) = &arg.kind
            && let Some(i) = unit.params[..nparams].iter().position(|x| x.name == *p)
            && unit.params[i].ty == ColType::Text
        {
            return Some(i);
        }
        self.err(
            "E0217",
            arg.span,
            format!("the {what} of `{call}` must be a `text` parameter of the action, passed as is"),
            format!("declare `{what} text` in the action's parameter list and pass `:{what}`: the server checks and hashes it before the transaction, so an expression, a literal or a `let` variable is not accepted"),
        );
        None
    }

    /// La valeur d'une colonne `file` : un paramètre déclaré de l'action,
    /// passé tel quel. Jamais la colonne d'une autre ligne : un contenu
    /// n'appartient qu'à une ligne.
    fn file_source(unit: &Unit, nparams: usize, e: &Expr) -> bool {
        // Un paramètre `file` de l'action, ou une variable qui tient le
        // fichier rendu par une fonction d'extension (seule façon pour une
        // variable d'avoir ce type).
        matches!(&e.kind, ExprKind::Param(p) if unit.params.iter().enumerate().any(|(i, x)| x.name == *p && (i < nparams || x.ty == ColType::File)))
    }

    /// Ajoute des codes d'erreur à ceux de l'action.
    fn add_codes(codes: &mut Vec<String>, new: &[&str]) {
        for c in new {
            if !codes.iter().any(|x| x == c) {
                codes.push(c.to_string());
            }
        }
    }

    /// `let nom = <expr>;` : `random_token()`, `auth_signup(...)`,
    /// `auth_login(...)`, ou une expression sans requête.
    fn let_expr(
        &mut self,
        unit: &mut Unit,
        name: &Ident,
        expr: &Expr,
        nparams: usize,
        codes: &mut Vec<String>,
    ) -> Option<CStmt> {
        if let ExprKind::Call {
            name: f,
            args,
            star,
            filter,
        } = &expr.kind
        {
            if f == "random_token" {
                if !args.is_empty() || *star || filter.is_some() {
                    self.err(
                        "E0204",
                        expr.span,
                        "`random_token` takes no argument",
                        "write `let token = random_token();`",
                    );
                    return None;
                }
                let param = self.declare_let(unit, name, ColType::Text, false)?;
                return Some(CStmt::LetToken { param });
            }
            if f == "random_code" {
                let digits = match (args.as_slice(), *star || filter.is_some()) {
                    ([a], false) => match &a.kind {
                        ExprKind::Int(n) if (4..=12).contains(n) => Some(*n as u8),
                        _ => None,
                    },
                    _ => None,
                };
                let Some(digits) = digits else {
                    self.err(
                        "E0204",
                        expr.span,
                        "`random_code` takes one argument: the number of digits, a literal from 4 to 12",
                        "write `let code = random_code(6);`: a text of 6 decimal digits, leading zeros kept",
                    );
                    return None;
                };
                let param = self.declare_let(unit, name, ColType::Text, false)?;
                return Some(CStmt::LetCode { param, digits });
            }
            if let Some(func) = self.externs.get(f).cloned() {
                return self.let_extern(unit, name, expr, &func, args, *star || filter.is_some(), nparams, codes);
            }
            // Déclarée, refusée à sa déclaration : l'erreur est déjà dite.
            // La variable reste déclarée, pour que `:nom` ne soit pas
            // signalé à son tour.
            if let Some(ret) = self.broken_externs.get(f).copied() {
                self.declare_let(unit, name, ret.unwrap_or(ColType::Text), false);
                return None;
            }
            if f == "auth_signup" || f == "auth_login" {
                if args.len() != 2 {
                    self.err(
                        "E0217",
                        expr.span,
                        format!("`{f}` takes 2 arguments, found {}", args.len()),
                        format!("write `let uid = {f}(:email, :password);`"),
                    );
                    return None;
                }
                let email = self.plain_param(unit, nparams, f, "email", &args[0]);
                let password = self.plain_param(unit, nparams, f, "password", &args[1]);
                let (email, password) = (email?, password?);
                if unit.auth.signup.is_some() || unit.auth.login.is_some() {
                    self.err(
                        "E0217",
                        expr.span,
                        "an action calls `auth_signup` or `auth_login` at most once",
                        "keep one call: a password is checked or hashed once, before the transaction; split the work into two actions if both are needed",
                    );
                    return None;
                }
                let param = self.declare_let(unit, name, ColType::Id, false)?;
                unit.secrets.push(unit.params[password].name.clone());
                return Some(if f == "auth_signup" {
                    unit.auth.signup = Some((email, password));
                    Self::add_codes(
                        codes,
                        &["email_invalid", "email_taken", "password_too_short", "rate_limited"],
                    );
                    CStmt::Signup { param }
                } else {
                    unit.auth.login = Some((email, password));
                    Self::add_codes(codes, &["invalid_credentials", "rate_limited"]);
                    CStmt::Login { param }
                });
            }
            if f.starts_with("auth_") {
                self.err(
                    "E0217",
                    expr.span,
                    format!("`{f}` gives no value to a `let`"),
                    AUTH_FORMS,
                );
                return None;
            }
        }
        let mut scopes = Vec::new();
        let t = self.expr(unit, &mut scopes, &PEnv::Unit, expr, None, &mut None)?;
        let mut tables = BTreeSet::new();
        expr_tables(&t.e, &mut tables);
        if !tables.is_empty() {
            self.err(
                "E0216",
                expr.span,
                format!("`let {}` computes a value and cannot read a table", name.name),
                "read with a query instead: `let n = select count(*) from t x where x.parent_id = :id;` or `let v = select x.col from t x where x.id = :id;`; keep `exists (...)` for a `check`",
            );
            return None;
        }
        let Some(ty) = t.ty else {
            self.err(
                "E0205",
                expr.span,
                format!("`let {}` has the value `null`, which has no type", name.name),
                "give it a value: a parameter, a literal, a function call or a computation",
            );
            return None;
        };
        if ty == ColType::Interval {
            self.err(
                "E0205",
                expr.span,
                format!("`let {}` cannot hold an `interval`", name.name),
                format!("keep whole seconds instead: `let s = extract(epoch from <interval>);`; {INTERVAL_FIX}"),
            );
            return None;
        }
        let param = self.declare_let(unit, name, ty, t.nullable)?;
        if ty == ColType::Text
            && let Some(lits) = text_literals(expr)
        {
            unit.text_lets.push((param, lits));
        }
        Some(CStmt::Let { param, expr: t.e })
    }

    /// `select f(x.col, :p) as nom` dans la projection d'une vue (13
    /// décembre 2026) : un appel par ligne rendue. Les arguments sont des
    /// expressions de la ligne (ou de son groupe), du type déclaré, sans
    /// sous-requête ; ni argument ni résultat `file`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn view_extern(
        &mut self,
        unit: &mut Unit,
        scopes: &mut Vec<Scope>,
        penv: &PEnv,
        call: &Expr,
        func: &std::sync::Arc<crate::ir::ExtFn>,
        args: &[Expr],
        odd: bool,
        aggs: &mut Vec<AggSpec>,
    ) -> Option<Typed> {
        let shape = format!(
            "write `select {}({}) as <name>`",
            func.name,
            func.params
                .iter()
                .map(|p| format!("<{} {}>", p.0, self.tname(p.1)))
                .collect::<Vec<_>>()
                .join(", ")
        );
        if func.ret == ColType::File || func.params.iter().any(|p| p.1 == ColType::File) {
            self.err(
                "E0553",
                call.span,
                format!(
                    "extension function `{}` takes or returns a `file`: it is not called once per row of a view",
                    func.name
                ),
                format!(
                    "a view calls a function of plain values (`int`, `decimal(s)`, `bool`, `text`, `json`); to build a file from the rows of a view, serve it on demand: `download \"/exports/report\" () from <view>() through {};`",
                    func.name
                ),
            );
            return None;
        }
        if odd || args.len() != func.params.len() {
            self.err(
                "E0553",
                call.span,
                format!(
                    "extension function `{}` takes {} argument{}, found {}",
                    func.name,
                    func.params.len(),
                    if func.params.len() == 1 { "" } else { "s" },
                    args.len()
                ),
                shape,
            );
            return None;
        }
        let mut out = Vec::with_capacity(args.len());
        let mut nullable = false;
        let mut ok = true;
        for (arg, (pname, pty)) in args.iter().zip(&func.params) {
            if matches!(
                arg.kind,
                ExprKind::Array(_) | ExprKind::Scalar(_) | ExprKind::Exists { .. }
            ) {
                self.err(
                    "E0553",
                    arg.span,
                    format!("argument `{pname}` of `{}` is a subquery", func.name),
                    "pass a column, a parameter or a calculation on them; join the table to pass one of its columns",
                );
                ok = false;
                continue;
            }
            let mut slot = Some(&mut *aggs);
            let Some(t) = self.expr(unit, scopes, penv, arg, Some(*pty), &mut slot) else {
                ok = false;
                continue;
            };
            let mut tables = BTreeSet::new();
            expr_tables(&t.e, &mut tables);
            if !tables.is_empty() {
                self.err(
                    "E0553",
                    arg.span,
                    format!("argument `{pname}` of `{}` is a subquery", func.name),
                    "pass a column, a parameter or a calculation on them; join the table to pass one of its columns",
                );
                ok = false;
                continue;
            }
            if t.ty.is_some_and(|ty| ty != *pty) {
                let found = t.ty.map(|ty| self.tname(ty)).unwrap_or_default();
                self.err(
                    "E0553",
                    arg.span,
                    format!(
                        "argument `{pname}` of `{}` is a `{}`, found a `{found}`",
                        func.name,
                        self.tname(*pty)
                    ),
                    ext_arg_fix(&shape, t.ty),
                );
                ok = false;
                continue;
            }
            nullable |= t.nullable || t.ty.is_none();
            out.push(t.e);
        }
        if !ok {
            return None;
        }
        // Un `text` ou un `json` peut revenir `null` ; un nombre ou un
        // booléen ne l'est que si un argument l'est (pas d'appel alors).
        let nullable = nullable || matches!(func.ret, ColType::Text | ColType::Json);
        Some(Typed {
            e: CExpr::Ext(func.clone(), out),
            ty: Some(func.ret),
            nullable,
        })
    }

    /// `let nom = f(args);`, `f` étant une `extern function` : types des
    /// arguments contre la déclaration, aucun argument ne lit une table.
    #[allow(clippy::too_many_arguments)]
    fn let_extern(
        &mut self,
        unit: &mut Unit,
        name: &Ident,
        call: &Expr,
        func: &std::sync::Arc<crate::ir::ExtFn>,
        args: &[Expr],
        odd: bool,
        nparams: usize,
        codes: &mut Vec<String>,
    ) -> Option<CStmt> {
        let shape = format!(
            "write `let {} = {}({});`",
            name.name,
            func.name,
            func.params
                .iter()
                .map(|p| format!("<{} {}>", p.0, self.tname(p.1)))
                .collect::<Vec<_>>()
                .join(", ")
        );
        if odd || args.len() != func.params.len() {
            self.err(
                "E0553",
                call.span,
                format!(
                    "extension function `{}` takes {} argument{}, found {}",
                    func.name,
                    func.params.len(),
                    if func.params.len() == 1 { "" } else { "s" },
                    args.len()
                ),
                shape,
            );
            return None;
        }
        let mut out = Vec::with_capacity(args.len());
        let mut nullable = false;
        let mut ok = true;
        for (arg, (pname, pty)) in args.iter().zip(&func.params) {
            let mut scopes = Vec::new();
            // Un `file` ne se passe que tel quel : un paramètre `file` de
            // l'action, ou le fichier rendu par un autre appel.
            if *pty == ColType::File {
                if !Self::file_source(unit, nparams, arg) {
                    self.err(
                        "E0553",
                        arg.span,
                        format!("argument `{pname}` of `{}` is a `file`: it takes a file as it was received", func.name),
                        format!(
                            "pass a `file` parameter of the action, `let v = {}(:doc);` with `doc file` in the parameter list; a stored file is not read back by an action",
                            func.name
                        ),
                    );
                    ok = false;
                    continue;
                }
                self.file_ok = true;
            }
            let t = self.expr(unit, &mut scopes, &PEnv::Unit, arg, Some(*pty), &mut None);
            self.file_ok = false;
            let Some(t) = t else {
                ok = false;
                continue;
            };
            let mut tables = BTreeSet::new();
            expr_tables(&t.e, &mut tables);
            if !tables.is_empty() {
                self.err(
                    "E0553",
                    arg.span,
                    format!("argument `{pname}` of `{}` reads a table", func.name),
                    "read the value first, `let v = select x.col from t x where x.id = :id;`, then pass `:v`",
                );
                ok = false;
                continue;
            }
            if t.ty.is_some_and(|ty| ty != *pty) {
                let found = t.ty.map(|ty| self.tname(ty)).unwrap_or_default();
                self.err(
                    "E0553",
                    arg.span,
                    format!(
                        "argument `{pname}` of `{}` is a `{}`, found a `{found}`",
                        func.name,
                        self.tname(*pty)
                    ),
                    ext_arg_fix(&shape, t.ty),
                );
                ok = false;
                continue;
            }
            nullable |= t.nullable || t.ty.is_none();
            out.push(t.e);
        }
        if !ok {
            unit.failed_lets.push(name.name.clone());
            return None;
        }
        // Un `text`, un `json` ou un `file` peut revenir `null` ; un nombre
        // ou un booléen ne l'est que si un argument l'est (pas d'appel alors).
        let nullable = nullable || matches!(func.ret, ColType::Text | ColType::Json | ColType::File);
        // Un fichier produit se range avant la transaction, hors du fil
        // d'écriture : ses arguments ne dépendent que de l'entrée.
        let early = out.iter().all(|a| input_only(a, nparams, &unit.early_lets));
        if func.ret == ColType::File && !early {
            self.err(
                "E0553",
                call.span,
                format!(
                    "`{}` returns a `file`, and one of its arguments is only known inside the transaction",
                    func.name
                ),
                format!(
                    "a generated file is built and stored before the transaction, off the write thread: pass only parameters of the action, constants, `session.user_id` and results of earlier extension calls made on them; to build a file from stored rows, serve it on demand: `download \"/exports/report\" () from <view>() through {};`",
                    func.name
                ),
            );
            unit.failed_lets.push(name.name.clone());
            return None;
        }
        let param = self.declare_let(unit, name, func.ret, nullable)?;
        if early {
            unit.early_lets.push(param);
        }
        Self::add_codes(codes, &["too_costly", "extension_failed", "extension_rate_limited"]);
        Some(CStmt::LetExtern {
            param,
            func: func.clone(),
            args: out,
            // Posé par `mark_early_externs`, une fois le corps compilé.
            early: false,
        })
    }

    /// Appel `auth_*` écrit comme instruction : `auth_set_password` et
    /// `auth_revoke_tokens`.
    fn auth_stmt(
        &mut self,
        unit: &mut Unit,
        name: &Ident,
        args: &[Expr],
        span: Span,
        nparams: usize,
        codes: &mut Vec<String>,
    ) -> Option<CStmt> {
        let f = name.name.as_str();
        match f {
            "auth_set_password" => {
                if args.len() != 2 {
                    self.err(
                        "E0217",
                        span,
                        format!("`{f}` takes 2 arguments, found {}", args.len()),
                        "write `auth_set_password(<account id>, :password);`, for example `auth_set_password(session.user_id, :password);`",
                    );
                    return None;
                }
                let password = self.plain_param(unit, nparams, f, "password", &args[1]);
                let mut scopes = Vec::new();
                let t = self.expr(unit, &mut scopes, &PEnv::Unit, &args[0], Some(ColType::Id), &mut None);
                let (password, t) = (password?, t?);
                if t.ty != Some(ColType::Id) {
                    self.mismatch(args[0].span, "first argument of `auth_set_password`", ColType::Id, t.ty);
                    return None;
                }
                let mut tables = BTreeSet::new();
                expr_tables(&t.e, &mut tables);
                if !tables.is_empty() {
                    self.err(
                        "E0217",
                        args[0].span,
                        "the account of `auth_set_password` cannot be a query",
                        "read it first: `let uid = select r.user_id from resets r where r.token = :token;` then `auth_set_password(:uid, :password);`",
                    );
                    return None;
                }
                if unit.auth.set_password.is_some() {
                    self.err(
                        "E0217",
                        span,
                        "an action calls `auth_set_password` at most once",
                        "keep one call: the new password is hashed once, before the transaction",
                    );
                    return None;
                }
                unit.auth.set_password = Some(password);
                unit.secrets.push(unit.params[password].name.clone());
                Self::add_codes(codes, &["password_too_short", "not_found", "rate_limited"]);
                Some(CStmt::SetPassword { user: t.e })
            }
            "auth_revoke_tokens" => {
                if args.len() != 2 {
                    self.err(
                        "E0217",
                        span,
                        format!("`{f}` takes 2 arguments, found {}", args.len()),
                        "write `auth_revoke_tokens(<account id>, <label>);`: `auth_revoke_tokens(session.user_id, :label);` revokes the caller's tokens that carry this label, `auth_revoke_tokens(session.user_id, null);` all of them",
                    );
                    return None;
                }
                let mut scopes = Vec::new();
                let user = self.expr(unit, &mut scopes, &PEnv::Unit, &args[0], Some(ColType::Id), &mut None);
                let label = self.expr(unit, &mut scopes, &PEnv::Unit, &args[1], Some(ColType::Text), &mut None);
                let (user, label) = (user?, label?);
                if user.ty != Some(ColType::Id) {
                    self.mismatch(
                        args[0].span,
                        "first argument of `auth_revoke_tokens`",
                        ColType::Id,
                        user.ty,
                    );
                    return None;
                }
                // Le libellé : un texte, ou `null` pour tous les jetons.
                if label.ty.is_some_and(|t| t != ColType::Text) {
                    self.mismatch(
                        args[1].span,
                        "second argument of `auth_revoke_tokens`",
                        ColType::Text,
                        label.ty,
                    );
                    return None;
                }
                for (arg, e) in [(&args[0], &user.e), (&args[1], &label.e)] {
                    let mut tables = BTreeSet::new();
                    expr_tables(e, &mut tables);
                    if !tables.is_empty() {
                        self.err(
                            "E0217",
                            arg.span,
                            "an argument of `auth_revoke_tokens` cannot be a query",
                            "read it first: `let uid = select m.user_id from members m where m.id = :member_id;` then `auth_revoke_tokens(:uid, null);`",
                        );
                        return None;
                    }
                }
                unit.auth.revoke_tokens = true;
                Self::add_codes(codes, &["not_found"]);
                Some(CStmt::RevokeTokens {
                    user: user.e,
                    label: label.e,
                })
            }
            "auth_signup" | "auth_login" => {
                self.err(
                    "E0217",
                    span,
                    format!("`{f}` gives the account id, which must be captured"),
                    format!("write `let uid = {f}(:email, :password);`"),
                );
                None
            }
            "auth_logout" | "auth_create_token" => {
                self.err(
                    "E0217",
                    span,
                    format!("`{f}` is a built-in action, not a statement"),
                    format!("post a form to it instead: `<form lingot-action=\"{f}\">`; {AUTH_FORMS}"),
                );
                None
            }
            _ => {
                self.err("E0217", span, format!("unknown account call `{f}`"), AUTH_FORMS);
                None
            }
        }
    }

    /// `perform <effet>(<param> => <expr>, ...);` : chaque argument a le type
    /// du paramètre qu'il nomme ; un paramètre sans défaut est obligatoire.
    fn perform(&mut self, unit: &mut Unit, effect: &Ident, args: &[(Ident, Expr)]) -> Option<CStmt> {
        let Some(ei) = self.effects.iter().position(|s| s.name == effect.name) else {
            let names: Vec<String> = self.effects.iter().map(|s| format!("`{}`", s.name)).collect();
            self.err(
                "E0802",
                effect.span,
                format!("unknown effect `{}`", effect.name),
                if names.is_empty() {
                    format!(
                        "declare it first: `effect {}(to text) as post \"https://api.example.com/v1/messages\" json (to => :to);`",
                        effect.name
                    )
                } else {
                    format!("declared effects: {}", names.join(", "))
                },
            );
            return None;
        };
        // Paramètres fautifs : leur erreur est déjà émise.
        let params = self.effects[ei].params.clone()?;
        let mut given: Vec<Option<CExpr>> = vec![None; params.len()];
        // Arguments fautifs : déjà signalés, pas « manquants » en plus.
        let mut faulty = vec![false; params.len()];
        let mut ok = true;
        for (name, value) in args {
            let Some(pi) = params.iter().position(|p| p.name == name.name) else {
                let known: Vec<String> = params.iter().map(|p| format!("`{}`", p.name)).collect();
                self.err(
                    "E0802",
                    name.span,
                    format!("effect `{}` has no parameter `{}`", effect.name, name.name),
                    if known.is_empty() {
                        format!("write `perform {}();`", effect.name)
                    } else {
                        format!("its parameters are {}", known.join(", "))
                    },
                );
                ok = false;
                continue;
            };
            if given[pi].is_some() {
                self.err(
                    "E0802",
                    name.span,
                    format!("argument `{}` is given twice", name.name),
                    "keep one",
                );
                ok = false;
                continue;
            }
            let want = &params[pi];
            let mut scopes = Vec::new();
            faulty[pi] = true;
            let Some(t) = self.expr(unit, &mut scopes, &PEnv::Unit, value, Some(want.ty), &mut None) else {
                ok = false;
                continue;
            };
            let wn = self.tname(want.ty);
            if let Some(ty) = t.ty
                && ty != want.ty
            {
                let gn = self.tname(ty);
                self.err(
                    "E0802",
                    value.span,
                    format!(
                        "argument `{}` of effect `{}`: expected `{wn}`, found `{gn}`",
                        name.name, effect.name
                    ),
                    format!("pass a value of type `{wn}`; types never convert implicitly"),
                );
                ok = false;
                continue;
            }
            if t.nullable && !want.nullable {
                self.err(
                    "E0802",
                    value.span,
                    format!(
                        "argument `{}` of effect `{}` may be null, but the parameter is not",
                        name.name, effect.name
                    ),
                    format!(
                        "pass a value that is never null (`coalesce(value, <fallback>)`, or `check ... is not null else 'code';` first), or declare the parameter `{} {wn} = null`",
                        name.name
                    ),
                );
                ok = false;
                continue;
            }
            given[pi] = Some(t.e);
        }
        let mut out = Vec::with_capacity(params.len());
        for ((p, g), faulty) in params.iter().zip(given).zip(faulty) {
            match g {
                Some(e) => out.push(e),
                None if faulty => {}
                None if p.required => {
                    self.err(
                        "E0802",
                        effect.span,
                        format!("`perform {}` lacks the argument `{}`", effect.name, p.name),
                        format!("add `{} => <value>`; arguments are named", p.name),
                    );
                    ok = false;
                }
                None => out.push(CExpr::Const(p.default.clone())),
            }
        }
        ok.then(|| CStmt::Perform {
            effect: ei,
            name: effect.name.clone(),
            names: params.iter().map(|p| p.name.clone()).collect(),
            types: params.iter().map(|p| p.ty).collect(),
            args: out,
        })
    }

    /// `let n = update ... in batches` : refusé, le compte n'existe qu'après
    /// l'action.
    fn batch_unread(&mut self, span: Span, let_name: Option<&Ident>, what: &str) -> bool {
        let Some(name) = let_name else { return true };
        self.err(
            "E0901",
            span,
            format!("`let {}` cannot count the rows of {what} `in batches`: it runs after the action", name.name),
            format!("remove `let {} =` (the rows written are listed by `GET /_lingot/jobs`), or remove `in batches` to count them inside the action", name.name),
        );
        false
    }

    /// Contrôle une instruction `in batches` et règle sa requête : parcourue
    /// par curseur comme une vue `page`, dans l'ordre de l'index de sa table
    /// menante. `sel` : le `select` d'un `insert`. `extra` visite les
    /// expressions de l'instruction hors de sa requête. Rend la liste des
    /// paramètres et variables que le travail doit garder.
    fn batch(
        &mut self,
        unit: &Unit,
        span: Span,
        q: &mut Query,
        sel: Option<&Select>,
        extra: &mut dyn FnMut(Visit<'_>),
    ) -> Option<Batch> {
        let walk = "its rows are walked in the order of one index, a batch at a time, like a view with `page`";
        if let Some((_, lspan)) = sel.and_then(|s| s.limit) {
            self.err(
                "E0902",
                lspan,
                "`limit` cannot bound a statement `in batches`",
                "remove `limit`: every row the `where` selects is written, a batch at a time; or remove `in batches` to write a bounded list inside the action",
            );
            return None;
        }
        let refused = if q.grouped {
            Some((
                "aggregates",
                "remove the aggregate or `group by`: read the value first with `let n = select count(*) ...;`, or remove `in batches`",
            ))
        } else if q.series.as_ref().is_some_and(|g| g.each.is_some()) {
            Some((
                "reads `json_each`, a list held by the action",
                "a `json_each` gives at most 10000 rows, read from a document the action already holds: remove `in batches`",
            ))
        } else if q.series.is_some() {
            Some((
                "reads `generate_series`, which no index orders",
                "a series gives at most 1000 rows: remove `in batches`",
            ))
        } else if !q.sort.is_empty() {
            Some((
                "sorts in memory",
                "remove `order by`, or order by plain columns of the first table only (`order by x.created_at, x.id`), so that an index serves the order",
            ))
        } else {
            let li = q.lead();
            let lead = &q.steps[li];
            if lead.single() {
                // Une ligne au plus : un seul lot, sans curseur.
                None
            } else if lead.left {
                Some((
                    "starts from a `left join`",
                    "write the table whose rows are walked after `from`, and join the others from it",
                ))
            } else if !q.steps[li + 1..].iter().all(Step::single) {
                Some((
                    "joins a table that can return several rows per row",
                    "join only by `id` or by all the columns of a `unique` constraint; test other rows with `exists (...)`",
                ))
            } else {
                q.page = Some(BATCH_ROWS);
                None
            }
        };
        if let Some((what, fix)) = refused {
            self.err(
                "E0902",
                span,
                format!("this statement cannot run `in batches`: it {what}"),
                format!("{fix} ({walk})"),
            );
            return None;
        }
        let mut reads: Vec<usize> = Vec::new();
        let mut note = |e: &CExpr| {
            if let CExpr::Param(i) = e
                && !reads.contains(i)
            {
                reads.push(*i);
            }
        };
        visit_query(q, &mut note);
        extra(&mut note);
        reads.sort_unstable();
        // Le travail garde des valeurs, pas un contenu : un fichier
        // n'existe que le temps de la requête qui l'a envoyé.
        if let Some(p) = reads
            .iter()
            .filter_map(|i| unit.params.get(*i))
            .find(|p| p.ty == ColType::File)
        {
            self.err(
                "E0901",
                span,
                format!("a statement `in batches` cannot read the file `:{}`", p.name),
                format!("a file lives for the request that sent it: store it first with a plain statement, or remove `in batches`; {FILE_FIX}"),
            );
            return None;
        }
        Some(Batch { reads, print: 0 })
    }

    /// `on conflict (cible) do update set ... [where ...]` d'un `insert` dans
    /// `ti`. La cible nomme exactement les colonnes d'une contrainte `unique`
    /// (dans un ordre quelconque) ; `set` ne change ni `id`, ni une colonne
    /// de la cible, ni un `file` ; les valeurs ne lisent que la ligne
    /// présente (`<table>.col`), la ligne proposée (`excluded.col`), les
    /// paramètres et les variables, sans sous-requête.
    fn upsert(&mut self, unit: &mut Unit, out: &[CStmt], ti: usize, up: &ast::Upsert) -> Option<Upsert> {
        let t = self.schema.tables[ti].clone();
        let tn = t.name.clone();
        let uniques: Vec<String> = t
            .indexes
            .iter()
            .filter(|ix| ix.unique)
            .map(|ix| {
                let cols: Vec<&str> = ix.cols.iter().map(|k| t.cols[k.col].name.as_str()).collect();
                format!("`({})`", cols.join(", "))
            })
            .collect();
        let target_fix = if uniques.is_empty() {
            format!(
                "table `{tn}` has no `unique` constraint: declare the key in the table (`unique (a, b)`), or write a plain `update {tn} set ... where id = :id`"
            )
        } else {
            format!(
                "name exactly the columns of a `unique` constraint of `{tn}`: {}",
                uniques.join(", ")
            )
        };
        if tn == "excluded" {
            self.err(
                "E0216",
                up.span,
                "table `excluded` cannot use `on conflict ... do update`: `excluded` names the proposed row",
                "rename the table",
            );
            return None;
        }
        let mut target: Vec<usize> = Vec::new();
        for c in &up.target {
            match t.col(&c.name) {
                Some(0) => {
                    self.err(
                        "E0216",
                        c.span,
                        "`on conflict (id)` never happens: `id` is assigned by Lingot",
                        target_fix.clone(),
                    );
                    return None;
                }
                Some(ci) if target.contains(&ci) => {
                    self.err(
                        "E0207",
                        c.span,
                        format!("column `{}` is listed twice in the conflict target", c.name),
                        "list each column once",
                    );
                    return None;
                }
                Some(ci) => target.push(ci),
                None => {
                    let cols = t.cols.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
                    self.err(
                        "E0202",
                        c.span,
                        format!("table `{tn}` has no column `{}`", c.name),
                        format!("columns of `{tn}`: {cols}"),
                    );
                    return None;
                }
            }
        }
        let Some(index) = t.indexes.iter().position(|ix| {
            ix.unique && ix.cols.len() == target.len() && ix.cols.iter().all(|k| target.contains(&k.col))
        }) else {
            let named: Vec<&str> = up.target.iter().map(|c| c.name.as_str()).collect();
            self.err(
                "E0216",
                up.span,
                format!(
                    "`on conflict ({})` does not name a `unique` constraint of `{tn}`",
                    named.join(", ")
                ),
                target_fix,
            );
            return None;
        };
        let cur = unit.slot();
        let excluded = unit.slot();
        let scope = || Scope {
            aliases: vec![
                Alias {
                    name: tn.clone(),
                    table: ti,
                    slot: cur,
                    nullable: false,
                    series: false,
                    each: false,
                },
                Alias {
                    name: "excluded".into(),
                    table: ti,
                    slot: excluded,
                    nullable: false,
                    series: false,
                    each: false,
                },
            ],
            bare: false,
        };
        let mut none: Option<&mut Vec<AggSpec>> = None;
        let mut ok = true;
        let mut sets: Vec<(usize, CExpr)> = Vec::new();
        let mut exprs: Vec<(Span, CExpr)> = Vec::new();
        for (col, e) in &up.sets {
            let Some(c) = t.col(&col.name) else {
                let cols = t.cols.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
                self.err(
                    "E0202",
                    col.span,
                    format!("table `{tn}` has no column `{}`", col.name),
                    format!("columns of `{tn}`: {cols}"),
                );
                ok = false;
                continue;
            };
            if c == 0 {
                self.err("E0216", col.span, "`id` cannot be changed", "remove `id` from `set`");
                ok = false;
                continue;
            }
            if target.contains(&c) {
                self.err(
                    "E0216",
                    col.span,
                    format!("`{}` is part of the conflict target: the row keeps its key", col.name),
                    format!(
                        "remove `{}` from `set`: the row found already has the proposed value",
                        col.name
                    ),
                );
                ok = false;
                continue;
            }
            if t.cols[c].ty == ColType::File {
                self.err(
                    "E0219",
                    col.span,
                    format!(
                        "`on conflict ... do update` cannot set the `file` column `{}`",
                        col.name
                    ),
                    format!(
                        "replace a file with a plain `update {tn} set {} = :file where ...`; {FILE_FIX}",
                        col.name
                    ),
                );
                ok = false;
                continue;
            }
            if sets.iter().any(|(x, _)| *x == c) {
                self.err(
                    "E0207",
                    col.span,
                    format!("column `{}` is set twice", col.name),
                    "set each column once",
                );
                ok = false;
                continue;
            }
            let hint = t.cols[c].ty;
            let mut scopes = vec![scope()];
            // Clé d'une autre table (E0205), comme pour `update ... set` :
            // `excluded.c` et `<table>.c` ont le domaine de leur colonne
            // (rapport n° 33, M1).
            // `excluded.id` passe d'abord : son E0216 (plus bas) dit la vraie
            // cause, avant le type ou le domaine (rapport n° 33, B7).
            // Rapport n° 84, M2 : `do update set c = :p`, `p` déclaré
            // `= absent`, garde la colonne quand il manque, comme `update`.
            let flag = match &e.kind {
                ExprKind::Param(p) => unit.params.iter().position(|x| x.name == absent_flag(p)),
                _ => None,
            };
            if flag.is_some()
                && t.cols[c].not_null
                && let ExprKind::Param(p) = &e.kind
            {
                self.absent_not_null.push(p.clone());
            }
            let v = self.expr(unit, &mut scopes, &PEnv::Unit, e, Some(hint), &mut none);
            let v = v.map(|mut v| {
                if flag.is_some() {
                    v.nullable = false;
                }
                v
            });
            match v {
                Some(v) if any_expr(&v.e, &|x| matches!(x, CExpr::Col { slot, col: 0 } if *slot == excluded)) => {
                    exprs.push((e.span, v.e));
                }
                Some(v)
                    if self.assignable(ti, c, &v, e.span)
                        && self.same_domain(out, &[(cur, ti), (excluded, ti)], &[], ti, c, &v.e, e.span) =>
                {
                    exprs.push((e.span, v.e.clone()));
                    let set = match flag {
                        Some(f) => {
                            CExpr::Case(vec![(CExpr::Param(f), CExpr::Col { slot: cur, col: c })], Box::new(v.e))
                        }
                        None => v.e,
                    };
                    sets.push((c, set));
                }
                _ => ok = false,
            }
        }
        let mut cond = None;
        if let Some(e) = &up.cond {
            let mut scopes = vec![scope()];
            match self.expr(unit, &mut scopes, &PEnv::Unit, e, Some(ColType::Bool), &mut none) {
                Some(v) if self.want_bool(&v, e.span, "`where` of `do update`") => {
                    exprs.push((e.span, v.e.clone()));
                    cond = Some(v.e);
                }
                _ => ok = false,
            }
        }
        // Ni sous-requête, ni `excluded.id` : la ligne proposée n'est pas
        // insérée, elle n'a pas d'identifiant.
        for (span, v) in &exprs {
            let mut sub = false;
            let mut new_id = false;
            visit_expr_ref(v, &mut |x| match x {
                CExpr::Exists { .. } | CExpr::Array(_) | CExpr::Scalar(_) => sub = true,
                CExpr::Col { slot, col: 0 } if *slot == excluded => new_id = true,
                _ => {}
            });
            if sub {
                self.err(
                    "E0216",
                    *span,
                    "`do update` reads no other row: no `exists`, `array` or subquery here",
                    format!(
                        "compute from `excluded.<col>`, `{tn}.<col>`, parameters and variables; read another row first with `let v = select ...;` and use `:v`"
                    ),
                );
                ok = false;
            }
            if new_id {
                self.err(
                    "E0216",
                    *span,
                    "`excluded.id` does not exist: the proposed row is not inserted",
                    format!("use `{tn}.id`, the `id` of the row found"),
                );
                ok = false;
            }
        }
        ok.then_some(Upsert {
            index,
            cur,
            excluded,
            sets,
            cond,
        })
    }

    #[allow(clippy::type_complexity)]
    pub fn statements(
        &mut self,
        unit: &mut Unit,
        body: &[Stmt],
        nparams: usize,
    ) -> Option<(Vec<CStmt>, Vec<(String, ColType)>, Vec<String>)> {
        let mut out = Vec::new();
        let mut returns = Vec::new();
        let mut codes: Vec<String> = Vec::new();
        let mut ok = true;
        let mut none: Option<&mut Vec<AggSpec>> = None;
        for (si, stmt) in body.iter().enumerate() {
            if si > 0
                && let Some(name) = match &body[si - 1] {
                    Stmt::Insert(prev) => prev.let_name.as_ref(),
                    Stmt::Let { name, .. } | Stmt::LetExpr { name, .. } => Some(name),
                    Stmt::Update { let_name, .. } | Stmt::Delete { let_name, .. } => let_name.as_ref(),
                    _ => None,
                }
                && !unit.params.iter().any(|p| p.name == name.name)
            {
                unit.failed_lets.push(name.name.clone());
            }
            match stmt {
                Stmt::Let { name, select, .. } => match self.let_select(unit, name, select) {
                    Some(st) => out.push(st),
                    None => ok = false,
                },
                Stmt::LetExpr { name, expr, .. } => match self.let_expr(unit, name, expr, nparams, &mut codes) {
                    Some(st) => out.push(st),
                    None => ok = false,
                },
                Stmt::Call { name, args, span } => match self.auth_stmt(unit, name, args, *span, nparams, &mut codes) {
                    Some(st) => out.push(st),
                    None => ok = false,
                },
                Stmt::Perform { effect, args, .. } => match self.perform(unit, effect, args) {
                    Some(st) => {
                        Self::add_codes(&mut codes, &["too_many_effects", "effects_backlog"]);
                        out.push(st);
                    }
                    None => ok = false,
                },
                Stmt::Check {
                    cond,
                    code,
                    status,
                    span,
                } => {
                    let wanted = status.map_or(400, |s| s.0);
                    match unit.statuses.iter().find(|x| x.0 == *code).map(|x| x.1) {
                        Some(prev) if prev != wanted => {
                            self.err(
                                "E0216",
                                status.map_or(*span, |s| s.1),
                                format!("error code '{code}' has two statuses in this action: {prev} and {wanted}"),
                                format!("a code has one status: write `status {}` on every `check` that gives '{code}', or use two codes", prev.max(wanted)),
                            );
                            ok = false;
                        }
                        Some(_) => {}
                        None => unit.statuses.push((code.clone(), wanted)),
                    }
                    if !check_code_ok(code) {
                        self.err(
                            "E0216",
                            *span,
                            format!("error code '{code}' is not an identifier"),
                            "use lowercase letters, digits and `_`, for example 'title_length'",
                        );
                        ok = false;
                    }
                    let mut scopes = Vec::new();
                    match self.expr(unit, &mut scopes, &PEnv::Unit, cond, Some(ColType::Bool), &mut none) {
                        Some(t) if self.want_bool(&t, cond.span, "`check` condition") => {
                            if !codes.contains(code) {
                                codes.push(code.clone());
                            }
                            out.push(CStmt::Check {
                                cond: t.e,
                                code: code.clone(),
                            });
                            // `check :x is not null else '...'` : `:x` n'est
                            // plus nul pour la suite de l'action.
                            let mut proven = Vec::new();
                            not_null_params(cond, &mut proven);
                            for name in proven {
                                if let Some(i) = unit.params.iter().position(|p| p.name == *name) {
                                    unit.not_null.push(i);
                                }
                            }
                        }
                        _ => ok = false,
                    }
                }
                Stmt::Insert(ins) => {
                    let Some(ti) = self.table_idx(&ins.table) else {
                        ok = false;
                        continue;
                    };
                    if ti == lingot_store::schema::TABLE_AUTH_USER {
                        self.err(
                            "E0216",
                            ins.table.span,
                            "table `auth_user` is read-only",
                            "accounts are created by the built-in action `auth_signup`",
                        );
                        ok = false;
                        continue;
                    }
                    let ncols = self.schema.tables[ti].cols.len();
                    let mut targets: Vec<usize> = Vec::new();
                    let mut cols_ok = true;
                    for c in &ins.columns {
                        match self.schema.tables[ti].col(&c.name) {
                            Some(0) => {
                                self.err("E0216", c.span, "`id` is assigned by Lingot", "remove `id` from the column list; capture it with `let x = insert ... returning id;`");
                                cols_ok = false;
                            }
                            Some(ci) if targets.contains(&ci) => {
                                self.err(
                                    "E0207",
                                    c.span,
                                    format!("column `{}` is listed twice", c.name),
                                    "list each column once",
                                );
                                cols_ok = false;
                            }
                            Some(ci) => targets.push(ci),
                            None => {
                                let t = &self.schema.tables[ti];
                                let cols = t.cols.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
                                let tn = t.name.clone();
                                self.err(
                                    "E0202",
                                    c.span,
                                    format!("table `{tn}` has no column `{}`", c.name),
                                    format!("columns of `{tn}`: {cols}"),
                                );
                                cols_ok = false;
                            }
                        }
                    }
                    if !cols_ok {
                        ok = false;
                        continue;
                    }
                    let mut values: Vec<Option<InsertValue>> = vec![None; ncols];
                    values[0] = Some(InsertValue::Expr(CExpr::Const(Value::Null)));
                    let mut stmt_ok = true;
                    let mut sel_query = None;
                    match &ins.source {
                        InsertSource::Values(vals) => {
                            if vals.len() != targets.len() {
                                self.err(
                                    "E0216",
                                    ins.span,
                                    format!("insert lists {} column(s) but {} value(s)", targets.len(), vals.len()),
                                    "give exactly one value per listed column",
                                );
                                ok = false;
                                continue;
                            }
                            for (&c, v) in targets.iter().zip(vals) {
                                let hint = self.schema.tables[ti].cols[c].ty;
                                let mut scopes = Vec::new();
                                self.file_ok = hint == ColType::File && Self::file_source(unit, nparams, v);
                                let t = self.expr(unit, &mut scopes, &PEnv::Unit, v, Some(hint), &mut none);
                                self.file_ok = false;
                                match t {
                                    Some(t)
                                        if self.assignable(ti, c, &t, v.span)
                                            && self.same_domain(&out, &[], &[], ti, c, &t.e, v.span) =>
                                    {
                                        values[c] = Some(InsertValue::Expr(t.e))
                                    }
                                    // La valeur est fautive : la colonne
                                    // n'est pas pour autant « sans valeur ».
                                    _ => {
                                        values[c] = Some(InsertValue::Expr(CExpr::Const(Value::Null)));
                                        stmt_ok = false
                                    }
                                }
                            }
                        }
                        InsertSource::Select(sel) => {
                            if sel.items.len() != targets.len() {
                                self.err(
                                    "E0216",
                                    ins.span,
                                    format!(
                                        "insert lists {} column(s) but the select returns {}",
                                        targets.len(),
                                        sel.items.len()
                                    ),
                                    "select exactly one value per listed column",
                                );
                                ok = false;
                                continue;
                            }
                            let hints: Vec<ColType> =
                                targets.iter().map(|&c| self.schema.tables[ti].cols[c].ty).collect();
                            let mut scopes = Vec::new();
                            self.insert_target = Some(ti);
                            let planned =
                                self.select(unit, &mut scopes, &PEnv::Unit, sel, SelMode::InsertSelect, &hints);
                            self.insert_target = None;
                            match planned {
                                Some(p) => {
                                    for (i, &c) in targets.iter().enumerate() {
                                        let (ty, nullable) = p.cols[i];
                                        let t = Typed {
                                            e: CExpr::Const(Value::Null),
                                            ty,
                                            nullable,
                                        };
                                        let span = sel.items[i].expr.span;
                                        let slots: Vec<(usize, usize)> =
                                            p.query.steps.iter().map(|s| (s.slot, s.table)).collect();
                                        if self.assignable(ti, c, &t, span)
                                            && p.query.project.get(i).is_none_or(|e| {
                                                self.same_domain(&out, &slots, &p.query.aggs, ti, c, e, span)
                                            })
                                        {
                                            values[c] = Some(InsertValue::FromSelect(i));
                                        } else {
                                            // La valeur est fautive : la
                                            // colonne n'est pas « sans valeur ».
                                            values[c] = Some(InsertValue::FromSelect(i));
                                            stmt_ok = false;
                                        }
                                    }
                                    sel_query = Some(p.query);
                                }
                                None => {
                                    // Le select est fautif : ses colonnes ne
                                    // sont pas pour autant « sans valeur ».
                                    for (i, &c) in targets.iter().enumerate() {
                                        values[c] = Some(InsertValue::FromSelect(i));
                                    }
                                    stmt_ok = false
                                }
                            }
                        }
                    }
                    let mut full: Vec<InsertValue> = Vec::with_capacity(ncols);
                    for (c, v) in values.into_iter().enumerate() {
                        match v {
                            Some(v) => full.push(v),
                            None => match self.default_value(unit, ti, c, ins.span) {
                                Some(v) => full.push(v),
                                None => stmt_ok = false,
                            },
                        }
                    }
                    let mut let_param = None;
                    if let (Some(name), Some(ret)) = (&ins.let_name, &ins.returning) {
                        if ins.on_conflict_nothing || ins.upsert.is_some() || sel_query.is_some() {
                            self.err(
                                "E0216",
                                name.span,
                                "`let` needs an insert that always creates exactly one row",
                                "use `insert ... values (...)` without `on conflict`; to know whether a row was written, drop `returning`: `let n = insert ... on conflict do nothing;` counts the rows written (0 or 1); to read the row of an `on conflict ... do update`, read it after: `let v = select x.id from t x where <the unique key>;`",
                            );
                            stmt_ok = false;
                        }
                        match self.schema.tables[ti].col(&ret.name) {
                            Some(rc) if self.schema.tables[ti].cols[rc].ty == ColType::File => {
                                self.err(
                                    "E0219",
                                    ret.span,
                                    format!("`returning {}` would read a `file` into a variable", ret.name),
                                    format!("return `id` instead: `let x = insert ... returning id;`; {FILE_FIX}"),
                                );
                                stmt_ok = false;
                            }
                            Some(rc) => {
                                if unit.params.iter().any(|p| p.name == name.name) {
                                    self.err(
                                        "E0207",
                                        name.span,
                                        format!("`{}` is already a parameter or a variable", name.name),
                                        "choose another name",
                                    );
                                    stmt_ok = false;
                                } else if stmt_ok {
                                    let col = &self.schema.tables[ti].cols[rc];
                                    unit.params.push(ParamDef {
                                        name: name.name.clone(),
                                        ty: col.ty,
                                        required: true,
                                        nullable: !(col.not_null || rc == 0),
                                        default: Value::Null,
                                    });
                                    let_param = Some((unit.params.len() - 1, rc));
                                }
                            }
                            None => {
                                let tn = self.schema.tables[ti].name.clone();
                                self.err(
                                    "E0202",
                                    ret.span,
                                    format!("table `{tn}` has no column `{}`", ret.name),
                                    "return a column of the inserted row, usually `id`",
                                );
                                stmt_ok = false;
                            }
                        }
                    }
                    // `let n = insert ...` sans `returning` : le nombre de
                    // lignes écrites. Jamais avec `in batches` (E0901 plus
                    // bas : l'instruction s'exécute après l'action).
                    let mut count_param = None;
                    if ins.returning.is_none() && ins.batches.is_none() && ins.let_name.is_some() {
                        match self.count_let(unit, ins.let_name.as_ref()) {
                            Some(p) => count_param = p,
                            None => stmt_ok = false,
                        }
                    }
                    let upsert = match &ins.upsert {
                        Some(up) => match self.upsert(unit, &out, ti, up) {
                            Some(u) => Some(Box::new(u)),
                            None => {
                                stmt_ok = false;
                                None
                            }
                        },
                        None => None,
                    };
                    if !stmt_ok {
                        ok = false;
                        continue;
                    }
                    // `in batches` : un `insert ... select`, jamais capturé.
                    let mut batch = None;
                    if let Some(bspan) = ins.batches {
                        let fix = "`in batches` ends an `insert ... select`, an `update` or a `delete`, and its result is not read by the action; an `insert ... values` writes one row: remove `in batches`";
                        let refused = if ins.let_name.is_some() {
                            Some("`let` cannot read an `insert ... in batches`: it runs after the action")
                        } else if sel_query.is_none() {
                            Some("`in batches` cannot end an `insert ... values`: it writes one row")
                        } else {
                            None
                        };
                        if let Some(msg) = refused {
                            self.err("E0901", bspan, msg, fix);
                            ok = false;
                            continue;
                        }
                        let (Some(q), InsertSource::Select(sel)) = (&mut sel_query, &ins.source) else {
                            continue;
                        };
                        let tn = self.schema.tables[ti].name.clone();
                        if upsert.is_some() {
                            self.err(
                                "E0902",
                                bspan,
                                format!("`insert into {tn} ... on conflict ... do update` cannot run `in batches`"),
                                "remove `in batches`: the statement then updates the rows it finds in the action; or write `on conflict do nothing in batches` to skip the rows that exist",
                            );
                            ok = false;
                            continue;
                        }
                        let mut read = BTreeSet::new();
                        query_tables(q, &mut read);
                        if read.contains(&ti) {
                            self.err(
                                "E0902",
                                bspan,
                                format!("`insert into {tn} ... in batches` reads `{tn}`, the table it writes"),
                                format!("each batch would read the rows of the batches before it: select from another table, or remove `in batches` (the statement then reads `{tn}` once, before it writes)"),
                            );
                            ok = false;
                            continue;
                        }
                        if !ins.on_conflict_nothing && self.schema.tables[ti].indexes.iter().any(|ix| ix.unique) {
                            self.err(
                                "E0904",
                                bspan,
                                format!("`insert into {tn} ... in batches` may break a `unique` constraint of `{tn}` after the action has committed"),
                                "write `on conflict do nothing in batches`: a row that already exists is skipped; without it, one duplicate would stop the work halfway, with the batches before it already written",
                            );
                            ok = false;
                            continue;
                        }
                        let full_ref = &full;
                        match self.batch(unit, bspan, q, Some(sel), &mut |f| {
                            for v in full_ref {
                                if let InsertValue::Expr(e) = v {
                                    visit_expr(e, f);
                                }
                            }
                        }) {
                            Some(b) => {
                                Self::add_codes(&mut codes, &["batches_backlog"]);
                                batch = Some(b);
                            }
                            None => {
                                ok = false;
                                continue;
                            }
                        }
                    }
                    for c in ["unique_violation", "foreign_key_violation"] {
                        if !codes.iter().any(|x| x == c) {
                            codes.push(c.to_string());
                        }
                    }
                    out.push(match sel_query {
                        Some(query) => CStmt::InsertSelect {
                            table: ti,
                            cols: targets,
                            defaults: full,
                            query,
                            on_conflict_nothing: ins.on_conflict_nothing,
                            upsert,
                            batch,
                            count_param,
                        },
                        None => CStmt::InsertValues {
                            table: ti,
                            values: full,
                            on_conflict_nothing: ins.on_conflict_nothing,
                            upsert,
                            let_param,
                            count_param,
                        },
                    });
                }
                Stmt::Update {
                    table,
                    sets,
                    cond,
                    let_name,
                    batches,
                    ..
                } => {
                    // Par lots : l'index suivi ne porte aucune colonne
                    // modifiée après celles que le `where` fixe ou borne.
                    let mut moving: Vec<usize> = match (batches, self.schema.table(&table.name)) {
                        (Some(_), Some(ti)) => sets
                            .iter()
                            .filter_map(|(col, _)| self.schema.tables[ti].col(&col.name))
                            .collect(),
                        _ => Vec::new(),
                    };
                    moving.sort_unstable();
                    moving.dedup();
                    let Some((ti, mut query)) = self.mutation(unit, table, cond.as_ref(), &moving) else {
                        ok = false;
                        continue;
                    };
                    let mut csets = Vec::new();
                    let slot = query.steps[0].slot;
                    for (col, e) in sets {
                        let Some(c) = self.schema.tables[ti].col(&col.name) else {
                            let t = &self.schema.tables[ti];
                            let cols = t.cols.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
                            let tn = t.name.clone();
                            self.err(
                                "E0202",
                                col.span,
                                format!("table `{tn}` has no column `{}`", col.name),
                                format!("columns of `{tn}`: {cols}"),
                            );
                            ok = false;
                            continue;
                        };
                        if c == 0 {
                            self.err("E0216", col.span, "`id` cannot be changed", "remove `id` from `set`");
                            ok = false;
                            continue;
                        }
                        if csets.iter().any(|(x, _)| *x == c) {
                            self.err(
                                "E0207",
                                col.span,
                                format!("column `{}` is set twice", col.name),
                                "set each column once",
                            );
                            ok = false;
                            continue;
                        }
                        let hint = self.schema.tables[ti].cols[c].ty;
                        let mut scopes = vec![Scope {
                            aliases: vec![Alias {
                                name: table.name.clone(),
                                table: ti,
                                slot,
                                nullable: false,
                                series: false,
                                each: false,
                            }],
                            bare: true,
                        }];
                        self.file_ok = hint == ColType::File && Self::file_source(unit, nparams, e);
                        let t = self.expr(unit, &mut scopes, &PEnv::Unit, e, Some(hint), &mut none);
                        self.file_ok = false;
                        // Issue #11 : `set c = :p`, `p` déclaré `= absent`,
                        // vaut pour une colonne `not null` : omis, il garde
                        // la colonne ; `null` envoyé est refusé par le
                        // contrôle de la ligne (`invalid_param`).
                        let absent_set = matches!(&e.kind, ExprKind::Param(p) if unit.params.iter().any(|x| x.name == absent_flag(p)));
                        if absent_set
                            && self.schema.tables[ti].cols[c].not_null
                            && let ExprKind::Param(p) = &e.kind
                        {
                            self.absent_not_null.push(p.clone());
                        }
                        let t = t.map(|mut t| {
                            if absent_set {
                                t.nullable = false;
                            }
                            t
                        });
                        match t {
                            Some(t)
                                if self.assignable(ti, c, &t, e.span)
                                    && self.same_domain(&out, &[(slot, ti)], &[], ti, c, &t.e, e.span) =>
                            {
                                // Issue #11 : `set c = :p`, `p` déclaré
                                // `= absent` et non envoyé, garde la colonne.
                                let flag = match &e.kind {
                                    ExprKind::Param(p) => unit.params.iter().position(|x| x.name == absent_flag(p)),
                                    _ => None,
                                };
                                let v = match flag {
                                    Some(f) => {
                                        CExpr::Case(vec![(CExpr::Param(f), CExpr::Col { slot, col: c })], Box::new(t.e))
                                    }
                                    None => t.e,
                                };
                                csets.push((c, v))
                            }
                            _ => ok = false,
                        }
                    }
                    for c in ["unique_violation", "foreign_key_violation"] {
                        if !codes.iter().any(|x| x == c) {
                            codes.push(c.to_string());
                        }
                    }
                    let let_param = self.count_let(unit, let_name.as_ref());
                    ok &= let_param.is_some();
                    let mut batch = None;
                    if let Some(bspan) = *batches {
                        if !self.batch_unread(bspan, let_name.as_ref(), "an update") {
                            ok = false;
                            continue;
                        }
                        // La colonne que le curseur suit ne bouge pas : la
                        // ligne repasserait devant lui. Connu une fois les
                        // index figés. L'index a été demandé sans colonne
                        // modifiée après celles du `where` (`moving`) : il
                        // n'en reste une que si le `where` lui-même la borne.
                        let moved = match &query.steps[0].access {
                            Access::Range { index, eq, .. } if self.frozen => self.schema.tables[ti].indexes[*index]
                                .cols
                                .iter()
                                .skip(eq.len())
                                .find(|k| csets.iter().any(|(c, _)| *c == k.col))
                                .map(|k| k.col),
                            _ => None,
                        };
                        if let Some(col) = moved {
                            let t = &self.schema.tables[ti];
                            let (tn, cn) = (t.name.clone(), t.cols[col].name.clone());
                            self.err(
                                "E0903",
                                bspan,
                                format!("`update {tn} ... in batches` sets `{cn}`, the column its batches follow"),
                                format!("the batches walk `{tn}` in the order of `{cn}` (the `where` bounds it with `<`, `>`, `between` or `starts_with`): a row whose `{cn}` changes would move ahead and be updated twice. Select the rows by an equality instead (`where {cn} = <value>`, or another column), or remove `in batches`"),
                            );
                            ok = false;
                            continue;
                        }
                        let sets_ref = &csets;
                        match self.batch(unit, bspan, &mut query, None, &mut |f| {
                            sets_ref.iter().for_each(|(_, e)| visit_expr(e, f))
                        }) {
                            Some(b) => {
                                Self::add_codes(&mut codes, &["batches_backlog"]);
                                batch = Some(b);
                            }
                            None => {
                                ok = false;
                                continue;
                            }
                        }
                    }
                    out.push(CStmt::Update {
                        table: ti,
                        query,
                        sets: csets,
                        let_param: let_param.flatten(),
                        batch,
                    });
                }
                Stmt::Delete {
                    table,
                    cond,
                    let_name,
                    batches,
                    ..
                } => match self.mutation(unit, table, cond.as_ref(), &[]) {
                    Some((ti, mut query)) => {
                        if !codes.iter().any(|x| x == "foreign_key_violation") {
                            codes.push("foreign_key_violation".to_string());
                        }
                        let let_param = self.count_let(unit, let_name.as_ref());
                        ok &= let_param.is_some();
                        let mut batch = None;
                        if let Some(bspan) = *batches {
                            if !self.batch_unread(bspan, let_name.as_ref(), "a delete") {
                                ok = false;
                                continue;
                            }
                            match self.batch(unit, bspan, &mut query, None, &mut |_| {}) {
                                Some(b) => {
                                    Self::add_codes(&mut codes, &["batches_backlog"]);
                                    batch = Some(b);
                                }
                                None => {
                                    ok = false;
                                    continue;
                                }
                            }
                        }
                        out.push(CStmt::Delete {
                            table: ti,
                            query,
                            let_param: let_param.flatten(),
                            batch,
                        });
                    }
                    None => ok = false,
                },
                Stmt::Return { items, span } => {
                    if si != body.len() - 1 {
                        self.err(
                            "E0216",
                            *span,
                            "`return` must be the last statement",
                            "move `return` to the end of the action",
                        );
                        ok = false;
                    }
                    let mut citems = Vec::new();
                    for it in items {
                        let mut scopes = Vec::new();
                        let redirect = it.alias.as_ref().is_some_and(|a| a.name == "redirect");
                        // Dans `redirect` seulement, `||` accepte un `id`.
                        self.link = redirect;
                        let t = self.expr(unit, &mut scopes, &PEnv::Unit, &it.expr, None, &mut none);
                        self.link = false;
                        let Some(t) = t else {
                            ok = false;
                            continue;
                        };
                        if redirect && t.ty.is_some_and(|x| x != ColType::Text) {
                            let g = t.ty.map(|x| self.tname(x)).unwrap_or_default();
                            self.err(
                                "E0205",
                                it.expr.span,
                                format!("returned value `redirect` must be a `text`, found `{g}`"),
                                "`redirect` is the local path a successful form goes to: return a text that starts with `/`, for example `return '/items/' || :id as redirect;`, or give the value another name",
                            );
                            ok = false;
                            continue;
                        }
                        if redirect && !codes.iter().any(|c| c == "invalid_redirect") {
                            codes.push("invalid_redirect".to_string());
                        }
                        let Some(ty) = t.ty else {
                            self.err(
                                "E0205",
                                it.expr.span,
                                "returned value `null` has no type",
                                "return a parameter or a `let` variable",
                            );
                            ok = false;
                            continue;
                        };
                        if ty == ColType::Interval {
                            self.err(
                                "E0205",
                                it.expr.span,
                                "an action cannot return an `interval`",
                                format!("return whole seconds instead: `extract(epoch from <interval>) as seconds`; {INTERVAL_FIX}"),
                            );
                            ok = false;
                            continue;
                        }
                        let name = it.alias.as_ref().map(|a| a.name.clone()).unwrap_or_default();
                        if citems.iter().any(|(n, _, _): &(String, CExpr, ColType)| *n == name) {
                            self.err(
                                "E0207",
                                it.expr.span,
                                format!("two returned values are named `{name}`"),
                                "give each returned value a distinct name",
                            );
                            ok = false;
                            continue;
                        }
                        returns.push((name.clone(), ty));
                        citems.push((name, t.e, ty));
                    }
                    out.push(CStmt::Return { items: citems });
                }
            }
        }
        mark_early_externs(nparams, &mut out);
        ok.then_some((out, returns, codes))
    }
}

/// Vrai si l'expression appelle un agrégat, à n'importe quelle profondeur
/// (sous-requêtes exclues : elles ont leurs propres règles).
/// Forme d'un code de `check`, d'une action ou d'une vue : minuscules,
/// chiffres et `_`, non vide.
/// Paramètres qu'une condition de `check` prouve non nuls : `:x is not
/// null`, seule ou reliée par `and`. Rien d'autre ne rétrécit.
fn not_null_params<'e>(e: &'e Expr, out: &mut Vec<&'e String>) {
    match &e.kind {
        ExprKind::And(a, b) => {
            not_null_params(a, out);
            not_null_params(b, out);
        }
        ExprKind::IsNull { expr, negated: true } => {
            if let ExprKind::Param(p) = &expr.kind {
                out.push(p);
            }
        }
        _ => {}
    }
}

/// Littéraux texte que peut valoir l'expression d'un `let` : un littéral, ou
/// un `case` dont chaque branche en est un. `None` pour toute autre forme.
fn text_literals(e: &Expr) -> Option<Vec<String>> {
    match &e.kind {
        ExprKind::Str(s) => Some(vec![s.clone()]),
        ExprKind::Case { whens, els } => {
            let mut out = Vec::new();
            for v in whens.iter().map(|w| &w.1).chain(els.as_deref()) {
                match &v.kind {
                    ExprKind::Str(s) => out.push(s.clone()),
                    _ => return None,
                }
            }
            Some(out)
        }
        _ => None,
    }
}

pub(crate) fn check_code_ok(code: &str) -> bool {
    !code.is_empty()
        && code
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub(crate) fn has_aggregate(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Call { name, args, .. } => {
            matches!(name.as_str(), "count" | "sum" | "min" | "max") || args.iter().any(has_aggregate)
        }
        ExprKind::Not(a)
        | ExprKind::Neg(a)
        | ExprKind::Extract { expr: a, .. }
        | ExprKind::IsNull { expr: a, .. }
        | ExprKind::IsAbsent { expr: a, .. } => has_aggregate(a),
        ExprKind::And(a, b)
        | ExprKind::Or(a, b)
        | ExprKind::Cmp(_, a, b)
        | ExprKind::Arith(_, a, b)
        | ExprKind::Concat(a, b) => has_aggregate(a) || has_aggregate(b),
        ExprKind::Between(a, b, c) => has_aggregate(a) || has_aggregate(b) || has_aggregate(c),
        ExprKind::InList(a, _) => has_aggregate(a),
        ExprKind::Case { whens, els } => {
            whens.iter().any(|(c, v)| has_aggregate(c) || has_aggregate(v)) || els.as_deref().is_some_and(has_aggregate)
        }
        _ => false,
    }
}

fn hint_none() -> Option<ColType> {
    None
}

/// Une condition peut-elle servir d'accès à la source `si` ?
fn usable(c: &Conj, src: &Source, si: usize, bound: &[usize]) -> bool {
    if src.left && c.on_of != Some(si) {
        return false;
    }
    c.deps.iter().all(|d| *d == src.slot || bound.contains(d))
}

/// Colonnes de la source contraintes par une égalité utilisable.
fn eq_cols(conjs: &[Conj], src: &Source, si: usize, bound: &[usize], array: bool) -> (Vec<usize>, bool) {
    let mut cols = Vec::new();
    let mut selective = false;
    for c in conjs {
        if c.used || !usable(c, src, si, bound) {
            continue;
        }
        if let CExpr::Cmp(CmpOp::Eq, a, b) = &c.expr {
            for (x, y) in [(a, b), (b, a)] {
                if let CExpr::Col { slot, col } = **x
                    && slot == src.slot
                {
                    let mut d = Vec::new();
                    slots_of(y, &mut d);
                    if !d.contains(&src.slot) {
                        selective |= if array { selects(y) } else { varies(y) };
                        if !cols.contains(&col) {
                            cols.push(col);
                        }
                    }
                }
            }
        }
    }
    (cols, selective)
}

/// L'expression dépend-elle d'un paramètre, de la session ou d'une colonne ?
pub(crate) fn varies(e: &CExpr) -> bool {
    depends(e, true)
}

/// Dans un `array(...)`, une égalité avec `e` lie-t-elle la table à la ligne
/// extérieure ou à l'appelant ? Comme `varies`, sauf la valeur d'une suite
/// (rapport n° 70, A-M4) : `x.day = today() - g.value` compare la colonne à
/// quelques constantes, une par valeur de la suite, et lit pour chacune les
/// lignes de tous les comptes. Elle ne lie pas plus qu'un littéral.
fn selects(e: &CExpr) -> bool {
    depends(e, false)
}

fn depends(e: &CExpr, series: bool) -> bool {
    let d = |x: &CExpr| depends(x, series);
    match e {
        CExpr::SeriesValue(_) => series,
        CExpr::Param(_)
        | CExpr::SessionUser
        | CExpr::SessionVisitor
        | CExpr::Col { .. }
        | CExpr::EachValue(_)
        | CExpr::EachIndex(_)
        | CExpr::Distance(_) => true,
        CExpr::Lower(a) | CExpr::Length(a) | CExpr::Unary(_, a) | CExpr::Json(_, a) => d(a),
        CExpr::Coalesce(a, b) | CExpr::Arith(_, a, b) | CExpr::Round(_, a, b) => d(a) || d(b),
        CExpr::Concat(v) | CExpr::Text(_, v) | CExpr::Ext(_, v) => v.iter().any(d),
        CExpr::Case(whens, els) => whens.iter().any(|(c, v)| d(c) || d(v)) || d(els),
        _ => false,
    }
}

/// Réécrit une expression pour une requête groupée : les colonnes deviennent
/// des clés de groupe. `None` si une colonne n'est pas groupée.
fn regroup(e: &CExpr, group_by: &[CExpr]) -> Option<CExpr> {
    if let Some(i) = group_by.iter().position(|g| g == e) {
        return Some(CExpr::GroupKey(i));
    }
    Some(match e {
        CExpr::Col { .. } | CExpr::SeriesValue(_) | CExpr::EachValue(_) | CExpr::EachIndex(_) | CExpr::Distance(_) => {
            return None;
        }
        CExpr::ContainsAll(a, b) => {
            CExpr::ContainsAll(Box::new(regroup(a, group_by)?), Box::new(regroup(b, group_by)?))
        }
        CExpr::Contains(a, b) => CExpr::Contains(Box::new(regroup(a, group_by)?), Box::new(regroup(b, group_by)?)),
        CExpr::StartsWith(a, b) => CExpr::StartsWith(Box::new(regroup(a, group_by)?), Box::new(regroup(b, group_by)?)),
        CExpr::Only(a, b) => CExpr::Only(Box::new(regroup(a, group_by)?), Box::new(regroup(b, group_by)?)),
        CExpr::Lower(a) => CExpr::Lower(Box::new(regroup(a, group_by)?)),
        CExpr::Length(a) => CExpr::Length(Box::new(regroup(a, group_by)?)),
        CExpr::Unary(op, a) => CExpr::Unary(*op, Box::new(regroup(a, group_by)?)),
        CExpr::Json(r, a) => CExpr::Json(r.clone(), Box::new(regroup(a, group_by)?)),
        CExpr::Not(a) => CExpr::Not(Box::new(regroup(a, group_by)?)),
        CExpr::IsNull(a, n) => CExpr::IsNull(Box::new(regroup(a, group_by)?), *n),
        CExpr::InList(a, v) => CExpr::InList(Box::new(regroup(a, group_by)?), v.clone()),
        CExpr::Coalesce(a, b) => CExpr::Coalesce(Box::new(regroup(a, group_by)?), Box::new(regroup(b, group_by)?)),
        CExpr::Cmp(op, a, b) => CExpr::Cmp(*op, Box::new(regroup(a, group_by)?), Box::new(regroup(b, group_by)?)),
        CExpr::Arith(op, a, b) => CExpr::Arith(*op, Box::new(regroup(a, group_by)?), Box::new(regroup(b, group_by)?)),
        CExpr::Round(op, a, b) => CExpr::Round(*op, Box::new(regroup(a, group_by)?), Box::new(regroup(b, group_by)?)),
        CExpr::And(v) => CExpr::And(v.iter().map(|x| regroup(x, group_by)).collect::<Option<Vec<_>>>()?),
        CExpr::Or(v) => CExpr::Or(v.iter().map(|x| regroup(x, group_by)).collect::<Option<Vec<_>>>()?),
        CExpr::Concat(v) => CExpr::Concat(v.iter().map(|x| regroup(x, group_by)).collect::<Option<Vec<_>>>()?),
        CExpr::Text(f, v) => CExpr::Text(*f, v.iter().map(|x| regroup(x, group_by)).collect::<Option<Vec<_>>>()?),
        CExpr::Ext(f, v) => CExpr::Ext(
            f.clone(),
            v.iter().map(|x| regroup(x, group_by)).collect::<Option<Vec<_>>>()?,
        ),
        CExpr::Case(whens, els) => CExpr::Case(
            whens
                .iter()
                .map(|(c, v)| Some((regroup(c, group_by)?, regroup(v, group_by)?)))
                .collect::<Option<Vec<_>>>()?,
            Box::new(regroup(els, group_by)?),
        ),
        CExpr::Exists { .. } | CExpr::Array(_) | CExpr::Scalar(_) => {
            let mut d = Vec::new();
            slots_of(e, &mut d);
            // Une sous-requête corrélée à une colonne non groupée est refusée.
            let _ = d;
            return None;
        }
        other => other.clone(),
    })
}

/// Les paramètres que lit une règle d'accès, sous-requêtes comprises. Le
/// serveur s'en sert pour juger la règle avant de signaler un paramètre
/// fautif qu'elle ne lit pas.
pub fn policy_params(policy: &Policy) -> Vec<usize> {
    let mut out = Vec::new();
    if let Policy::Expr(e) = policy {
        visit_expr(e, &mut |x| {
            if let CExpr::Param(i) = x
                && !out.contains(i)
            {
                out.push(*i);
            }
        });
    }
    out
}

/// Visite toutes les expressions d'une requête, sous-requêtes comprises.
pub(crate) fn visit_query(q: &Query, f: &mut dyn FnMut(&CExpr)) {
    let mut each = |e: &CExpr| visit_expr(e, f);
    q.pre.iter().chain(q.series_exprs()).for_each(&mut each);
    for s in &q.steps {
        match &s.access {
            Access::Point { id } => each(id),
            Access::Scan => {}
            Access::Range { eq, lo, hi, prefix, .. } => {
                eq.iter().chain(prefix).for_each(&mut each);
                [lo, hi].into_iter().flatten().for_each(|b| each(&b.0));
            }
            Access::Search { .. } => s.access.exprs().into_iter().for_each(&mut each),
        }
        s.on.iter().chain(&s.post).for_each(&mut each);
    }
    q.group_by.iter().chain(&q.project).for_each(&mut each);
    for a in &q.aggs {
        a.arg.iter().chain(&a.filter).for_each(&mut each);
    }
    q.sort.iter().for_each(|k| each(&k.expr));
}

/// Rend chaque expression propre d'une requête (conditions, accès,
/// projection, tri...), sans y descendre : à combiner avec `visit_expr_ref`.
pub(crate) fn visit_own_exprs<'a>(q: &'a Query, f: &mut dyn FnMut(&'a CExpr)) {
    q.pre.iter().chain(q.series_exprs()).for_each(&mut *f);
    for s in &q.steps {
        match &s.access {
            Access::Point { id } => f(id),
            Access::Scan => {}
            Access::Range { eq, lo, hi, prefix, .. } => {
                eq.iter().chain(prefix).for_each(&mut *f);
                [lo, hi].into_iter().flatten().for_each(|b| f(&b.0));
            }
            Access::Search { .. } => s.access.exprs().into_iter().for_each(&mut *f),
        }
        s.on.iter().chain(&s.post).for_each(&mut *f);
    }
    q.group_by.iter().chain(&q.project).for_each(&mut *f);
    for a in &q.aggs {
        a.arg.iter().chain(&a.filter).for_each(&mut *f);
    }
    q.sort.iter().for_each(|k| f(&k.expr));
}

/// Visite une expression et tout ce qu'elle contient, en gardant la durée
/// de vie des nœuds : pour qui veut retenir les sous-requêtes rencontrées.
pub(crate) fn visit_expr_ref<'a>(e: &'a CExpr, f: &mut dyn FnMut(&'a CExpr)) {
    f(e);
    match e {
        CExpr::Lower(a)
        | CExpr::Length(a)
        | CExpr::Unary(_, a)
        | CExpr::Not(a)
        | CExpr::IsNull(a, _)
        | CExpr::InList(a, _)
        | CExpr::Json(_, a) => visit_expr_ref(a, f),
        CExpr::Coalesce(a, b)
        | CExpr::Cmp(_, a, b)
        | CExpr::Arith(_, a, b)
        | CExpr::Round(_, a, b)
        | CExpr::Contains(a, b)
        | CExpr::ContainsAll(a, b)
        | CExpr::StartsWith(a, b)
        | CExpr::Only(a, b) => {
            visit_expr_ref(a, f);
            visit_expr_ref(b, f);
        }
        CExpr::And(v) | CExpr::Or(v) | CExpr::Concat(v) | CExpr::Text(_, v) | CExpr::Ext(_, v) => {
            v.iter().for_each(|x| visit_expr_ref(x, f))
        }
        CExpr::Case(whens, els) => {
            for (c, v) in whens {
                visit_expr_ref(c, f);
                visit_expr_ref(v, f);
            }
            visit_expr_ref(els, f);
        }
        // Les sous-requêtes sont rendues au visiteur, qui y descend lui-même.
        _ => {}
    }
}

/// Vrai si `e` ne dépend que de l'entrée d'une action : des constantes, ses
/// paramètres déclarés (les `nparams` premiers), `session.user_id`, et les
/// variables de `known`. Ni table, ni horloge (`now()` est fixé à l'ouverture
/// de la transaction).
pub fn input_only(e: &CExpr, nparams: usize, known: &[usize]) -> bool {
    let mut ok = true;
    visit_expr(e, &mut |x| match x {
        CExpr::Param(i) => ok &= *i < nparams || known.contains(i),
        CExpr::Const(_)
        | CExpr::SessionUser
        | CExpr::SessionVisitor
        | CExpr::Interval(_)
        | CExpr::Decimal(..)
        | CExpr::Lower(_)
        | CExpr::Length(_)
        | CExpr::Contains(..)
        | CExpr::ContainsAll(..)
        | CExpr::StartsWith(..)
        | CExpr::Only(..)
        | CExpr::Coalesce(..)
        | CExpr::Case(..)
        | CExpr::Arith(..)
        | CExpr::Round(..)
        | CExpr::Concat(_)
        | CExpr::Text(..)
        | CExpr::Not(_)
        | CExpr::And(_)
        | CExpr::Or(_)
        | CExpr::Cmp(..)
        | CExpr::IsNull(..)
        | CExpr::InList(..)
        | CExpr::Unary(..)
        | CExpr::Json(..) => {}
        // Tout le reste (colonne, horloge, sous-requête...) : dans la
        // transaction, l'option la plus stricte.
        _ => ok = false,
    });
    ok
}

/// Pose `early` sur les appels d'extension d'une action dont les arguments
/// ne dépendent que de son entrée (voir `input_only`). Le résultat d'un
/// appel `early` est lui-même connu avant la transaction.
pub fn mark_early_externs(nparams: usize, stmts: &mut [CStmt]) {
    let mut known = Vec::new();
    for s in stmts {
        if let CStmt::LetExtern { param, args, early, .. } = s {
            *early = args.iter().all(|a| input_only(a, nparams, &known));
            if *early {
                known.push(*param);
            }
        }
    }
}

pub(crate) fn visit_expr(e: &CExpr, f: &mut dyn FnMut(&CExpr)) {
    f(e);
    match e {
        CExpr::Lower(a)
        | CExpr::Length(a)
        | CExpr::Unary(_, a)
        | CExpr::Not(a)
        | CExpr::IsNull(a, _)
        | CExpr::InList(a, _)
        | CExpr::Json(_, a) => visit_expr(a, f),
        CExpr::Coalesce(a, b)
        | CExpr::Cmp(_, a, b)
        | CExpr::Arith(_, a, b)
        | CExpr::Round(_, a, b)
        | CExpr::Contains(a, b)
        | CExpr::ContainsAll(a, b)
        | CExpr::StartsWith(a, b)
        | CExpr::Only(a, b) => {
            visit_expr(a, f);
            visit_expr(b, f);
        }
        CExpr::And(v) | CExpr::Or(v) | CExpr::Concat(v) | CExpr::Text(_, v) | CExpr::Ext(_, v) => {
            v.iter().for_each(|x| visit_expr(x, f))
        }
        CExpr::Case(whens, els) => {
            for (c, v) in whens {
                visit_expr(c, f);
                visit_expr(v, f);
            }
            visit_expr(els, f);
        }
        CExpr::Exists { query, .. } | CExpr::Array(query) | CExpr::Scalar(query) => visit_query(query, f),
        _ => {}
    }
}

/// Lecture « index seul ». Pour chaque parcours d'index d'une requête, si un
/// index contient toutes les colonnes que la requête lit de cette table, la
/// ligne n'est plus chargée. Un autre index de même préfixe d'égalités peut
/// remplacer celui du plan quand l'ordre du parcours ne compte pas (requête
/// triée en mémoire ou groupée, sans pagination ni bornes).
pub fn index_only(schema: &Schema, q: &mut Query) {
    for si in 0..q.steps.len() {
        let (slot, table) = (q.steps[si].slot, q.steps[si].table);
        let Access::Range {
            index,
            eq,
            lo,
            hi,
            prefix,
            ..
        } = &q.steps[si].access
        else {
            continue;
        };
        let mut used: Vec<usize> = Vec::new();
        visit_query(q, &mut |e| {
            if let CExpr::Col { slot: s, col } = e
                && *s == slot
                && *col != 0
                && !used.contains(col)
            {
                used.push(*col);
            }
        });
        let t = &schema.tables[table];
        let covers = |ix: &IndexDef| {
            lingot_store::codec::key_decodable(&ix.cols) && used.iter().all(|c| ix.cols.iter().any(|k| k.col == *c))
        };
        // Source fautive : l'index du plan peut manquer.
        let Some(current) = t.indexes.get(*index) else {
            continue;
        };
        // L'ordre du parcours ne compte pas : un autre index peut servir, s'il
        // range comme celui du plan les égalités, puis la colonne bornée.
        let free_order = (!q.sort.is_empty() || q.grouped) && q.page.is_none() && prefix.is_none();
        let n = eq.len();
        let same = n + usize::from(lo.is_some() || hi.is_some());
        let chosen = if covers(current) {
            Some(*index)
        } else if free_order && !current.unique {
            // Même préfixe d'égalités, dans le même ordre ; le plus court d'abord.
            let mut alts: Vec<usize> = (0..t.indexes.len())
                .filter(|&i| {
                    let ix = &t.indexes[i];
                    !ix.unique
                        && ix.cols.len() >= same
                        && current.cols.len() >= same
                        && ix.cols[..same]
                            .iter()
                            .zip(&current.cols[..same])
                            .all(|(a, b)| a.col == b.col && a.desc == b.desc && a.nulls_first == b.nulls_first)
                        && covers(ix)
                })
                .collect();
            alts.sort_by_key(|&i| t.indexes[i].cols.len());
            alts.first().copied()
        } else {
            None
        };
        if let Some(i) = chosen {
            if let Access::Range { index, .. } = &mut q.steps[si].access {
                *index = i;
            }
            q.steps[si].index_only = true;
        }
    }
}

/// Colonnes qu'un index couvrant ajoute au plus à celles du parcours.
const COVER_MAX_COLS: usize = 4;

/// Index couvrant d'un agrégat (15 décembre 2026). Une vue groupée, sans
/// page, dont la table menante est lue par un intervalle d'index que rien ne
/// borne (`scan (...)` déclaré, unité `operator`) lit chaque ligne de
/// l'intervalle pour quelques colonnes : si elles sont de largeur fixe et peu
/// nombreuses, la demande d'index les prend à sa suite, et le parcours ne
/// charge plus aucune ligne (`index_only`). L'index du parcours n'est pas
/// doublé : la demande élargie sert aussi la demande d'origine.
pub fn cover_request(schema: &Schema, q: &Query) -> Option<IndexReq> {
    if !q.grouped || q.page.is_some() {
        return None;
    }
    let st = q.steps.get(q.lead())?;
    let Access::Range {
        eq_cols,
        at_most_one: false,
        prefix: None,
        ..
    } = &st.access
    else {
        return None;
    };
    if !st.unbounded || st.left || matches!(st.tail.last(), Some(&(0, _, _))) {
        return None;
    }
    let mut used: Vec<usize> = Vec::new();
    visit_query(q, &mut |e| {
        if let CExpr::Col { slot, col } = e
            && *slot == st.slot
            && *col != 0
            && !used.contains(col)
        {
            used.push(*col);
        }
    });
    let t = &schema.tables[st.table];
    let fixed = |c: usize| !matches!(t.cols[c].ty, ColType::Text | ColType::File | ColType::Json);
    if !used.iter().all(|&c| fixed(c)) {
        return None;
    }
    let mut extra: Vec<usize> = used
        .into_iter()
        .filter(|c| !eq_cols.contains(c) && !st.tail.iter().any(|k| k.0 == *c))
        .collect();
    if extra.is_empty() || extra.len() > COVER_MAX_COLS {
        return None;
    }
    extra.sort_unstable();
    let mut eq = eq_cols.clone();
    eq.sort_unstable();
    let mut tail = st.tail.clone();
    tail.extend(extra.into_iter().map(|c| (c, false, false)));
    Some(IndexReq {
        table: st.table,
        eq,
        tail,
        avoid: Vec::new(),
    })
}

/// Demande d'index compté (issue #29, `lingot_store::counts`) : ses
/// colonnes, dans l'ordre de la clé.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CountReq {
    pub table: usize,
    /// Colonnes des égalités, triées.
    pub eq: Vec<usize>,
    /// Colonne bornée par l'intervalle, à la suite des égalités.
    pub range: Option<usize>,
    /// Les autres colonnes que la requête lit, triées.
    pub rest: Vec<usize>,
}

/// La dernière table d'une requête groupée peut-elle être lue par un index
/// compté ? Rend son rang et les colonnes lues (hors `id`). Il faut : pas de
/// page ni de suite, un intervalle d'index (ni préfixe de texte, ni ligne
/// unique, ni présélection), des colonnes lues toutes de largeur fixe, et
/// aucun usage de `id` hors de l'argument direct d'un `count` (non nul pour
/// toute ligne liée, quel que soit son `id`). Seule la dernière table : le
/// poids d'une entrée ne vaut que pour les agrégats, que rien ne lit après
/// elle.
fn counted_step(schema: &Schema, q: &Query) -> Option<(usize, Vec<usize>)> {
    if !q.grouped || q.page.is_some() || q.series.is_some() {
        return None;
    }
    let si = q.steps.len().checked_sub(1)?;
    let st = &q.steps[si];
    if st.prefilter.is_some() {
        return None;
    }
    let Access::Range {
        at_most_one: false,
        prefix: None,
        ..
    } = &st.access
    else {
        return None;
    };
    let mut used: Vec<usize> = Vec::new();
    let mut id_reads = 0usize;
    visit_query(q, &mut |e| {
        if let CExpr::Col { slot, col } = e
            && *slot == st.slot
        {
            if *col == 0 {
                id_reads += 1;
            } else if !used.contains(col) {
                used.push(*col);
            }
        }
    });
    let counted_ids = q
        .aggs
        .iter()
        .filter(|a| a.func == AggFunc::Count && matches!(&a.arg, Some(CExpr::Col { slot, col: 0 }) if *slot == st.slot))
        .count();
    if id_reads > counted_ids {
        return None;
    }
    let t = &schema.tables[st.table];
    if used
        .iter()
        .any(|&c| matches!(t.cols[c].ty, ColType::Text | ColType::File | ColType::Json))
    {
        return None;
    }
    used.sort_unstable();
    Some((si, used))
}

/// Index compté que demande une requête (première passe, index pas encore
/// construits : les colonnes viennent du plan, pas de l'index).
pub fn count_request(schema: &Schema, q: &Query) -> Option<CountReq> {
    let (si, used) = counted_step(schema, q)?;
    let st = &q.steps[si];
    let Access::Range { eq_cols, lo, hi, .. } = &st.access else {
        return None;
    };
    let range = if lo.is_some() || hi.is_some() {
        Some(st.tail.first()?.0)
    } else {
        None
    };
    let mut eq = eq_cols.clone();
    eq.sort_unstable();
    let rest: Vec<usize> = used
        .into_iter()
        .filter(|c| !eq.contains(c) && Some(*c) != range)
        .collect();
    if rest.len() > COVER_MAX_COLS {
        return None;
    }
    Some(CountReq {
        table: st.table,
        eq,
        range,
        rest,
    })
}

/// Les index comptés que demande une vue : sa requête, et chaque agrégat par
/// ligne de sa projection (`(select count(*) from follows f where
/// f.followee = u.id) as followers`).
pub fn count_requests(schema: &Schema, q: &Query) -> Vec<CountReq> {
    std::iter::once(q)
        .chain(q.project.iter().filter_map(|e| match e {
            CExpr::Scalar(sub) => Some(&**sub),
            _ => None,
        }))
        .filter_map(|q| count_request(schema, q))
        .collect()
}

/// `counted_plan` pour une vue et les agrégats par ligne de sa projection.
pub fn counted_plans(schema: &Schema, q: &mut Query) {
    counted_plan(schema, q);
    for e in &mut q.project {
        if let CExpr::Scalar(sub) = e {
            counted_plan(schema, sub);
        }
    }
}

/// Index comptés qu'une table tient au plus (rapport n° 76, M1 : chaque
/// index compté coûte une lecture et une écriture à chaque écriture de la
/// table ; quatorze faisaient perdre 12 à 17 % des créations).
pub const COUNTS_PER_TABLE: usize = 4;

/// Les demandes retenues : au plus `COUNTS_PER_TABLE` par table, les plus
/// étroites d'abord (moins de valeurs distinctes, donc moins d'entrées à
/// lire, et ce sont les compteurs). Deux demandes ne partagent un index que
/// si elles sont identiques (rapport n° 76, M2 : servi par l'index plus
/// large d'une vue sœur, un `count(*)` d'une entrée en lisait des milliers).
pub fn select_counts(reqs: &BTreeSet<CountReq>) -> BTreeSet<CountReq> {
    let mut list: Vec<&CountReq> = reqs.iter().collect();
    list.sort_by_key(|r| (r.eq.len() + usize::from(r.range.is_some()) + r.rest.len(), *r));
    let mut per: HashMap<usize, usize> = HashMap::new();
    let mut out = BTreeSet::new();
    for r in list {
        let n = per.entry(r.table).or_default();
        if *n < COUNTS_PER_TABLE {
            *n += 1;
            out.insert(r.clone());
        }
    }
    out
}

/// Construit les index comptés retenus (`select_counts`), un par demande.
/// Arbre `i/<table>/n(<colonnes>)`.
pub fn build_counts(schema: &mut Schema, reqs: &BTreeSet<CountReq>) {
    for req in reqs {
        let t = &schema.tables[req.table];
        let cols: Vec<KeyCol> = req
            .eq
            .iter()
            .chain(&req.range)
            .chain(&req.rest)
            .map(|&c| KeyCol {
                col: c,
                ty: t.cols[c].ty,
                nullable: !t.cols[c].not_null,
                desc: false,
                nulls_first: false,
            })
            .collect();
        let names: Vec<&str> = cols.iter().map(|k| t.cols[k.col].name.as_str()).collect();
        let name = format!("n({})", names.join("+"));
        let tree = schema.trees.len();
        schema.trees.push(format!("i/{}/{}", t.name, name));
        schema.tables[req.table].counts.push(IndexDef {
            name,
            tree,
            cols,
            unique: false,
        });
    }
}

/// Seconde passe : la dernière table d'une requête groupée passe sur
/// l'index compté qui la sert, s'il existe. Les égalités sont rangées dans
/// l'ordre de sa clé ; l'intervalle reste sur la même colonne.
pub fn counted_plan(schema: &Schema, q: &mut Query) {
    let Some((si, used)) = counted_step(schema, q) else {
        return;
    };
    let st = &q.steps[si];
    let t = &schema.tables[st.table];
    let Access::Range {
        index, eq_cols, lo, hi, ..
    } = &st.access
    else {
        return;
    };
    let n = eq_cols.len();
    let range = if lo.is_some() || hi.is_some() {
        match t.indexes.get(*index).and_then(|ix| ix.cols.get(n)) {
            Some(k) => Some(k.col),
            None => return,
        }
    } else {
        None
    };
    let mut want: Vec<usize> = eq_cols.clone();
    want.sort_unstable();
    let found = t.counts.iter().position(|ix| {
        let mut head: Vec<usize> = ix.cols.iter().take(n).map(|k| k.col).collect();
        head.sort_unstable();
        ix.cols.len() >= n
            && head == want
            && range.is_none_or(|r| ix.cols.get(n).is_some_and(|k| k.col == r))
            && used.iter().all(|c| ix.cols.iter().any(|k| k.col == *c))
            // Aucune colonne de plus que ce que la requête lit (M2).
            && ix
                .cols
                .iter()
                .all(|k| want.contains(&k.col) || Some(k.col) == range || used.contains(&k.col))
            && lingot_store::codec::key_decodable(&ix.cols)
    });
    let Some(ci) = found else {
        return;
    };
    let order: Vec<usize> = t.counts[ci].cols[..n]
        .iter()
        .filter_map(|k| eq_cols.iter().position(|c| *c == k.col))
        .collect();
    let st = &mut q.steps[si];
    if let Access::Range { index, eq, eq_cols, .. } = &mut st.access {
        *eq = order.iter().map(|&i| eq[i].clone()).collect();
        *eq_cols = order.iter().map(|&i| eq_cols[i]).collect();
        *index = ci;
    }
    st.counted = true;
    st.index_only = true;
}

/// Cherche un index qui sert une demande.
pub fn find_index(schema: &Schema, req: &IndexReq) -> Option<usize> {
    let t = &schema.tables[req.table];
    // Les index `unique` d'abord : ils disent « une ligne au plus ».
    let mut order: Vec<usize> = (0..t.indexes.len()).collect();
    order.sort_by_key(|&i| !t.indexes[i].unique);
    order.into_iter().find(|&i| serves(t, &t.indexes[i], req))
}

fn serves(t: &lingot_store::TableDef, ix: &IndexDef, req: &IndexReq) -> bool {
    let k = req.eq.len();
    if ix.cols.len() < k {
        return false;
    }
    if ix.unique && ix.cols.iter().any(|c| !t.cols[c.col].not_null) {
        return false;
    }
    let mut prefix: Vec<usize> = ix.cols[..k].iter().map(|c| c.col).collect();
    prefix.sort();
    if prefix != req.eq {
        return false;
    }
    let rest = &ix.cols[k..];
    let (tail, ends_with_id) = match req.tail.last() {
        Some(&(0, false, _)) => (&req.tail[..req.tail.len() - 1], true),
        _ => (&req.tail[..], false),
    };
    if rest.len() < tail.len() {
        return false;
    }
    for (kc, &(col, desc, nf)) in rest.iter().zip(tail) {
        if kc.col != col || kc.desc != desc || (kc.nullable && kc.nulls_first != nf) {
            return false;
        }
    }
    if rest[tail.len()..].iter().any(|kc| req.avoid.contains(&kc.col)) {
        return false;
    }
    !ends_with_id || rest.len() == tail.len()
}

/// Termes du premier niveau d'une conjonction source (`a and b and c`).
fn and_parts<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>) {
    match &e.kind {
        ExprKind::And(a, b) => {
            and_parts(a, out);
            and_parts(b, out);
        }
        _ => out.push(e),
    }
}

/// Un appel `matches(...)`.
fn is_matches(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Call { name, star: false, filter: None, .. } if name == "matches")
}

/// Un appel `matches(...)`, `within(...)` ou `inside(...)` : la recherche
/// d'une vue.
fn is_search(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Call { name, star: false, filter: None, .. } if matches!(name.as_str(), "matches" | "within" | "inside"))
}

/// L'index de recherche qui sert exactement une demande.
pub fn find_search(schema: &Schema, req: &SearchReq) -> Option<usize> {
    schema.tables[req.table].searches.iter().position(|x| {
        x.geo == req.geo
            && x.tri == req.tri
            && x.cols == req.cols
            && x.part.iter().map(|k| k.col).eq(req.part.iter().copied())
    })
}

/// Construit les index de recherche demandés : un par couple (partition,
/// colonnes cherchées), arbre `i/<table>/<partition>+match(<colonnes>)`.
pub fn build_searches(schema: &mut Schema, reqs: &BTreeSet<SearchReq>) {
    for req in reqs {
        if find_search(schema, req).is_some() {
            continue;
        }
        let t = &schema.tables[req.table];
        let part: Vec<KeyCol> = req
            .part
            .iter()
            .map(|&c| KeyCol {
                col: c,
                ty: t.cols[c].ty,
                nullable: !t.cols[c].not_null,
                desc: false,
                nulls_first: false,
            })
            .collect();
        let mut name: Vec<String> = req.part.iter().map(|&c| t.cols[c].name.clone()).collect();
        let cols: Vec<&str> = req.cols.iter().map(|&c| t.cols[c].name.as_str()).collect();
        let kind = match (req.geo, req.tri) {
            (true, _) => "geo",
            (_, true) => "tri",
            _ => "match",
        };
        name.push(format!("{kind}({})", cols.join(",")));
        let name = name.join("+");
        let tree = schema.trees.len();
        schema.trees.push(format!("i/{}/{}", t.name, name));
        if req.tri {
            // Les textes récents d'un index de trigrammes : l'arbre suivant
            // (`lingot_store::grams::recent_tree`).
            schema.trees.push(format!("i/{}/{}~new", t.name, name));
        }
        schema.tables[req.table].searches.push(lingot_store::search::SearchDef {
            name,
            tree,
            part,
            cols: req.cols.clone(),
            geo: req.geo,
            tri: req.tri,
        });
    }
}

/// Construit les index demandés, sans doublon : un index dont un autre est le
/// préfixe n'est pas créé.
pub fn build_indexes(schema: &mut Schema, reqs: &BTreeSet<IndexReq>) {
    let mut list: Vec<&IndexReq> = reqs.iter().collect();
    // Les demandes les plus longues d'abord : elles servent les plus courtes.
    list.sort_by_key(|r| std::cmp::Reverse(r.eq.len() + r.tail.len()));
    for req in list {
        if find_index(schema, req).is_some() {
            continue;
        }
        let t = &schema.tables[req.table];
        let mut cols: Vec<KeyCol> = Vec::new();
        let mut name = String::new();
        let tail: Vec<(usize, bool, bool)> = match req.tail.last() {
            Some(&(0, false, _)) => req.tail[..req.tail.len() - 1].to_vec(),
            _ => req.tail.clone(),
        };
        for &c in &req.eq {
            cols.push(KeyCol {
                col: c,
                ty: t.cols[c].ty,
                nullable: !t.cols[c].not_null,
                desc: false,
                nulls_first: false,
            });
        }
        for &(c, desc, nf) in &tail {
            cols.push(KeyCol {
                col: c,
                ty: t.cols[c].ty,
                nullable: !t.cols[c].not_null,
                desc,
                nulls_first: nf,
            });
        }
        for kc in &cols {
            if !name.is_empty() {
                name.push('+');
            }
            name.push_str(&t.cols[kc.col].name);
            if kc.desc {
                name.push_str("~desc");
            }
            if kc.nullable && kc.nulls_first {
                name.push_str("~nf");
            }
        }
        let tree_name = format!("i/{}/{}", t.name, name);
        let tree = schema.trees.len();
        schema.trees.push(tree_name);
        schema.tables[req.table].indexes.push(IndexDef {
            name,
            tree,
            cols,
            unique: false,
        });
    }
}

/// Usages des paramètres dans une expression source, sous-requêtes
/// comprises : (nom, position, vrai si le paramètre est l'argument direct de
/// `length(...)`). Sert à vérifier qu'un mot de passe ne sort pas des appels
/// `auth_*` (E0218).
pub fn param_uses(e: &Expr, out: &mut Vec<(String, Span, bool)>) {
    let mut each = |x: &Expr| param_uses(x, out);
    match &e.kind {
        ExprKind::Param(p) => out.push((p.clone(), e.span, false)),
        ExprKind::Call { name, args, filter, .. } => {
            if name == "length"
                && let [arg] = args.as_slice()
                && let ExprKind::Param(p) = &arg.kind
            {
                out.push((p.clone(), arg.span, true));
                return;
            }
            args.iter().for_each(&mut each);
            filter.iter().for_each(|f| each(f));
        }
        ExprKind::Not(a)
        | ExprKind::Neg(a)
        | ExprKind::Extract { expr: a, .. }
        | ExprKind::IsNull { expr: a, .. }
        | ExprKind::IsAbsent { expr: a, .. } => each(a),
        ExprKind::And(a, b)
        | ExprKind::Or(a, b)
        | ExprKind::Cmp(_, a, b)
        | ExprKind::Arith(_, a, b)
        | ExprKind::Concat(a, b) => {
            each(a);
            each(b);
        }
        ExprKind::Between(a, b, c) => {
            each(a);
            each(b);
            each(c);
        }
        ExprKind::InList(a, items) => {
            each(a);
            items.iter().for_each(&mut each);
        }
        ExprKind::Case { whens, els } => {
            for (c, v) in whens {
                each(c);
                each(v);
            }
            els.iter().for_each(|x| each(x));
        }
        ExprKind::Exists { select, .. } | ExprKind::Array(select) | ExprKind::Scalar(select) => {
            select_param_uses(select, out)
        }
        ExprKind::Null
        | ExprKind::Bool(_)
        | ExprKind::Int(_)
        | ExprKind::Dec(..)
        | ExprKind::Str(_)
        | ExprKind::SessionUserId
        | ExprKind::SessionVisitor
        | ExprKind::Column { .. }
        | ExprKind::Interval { .. } => {}
    }
}

/// Comme [`param_uses`], pour toutes les expressions d'un `select`.
pub fn select_param_uses(s: &Select, out: &mut Vec<(String, Span, bool)>) {
    let exprs = s
        .items
        .iter()
        .map(|i| &i.expr)
        .chain(s.series.iter().flatten())
        .chain(s.joins.iter().map(|j| &j.on))
        .chain(&s.where_)
        .chain(&s.group_by)
        .chain(s.order_by.iter().map(|o| &o.expr));
    for e in exprs {
        param_uses(e, out);
    }
}

/// Relève, dans la condition `on` de la table jointe `alias`, les appels
/// `json_id(<each>.value, '/p')` comparés par égalité à `alias.id` (dans un
/// sens ou dans l'autre), au premier niveau de la conjonction.
fn json_id_joins(on: &Expr, alias: &str, each: &str, out: &mut Vec<Span>) {
    match &on.kind {
        ExprKind::And(a, b) => {
            json_id_joins(a, alias, each, out);
            json_id_joins(b, alias, each, out);
        }
        ExprKind::Cmp(ast::CmpOp::Eq, a, b) => {
            for (k, v) in [(a, b), (b, a)] {
                let key = matches!(&k.kind, ExprKind::Column { table: Some(t), name } if t == alias && name == "id");
                if let ExprKind::Call {
                    name,
                    args,
                    star: false,
                    filter: None,
                } = &v.kind
                    && key
                    && name == "json_id"
                    && args.len() == 2
                    && matches!(&args[0].kind, ExprKind::Column { table: Some(t), name } if t == each && name == "value")
                {
                    out.push(v.span);
                }
            }
        }
        _ => {}
    }
}

/// Une écriture qu'un rôle global non prouvé aurait couverte.
pub struct RoleMiss {
    pub role: String,
    pub why: String,
    pub fix: String,
    pub span: lingot_syntax::Span,
    /// Nom de l'action : une entrée par action dans l'erreur (rapport n° 66).
    pub action: String,
}

/// Nom du drapeau caché d'un paramètre `= absent` (issue #11) : vrai quand
/// l'appelant ne l'a pas envoyé. Une espace : aucun nom de la source ne le
/// rejoint.
pub fn absent_flag(param: &str) -> String {
    format!("{param} is absent")
}

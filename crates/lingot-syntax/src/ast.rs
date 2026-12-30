//! AST des fichiers `.lingot`. Chaque nœud nommé porte sa position.

use crate::diag::Span;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum Decl {
    Enum(EnumDecl),
    Table(TableDecl),
    Predicate(PredicateDecl),
    View(ViewDecl),
    Action(ActionDecl),
    Policy(PolicyDecl),
    Page(PageDecl),
    Expose(ExposeDecl),
    Schedule(ScheduleDecl),
    Download(DownloadDecl),
    Layout(LayoutDecl),
    Migrate(MigrateDecl),
    Effect(EffectDecl),
    Extern(ExternDecl),
    Columns(ColumnsDecl),
    Test(TestDecl),
}

/// `columns nom(a, b) as <colonnes>;` (banc n° 1, 10 décembre 2026) : une
/// liste de colonnes nommée, écrite sur des alias de table, que la
/// projection d'une vue reprend par `nom(p, a)`.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnsDecl {
    pub name: Ident,
    /// Alias de table sur lesquels les colonnes sont écrites.
    pub aliases: Vec<Ident>,
    pub items: Vec<SelectItem>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnumDecl {
    pub name: Ident,
    pub values: Vec<(String, Span)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableDecl {
    pub name: Ident,
    pub columns: Vec<ColumnDecl>,
    pub uniques: Vec<UniqueDecl>,
    /// `with history` après la liste des colonnes : la position de `with`.
    pub history: Option<Span>,
    /// `with history keep <n> <unité>` : la rétention écrite, validée par le
    /// compilateur (E0224).
    pub keep: Option<HistoryKeep>,
}

/// `keep <n> <unité>` après `with history`, tel qu'écrit : le nombre en
/// chiffres et l'unité en mot. Seule `days` (ou `day`) est admise ; le
/// compilateur refuse le reste avec sa correction.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryKeep {
    pub count: String,
    pub unit: Ident,
    /// Position de `keep`.
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UniqueDecl {
    pub columns: Vec<Ident>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColumnDecl {
    pub name: Ident,
    pub ty: Ident,
    pub primary_key: bool,
    pub not_null: bool,
    pub default: Option<Expr>,
    pub references: Option<Reference>,
    /// `max_bytes <n>` (13 décembre 2026) : la taille qu'une colonne `text`
    /// garde au plus, relevée au-delà du défaut. Le nombre écrit et la
    /// position de `max_bytes` ; le compilateur juge le type et les bornes
    /// (E0229).
    pub max_bytes: Option<(u64, Span)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    pub table: Ident,
    pub column: Ident,
    pub cascade: bool,
    /// `on delete set null` ; jamais avec `cascade`. Ni l'un ni l'autre :
    /// `on delete restrict`.
    pub set_null: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: Ident,
    pub ty: Ident,
    /// `as image(n)` après `file` : côté du carré de réduction, en pixels.
    pub image: Option<(u32, Span)>,
    pub default: Option<Expr>,
    /// `= absent` (issue #11) : le paramètre d'action peut manquer ; il vaut
    /// alors `null`, `:p is absent` le dit, et `set c = :p` garde la colonne.
    pub absent: Option<Span>,
    /// `else '<code>'` après le défaut : sur une page, une valeur mal formée
    /// de la chaîne de requête donne le défaut et ce code dans
    /// `request.error`, au lieu d'une page 400.
    pub else_code: Option<(String, Span)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PredicateDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub body: Expr,
    /// `function` : une expression nommée de n'importe quel type, au lieu
    /// d'une condition.
    pub value: bool,
}

/// `extern function quote(base int, nights int) returns int from "tarifs.wasm";` :
/// une fonction du module d'extension `ext/tarifs.wasm`, appelée dans une
/// action par `let p = quote(:base, :nights);` (`docs/09-point-d-extension.md`).
#[derive(Clone, Debug, PartialEq)]
pub struct ExternDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub returns: Ident,
    /// Nom du fichier dans `ext/`.
    pub module: (String, Span),
}

/// `layout "base.html" load me = current_user();` : ce que le gabarit commun
/// charge pour chaque page qui le nomme.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutDecl {
    pub file: (String, Span),
    pub loads: Vec<Load>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub returns_one: bool,
    /// `check <cond> else '<code>' [status n]` avant le `select` : conditions
    /// d'entrée, jugées après la règle d'accès et avant la requête.
    pub checks: Vec<ViewCheck>,
    pub select: Select,
    pub page: Option<(u64, Span)>,
    /// `page n max m` : la plus grande taille de page que l'appelant peut
    /// demander par le paramètre implicite `limit`.
    pub page_max: Option<(u64, Span)>,
    /// `page n numbered k` (issue #4) : le plus grand numéro de page que
    /// l'appelant peut demander par le paramètre implicite `page`.
    pub numbered: Option<(u64, Span)>,
    /// `scan (t1, t2)` en fin de vue : tables que la vue déclare parcourir
    /// sans égalité qui les borne. Vide sans la déclaration.
    pub scan: Vec<Ident>,
    /// `sort (nom, ...)` (tranche 3, 9 décembre 2026) : colonnes projetées
    /// par lesquelles l'appelant peut trier, dans les deux sens, par le
    /// paramètre implicite `sort`. Vide sans la déclaration.
    pub sort: Vec<Ident>,
}

/// Condition d'entrée d'une vue : même forme que le `check` d'une action,
/// sans `;`.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewCheck {
    pub cond: Expr,
    pub code: String,
    pub status: Option<(u16, Span)>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActionDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub body: Vec<Stmt>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stmt {
    /// `status` : `check <cond> else '<code>' status <n>`, le statut HTTP de
    /// ce code par l'API (400 sans lui).
    Check {
        cond: Expr,
        code: String,
        status: Option<(u16, Span)>,
        span: Span,
    },
    Insert(Insert),
    /// `let nom = <expr>;` : une valeur calculée sans requête, ou l'un des
    /// appels `random_token()`, `auth_signup(...)`, `auth_login(...)`.
    LetExpr {
        name: Ident,
        expr: Expr,
        span: Span,
    },
    /// `auth_set_password(<id>, :password);`, `auth_revoke_tokens(<id>,
    /// <libellé>);` : un appel d'authentification écrit comme instruction.
    Call {
        name: Ident,
        args: Vec<Expr>,
        span: Span,
    },
    /// `let nom = select <expr> from ... where ...` : lit une valeur.
    Let {
        name: Ident,
        select: Box<Select>,
        span: Span,
    },
    /// `cond` absent : toutes les lignes (unité `operator` seulement).
    /// `let_name` : `let n = update ...`, le nombre de lignes touchées.
    Update {
        table: Ident,
        sets: Vec<(Ident, Expr)>,
        cond: Option<Expr>,
        let_name: Option<Ident>,
        /// `in batches` : l'instruction s'exécute après la validation de
        /// l'action, par lots.
        batches: Option<Span>,
        span: Span,
    },
    Delete {
        table: Ident,
        cond: Option<Expr>,
        let_name: Option<Ident>,
        batches: Option<Span>,
        span: Span,
    },
    Return {
        items: Vec<SelectItem>,
        span: Span,
    },
    /// `perform <effet>(<param> => <expr>, ...);` : inscrit un appel sortant
    /// dans la transaction de l'action.
    Perform {
        effect: Ident,
        args: Vec<(Ident, Expr)>,
        span: Span,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Insert {
    pub table: Ident,
    pub columns: Vec<Ident>,
    pub source: InsertSource,
    pub on_conflict_nothing: bool,
    /// `on conflict (a, b) do update set c = excluded.c [where ...]`.
    pub upsert: Option<Upsert>,
    /// `let nom = insert ... returning col` : la valeur de la colonne.
    /// Sans `returning` : le nombre de lignes écrites.
    pub let_name: Option<Ident>,
    pub returning: Option<Ident>,
    /// `in batches` : l'instruction s'exécute après la validation de
    /// l'action, par lots.
    pub batches: Option<Span>,
    pub span: Span,
}

/// `on conflict (cible) do update set col = expr, ... [where cond]` : la
/// ligne déjà présente sous la même clé `unique` est mise à jour.
#[derive(Clone, Debug, PartialEq)]
pub struct Upsert {
    pub target: Vec<Ident>,
    pub sets: Vec<(Ident, Expr)>,
    pub cond: Option<Expr>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InsertSource {
    Values(Vec<Expr>),
    Select(Box<Select>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PolicyDecl {
    pub target: Ident,
    pub rule: PolicyRule,
    /// `unscoped (t1, t2)` : tables dont les écritures de l'action échappent
    /// au contrôle E0305. Vide sans la dérogation.
    pub unscoped: Vec<Ident>,
    /// `unguarded (t1, t2)` (rapport n° 62, 11 décembre 2026) : tables que
    /// la vue lit à dessein sans le prédicat que les autres vues leur
    /// appliquent. La note de `lingot check` se tait, `lingot access` le
    /// rapporte. Vide sans la déclaration.
    pub unguarded: Vec<Ident>,
    /// `limit n [failures] per interval '...' [by account]` (banc n° 4,
    /// 14 décembre 2026) : débit déclaré de la vue ou de l'action.
    pub limit: Option<PolicyLimit>,
    /// `else not_found` (issue #11, 24 décembre 2026) : un refus de la
    /// condition répond comme une ligne absente (404), pas 403.
    pub else_not_found: bool,
    /// `<garde> else not_found and <suite>` (issue #40, 26 décembre 2026) :
    /// la règle est `<garde> and <suite>` ; un refus répond 404 si la garde
    /// est fausse (l'appelant n'apprend rien de la ligne), 403 sinon (il la
    /// voit, mais son rôle ne suffit pas).
    pub not_found_unless: Option<Expr>,
}

/// Débit déclaré dans une règle : au plus `count` appels (ou appels
/// refusés, avec `failures`) par fenêtre glissante de `micros`, comptés par
/// adresse cliente, ou par compte avec `by account`.
#[derive(Clone, Debug, PartialEq)]
pub struct PolicyLimit {
    pub count: u64,
    pub failures: bool,
    pub micros: i64,
    /// Texte de l'intervalle, tel qu'écrit.
    pub text: String,
    pub by_account: bool,
    /// Position du mot `limit`.
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PolicyRule {
    Public,
    Authenticated,
    /// Réservé à qui détient le secret de `[operator]`.
    Operator,
    Expr(Expr),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageDecl {
    pub path: String,
    pub span: Span,
    pub params: Vec<Param>,
    pub authenticated: bool,
    pub loads: Vec<Load>,
    /// `cache interval '<n> <unité>'` (9 décembre 2026) : durée en
    /// secondes et position. La page sort en `Cache-Control: public`.
    pub cache: Option<(i64, Span)>,
    /// `sitemap <vue>` (30 décembre 2026) : la vue publique, sans paramètre,
    /// dont chaque ligne donne une adresse de la page (une colonne par
    /// paramètre du chemin, `lastmod` facultative) pour `/sitemap.xml`.
    pub sitemap: Option<Ident>,
    pub render: (String, Span),
    pub layout: Option<(String, Span)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Load {
    pub name: Ident,
    pub view: Ident,
    pub args: Vec<(Ident, Expr)>,
    /// `load x = a(...) or b(...)` : les vues suivantes, chacune avec ses
    /// arguments. La première dont la règle admet l'appelant répond.
    pub alts: Vec<(Ident, Vec<(Ident, Expr)>)>,
    /// `a(...) when (<condition>) or b(...)` (29 décembre 2026, retours
    /// d'Atlas v0.3) : la condition de chaque vue, dans l'ordre (la première,
    /// puis chaque `or`), sur les paramètres de la page ; une vue dont la
    /// condition est fausse est sautée. Vide : aucune condition.
    pub whens: Vec<Option<Expr>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExposeDecl {
    pub is_view: bool,
    pub name: Ident,
    /// `expose view a or b as get ...` : les vues suivantes. La première
    /// dont la règle admet l'appelant répond.
    pub alts: Vec<Ident>,
    /// `when (...)` de chaque vue, dans l'ordre (`name` puis `alts`). Vide :
    /// aucun.
    pub whens: Vec<Option<Expr>>,
    /// Vrai pour `post` seulement ; `method` dit tout.
    pub method_post: bool,
    pub method: Method,
    pub path: String,
    pub path_span: Span,
    pub status: Option<u16>,
    /// `returns <vue>(<param> => <nom>, ...)` : la réponse d'une action est
    /// celle de cette vue, lue après la validation.
    pub returns: Option<ExposeReturns>,
    /// `rows only` : la réponse d'une vue à `limit` est `{"rows": [...]}`,
    /// sans `next_cursor`.
    pub rows_only: Option<Span>,
}

/// La vue qui forme la réponse d'une action exposée. Chaque argument nomme
/// une valeur du `return` de l'action ou l'un de ses paramètres, sans `:`.
#[derive(Clone, Debug, PartialEq)]
pub struct ExposeReturns {
    pub view: Ident,
    /// (paramètre de la vue, nom dans l'action)
    pub args: Vec<(Ident, Ident)>,
}

/// `download "<chemin>" (<params>) from <vue>(<arguments nommés>) [as image | as csv];`
/// : sert en téléchargement le fichier que rend une vue ; avec `as image`,
/// l'affiche dans la page (`<img src>`), pour les seuls types d'image ; avec
/// `as csv`, sert les lignes d'une vue de liste en CSV.
#[derive(Clone, Debug, PartialEq)]
pub struct DownloadDecl {
    pub path: String,
    pub span: Span,
    pub params: Vec<Param>,
    pub view: Ident,
    pub args: Vec<(Ident, Expr)>,
    /// `from a(...) or b(...)` : les vues suivantes, chacune avec ses
    /// arguments. La première dont la règle admet l'appelant répond
    /// (12 décembre 2026, comme `load` et `expose`).
    pub alts: Vec<(Ident, Vec<(Ident, Expr)>)>,
    /// `as image` : servie `inline`, png, jpeg, gif ou webp seulement.
    pub image: bool,
    /// `as csv` : les lignes d'une vue paginée ou à `limit`, en CSV.
    pub csv: bool,
    /// `as csv local` (issue #8) : le séparateur et la forme des nombres de
    /// la langue de la requête (`;` et virgule décimale en français). Sans
    /// `local`, la forme RFC 4180, lisible par une machine.
    pub csv_local: bool,
    /// `as csv plain` (issue #38) : sans la marque d'ordre des octets, pour
    /// un programme qui lit l'en-tête tel quel.
    pub csv_plain: bool,
    /// `as json` (issue #38) : `{"rows": [...]}`, chaque ligne écrite comme
    /// par l'API.
    pub json: bool,
    /// `max n` après `as csv` ou `as json` (issue #38) : les n premières
    /// lignes dans l'ordre de la vue, le fichier complet ; sans `max`, au-delà
    /// de `[server] max_export_rows`, la réponse est interrompue.
    pub max_rows: Option<(u64, Span)>,
    /// `through f` : le résultat de la vue, en JSON, passe par la fonction
    /// d'extension `f`, qui rend le fichier servi (11 décembre 2026).
    pub through: Option<Ident>,
    /// `through f type "text/csv"` (issue #7) : le type servi du fichier
    /// que rend la fonction, avec sa position ; sans lui, le type reconnu
    /// au contenu.
    pub through_type: Option<(String, Span)>,
}

/// Méthode HTTP d'une route `expose`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Delete,
    /// Issue #11 (24 décembre 2026) : modification partielle.
    Patch,
}

impl Method {
    pub const ALL: [Method; 5] = [Method::Get, Method::Post, Method::Put, Method::Delete, Method::Patch];

    /// Le mot de la source.
    pub fn word(self) -> &'static str {
        match self {
            Method::Get => "get",
            Method::Post => "post",
            Method::Put => "put",
            Method::Delete => "delete",
            Method::Patch => "patch",
        }
    }
}

/// `test "<nom>" [seed "<dossier>"] as begin <étape>; ... end;` (issue #15,
/// 29 décembre 2026) : un essai de l'application, joué par `lingot test` sur
/// une base neuve. Le serveur l'ignore.
#[derive(Clone, Debug, PartialEq)]
pub struct TestDecl {
    pub name: String,
    pub span: Span,
    /// Dossier de fichiers CSV importés avant la première étape, relatif au
    /// dossier de l'application.
    pub seed: Option<(String, Span)>,
    pub steps: Vec<TestStep>,
}

/// Une étape d'un essai.
#[derive(Clone, Debug, PartialEq)]
pub struct TestStep {
    pub span: Span,
    /// `let <nom> = ...` : la valeur rendue par l'action, ou la première
    /// ligne de la vue.
    pub bind: Option<Ident>,
    pub kind: TestStepKind,
    pub expects: Vec<TestExpect>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TestStepKind {
    /// `as '<email>'`, `as anonymous`, `as operator`.
    As(TestCaller),
    /// `do <action>(<nom> => <valeur>, ...)`.
    Do {
        action: Ident,
        args: Vec<(Ident, TestValue)>,
    },
    /// `see <vue>(<nom> => <valeur>, ...)`.
    See { view: Ident, args: Vec<(Ident, TestValue)> },
    /// `get "<chemin>"` : `{x.champ}` y est remplacé par la valeur liée.
    Get { path: String },
    /// `at '<timestamp>'` : fige l'horloge de l'application.
    At(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum TestCaller {
    Anonymous,
    Operator,
    Email(String),
}

/// Valeur d'un argument ou d'une attente : un littéral, ou `:x.champ`.
#[derive(Clone, Debug, PartialEq)]
pub enum TestValue {
    Null,
    Bool(bool),
    Int(i64),
    Dec(i64, u8),
    Str(String),
    Ref { name: Ident, path: Vec<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum TestExpect {
    Ok(Span),
    Status(u16, Span),
    Code(String, Span),
    Rows(u64, Span),
    /// `(<champ> = <valeur>, ...)` ; un champ peut être pointé (`author.email`).
    Fields(Vec<(Vec<String>, Span, TestValue)>),
    Contains(String, Span),
    Lacks(String, Span),
}

/// `schedule <action> every interval '<n> <unité>';`
#[derive(Clone, Debug, PartialEq)]
pub struct ScheduleDecl {
    pub action: Ident,
    /// Intervalle en microsecondes, et son texte.
    pub micros: i64,
    pub text: String,
    /// Position du littéral `interval`.
    pub span: Span,
}

/// `migrate drop table t;`, `migrate drop column t.c;`,
/// `migrate rename table a to b;`, `migrate rename column t.a to b;` : ce que
/// la migration du schéma ne fait pas seule, parce que cela détruit ou
/// renomme des données.
#[derive(Clone, Debug, PartialEq)]
pub struct MigrateDecl {
    pub op: MigrateOp,
    /// Position du mot `migrate`.
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MigrateOp {
    DropTable(Ident),
    /// Table, colonne.
    DropColumn(Ident, Ident),
    /// Ancien nom, nouveau nom.
    RenameTable(Ident, Ident),
    /// Table (son nom dans la source courante), ancien nom, nouveau nom.
    RenameColumn(Ident, Ident, Ident),
}

/// `effect <nom>(<params>) as <méthode> "<url>" [query (...)] [header "N" =
/// <expr>]... [json (...)] [retry n] [then <action>(...)] [else <action>(...)];`
/// : un appel HTTP sortant, mis en file par `perform`.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub method: Method,
    /// L'URL, toujours un littéral ; le chemin peut porter des `{param}`.
    pub url: (String, Span),
    /// `query (clé => valeur, ...)`.
    pub query: Vec<EffectPair>,
    pub headers: Vec<EffectHeader>,
    /// `json (clé => valeur, ...)` et la position du mot `json`.
    pub json: Option<(Vec<EffectPair>, Span)>,
    /// `retry n` : nombre total de tentatives.
    pub retry: Option<(u64, Span)>,
    /// Issue #12 : `retry n every interval '30 seconds'`, un délai constant
    /// entre deux tentatives (microsecondes, position).
    pub retry_every: Option<(i64, Span)>,
    pub then: Option<EffectCall>,
    pub els: Option<EffectCall>,
}

/// Une paire `clé => valeur` de `query (...)` ou de `json (...)`. La clé est
/// un nom nu ou une chaîne entre guillemets doubles (`"api-version"`).
#[derive(Clone, Debug, PartialEq)]
pub struct EffectPair {
    pub key: String,
    pub span: Span,
    pub value: Expr,
}

/// `header "<Nom>" = <expression texte>`.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectHeader {
    pub name: String,
    pub span: Span,
    pub value: Expr,
}

/// `then <action>(<param> => <valeur>, ...)` ou `else ...`.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectCall {
    pub action: Ident,
    pub args: Vec<(Ident, Expr)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Select {
    pub items: Vec<SelectItem>,
    /// Première source. Pour une source intégrée, `from.table` porte son
    /// nom (`generate_series` ou `json_each`) et `series` ses arguments.
    pub from: TableRef,
    /// `from generate_series(a, b[, pas]) g` ou `from json_each(j, p) e` :
    /// les arguments de la source intégrée.
    pub series: Option<Vec<Expr>>,
    pub joins: Vec<Join>,
    pub where_: Option<Expr>,
    pub group_by: Vec<Expr>,
    pub order_by: Vec<OrderItem>,
    pub limit: Option<(u64, Span)>,
    /// `array(select ... limit <expr> max n offset <expr>)` (26 décembre
    /// 2026, #39) : la taille calculée, bornée par `limit` (le `max`), et
    /// les lignes sautées. Dans un `array(...)` seulement.
    pub limit_by: Option<Expr>,
    pub offset: Option<Expr>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SelectItem {
    pub expr: Expr,
    /// `as nom`, ou la clé d'un alias pointé `as objet.clé`.
    pub alias: Option<Ident>,
    /// Alias pointé `as objet.clé` : le nom de l'objet imbriqué. `alias`
    /// porte alors la clé.
    pub object: Option<Ident>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableRef {
    pub table: Ident,
    pub alias: Ident,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Join {
    pub left: bool,
    pub table: TableRef,
    pub on: Expr,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OrderItem {
    pub expr: Expr,
    pub desc: bool,
    /// `Some(true)` : `nulls first` ; `Some(false)` : `nulls last`.
    pub nulls_first: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpOp {
    pub fn symbol(self) -> &'static str {
        match self {
            CmpOp::Eq => "=",
            CmpOp::Ne => "<>",
            CmpOp::Lt => "<",
            CmpOp::Le => "<=",
            CmpOp::Gt => ">",
            CmpOp::Ge => ">=",
        }
    }
}

/// Opérateur arithmétique. `/` et `%` ne s'appliquent qu'aux `int`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArithOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

impl ArithOp {
    pub fn symbol(self) -> &'static str {
        match self {
            ArithOp::Add => "+",
            ArithOp::Sub => "-",
            ArithOp::Mul => "*",
            ArithOp::Div => "/",
            ArithOp::Mod => "%",
        }
    }

    /// Priorité : `*`, `/` et `%` lient plus fort que `+` et `-`.
    pub fn prec(self) -> u8 {
        match self {
            ArithOp::Mul | ArithOp::Div | ArithOp::Mod => 2,
            ArithOp::Add | ArithOp::Sub => 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Null,
    Bool(bool),
    Int(i64),
    /// Littéral décimal : la valeur sans la virgule et le nombre de
    /// décimales écrites (`12.50` : 1250 et 2). De 1 à 9 décimales.
    Dec(i64, u8),
    Str(String),
    Param(String),
    SessionUserId,
    /// `session.visitor` (issue #5) : l'identifiant du navigateur, texte
    /// opaque, `null` sans cookie de navigateur.
    SessionVisitor,
    /// `alias.col` ou `col`.
    Column {
        table: Option<String>,
        name: String,
    },
    /// Fonction, agrégat ou prédicat. `star` : `count(*)`.
    Call {
        name: String,
        args: Vec<Expr>,
        star: bool,
        filter: Option<Box<Expr>>,
    },
    Not(Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Cmp(CmpOp, Box<Expr>, Box<Expr>),
    /// `a + b`, `a - b`, `a * b`, `a / b`, `a % b`.
    Arith(ArithOp, Box<Expr>, Box<Expr>),
    /// `a || b` : concaténation de texte, moins prioritaire que `+` et `-`.
    Concat(Box<Expr>, Box<Expr>),
    /// `interval '<n> <unité>'` : la durée en microsecondes, et son texte.
    Interval {
        micros: i64,
        text: String,
    },
    /// `extract(<champ> from <expr>)`.
    Extract {
        field: Ident,
        expr: Box<Expr>,
    },
    /// Moins unaire devant autre chose qu'un littéral.
    Neg(Box<Expr>),
    Between(Box<Expr>, Box<Expr>, Box<Expr>),
    IsNull {
        expr: Box<Expr>,
        negated: bool,
    },
    /// `:p is [not] absent` (issue #11).
    IsAbsent {
        expr: Box<Expr>,
        negated: bool,
    },
    InList(Box<Expr>, Vec<Expr>),
    Exists {
        select: Box<Select>,
        negated: bool,
    },
    Array(Box<Select>),
    /// `case when <cond> then <expr> ... [else <expr>] end` : forme
    /// « recherchée » seulement.
    Case {
        whens: Vec<(Expr, Expr)>,
        els: Option<Box<Expr>>,
    },
    /// `(select <agrégat> from ...)` : une valeur par ligne.
    Scalar(Box<Select>),
}

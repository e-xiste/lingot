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
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    pub table: Ident,
    pub column: Ident,
    pub cascade: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: Ident,
    pub ty: Ident,
    pub default: Option<Expr>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PredicateDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub body: Expr,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub returns_one: bool,
    pub select: Select,
    pub page: Option<(u64, Span)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActionDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub body: Vec<Stmt>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stmt {
    Check {
        cond: Expr,
        code: String,
        span: Span,
    },
    Insert(Insert),
    /// `let nom = select <expr> from ... where ...` : lit une valeur.
    Let {
        name: Ident,
        select: Box<Select>,
        span: Span,
    },
    Update {
        table: Ident,
        sets: Vec<(Ident, Expr)>,
        cond: Expr,
        span: Span,
    },
    Delete {
        table: Ident,
        cond: Expr,
        span: Span,
    },
    Return {
        items: Vec<SelectItem>,
        span: Span,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Insert {
    pub table: Ident,
    pub columns: Vec<Ident>,
    pub source: InsertSource,
    pub on_conflict_nothing: bool,
    /// `let nom = insert ... returning col`
    pub let_name: Option<Ident>,
    pub returning: Option<Ident>,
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
}

#[derive(Clone, Debug, PartialEq)]
pub enum PolicyRule {
    Public,
    Authenticated,
    Expr(Expr),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageDecl {
    pub path: String,
    pub span: Span,
    pub params: Vec<Param>,
    pub authenticated: bool,
    pub loads: Vec<Load>,
    pub render: (String, Span),
    pub layout: Option<(String, Span)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Load {
    pub name: Ident,
    pub view: Ident,
    pub args: Vec<(Ident, Expr)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExposeDecl {
    pub is_view: bool,
    pub name: Ident,
    pub method_post: bool,
    pub path: String,
    pub path_span: Span,
    pub status: Option<u16>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Select {
    pub items: Vec<SelectItem>,
    pub from: TableRef,
    pub joins: Vec<Join>,
    pub where_: Option<Expr>,
    pub group_by: Vec<Expr>,
    pub order_by: Vec<OrderItem>,
    pub limit: Option<(u64, Span)>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SelectItem {
    pub expr: Expr,
    pub alias: Option<Ident>,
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
    Str(String),
    Param(String),
    SessionUserId,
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
    InList(Box<Expr>, Vec<Expr>),
    Exists {
        select: Box<Select>,
        negated: bool,
    },
    Array(Box<Select>),
    /// `(select <agrégat> from ...)` : une valeur par ligne.
    Scalar(Box<Select>),
}

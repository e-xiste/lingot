//! Rapports pour l'humain et pour l'agent : `lingot access` (règle et tables
//! de chaque vue et action) et `lingot explain` (plan, index, lignes lues).

use crate::compile::{expr_tables, query_tables};
use crate::ir::*;
use lingot_syntax::ast::{Expr, ExprKind, Select};
use lingot_syntax::diag::json_str;
use std::collections::BTreeSet;

/// Réécrit une expression source sur une ligne.
pub fn fmt_expr(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Null => "null".into(),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Int(n) => n.to_string(),
        ExprKind::Str(s) => format!("'{}'", s.replace('\'', "''")),
        ExprKind::Param(p) => format!(":{p}"),
        ExprKind::SessionUserId => "session.user_id".into(),
        ExprKind::Column { table: Some(t), name } => format!("{t}.{name}"),
        ExprKind::Column { table: None, name } => name.clone(),
        ExprKind::Call {
            name,
            args,
            star,
            filter,
        } => {
            let a = if *star {
                "*".to_string()
            } else {
                args.iter().map(fmt_expr).collect::<Vec<_>>().join(", ")
            };
            match filter {
                Some(f) => format!("{name}({a}) filter (where {})", fmt_expr(f)),
                None => format!("{name}({a})"),
            }
        }
        ExprKind::Not(a) => format!("not ({})", fmt_expr(a)),
        ExprKind::And(a, b) => format!("{} and {}", fmt_operand(a), fmt_operand(b)),
        ExprKind::Or(a, b) => format!("({} or {})", fmt_expr(a), fmt_expr(b)),
        ExprKind::Cmp(op, a, b) => format!("{} {} {}", fmt_expr(a), op.symbol(), fmt_expr(b)),
        ExprKind::Arith(op, a, b) => {
            // Parenthèses là où la source en avait besoin.
            let side = |x: &Expr, right: bool| match &x.kind {
                ExprKind::Arith(o, ..) if o.prec() < op.prec() || (right && o.prec() == op.prec()) => {
                    format!("({})", fmt_expr(x))
                }
                ExprKind::Neg(_) if right => format!("({})", fmt_expr(x)),
                ExprKind::Concat(..) => format!("({})", fmt_expr(x)),
                _ => fmt_expr(x),
            };
            format!("{} {} {}", side(a, false), op.symbol(), side(b, true))
        }
        ExprKind::Concat(a, b) => {
            // Associatif à gauche : seul l'opérande droit se parenthèse.
            let right = match &b.kind {
                ExprKind::Concat(..) => format!("({})", fmt_expr(b)),
                _ => fmt_expr(b),
            };
            format!("{} || {right}", fmt_expr(a))
        }
        ExprKind::Interval { text, .. } => format!("interval '{text}'"),
        ExprKind::Extract { field, expr } => format!("extract({} from {})", field.name, fmt_expr(expr)),
        ExprKind::Neg(a) => match &a.kind {
            ExprKind::Arith(..) | ExprKind::Neg(_) => format!("-({})", fmt_expr(a)),
            _ => format!("-{}", fmt_expr(a)),
        },
        ExprKind::Between(x, lo, hi) => format!("{} between {} and {}", fmt_expr(x), fmt_expr(lo), fmt_expr(hi)),
        ExprKind::IsNull { expr, negated } => {
            format!("{} is {}null", fmt_expr(expr), if *negated { "not " } else { "" })
        }
        ExprKind::InList(x, items) => format!(
            "{} in ({})",
            fmt_expr(x),
            items.iter().map(fmt_expr).collect::<Vec<_>>().join(", ")
        ),
        ExprKind::Exists { select, negated } => {
            format!("{}exists ({})", if *negated { "not " } else { "" }, fmt_select(select))
        }
        ExprKind::Array(select) => format!("array({})", fmt_select(select)),
        ExprKind::Case { whens, els } => {
            let mut out = String::from("case");
            for (c, v) in whens {
                out.push_str(&format!(" when {} then {}", fmt_expr(c), fmt_expr(v)));
            }
            if let Some(e) = els {
                out.push_str(&format!(" else {}", fmt_expr(e)));
            }
            out.push_str(" end");
            out
        }
        ExprKind::Scalar(select) => format!("({})", fmt_select(select)),
    }
}

fn fmt_operand(e: &Expr) -> String {
    fmt_expr(e)
}

fn fmt_select(s: &Select) -> String {
    let series = match &s.series {
        Some(args) => format!("({})", args.iter().map(fmt_expr).collect::<Vec<_>>().join(", ")),
        None => String::new(),
    };
    let mut out = format!(
        "select {} from {}{series} {}",
        s.items.iter().map(|i| fmt_expr(&i.expr)).collect::<Vec<_>>().join(", "),
        s.from.table.name,
        s.from.alias.name
    );
    for j in &s.joins {
        out.push_str(&format!(
            " {}join {} {} on {}",
            if j.left { "left " } else { "" },
            j.table.table.name,
            j.table.alias.name,
            fmt_expr(&j.on)
        ));
    }
    if let Some(w) = &s.where_ {
        out.push_str(&format!(" where {}", fmt_expr(w)));
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessEntry {
    pub name: String,
    pub kind: &'static str,
    pub policy: String,
    pub reads: Vec<String>,
    pub writes: Vec<String>,
    /// Parcours qu'aucune égalité ne borne (unités `operator` seulement) :
    /// `<table> using <index>` ou `<table> in primary key order`.
    pub scans: Vec<String>,
    /// Parcours qu'une vue déclare par `scan (...)`, sous la même forme.
    pub declared_scans: Vec<String>,
    /// Appels `auth_*` d'une action : elle crée un compte, ouvre une session
    /// ou change un mot de passe.
    pub auth: Vec<String>,
    /// Tables d'une action dont les écritures sont dispensées du contrôle
    /// E0305 par `unscoped (...)`.
    pub unscoped: Vec<String>,
    /// Routes et pages qui lient cette vue à d'autres par `or` : `get
    /// /api/bookings: all_bookings or my_bookings`.
    pub or_routes: Vec<String>,
}

/// Les `or` où figure la vue `vi` : une ligne par route `expose` et par
/// `load`, avec les vues dans l'ordre où elles sont essayées.
fn or_routes(p: &Program, vi: usize) -> Vec<String> {
    let names = |views: &[usize]| {
        views
            .iter()
            .map(|&v| p.views[v].name.as_str())
            .collect::<Vec<_>>()
            .join(" or ")
    };
    let mut out = Vec::new();
    for a in p.apis.iter().filter(|a| a.is_view && !a.alts.is_empty()) {
        let views: Vec<usize> = std::iter::once(a.target).chain(a.alts.iter().copied()).collect();
        if views.contains(&vi) {
            out.push(format!("{} {}: {}", a.method.word(), a.path, names(&views)));
        }
    }
    for page in &p.pages {
        for l in page.loads.iter().filter(|l| !l.alts.is_empty()) {
            let views: Vec<usize> = l.calls().map(|c| c.0).collect();
            if views.contains(&vi) {
                out.push(format!("page {} load {}: {}", page.path, l.name, names(&views)));
            }
        }
    }
    out
}

/// Parcours non bornés d'une requête, sous-requêtes comprises.
fn query_scans(p: &Program, q: &Query, out: &mut BTreeSet<String>) {
    let mut each = |e: &CExpr| expr_scans(p, e, out);
    q.pre.iter().chain(q.series_exprs()).for_each(&mut each);
    for s in &q.steps {
        s.on.iter().chain(&s.post).for_each(&mut each);
    }
    q.project.iter().for_each(&mut each);
    for s in q.steps.iter().filter(|s| s.unbounded) {
        let t = &p.schema.tables[s.table];
        out.insert(match &s.access {
            Access::Range { index, .. } => format!("{} using {}", t.name, p.schema.trees[t.indexes[*index].tree]),
            _ => format!("{} in primary key order", t.name),
        });
    }
}

fn expr_scans(p: &Program, e: &CExpr, out: &mut BTreeSet<String>) {
    match e {
        CExpr::Exists { query, .. } | CExpr::Array(query) | CExpr::Scalar(query) => query_scans(p, query, out),
        CExpr::Lower(a)
        | CExpr::Length(a)
        | CExpr::Unary(_, a)
        | CExpr::Not(a)
        | CExpr::IsNull(a, _)
        | CExpr::InList(a, _) => expr_scans(p, a, out),
        CExpr::Coalesce(a, b) | CExpr::Cmp(_, a, b) | CExpr::Arith(_, a, b) | CExpr::Contains(a, b) => {
            expr_scans(p, a, out);
            expr_scans(p, b, out);
        }
        CExpr::And(v) | CExpr::Or(v) | CExpr::Concat(v) => v.iter().for_each(|x| expr_scans(p, x, out)),
        CExpr::Case(whens, els) => {
            for (c, v) in whens {
                expr_scans(p, c, out);
                expr_scans(p, v, out);
            }
            expr_scans(p, els, out);
        }
        _ => {}
    }
}

fn names(p: &Program, set: &BTreeSet<usize>) -> Vec<String> {
    let mut v: Vec<String> = set.iter().map(|&t| p.schema.tables[t].name.clone()).collect();
    v.sort();
    v
}

fn cascade(p: &Program, table: usize, out: &mut BTreeSet<usize>) {
    for ch in &p.schema.tables[table].children {
        if ch.cascade && out.insert(ch.table) {
            cascade(p, ch.table, out);
        }
    }
}

/// Pour chaque vue et action : sa règle et les tables lues ou écrites.
pub fn access(p: &Program) -> Vec<AccessEntry> {
    let mut out = Vec::new();
    for (vi, v) in p.views.iter().enumerate() {
        let mut reads = BTreeSet::new();
        query_tables(&v.query, &mut reads);
        // Un `check` de vue lit aussi : ses tables comptent (rapport n° 10).
        for k in &v.checks {
            expr_tables(&k.cond, &mut reads);
        }
        if let Policy::Expr(e) = &v.policy {
            expr_tables(e, &mut reads);
        }
        let mut scans = BTreeSet::new();
        query_scans(p, &v.query, &mut scans);
        // Hors d'une unité `operator`, un parcours est celui que la vue déclare.
        let (scans, declared) = if v.policy == Policy::Operator {
            (scans, BTreeSet::new())
        } else {
            (BTreeSet::new(), scans)
        };
        out.push(AccessEntry {
            name: v.name.clone(),
            kind: "view",
            policy: v.policy_text.clone(),
            reads: names(p, &reads),
            writes: Vec::new(),
            scans: scans.into_iter().collect(),
            declared_scans: declared.into_iter().collect(),
            auth: Vec::new(),
            unscoped: Vec::new(),
            or_routes: or_routes(p, vi),
        });
    }
    for a in &p.actions {
        let (mut reads, mut writes) = (BTreeSet::new(), BTreeSet::new());
        let mut scans = BTreeSet::new();
        if let Policy::Expr(e) = &a.policy {
            expr_tables(e, &mut reads);
        }
        for s in &a.stmts {
            match s {
                CStmt::Check { cond, .. } => expr_scans(p, cond, &mut scans),
                CStmt::Let { expr, .. } => expr_scans(p, expr, &mut scans),
                CStmt::InsertSelect { query, .. }
                | CStmt::LetSelect { query, .. }
                | CStmt::Update { query, .. }
                | CStmt::Delete { query, .. } => query_scans(p, query, &mut scans),
                _ => {}
            }
        }
        match a.builtin {
            Some(Builtin::Signup) => {
                writes.insert(0);
            }
            Some(Builtin::Login) => {
                reads.insert(0);
            }
            _ => {}
        }
        for s in &a.stmts {
            match s {
                CStmt::Check { cond, .. } => expr_tables(cond, &mut reads),
                CStmt::InsertValues { table, values, .. } => {
                    writes.insert(*table);
                    for v in values {
                        if let InsertValue::Expr(e) = v {
                            expr_tables(e, &mut reads);
                        }
                    }
                }
                CStmt::InsertSelect { table, query, .. } => {
                    writes.insert(*table);
                    query_tables(query, &mut reads);
                }
                CStmt::LetSelect { query, .. } => query_tables(query, &mut reads),
                CStmt::Update { table, query, sets, .. } => {
                    writes.insert(*table);
                    let mut r = BTreeSet::new();
                    query_tables(query, &mut r);
                    r.remove(table);
                    reads.extend(r);
                    for (_, e) in sets {
                        expr_tables(e, &mut reads);
                    }
                }
                CStmt::Delete { table, query, .. } => {
                    writes.insert(*table);
                    cascade(p, *table, &mut writes);
                    let mut r = BTreeSet::new();
                    query_tables(query, &mut r);
                    r.remove(table);
                    reads.extend(r);
                }
                CStmt::Return { items } => items.iter().for_each(|(_, e, _)| expr_tables(e, &mut reads)),
                CStmt::Let { expr, .. } => expr_tables(expr, &mut reads),
                CStmt::LetToken { .. } => {}
                // Les comptes vivent dans `auth_user` (table 0).
                CStmt::Signup { .. } | CStmt::SetPassword { .. } => {
                    writes.insert(0);
                }
                CStmt::Login { .. } => {
                    reads.insert(0);
                }
            }
        }
        out.push(AccessEntry {
            name: a.name.clone(),
            kind: "action",
            policy: a.policy_text.clone(),
            reads: names(p, &reads),
            writes: names(p, &writes),
            scans: scans.into_iter().collect(),
            declared_scans: Vec::new(),
            auth: a.auth.names().iter().map(|n| n.to_string()).collect(),
            unscoped: a.unscoped.iter().map(|&t| p.schema.tables[t].name.clone()).collect(),
            or_routes: Vec::new(),
        });
    }
    out
}

fn json_list(items: &[String]) -> String {
    format!("[{}]", items.iter().map(|s| json_str(s)).collect::<Vec<_>>().join(","))
}

pub fn access_json(p: &Program) -> String {
    let entries: Vec<String> = access(p)
        .iter()
        .map(|e| {
            // `scans` n'apparaît que s'il y en a : une unité `operator`.
            let scans = if e.scans.is_empty() {
                String::new()
            } else {
                format!(",\"scans\":{}", json_list(&e.scans))
            };
            // `declared_scans` : une vue qui porte `scan (...)`.
            let scans = if e.declared_scans.is_empty() {
                scans
            } else {
                format!("{scans},\"declared_scans\":{}", json_list(&e.declared_scans))
            };
            // `auth` n'apparaît que pour une action qui appelle `auth_*`.
            let auth = if e.auth.is_empty() {
                String::new()
            } else {
                format!(",\"auth\":{}", json_list(&e.auth))
            };
            // `unscoped` n'apparaît que pour une action qui porte la dérogation.
            let unscoped = if e.unscoped.is_empty() {
                String::new()
            } else {
                format!(",\"unscoped\":{}", json_list(&e.unscoped))
            };
            // `or` n'apparaît que pour une vue liée à d'autres sur une route.
            let unscoped = if e.or_routes.is_empty() {
                unscoped
            } else {
                format!("{unscoped},\"or\":{}", json_list(&e.or_routes))
            };
            format!(
                "{{\"name\":{},\"kind\":{},\"policy\":{},\"reads\":{},\"writes\":{}{scans}{auth}{unscoped}}}",
                json_str(&e.name),
                json_str(e.kind),
                json_str(&e.policy),
                json_list(&e.reads),
                json_list(&e.writes)
            )
        })
        .collect();
    format!("[{}]", entries.join(","))
}

pub fn access_text(p: &Program) -> String {
    let mut out = String::new();
    for e in access(p) {
        out.push_str(&format!("{} {}\n  policy: {}\n", e.kind, e.name, e.policy));
        if !e.reads.is_empty() {
            out.push_str(&format!("  reads:  {}\n", e.reads.join(", ")));
        }
        if !e.writes.is_empty() {
            out.push_str(&format!("  writes: {}\n", e.writes.join(", ")));
        }
        if !e.scans.is_empty() {
            out.push_str(&format!(
                "  scans:  {} (full scan, operator only)\n",
                e.scans.join(", ")
            ));
        }
        if !e.declared_scans.is_empty() {
            out.push_str(&format!(
                "  scans:  {} (declared by `scan (...)`)\n",
                e.declared_scans.join(", ")
            ));
        }
        if !e.auth.is_empty() {
            let what: Vec<&str> = e
                .auth
                .iter()
                .map(|a| match a.as_str() {
                    "auth_signup" => "auth_signup (creates an account and opens its session)",
                    "auth_login" => "auth_login (opens a session)",
                    _ => "auth_set_password (changes a password and closes the account's sessions)",
                })
                .collect();
            out.push_str(&format!("  auth:   {}\n", what.join(", ")));
        }
        if !e.unscoped.is_empty() {
            out.push_str(&format!(
                "  unscoped: {} (writes exempt from the per-user check)\n",
                e.unscoped.join(", ")
            ));
        }
        for r in &e.or_routes {
            out.push_str(&format!(
                "  or:     {r} (the first view whose policy admits the caller answers)\n"
            ));
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Explain {
    pub plan: Vec<String>,
    pub indexes: Vec<String>,
    pub rows_read_bound: Option<u64>,
    /// Un accès n'est borné par aucune égalité : vue `operator`.
    pub full_scan: bool,
    /// Un accès n'est borné par aucune égalité, et la vue le déclare par
    /// `scan (...)`.
    pub declared_scan: bool,
}

struct Ex<'a> {
    p: &'a Program,
    /// Table de chaque emplacement.
    slots: Vec<Option<usize>>,
    lines: Vec<String>,
    indexes: BTreeSet<String>,
    /// Ce qu'on dit d'un accès sans égalité bornante.
    scan_note: &'static str,
}

fn collect_slots(q: &Query, slots: &mut Vec<Option<usize>>) {
    for s in &q.steps {
        if slots.len() <= s.slot {
            slots.resize(s.slot + 1, None);
        }
        slots[s.slot] = Some(s.table);
    }
    let mut visit = |e: &CExpr| collect_expr_slots(e, slots);
    q.pre.iter().chain(q.series_exprs()).for_each(&mut visit);
    for s in &q.steps {
        s.on.iter().chain(&s.post).for_each(&mut visit);
    }
    q.project.iter().for_each(&mut visit);
    for a in &q.aggs {
        a.filter.iter().for_each(&mut visit);
    }
}

/// Écrit une durée comme un littéral, dans la plus grande unité exacte.
fn fmt_interval(micros: i64) -> String {
    let units = [(86_400_000_000, "day"), (3_600_000_000, "hour"), (60_000_000, "minute")];
    let (n, unit) = units
        .iter()
        .find(|(per, _)| micros != 0 && micros % per == 0)
        .map_or((micros / 1_000_000, "second"), |(per, unit)| (micros / per, *unit));
    format!("interval '{n} {unit}{}'", if n == 1 { "" } else { "s" })
}

fn collect_expr_slots(e: &CExpr, slots: &mut Vec<Option<usize>>) {
    match e {
        CExpr::Exists { query, .. } | CExpr::Array(query) | CExpr::Scalar(query) => collect_slots(query, slots),
        CExpr::Lower(a)
        | CExpr::Length(a)
        | CExpr::Unary(_, a)
        | CExpr::Not(a)
        | CExpr::IsNull(a, _)
        | CExpr::InList(a, _) => collect_expr_slots(a, slots),
        CExpr::Coalesce(a, b) | CExpr::Cmp(_, a, b) | CExpr::Arith(_, a, b) | CExpr::Contains(a, b) => {
            collect_expr_slots(a, slots);
            collect_expr_slots(b, slots);
        }
        CExpr::And(v) | CExpr::Or(v) | CExpr::Concat(v) => v.iter().for_each(|x| collect_expr_slots(x, slots)),
        CExpr::Case(whens, els) => {
            for (c, v) in whens {
                collect_expr_slots(c, slots);
                collect_expr_slots(v, slots);
            }
            collect_expr_slots(els, slots);
        }
        _ => {}
    }
}

impl Ex<'_> {
    fn expr(&self, e: &CExpr, params: &[ParamDef]) -> String {
        match e {
            CExpr::Const(v) => match v {
                Value::Null => "null".into(),
                Value::Text(s) => format!("'{s}'"),
                Value::Id(n) => n.to_string(),
                Value::Int(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                Value::Enum(r) => format!("#{r}"),
                other => format!("{other:?}"),
            },
            CExpr::Param(i) => format!(":{}", params.get(*i).map(|p| p.name.as_str()).unwrap_or("?")),
            CExpr::SessionUser => "session.user_id".into(),
            CExpr::Col { slot, col } => match self.slots.get(*slot).copied().flatten() {
                Some(t) => format!(
                    "{}.{}",
                    self.p.schema.tables[t].name, self.p.schema.tables[t].cols[*col].name
                ),
                None => format!("${slot}.{col}"),
            },
            CExpr::Now => "now()".into(),
            CExpr::Today => "today()".into(),
            CExpr::SeriesValue(_) => "generate_series.value".into(),
            CExpr::Contains(a, b) => format!("contains({}, {})", self.expr(a, params), self.expr(b, params)),
            CExpr::Lower(a) => format!("lower({})", self.expr(a, params)),
            CExpr::Length(a) => format!("length({})", self.expr(a, params)),
            CExpr::Coalesce(a, b) => format!("coalesce({}, {})", self.expr(a, params), self.expr(b, params)),
            CExpr::Case(whens, els) => {
                let mut out = String::from("case");
                for (c, v) in whens {
                    out.push_str(&format!(" when {} then {}", self.expr(c, params), self.expr(v, params)));
                }
                if !matches!(**els, CExpr::Const(Value::Null)) {
                    out.push_str(&format!(" else {}", self.expr(els, params)));
                }
                out.push_str(" end");
                out
            }
            CExpr::Interval(micros) => fmt_interval(*micros),
            // Le passage d'une date à un instant ne s'écrit pas dans la source.
            CExpr::Unary(UnOp::DayLocal | UnOp::FromLocal, a) => self.expr(a, params),
            CExpr::Unary(UnOp::DateOf, a) => format!("date({})", self.expr(a, params)),
            CExpr::Unary(UnOp::Extract(part), a) => format!("extract({} from {})", part.name(), self.expr(a, params)),
            CExpr::Unary(UnOp::Upper, a) => format!("upper({})", self.expr(a, params)),
            CExpr::Unary(UnOp::Trim, a) => format!("trim({})", self.expr(a, params)),
            // La conversion en texte ne s'écrit pas dans la source ; un calcul
            // converti garde ses parenthèses.
            CExpr::Unary(UnOp::ToText(_), a) => match **a {
                CExpr::Arith(..) => format!("({})", self.expr(a, params)),
                _ => self.expr(a, params),
            },
            CExpr::Unary(UnOp::Lpad(n, c), a) => format!("lpad({}, {n}, '{c}')", self.expr(a, params)),
            CExpr::Unary(UnOp::FileName, a) => format!("file_name({})", self.expr(a, params)),
            CExpr::Unary(UnOp::FileSize, a) => format!("file_size({})", self.expr(a, params)),
            CExpr::Unary(UnOp::FileType, a) => format!("file_type({})", self.expr(a, params)),
            CExpr::Concat(v) => v.iter().map(|x| self.expr(x, params)).collect::<Vec<_>>().join(" || "),
            CExpr::Arith(op, a, b) => {
                let side = |x: &CExpr, right: bool| match x {
                    CExpr::Arith(o, ..) if o.prec() < op.prec() || (right && o.prec() == op.prec()) => {
                        format!("({})", self.expr(x, params))
                    }
                    _ => self.expr(x, params),
                };
                format!("{} {} {}", side(a, false), op.symbol(), side(b, true))
            }
            CExpr::Not(a) => format!("not ({})", self.expr(a, params)),
            CExpr::And(v) => v.iter().map(|x| self.expr(x, params)).collect::<Vec<_>>().join(" and "),
            CExpr::Or(v) => format!(
                "({})",
                v.iter().map(|x| self.expr(x, params)).collect::<Vec<_>>().join(" or ")
            ),
            CExpr::Cmp(op, a, b) => format!("{} {} {}", self.expr(a, params), op.symbol(), self.expr(b, params)),
            CExpr::IsNull(a, n) => format!("{} is {}null", self.expr(a, params), if *n { "not " } else { "" }),
            CExpr::InList(a, v) => format!("{} in ({} values)", self.expr(a, params), v.len()),
            CExpr::Exists { negated, .. } => {
                format!("{}exists(...)", if *negated { "not " } else { "" })
            }
            CExpr::Array(_) => "array(...)".into(),
            CExpr::Scalar(_) => "(select ...)".into(),
            CExpr::Agg(i) => format!("agg#{i}"),
            CExpr::GroupKey(i) => format!("group#{i}"),
        }
    }

    fn sub(&mut self, e: &CExpr, params: &[ParamDef], depth: usize) {
        match e {
            CExpr::Exists { query, negated } => {
                self.line(
                    depth,
                    format!("SemiJoin {}", if *negated { "not exists" } else { "exists" }),
                );
                self.query(query, params, depth + 1);
            }
            CExpr::Array(query) => {
                self.line(depth, "Collect array, one sub-plan per row".to_string());
                self.query(query, params, depth + 1);
            }
            CExpr::Scalar(query) => {
                self.line(depth, "Aggregate, one sub-plan per row".to_string());
                self.query(query, params, depth + 1);
            }
            CExpr::Lower(a)
            | CExpr::Length(a)
            | CExpr::Unary(_, a)
            | CExpr::Not(a)
            | CExpr::IsNull(a, _)
            | CExpr::InList(a, _) => self.sub(a, params, depth),
            CExpr::Coalesce(a, b) | CExpr::Cmp(_, a, b) | CExpr::Contains(a, b) => {
                self.sub(a, params, depth);
                self.sub(b, params, depth);
            }
            CExpr::And(v) | CExpr::Or(v) | CExpr::Concat(v) => v.iter().for_each(|x| self.sub(x, params, depth)),
            CExpr::Case(whens, els) => {
                for (c, v) in whens {
                    self.sub(c, params, depth);
                    self.sub(v, params, depth);
                }
                self.sub(els, params, depth);
            }
            _ => {}
        }
    }

    fn line(&mut self, depth: usize, s: String) {
        self.lines.push(format!("{}{}", "  ".repeat(depth), s));
    }

    fn query(&mut self, q: &Query, params: &[ParamDef], depth: usize) {
        for f in &q.pre {
            let s = self.expr(f, params);
            self.line(depth, format!("Filter (once) {s}"));
            self.sub(f, params, depth + 1);
        }
        if let Some(g) = &q.series {
            let step = match &g.step {
                Some(e) => format!(", {}", self.expr(e, params)),
                None => String::new(),
            };
            let line = format!(
                "Series generate_series({}, {}{step}), at most {SERIES_MAX_VALUES} values",
                self.expr(&g.first, params),
                self.expr(&g.last, params)
            );
            self.line(depth, line);
            for f in &g.filter {
                let txt = self.expr(f, params);
                self.line(depth + 1, format!("Filter {txt}"));
                self.sub(f, params, depth + 2);
            }
        }
        for (i, s) in q.steps.iter().enumerate() {
            let t = &self.p.schema.tables[s.table];
            // Sous une suite, toute table est lue pour chaque valeur.
            let prefix = match (i > 0 || q.series.is_some(), s.left) {
                (false, _) => "",
                (_, true) => "Lookup (left) ",
                (_, false) => "Lookup ",
            };
            // Dit en clair ce qu'une unité ordinaire n'aurait pas le droit de faire.
            let note = if s.unbounded { self.scan_note } else { "" };
            let line = match &s.access {
                Access::Point { id } => format!("{prefix}PointGet {} where id = {}", t.name, self.expr(id, params)),
                Access::Scan => format!("{prefix}FullScan {} in primary key order{note}", t.name),
                Access::Range {
                    index,
                    eq,
                    lo,
                    hi,
                    at_most_one,
                    ..
                } => {
                    let ix = &t.indexes[*index];
                    let tree = self.p.schema.trees[ix.tree].clone();
                    self.indexes.insert(tree.clone());
                    let mut conds: Vec<String> = ix
                        .cols
                        .iter()
                        .zip(eq)
                        .map(|(k, e)| format!("{} = {}", t.cols[k.col].name, self.expr(e, params)))
                        .collect();
                    if let Some(k) = ix.cols.get(eq.len()) {
                        if let Some((e, inc)) = lo {
                            conds.push(format!(
                                "{} {} {}",
                                t.cols[k.col].name,
                                if *inc { ">=" } else { ">" },
                                self.expr(e, params)
                            ));
                        }
                        if let Some((e, inc)) = hi {
                            conds.push(format!(
                                "{} {} {}",
                                t.cols[k.col].name,
                                if *inc { "<=" } else { "<" },
                                self.expr(e, params)
                            ));
                        }
                    }
                    format!(
                        "{prefix}{} {} using {tree}{}{}{}{note}",
                        if s.index_only { "IndexOnlyRange" } else { "IndexRange" },
                        t.name,
                        if conds.is_empty() { "" } else { " where " },
                        conds.join(" and "),
                        if *at_most_one { " (at most one row)" } else { "" }
                    )
                }
            };
            self.line(depth, line);
            for f in s.on.iter().chain(&s.post) {
                let txt = self.expr(f, params);
                self.line(depth + 1, format!("Filter {txt}"));
                self.sub(f, params, depth + 2);
            }
        }
        if q.grouped {
            self.line(
                depth,
                format!(
                    "Aggregate {} group column(s), {} aggregate(s)",
                    q.group_by.len(),
                    q.aggs.len()
                ),
            );
        }
        for e in &q.project {
            self.sub(e, params, depth);
        }
        if !q.sort.is_empty() {
            self.line(depth, format!("Sort in memory on {} column(s)", q.sort.len()));
        }
        match (q.page, q.limit) {
            (Some(n), _) => match q.page_max {
                Some(m) => self.line(
                    depth,
                    format!("Limit {n} per page, at most {m} (`limit`), cursor on the index key"),
                ),
                None => self.line(depth, format!("Limit {n} per page, cursor on the index key")),
            },
            (None, Some(n)) => self.line(depth, format!("Limit {n}")),
            _ => {}
        }
    }
}

/// Borne des lignes lues par une requête, quand elle est connue.
fn bound(q: &Query) -> Option<u64> {
    let single = |s: &Step| {
        matches!(
            &s.access,
            Access::Point { .. } | Access::Range { at_most_one: true, .. }
        )
    };
    let has_exists = |v: &[CExpr]| {
        v.iter().any(|e| {
            let mut t = BTreeSet::new();
            expr_tables(e, &mut t);
            !t.is_empty()
        })
    };
    if has_exists(&q.pre) || q.steps.iter().any(|s| has_exists(&s.on) || has_exists(&s.post)) {
        return None;
    }
    // Sous une suite, chaque table est lue une fois par valeur.
    if q.series.is_some() {
        return None;
    }
    let first = q.steps.first()?;
    let filtered = q.steps.iter().any(|s| !s.on.is_empty() || !s.post.is_empty());
    let driving = if single(first) {
        1
    } else if !q.grouped && q.sort.is_empty() && !filtered {
        // La plus grande page que l'appelant peut demander.
        q.page_max.or(q.page).or(q.limit)? + 1
    } else {
        return None;
    };
    if !q.steps[1..].iter().all(single) {
        return None;
    }
    let mut total = driving * q.steps.len() as u64;
    for e in &q.project {
        if let CExpr::Array(sub) | CExpr::Scalar(sub) = e {
            total += driving * bound(sub)?;
        }
    }
    Some(total)
}

/// Plan d'une vue.
pub fn explain(p: &Program, view: &str) -> Option<Explain> {
    let vi = p.view(view)?;
    let v = &p.views[vi];
    let mut slots = Vec::new();
    collect_slots(&v.query, &mut slots);
    if let Policy::Expr(e) = &v.policy {
        collect_expr_slots(e, &mut slots);
    }
    for k in &v.checks {
        collect_expr_slots(&k.cond, &mut slots);
    }
    let mut ex = Ex {
        p,
        slots,
        lines: Vec::new(),
        indexes: BTreeSet::new(),
        scan_note: if v.policy == Policy::Operator {
            " (full scan, operator only)"
        } else {
            " (declared scan)"
        },
    };
    // Une route ou une page essaie cette vue avec d'autres : le plan est
    // celui de cette branche seule.
    for r in or_routes(p, vi) {
        ex.line(
            0,
            format!("Or {r} (the first view whose policy admits the caller answers)"),
        );
    }
    match &v.policy {
        Policy::Public => ex.line(0, "Policy public".into()),
        Policy::Authenticated => ex.line(0, "Policy authenticated".into()),
        Policy::Operator => ex.line(0, "Policy operator".into()),
        Policy::Expr(e) => {
            ex.line(0, format!("Policy {}", v.policy_text));
            ex.sub(e, &v.params, 1);
        }
    }
    for k in &v.checks {
        ex.line(0, format!("Check {} else '{}' status {}", k.text, k.code, k.status));
        ex.sub(&k.cond, &v.params, 1);
    }
    ex.query(&v.query, &v.params, 0);
    Some(Explain {
        plan: ex.lines,
        indexes: ex.indexes.into_iter().collect(),
        rows_read_bound: bound(&v.query),
        full_scan: v.policy == Policy::Operator && {
            let mut scans = BTreeSet::new();
            query_scans(p, &v.query, &mut scans);
            !scans.is_empty()
        },
        declared_scan: v.declared_scan(),
    })
}

pub fn explain_json(e: &Explain) -> String {
    format!(
        "{{\"plan\":{},\"indexes\":{},\"rows_read_bound\":{}{}}}",
        json_list(&e.plan),
        json_list(&e.indexes),
        e.rows_read_bound
            .map(|n| n.to_string())
            .unwrap_or_else(|| "null".into()),
        if e.full_scan {
            ",\"full_scan\":true"
        } else if e.declared_scan {
            ",\"declared_scan\":true"
        } else {
            ""
        }
    )
}

pub fn explain_text(e: &Explain) -> String {
    let mut out = e.plan.join("\n");
    out.push_str(&format!(
        "\nindexes: {}\n",
        if e.indexes.is_empty() {
            "primary keys only".to_string()
        } else {
            e.indexes.join(", ")
        }
    ));
    out.push_str(&match e.rows_read_bound {
        Some(n) => format!("rows read at most: {n}\n"),
        None if e.full_scan => "rows read at most: the whole table (full scan, operator only)\n".to_string(),
        None if e.declared_scan => "rows read at most: the whole table (declared scan)\n".to_string(),
        None => "rows read at most: bounded by the index prefix (data dependent)\n".to_string(),
    });
    out
}

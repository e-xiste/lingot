//! Rapports pour l'humain et pour l'agent : `lingot access` (règle et tables
//! de chaque vue et action) et `lingot explain` (plan, index, lignes lues).

use crate::compile::{any_query, expr_tables, query_tables};
use crate::ir::*;
use crate::writes::{TopEq, is_session_eq, top_eqs, top_terms};
use lingot_store::OnDelete;
use lingot_syntax::ast::{Expr, ExprKind, PredicateDecl, Select};
use lingot_syntax::diag::json_str;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

/// Réécrit une expression source sur une ligne.
pub fn fmt_expr(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Null => "null".into(),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Int(n) => n.to_string(),
        ExprKind::Dec(n, k) => {
            let mut out = String::new();
            lingot_store::value::format_decimal(*n, *k, &mut out);
            out
        }
        ExprKind::Str(s) => format!("'{}'", s.replace('\'', "''")),
        ExprKind::Param(p) => format!(":{p}"),
        ExprKind::SessionUserId => "session.user_id".into(),
        ExprKind::SessionVisitor => "session.visitor".into(),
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
        ExprKind::IsAbsent { expr, negated } => {
            format!("{} is {}absent", fmt_expr(expr), if *negated { "not " } else { "" })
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
    /// Tables écrites par contrecoup d'une suppression : `docs (set null)`,
    /// `likes (cascade)`. Ces lignes ne sont bornées par aucun compte.
    pub on_delete: Vec<String>,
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
    /// Lectures de lignes d'autres comptes qu'une action fait sous sa
    /// dérogation `unscoped`, par la jointure d'un `json_each` : `secrets
    /// (body -> copies.body)` (rapport n° 61, M4).
    pub reads_others: Vec<String>,
    /// Tables qu'une action écrit par lots (`in batches`), après sa
    /// validation. Elles figurent aussi dans `writes`.
    pub batched: Vec<String>,
    /// Lignes qu'une action tire d'un document par `json_each` : `json_each
    /// over :doc at '/offers', at most 10000 rows, into offers`.
    pub ingests: Vec<String>,
    /// Appels d'une action à un module d'extension : `quote from
    /// ext/tarifs.wasm`. Du code hors de la source vérifiée.
    pub extensions: Vec<String>,
    /// Mises à jour sur conflit d'une action : `offers on conflict (owner,
    /// ref) do update set price, title`. La table figure aussi dans `writes`.
    pub upserts: Vec<String>,
    /// Routes et pages qui lient cette vue à d'autres par `or` : `get
    /// /api/bookings: all_bookings or my_bookings`.
    pub or_routes: Vec<String>,
    /// Vue : ce qui lie ses lignes à l'appelant. `None` pour une action.
    pub scope: Option<Scope>,
    /// Par où l'unité s'atteint : `page /bookings`, `api get /api/bookings`,
    /// `download ...`, `response of post ...`, `form post /_action/x`,
    /// `schedule every 1 minute`. Vide : aucune route n'y mène.
    pub routes: Vec<String>,
    /// Action : un gabarit la poste, elle a la route `POST /_action/<nom>`.
    pub form: bool,
    /// Une route `expose` mène à l'unité.
    pub api: bool,
    /// Débit déclaré dans la règle (`limit ...`).
    pub limit: Option<crate::ir::Limit>,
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
            Access::Range { index, .. } => {
                let ix = if s.counted {
                    &t.counts[*index]
                } else {
                    &t.indexes[*index]
                };
                format!("{} using {}", t.name, p.schema.trees[ix.tree])
            }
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
        | CExpr::InList(a, _)
        | CExpr::Json(_, a) => expr_scans(p, a, out),
        CExpr::Coalesce(a, b)
        | CExpr::Cmp(_, a, b)
        | CExpr::Arith(_, a, b)
        | CExpr::Round(_, a, b)
        | CExpr::Contains(a, b)
        | CExpr::ContainsAll(a, b)
        | CExpr::StartsWith(a, b)
        | CExpr::Only(a, b) => {
            expr_scans(p, a, out);
            expr_scans(p, b, out);
        }
        CExpr::And(v) | CExpr::Or(v) | CExpr::Concat(v) | CExpr::Text(_, v) | CExpr::Ext(_, v) => {
            v.iter().for_each(|x| expr_scans(p, x, out))
        }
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

/// Tables qu'une suppression dans `table` écrit par ses clés étrangères :
/// celles dont les lignes sont supprimées en cascade, et ainsi de suite, et
/// celles dont une colonne passe à `null` (`on delete set null`).
fn cascade(p: &Program, table: usize, out: &mut BTreeSet<usize>) {
    cascade_from(p, table, out, &mut BTreeSet::new());
}

/// `deleted` : tables dont des lignes sont supprimées, déjà parcourues. Une
/// table d'abord écrite par `set null` peut encore l'être par une cascade.
fn cascade_from(p: &Program, table: usize, out: &mut BTreeSet<usize>, deleted: &mut BTreeSet<usize>) {
    for ch in &p.schema.tables[table].children {
        match ch.on_delete {
            OnDelete::Restrict => {}
            // La ligne enfant reste : rien ne se propage au-delà d'elle.
            OnDelete::SetNull => {
                out.insert(ch.table);
            }
            OnDelete::Cascade => {
                out.insert(ch.table);
                if deleted.insert(ch.table) {
                    cascade_from(p, ch.table, out, deleted);
                }
            }
        }
    }
}

/// Tables atteintes par la suppression d'une ligne de `table`, avec la façon
/// dont elles le sont.
fn follows(p: &Program, table: usize) -> BTreeSet<(usize, &'static str)> {
    let mut out = BTreeSet::new();
    let (mut todo, mut deleted) = (vec![table], BTreeSet::from([table]));
    while let Some(t) = todo.pop() {
        for ch in &p.schema.tables[t].children {
            match ch.on_delete {
                OnDelete::Restrict => {}
                OnDelete::SetNull => {
                    out.insert((ch.table, "set null"));
                }
                OnDelete::Cascade => {
                    out.insert((ch.table, "cascade"));
                    if deleted.insert(ch.table) {
                        todo.push(ch.table);
                    }
                }
            }
        }
    }
    out
}

/// Vrai si l'expression source dépend de `session.user_id`, directement ou
/// par un prédicat qu'elle appelle. `depth` borne la descente : un prédicat
/// récursif est une erreur signalée ailleurs.
fn mentions_user(e: &Expr, preds: &HashMap<String, &PredicateDecl>, depth: usize) -> bool {
    let m = |x: &Expr| mentions_user(x, preds, depth);
    let sel = |s: &Select| {
        s.items.iter().any(|i| m(&i.expr))
            || s.series.iter().flatten().any(m)
            || s.joins.iter().any(|j| m(&j.on))
            || s.where_.iter().any(m)
    };
    match &e.kind {
        ExprKind::SessionUserId | ExprKind::SessionVisitor => true,
        ExprKind::Null
        | ExprKind::Bool(_)
        | ExprKind::Int(_)
        | ExprKind::Dec(..)
        | ExprKind::Str(_)
        | ExprKind::Param(_)
        | ExprKind::Column { .. }
        | ExprKind::Interval { .. } => false,
        ExprKind::Call { name, args, filter, .. } => {
            args.iter().any(m)
                || filter.as_deref().is_some_and(m)
                || (depth < 32
                    && preds
                        .get(name)
                        .is_some_and(|p| mentions_user(&p.body, preds, depth + 1)))
        }
        ExprKind::Not(a) | ExprKind::Neg(a) => m(a),
        ExprKind::Extract { expr, .. } | ExprKind::IsNull { expr, .. } | ExprKind::IsAbsent { expr, .. } => m(expr),
        ExprKind::And(a, b)
        | ExprKind::Or(a, b)
        | ExprKind::Cmp(_, a, b)
        | ExprKind::Arith(_, a, b)
        | ExprKind::Concat(a, b) => m(a) || m(b),
        ExprKind::Between(x, lo, hi) => m(x) || m(lo) || m(hi),
        ExprKind::InList(x, items) => m(x) || items.iter().any(m),
        ExprKind::Exists { select, .. } => sel(select),
        ExprKind::Array(select) | ExprKind::Scalar(select) => sel(select),
        ExprKind::Case { whens, els } => whens.iter().any(|(c, v)| m(c) || m(v)) || els.as_deref().is_some_and(m),
    }
}

/// Conditions d'une vue qui dépendent de `session.user_id` : les termes du
/// `where` et des `join ... on` (hors `left join`, qui ne retire aucune
/// ligne), réécrits sur une ligne.
pub fn user_conds(s: &Select, preds: &HashMap<String, &PredicateDecl>) -> Vec<String> {
    fn terms<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
        match &e.kind {
            ExprKind::And(a, b) => {
                terms(a, out);
                terms(b, out);
            }
            _ => out.push(e),
        }
    }
    let mut all = Vec::new();
    for j in s.joins.iter().filter(|j| !j.left) {
        terms(&j.on, &mut all);
    }
    if let Some(w) = &s.where_ {
        terms(w, &mut all);
    }
    all.into_iter()
        .filter(|e| mentions_user(e, preds, 0))
        .map(fmt_expr)
        .collect()
}

/// Ce qui, dans la requête d'une vue, lie ses lignes à l'appelant. Le
/// constat porte sur chaque table dont la vue rend des données (requête
/// principale, `array(select ...)`, sous-requête scalaire). Il ne classe
/// `user` que le cas sûr et décrit le reste : deux versions plus généreuses
/// ont chacune annoncé cloisonnées des vues qui ne l'étaient pas (rapports
/// n° 14 et n° 15 du testeur).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Scope {
    /// `user` : chaque table est bornée par sa colonne de compte (`= session
    /// .user_id`), ou est l'enfant direct d'une table bornée ;
    /// `references` : de plus, des lignes sont lues par la référence d'une
    /// ligne bornée (son parent, que celui qui écrit la ligne choisit) ;
    /// `partial` : une table rendue n'est ni l'un ni l'autre ;
    /// `conditional` : `session.user_id` figure dans les conditions sans
    /// borner aucune table ; `none` : la requête n'en dépend pas.
    pub kind: &'static str,
    /// Les égalités sur une colonne de compte : `bookings.client_id =
    /// session.user_id`.
    pub by: Vec<String>,
    /// Tables enfants d'une table bornée (leur clé étrangère désigne une
    /// ligne bornée).
    pub children: Vec<String>,
    /// Tables lues par la référence d'une ligne bornée : non bornées.
    pub references: Vec<String>,
    /// Tables qui portent un compte, lues par la référence d'une ligne
    /// bornée : les lignes d'un autre compte sont à portée.
    pub owned_refs: Vec<String>,
    /// Tables dont les lignes rendues ne sont bornées par rien de cela.
    pub free: Vec<String>,
    /// Tables lues par un `exists` d'une condition : ce que la présence ou
    /// l'absence d'une ligne peut révéler.
    pub filters: Vec<String>,
    /// Égalités d'une clé avec un paramètre : `bookings.id = :id`.
    pub chosen: Vec<String>,
    /// Parmi ces paramètres, ceux que la règle de la vue ne lit pas.
    pub unruled: Vec<String>,
    /// Tables atteintes par une valeur (rapport n° 70, A-M4) : aucune
    /// égalité ne les lie par une clé (`id`, `references`), un paramètre ou
    /// le compte ; toute ligne qui porte la valeur est lue, de qui qu'elle
    /// soit. `interventions.client_name = workshops.name`.
    pub by_value: Vec<String>,
    /// Texte source des conditions qui dépendent de `session.user_id`.
    pub conds: Vec<String>,
    /// Vue `authenticated` seulement : les paramètres identifiants qui
    /// choisissent un conteneur sans que rien ne le lie à l'appelant
    /// (`guessable`, voir `Guessable`).
    pub guessable: Vec<Guessable>,
}

/// Un paramètre identifiant d'une vue `authenticated` : tout compte connecté
/// lit les lignes du conteneur dont il devine l'identifiant.
///
/// Est identifiant un paramètre `:p` comparé par égalité (terme de premier
/// niveau du `where`, d'un `join ... on`, ou d'un accès par index, recherche
/// bornée par `matches` comprise) à la colonne `id` d'une table ou à une
/// colonne `references`, dans une requête dont la vue rend des données
/// (requête, `array(select ...)`, sous-requête scalaire). Il n'est pas
/// signalé si la ligne comparée est bornée par `session.user_id` (égalité sur
/// sa colonne de compte, ou enfant direct d'une ligne bornée) : la vue ne
/// rend alors que des lignes de l'appelant. Sous `public`, `operator` ou une
/// règle qui lit le paramètre, rien n'est signalé ici (une règle qui ne le
/// lit pas relève de `unruled`). Un historique n'est jamais en cause : E0224
/// exige déjà que la règle contrôle `h.row_id = :p`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guessable {
    /// Nom du paramètre, sans `:`.
    pub param: String,
    /// Colonne comparée : `notes.notebook_id`.
    pub column: String,
    /// Table dont le paramètre désigne une ligne : la table de la colonne
    /// pour `id`, la table référencée sinon.
    pub designates: String,
    /// Correction proposée : une règle qui contrôle le paramètre, ou
    /// `public` si le contenu est public par lien.
    pub fix: String,
}

/// La règle d'exemple qui contrôle `:p` pour une ligne de `d` : par sa
/// colonne de compte, par une table de membres (une table qui porte un
/// compte et désigne `d`), ou par l'égalité avec l'appelant pour `auth_user`.
/// `None` : `d` n'a ni colonne de compte ni table de membres (un catalogue,
/// le plus souvent).
fn controlling_rule(p: &Program, d: usize, param: &str) -> Option<String> {
    let schema = &p.schema;
    let dn = &schema.tables[d].name;
    if d == lingot_store::schema::TABLE_AUTH_USER {
        return Some(format!(":{param} = session.user_id"));
    }
    if let Some(owner) = crate::writes::owner_col(schema, d) {
        return Some(format!(
            "exists (select 1 from {dn} x where x.id = :{param} and x.{owner} = session.user_id)"
        ));
    }
    // Une table de membres : une colonne vers `d`, une colonne de compte, et
    // une contrainte `unique` sur ces deux colonnes exactement (un compte
    // est membre une fois). Une réservation (`bookings.service_id`,
    // `bookings.client_id`) n'en est pas une.
    let members = schema.tables.iter().enumerate().find_map(|(ti, t)| {
        if ti == d || ti == lingot_store::schema::TABLE_AUTH_USER {
            return None;
        }
        let account = t
            .cols
            .iter()
            .position(|c| c.references.map(|r| r.0) == Some(lingot_store::schema::TABLE_AUTH_USER))?;
        let link = t
            .cols
            .iter()
            .skip(1)
            .position(|c| c.references.map(|r| r.0) == Some(d))?
            + 1;
        let pair = t
            .indexes
            .iter()
            .any(|ix| ix.unique && ix.cols.len() == 2 && ix.cols.iter().all(|k| k.col == account || k.col == link));
        pair.then(|| {
            (
                t.name.as_str(),
                t.cols[link].name.as_str(),
                t.cols[account].name.as_str(),
            )
        })
    });
    members.map(|(m, link, account)| {
        format!("exists (select 1 from {m} m where m.{link} = :{param} and m.{account} = session.user_id)")
    })
}

/// Les requêtes dont une vue rend des données : la requête et, récursivement,
/// ses `array(select ...)` et sous-requêtes scalaires. Un `exists` filtre et
/// ne rend rien : ses tables n'y figurent pas, sauf imbriqué dans une
/// projection (constat plus sévère, jamais plus rassurant).
fn data_queries<'a>(q: &'a Query, out: &mut Vec<&'a Query>) {
    out.push(q);
    let mut nested: Vec<&'a Query> = Vec::new();
    let exprs = q
        .project
        .iter()
        .chain(&q.group_by)
        .chain(q.aggs.iter().flat_map(|a| a.arg.iter().chain(&a.filter)))
        .chain(q.sort.iter().map(|k| &k.expr));
    for e in exprs {
        crate::compile::visit_expr_ref(e, &mut |x| {
            if let CExpr::Array(sub) | CExpr::Scalar(sub) = x {
                nested.push(sub);
            }
        });
    }
    for sub in nested {
        if !out.iter().any(|seen| std::ptr::eq(*seen, sub)) {
            data_queries(sub, out);
        }
    }
}

fn push_once(v: &mut Vec<String>, s: String) {
    if !v.contains(&s) {
        v.push(s);
    }
}

/// Les comparaisons d'une colonne `id` ou `references` à une expression qui
/// lit un paramètre, quel que soit l'opérateur et où qu'elles soient dans
/// les conditions et les accès de `q` et de ses sous-requêtes : (emplacement,
/// table, colonne, paramètre). Dans une sous-requête, une comparaison n'est
/// pas relevée si **son propre emplacement** est lié à l'appelant : une
/// égalité de premier niveau `compte = session.user_id` sur cet
/// emplacement, une égalité de premier niveau qui en fait l'enfant direct
/// d'un emplacement lié (`enfant.fk = parent.id`, rapport n° 40 : deux
/// sœurs qui désignent un même parent ne se lient pas), ou un lien fait
/// par une requête englobante ou par `view_scope` (`bound`). Une égalité de
/// session qui lie une autre ligne ne couvre rien (rapport n° 39 ; le
/// rapport n° 38 sautait toute la sous-requête).
fn param_reads(
    p: &Program,
    q: &Query,
    outer: &[(usize, usize)],
    bound: &[usize],
    out: &RefCell<Vec<(usize, usize, usize, usize)>>,
) {
    let mut tables: Vec<(usize, usize)> = outer.to_vec();
    tables.extend(q.steps.iter().map(|s| (s.slot, s.table)));
    let mut bound: Vec<usize> = bound.to_vec();
    if !outer.is_empty() {
        let eqs = top_eqs(q);
        for e in &eqs {
            if is_session_eq(&p.schema, e) && !bound.contains(&e.slot) {
                bound.push(e.slot);
            }
        }
        let table_of = |slot: usize| tables.iter().rev().find(|x| x.0 == slot).map(|x| x.1);
        loop {
            let mut grew = false;
            for e in &eqs {
                let CExpr::Col { slot: s2, col: c2 } = *e.rhs else {
                    continue;
                };
                let Some(t2) = table_of(s2) else { continue };
                // Rapport n° 40 : seul l'enfant direct d'une ligne liée l'est
                // (`enfant.fk = parent.id`, `fk references` la table du
                // parent). Deux colonnes qui désignent une même troisième
                // ligne (`x.product_id = o.product_id`) ne lient pas deux
                // lignes sœurs.
                let points = |ct: usize, fk: usize, pt: usize, pc: usize| {
                    pc == 0
                        && fk != 0
                        && p.schema.tables[ct].cols.get(fk).and_then(|c| c.references).map(|r| r.0) == Some(pt)
                };
                for (child, parent) in [
                    ((e.slot, e.table, e.col), (s2, t2, c2)),
                    ((s2, t2, c2), (e.slot, e.table, e.col)),
                ] {
                    if points(child.1, child.2, parent.1, parent.2)
                        && bound.contains(&parent.0)
                        && !bound.contains(&child.0)
                    {
                        bound.push(child.0);
                        grew = true;
                    }
                }
            }
            if !grew {
                break;
            }
        }
    }
    let record = |slot: usize, col: usize, rhs: &CExpr| {
        let Some(t) = tables.iter().rev().find(|x| x.0 == slot).map(|x| x.1) else {
            return;
        };
        if bound.contains(&slot)
            || !(col == 0 || p.schema.tables[t].cols.get(col).is_some_and(|c| c.references.is_some()))
        {
            return;
        }
        fn params(e: &CExpr, out: &RefCell<Vec<usize>>) -> bool {
            if let CExpr::Param(i) = e {
                out.borrow_mut().push(*i);
            }
            crate::compile::any_child(e, &|x| params(x, out), &|_| false)
        }
        let ps = RefCell::new(Vec::new());
        params(rhs, &ps);
        for i in ps.into_inner() {
            let x = (slot, t, col, i);
            if !out.borrow().contains(&x) {
                out.borrow_mut().push(x);
            }
        }
    };
    let sub = |query: &Query| {
        param_reads(p, query, &tables, &bound, out);
        false
    };
    fn walk(e: &CExpr, record: &dyn Fn(usize, usize, &CExpr), sub: &dyn Fn(&Query) -> bool) -> bool {
        if let CExpr::Cmp(_, a, b) = e {
            for (x, y) in [(a, b), (b, a)] {
                if let CExpr::Col { slot, col } = **x {
                    record(slot, col, y);
                }
            }
        }
        crate::compile::any_child(e, &|x| walk(x, record, sub), sub)
    }
    for s in &q.steps {
        match &s.access {
            Access::Point { id } => record(s.slot, 0, id),
            Access::Scan => {}
            Access::Range {
                index,
                eq,
                eq_cols,
                lo,
                hi,
                prefix,
                ..
            } => {
                for (rhs, col) in eq.iter().zip(eq_cols) {
                    record(s.slot, *col, rhs);
                }
                let next = p.schema.tables[s.table]
                    .indexes
                    .get(*index)
                    .and_then(|ix| ix.cols.get(eq.len()))
                    .map(|k| k.col);
                if let Some(col) = next {
                    for b in [lo.as_ref().map(|b| &b.0), hi.as_ref().map(|b| &b.0), prefix.as_ref()]
                        .into_iter()
                        .flatten()
                    {
                        record(s.slot, col, b);
                    }
                }
            }
            Access::Search { eq, eq_cols, .. } => {
                for (rhs, col) in eq.iter().zip(eq_cols) {
                    record(s.slot, *col, rhs);
                }
            }
        }
    }
    crate::compile::each_query_cond(q, &|e| walk(e, &record, &sub));
}

fn view_scope(p: &Program, v: &View) -> Scope {
    let mut queries = Vec::new();
    data_queries(&v.query, &mut queries);
    let name = |table: usize, col: usize| {
        let t = &p.schema.tables[table];
        format!("{}.{}", t.name, t.cols[col].name)
    };
    let mut scope = Scope {
        conds: v.user_conds.clone(),
        ..Scope::default()
    };
    let mut table_of: HashMap<usize, usize> = HashMap::new();
    for s in queries.iter().flat_map(|q| &q.steps) {
        table_of.insert(s.slot, s.table);
    }
    let ruled = crate::compile::policy_params(&v.policy);
    let auth = p.schema.tables.iter().position(|t| t.name == "auth_user");
    // Colonne qui porte un compte : la clé de `auth_user`, une clé étrangère
    // vers elle, ou une colonne remplie par défaut avec `session.user_id`.
    let account_col = |table: usize, col: usize| {
        let c = &p.schema.tables[table].cols[col];
        (Some(table) == auth && col == 0)
            || (c.references.is_some() && c.references.map(|r| r.0) == auth)
            || (col != 0 && c.default == lingot_store::DefaultKind::SessionUser)
    };
    let own_account = |table: usize| (0..p.schema.tables[table].cols.len()).find(|c| account_col(table, *c));
    let mut bound: Vec<usize> = Vec::new();
    // Par quelle colonne de compte chaque emplacement est borné.
    let mut bound_by: HashMap<usize, usize> = HashMap::new();
    // (emplacement, colonne, autre emplacement, autre colonne, la condition
    // peut-elle qualifier l'autre côté ?)
    let mut links: Vec<(usize, usize, usize, usize, bool)> = Vec::new();
    // Égalités d'une clé avec un paramètre que la règle ne lit pas :
    // (emplacement, table, colonne, paramètre).
    let mut picked: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut eq = |scope: &mut Scope, e: &TopEq, both: bool| match e.rhs {
        // Seule une colonne de compte borne : `category_id = session.user_id`
        // compare deux nombres sans rapport.
        CExpr::SessionUser => {
            if is_session_eq(&p.schema, e) {
                push_once(&mut scope.by, format!("{} = session.user_id", name(e.table, e.col)));
                if !bound.contains(&e.slot) {
                    bound.push(e.slot);
                    bound_by.insert(e.slot, e.col);
                }
            }
        }
        CExpr::Param(i) => {
            let key = e.col == 0 || p.schema.tables[e.table].cols[e.col].references.is_some();
            if let Some(def) = v.params.get(*i).filter(|_| key) {
                push_once(&mut scope.chosen, format!("{} = :{}", name(e.table, e.col), def.name));
                if !ruled.contains(i) {
                    push_once(&mut scope.unruled, def.name.clone());
                    if !picked.contains(&(e.slot, e.table, e.col, *i)) {
                        picked.push((e.slot, e.table, e.col, *i));
                    }
                }
            }
        }
        CExpr::Col { slot, col } => links.push((e.slot, e.col, *slot, *col, both)),
        _ => {}
    };
    for q in &queries {
        for e in top_eqs(q) {
            eq(&mut scope, &e, true);
        }
        // Un `left join` ne retire aucune ligne des autres tables : son
        // accès ne qualifie que lui.
        for s in q.steps.iter().filter(|s| s.left) {
            let one = |col: usize, rhs| TopEq {
                slot: s.slot,
                table: s.table,
                col,
                rhs,
            };
            match &s.access {
                Access::Point { id } => eq(&mut scope, &one(0, id), false),
                Access::Range { eq: eqs, eq_cols, .. } | Access::Search { eq: eqs, eq_cols, .. } => {
                    for (rhs, col) in eqs.iter().zip(eq_cols) {
                        eq(&mut scope, &one(*col, rhs), false);
                    }
                }
                Access::Scan => {}
            }
        }
        // Ce qu'un `exists` lit sans regarder l'appelant : la présence
        // d'une ligne d'autrui se devine.
        for term in top_terms(q) {
            if crate::compile::any_expr(term, &|x| matches!(x, CExpr::Exists { .. }))
                && !crate::compile::any_expr(term, &|x| *x == CExpr::SessionUser)
            {
                let mut tables = BTreeSet::new();
                expr_tables(term, &mut tables);
                for t in tables {
                    push_once(&mut scope.filters, p.schema.tables[t].name.clone());
                }
            }
        }
    }
    // Rapport n° 70, A-M4 : une table que rien ne lie par une clé. La
    // requête et ses sous-requêtes se jugent de même : une jointure ou un
    // `array(...)` par une valeur lit hors de ce que la ligne extérieure
    // cloisonne.
    for q in &queries {
        let tops = top_eqs(q);
        for s in q.steps.iter().filter(|s| !s.unbounded) {
            let mut eqs: Vec<(usize, &CExpr)> = tops
                .iter()
                .filter(|e| e.slot == s.slot)
                .map(|e| (e.col, e.rhs))
                .collect();
            match &s.access {
                Access::Point { id } => eqs.push((0, id)),
                Access::Range { eq, eq_cols, .. } | Access::Search { eq, eq_cols, .. } => {
                    eqs.extend(eq_cols.iter().copied().zip(eq.iter()));
                }
                Access::Scan => {}
            }
            let mut terms = Vec::new();
            s.on.iter().for_each(|e| crate::writes::conj(e, &mut terms));
            for t in terms {
                if let CExpr::Cmp(CmpOp::Eq, a, b) = t {
                    for (x, y) in [(a, b), (b, a)] {
                        if let CExpr::Col { slot, col } = **x
                            && slot == s.slot
                        {
                            eqs.push((col, y));
                        }
                    }
                }
            }
            let series = |e: &CExpr| crate::compile::any_expr(e, &|x| matches!(x, CExpr::SeriesValue(_)));
            let is_key = |t: usize, c: usize| c == 0 || p.schema.tables[t].cols[c].references.is_some();
            let keyed = |col: usize, rhs: &CExpr| match rhs {
                CExpr::Col { slot, col: c2 } => {
                    is_key(s.table, col) && table_of.get(slot).is_some_and(|t2| is_key(*t2, *c2))
                }
                // Un paramètre, le compte, un élément de `json_each` : dits
                // ailleurs (`chosen`, `by`, E0223). Un littéral ne lie rien.
                // La valeur d'une suite ne lie rien non plus : `x.day =
                // :d - g.value` lit ce jour pour tous les conteneurs.
                e => {
                    !series(e)
                        && crate::compile::any_expr(e, &|x| {
                            matches!(
                                x,
                                CExpr::Param(_) | CExpr::SessionUser | CExpr::EachValue(_) | CExpr::EachIndex(_)
                            )
                        })
                }
            };
            if eqs.iter().any(|(c, r)| keyed(*c, r)) {
                continue;
            }
            let other = eqs.iter().find_map(|(c, r)| {
                if series(r) {
                    return Some(format!("{} = a value of generate_series", name(s.table, *c)));
                }
                let mut slots = Vec::new();
                crate::compile::slots_of(r, &mut slots);
                slots.retain(|x| *x != s.slot && table_of.contains_key(x));
                let with = match r {
                    CExpr::Col { slot, col } => name(*table_of.get(slot)?, *col),
                    _ => format!(
                        "a value computed from {}",
                        p.schema.tables[*table_of.get(slots.first()?)?].name
                    ),
                };
                Some(format!("{} = {with}", name(s.table, *c)))
            });
            if let Some(o) = other {
                push_once(&mut scope.by_value, o);
            }
        }
    }
    // `fk` de l'emplacement `child` désigne-t-elle la clé de `parent` ?
    let points = |child: usize, fk: usize, parent: usize, pcol: usize| {
        pcol == 0
            && fk != 0
            && match (table_of.get(&child), table_of.get(&parent)) {
                (Some(ct), Some(pt)) => p.schema.tables[*ct].cols[fk].references.map(|r| r.0) == Some(*pt),
                _ => false,
            }
    };
    // Comment un emplacement a été borné sans égalité directe : la colonne
    // qui le relie.
    let mut via: HashMap<usize, usize> = HashMap::new();
    // Enfants qui portent leur propre compte : le parent ne les borne pas.
    let mut own: HashMap<usize, usize> = HashMap::new();
    loop {
        let before = bound.len();
        for &(a, acol, b, bcol, both) in &links {
            for (x, xcol, y, ycol) in
                [(a, acol, b, bcol), (b, bcol, a, acol)]
                    .into_iter()
                    .take(if both { 2 } else { 1 })
            {
                if bound.contains(&x) || !bound.contains(&y) {
                    continue;
                }
                let (Some(&xt), Some(&yt)) = (table_of.get(&x), table_of.get(&y)) else {
                    continue;
                };
                // Deux colonnes de compte égales, dont celle qui borne `y`.
                let same_account = account_col(xt, xcol) && account_col(yt, ycol) && bound_by.get(&y) == Some(&ycol);
                // Enfant direct : sa clé étrangère désigne la ligne bornée.
                // Il n'est borné par elle que s'il ne porte pas de compte.
                let child = points(x, xcol, y, ycol);
                if same_account {
                    bound.push(x);
                    bound_by.insert(x, xcol);
                    via.insert(x, xcol);
                } else if child {
                    match own_account(xt) {
                        None => {
                            bound.push(x);
                            via.insert(x, xcol);
                        }
                        Some(c) => {
                            own.insert(x, c);
                        }
                    }
                }
            }
        }
        if bound.len() == before {
            break;
        }
    }
    // Monter vers le parent d'une ligne bornée : noté à part, avec la
    // colonne suivie, et l'on n'en repart pas.
    let mut referenced: HashMap<usize, String> = HashMap::new();
    for &(a, acol, b, bcol, both) in &links {
        for (x, xcol, y, ycol) in [(a, acol, b, bcol), (b, bcol, a, acol)]
            .into_iter()
            .take(if both { 2 } else { 1 })
        {
            // `x` est le parent que désigne `y.ycol`.
            if points(y, ycol, x, xcol) && bound.contains(&y) && !bound.contains(&x) {
                referenced.entry(x).or_insert_with(|| name(table_of[&y], ycol));
            }
        }
    }
    let direct: Vec<usize> = bound.iter().copied().filter(|s| !via.contains_key(s)).collect();
    for s in queries.iter().flat_map(|q| &q.steps) {
        let t = &p.schema.tables[s.table];
        if direct.contains(&s.slot) {
            continue;
        }
        if let Some(col) = via.get(&s.slot) {
            push_once(&mut scope.children, format!("{} (by {})", t.name, t.cols[*col].name));
        } else if let Some(by) = referenced.get(&s.slot) {
            // Une table qui porte un compte, lue par référence : les lignes
            // d'un autre compte sont à portée.
            match own_account(s.table) {
                Some(c) => push_once(
                    &mut scope.owned_refs,
                    format!("{} (by {by}; has its own {})", t.name, t.cols[c].name),
                ),
                None => push_once(&mut scope.references, format!("{} (by {by})", t.name)),
            }
        } else if let Some(c) = own.get(&s.slot) {
            push_once(
                &mut scope.free,
                format!("{} (child rows carry their own {})", t.name, t.cols[*c].name),
            );
        } else {
            push_once(&mut scope.free, t.name.clone());
        }
    }
    // Sous `authenticated`, un paramètre identifiant qui choisit une ligne
    // que rien ne borne par l'appelant : tout compte la lit en devinant
    // l'identifiant.
    if v.policy == Policy::Authenticated {
        // Rapport n° 38 : toute comparaison d'une colonne `id` ou
        // `references` à une expression qui lit un paramètre, où qu'elle
        // soit dans les conditions et les accès (sous `or`, dans un
        // `exists`, sous `coalesce`, en borne d'intervalle), choisit aussi
        // des lignes.
        let deep = RefCell::new(Vec::new());
        for q in &queries {
            // Les emplacements que `view_scope` a liés à l'appelant le
            // restent dans les sous-requêtes (rapport n° 40).
            param_reads(p, q, &[], &bound, &deep);
        }
        for x in deep.into_inner() {
            if !ruled.contains(&x.3) && x.3 < v.params.len() && !picked.contains(&x) {
                picked.push(x);
            }
        }
        for &(slot, table, col, i) in &picked {
            if bound.contains(&slot) {
                continue;
            }
            let Some(d) = crate::writes::domain(&p.schema, table, col) else {
                continue;
            };
            let param = &v.params[i].name;
            let dn = &p.schema.tables[d].name;
            let column = name(table, col);
            if scope.guessable.iter().any(|g| g.column == column && &g.param == param) {
                continue;
            }
            let vn = &v.name;
            let public = format!(
                "if any row of `{dn}` is meant to be read by whoever has its id, even without an account, say so: `policy {vn}: public;`"
            );
            let fix = match controlling_rule(p, d, param) {
                Some(rule) => format!(
                    "if a row of `{dn}` is not for every signed-in user, control `:{param}` in the policy: `policy {vn}: {rule};` (or a predicate of yours that does, such as `can_read(:{param})`); {public}"
                ),
                None => format!(
                    "`{dn}` has no account column and no members table (a `unique` pair of a reference to `{dn}` and a reference to `auth_user`): if it is a catalogue every signed-in user may read, this is intended; if its rows belong to someone, give it an owner or members and control `:{param}` in the policy, as in `policy {vn}: exists (select 1 from {dn} x where x.id = :{param} and x.owner = session.user_id);`; {public}"
                ),
            };
            scope.guessable.push(Guessable {
                param: param.clone(),
                column,
                designates: dn.clone(),
                fix,
            });
        }
    }
    let is_user = |e: &CExpr| *e == CExpr::SessionUser;
    scope.kind = if scope.by.is_empty() {
        if !v.user_conds.is_empty()
            || any_query(&v.query, &is_user)
            || v.checks.iter().any(|k| crate::compile::any_expr(&k.cond, &is_user))
        {
            "conditional"
        } else {
            "none"
        }
    } else if !scope.free.is_empty() || !scope.owned_refs.is_empty() {
        "partial"
    } else if !scope.references.is_empty() {
        "references"
    } else {
        "user"
    };
    scope
}

/// Une cible d'une route : la vue ou l'action, et sa règle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteTarget {
    /// `view` ou `action`.
    pub kind: &'static str,
    pub name: String,
    pub policy: String,
    /// Rôle dans la route : `load <nom>` (page), `alternative` (vue suivante
    /// d'un `or`), `response` (vue d'un `returns`) ; vide pour la cible même.
    pub role: String,
}

/// Une porte de l'application : ce qu'une requête HTTP (ou le planificateur)
/// atteint, et sous quelle règle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// `get`, `post`, `put`, `delete` ; vide pour un `schedule`.
    pub method: &'static str,
    /// Chemin ; pour un `schedule`, sa période (`every 1 minute`).
    pub path: String,
    /// `page`, `form`, `expose`, `download`, `image` (`download ... as image`),
    /// `csv` (`download ... as csv`),
    /// `schedule`, `effect`, `static`, `health`.
    pub via: &'static str,
    /// Règle qui garde la route : `public` ou `authenticated` pour une page
    /// (chaque `load` garde en plus sa règle), celle de la cible sinon.
    pub policy: String,
    pub targets: Vec<RouteTarget>,
}

fn view_target(p: &Program, vi: usize, role: impl Into<String>) -> RouteTarget {
    RouteTarget {
        kind: "view",
        name: p.views[vi].name.clone(),
        policy: p.views[vi].policy_text.clone(),
        role: role.into(),
    }
}

fn action_target(p: &Program, ai: usize) -> RouteTarget {
    RouteTarget {
        kind: "action",
        name: p.actions[ai].name.clone(),
        policy: p.actions[ai].policy_text.clone(),
        role: String::new(),
    }
}

/// Période d'un `schedule` : `every 1 minute`.
fn every(micros: i64) -> String {
    let lit = fmt_interval(micros);
    format!("every {}", lit.trim_start_matches("interval '").trim_end_matches('\''))
}

/// Toutes les routes de l'application : pages, téléchargements, formulaires
/// d'action, routes `expose`, travaux planifiés, fichiers statiques.
pub fn routes(p: &Program) -> Vec<Route> {
    let mut out = Vec::new();
    for page in &p.pages {
        let mut targets = Vec::new();
        for l in &page.loads {
            for (i, c) in l.calls().enumerate() {
                let role = if i == 0 {
                    format!("load {}", l.name)
                } else {
                    "alternative".to_string()
                };
                targets.push(view_target(p, c.0, role));
            }
        }
        out.push(Route {
            method: "get",
            path: page.path.clone(),
            via: "page",
            policy: if p.page_session(page) {
                "authenticated"
            } else {
                "public"
            }
            .to_string(),
            targets,
        });
    }
    for d in &p.downloads {
        out.push(Route {
            method: "get",
            path: d.path.clone(),
            via: if d.image {
                "image"
            } else if let Some(c) = &d.csv {
                // Rapport n° 80, m6 : la forme de la langue se voit.
                if c.local { "csv local" } else { "csv" }
            } else if d.through.is_some() {
                "extension"
            } else {
                "download"
            },
            policy: p.views[d.view].policy_text.clone(),
            targets: vec![view_target(p, d.view, "")],
        });
    }
    for (ai, _) in p.form_routes().iter().enumerate().filter(|x| *x.1) {
        out.push(Route {
            method: "post",
            path: format!("/_action/{}", p.actions[ai].name),
            // Appelée par un module client seulement (10 décembre 2026).
            via: if p.posted_by_form(ai) { "form" } else { "module" },
            policy: p.actions[ai].policy_text.clone(),
            targets: vec![action_target(p, ai)],
        });
    }
    for a in &p.apis {
        let mut targets = Vec::new();
        let policy;
        if a.is_view {
            targets.push(view_target(p, a.target, ""));
            targets.extend(a.alts.iter().map(|&v| view_target(p, v, "alternative")));
            policy = if a.alts.is_empty() {
                targets[0].policy.clone()
            } else {
                let all: Vec<&str> = targets.iter().map(|t| t.policy.as_str()).collect();
                format!("first of: {}", all.join("; "))
            };
        } else {
            targets.push(action_target(p, a.target));
            policy = targets[0].policy.clone();
            if let Some(r) = &a.returns {
                targets.push(view_target(p, r.view, "response"));
            }
        }
        out.push(Route {
            method: a.method.word(),
            path: a.path.clone(),
            via: "expose",
            policy,
            targets,
        });
    }
    for s in &p.schedules {
        out.push(Route {
            method: "",
            path: every(s.every_micros),
            via: "schedule",
            policy: p.actions[s.action].policy_text.clone(),
            targets: vec![action_target(p, s.action)],
        });
    }
    // L'action `then` ou `else` d'un effet : lancée par le serveur après
    // l'appel sortant, sans utilisateur.
    for e in &p.effects {
        for (when, call) in [("then", &e.then), ("else", &e.els)] {
            if let Some(call) = call {
                out.push(Route {
                    method: "",
                    path: format!("{when} of effect {}", e.name),
                    via: "effect",
                    policy: p.actions[call.action].policy_text.clone(),
                    targets: vec![action_target(p, call.action)],
                });
            }
        }
    }
    if !p.statics.is_empty() {
        out.push(Route {
            method: "get",
            path: "/static/<file>".to_string(),
            via: "static",
            policy: "public".to_string(),
            targets: Vec::new(),
        });
    }
    out.push(Route {
        method: "get",
        path: "/_lingot/health".to_string(),
        via: "health",
        policy: "public".to_string(),
        targets: Vec::new(),
    });
    out
}

impl Route {
    /// `get /api/bookings` ; pour un `schedule`, `every 1 minute`.
    pub fn name(&self) -> String {
        if self.method.is_empty() {
            self.path.clone()
        } else {
            format!("{} {}", self.method, self.path)
        }
    }

    /// Les cibles sur une ligne : `view a [règle] or b [règle]`, `action x
    /// [règle], returns view v [règle]`, `loads me [public], b = booking [règle]`.
    fn targets_text(&self, statics: usize) -> String {
        let mut out = String::new();
        for t in &self.targets {
            let item = format!("{} [{}]", t.name, t.policy);
            let piece = match t.role.as_str() {
                "alternative" => format!(" or {item}"),
                "response" => format!(", returns view {item}"),
                "" => format!("{} {item}", t.kind),
                load => {
                    let var = load.trim_start_matches("load ");
                    let sep = if out.is_empty() { "loads " } else { ", " };
                    if var == t.name {
                        format!("{sep}{item}")
                    } else {
                        format!("{sep}{var} = {item}")
                    }
                }
            };
            out.push_str(&piece);
        }
        match self.via {
            "page" if out.is_empty() => format!("{}, no load", self.policy),
            "page" => format!("{}; {out}", self.policy),
            "static" => format!("public, {statics} file(s)"),
            "health" => "public, liveness probe".to_string(),
            _ => out,
        }
    }
}

/// Routes d'une vue ou d'une action, pour son entrée : `page /bookings (load
/// items)`, `api get /api/bookings`, `form post /_action/x`...
fn entry_routes(routes: &[Route], kind: &str, name: &str) -> Vec<String> {
    let mut out = Vec::new();
    for r in routes {
        for t in r.targets.iter().filter(|t| t.kind == kind && t.name == name) {
            let line = match (r.via, t.role.as_str()) {
                ("page", _) => format!("page {}", r.path),
                ("expose", "response") => format!("response of {}", r.name()),
                ("expose", _) => format!("api {}", r.name()),
                ("schedule", _) => format!("schedule {}", r.path),
                ("effect", _) => r.path.clone(),
                (via, _) => format!("{via} {}", r.name()),
            };
            if !out.contains(&line) {
                out.push(line);
            }
        }
    }
    out
}

/// Un réglage de `lingot.toml` qui touche la sécurité et s'écarte du défaut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    /// `[server] max_rows_read`, `[operator]`...
    pub name: &'static str,
    /// Valeur et défaut, écrits en JSON.
    pub value: String,
    pub default: String,
}

/// Les colonnes `text` dont le schéma relève la limite par `max_bytes` (13
/// décembre 2026) : (`table.colonne`, octets). Un réglage hors défaut, que
/// `lingot access` liste avec ceux de `lingot.toml`.
pub fn raised_columns(p: &Program) -> Vec<(String, usize)> {
    p.schema
        .tables
        .iter()
        .filter(|t| lingot_store::schema::history_base(&t.name).is_none())
        .flat_map(|t| {
            t.cols
                .iter()
                .filter_map(move |c| c.max_bytes.map(|n| (format!("{}.{}", t.name, c.name), n)))
        })
        .collect()
}

/// Les réglages de sécurité que l'application a changés.
pub fn settings(p: &Program) -> Vec<Setting> {
    let c = &p.config;
    let mut out = Vec::new();
    let mut num = |name: &'static str, value: u64, default: u64| {
        if value != default {
            out.push(Setting {
                name,
                value: value.to_string(),
                default: default.to_string(),
            });
        }
    };
    num("[server] max_rows_read", c.max_rows_read, DEFAULT_MAX_ROWS_READ);
    num(
        "[server] max_view_rows",
        c.max_view_rows,
        crate::ir::DEFAULT_MAX_VIEW_ROWS,
    );
    num("[server] max_exec_ms", c.max_exec_ms, crate::ir::DEFAULT_MAX_EXEC_MS);
    num(
        "[server] max_action_ms",
        c.max_action_ms,
        crate::ir::DEFAULT_MAX_ACTION_MS,
    );
    num("[server] max_export_rows", c.max_export_rows, DEFAULT_MAX_EXPORT_ROWS);
    num(
        "[server] max_exports",
        c.max_exports as u64,
        crate::ir::DEFAULT_MAX_EXPORTS as u64,
    );
    num(
        "[server] max_exports_per_client",
        c.max_exports_per_client as u64,
        crate::ir::DEFAULT_MAX_EXPORTS_PER_CLIENT as u64,
    );
    num("[server] proxies", c.proxies as u64, 0);
    // TLS natif (9 décembre 2026) : HSTS raccourci ou coupé.
    if let Some(t) = &c.tls {
        num("[server] hsts_max_age", t.hsts_max_age, crate::ir::DEFAULT_HSTS_MAX_AGE);
    }
    num(
        "[auth] login_attempts_per_minute",
        u64::from(c.login_attempts_per_minute),
        u64::from(DEFAULT_LOGIN_ATTEMPTS_PER_MINUTE),
    );
    num(
        "[auth] signups_per_minute",
        u64::from(c.signups_per_minute),
        u64::from(DEFAULT_SIGNUPS_PER_MINUTE),
    );
    num(
        "[auth] session_days",
        u64::from(c.session_days),
        u64::from(crate::ir::DEFAULT_SESSION_DAYS),
    );
    num(
        "[extensions] budgets_per_minute",
        u64::from(c.ext_budgets_per_minute),
        u64::from(crate::ir::DEFAULT_EXT_BUDGETS_PER_MINUTE),
    );
    // Bornes des fonctions d'extension relevées ou abaissées (11 décembre
    // 2026) : un relecteur voit qu'une application s'est donné plus.
    let (e, d) = (&c.ext, crate::ir::ExtBounds::default());
    num("[extensions] fuel", e.fuel, d.fuel);
    num("[extensions] transaction_fuel", e.transaction_fuel, d.transaction_fuel);
    num(
        "[extensions] memory_bytes",
        e.memory_bytes as u64,
        d.memory_bytes as u64,
    );
    num("[extensions] text_bytes", e.text_bytes as u64, d.text_bytes as u64);
    num("[extensions] json_bytes", e.json_bytes as u64, d.json_bytes as u64);
    num("[extensions] file_bytes", e.file_bytes as u64, d.file_bytes as u64);
    num("[extensions] view_fuel", e.view_fuel, d.view_fuel);
    num(
        "[extensions] caller_share_percent",
        u64::from(e.caller_share_percent),
        u64::from(d.caller_share_percent),
    );
    num(
        "[extensions] caller_waiting",
        u64::from(e.caller_waiting),
        u64::from(d.caller_waiting),
    );
    num(
        "[extensions] view_share_percent",
        u64::from(e.view_share_percent),
        u64::from(d.view_share_percent),
    );
    num(
        "[extensions] address_budgets_per_minute",
        u64::from(e.address_budgets_per_minute),
        u64::from(d.address_budgets_per_minute),
    );
    num(
        "[auth] password_min_length",
        c.password_min_length as u64,
        DEFAULT_PASSWORD_MIN_LENGTH as u64,
    );
    num(
        "[uploads] max_file_bytes",
        c.max_file_bytes as u64,
        UPLOAD_DEFAULT_BYTES as u64,
    );
    num(
        "[uploads] max_request_bytes",
        c.max_request_bytes as u64,
        REQUEST_DEFAULT_BYTES as u64,
    );
    num(
        "[uploads] max_image_input_bytes",
        c.max_image_input_bytes as u64,
        IMAGE_INPUT_DEFAULT_BYTES as u64,
    );
    // Import à coût de hachage réduit (15 décembre 2026) : un compte importé
    // garde un hachage faible jusqu'à sa première connexion.
    if c.import_reduced_cost {
        out.push(Setting {
            name: "[auth] import_password_cost",
            value: json_str("reduced: an imported password keeps a hash about 40 times cheaper to guess until the first successful login of its account"),
            default: json_str("full"),
        });
    }
    if let Some(op) = &c.operator {
        out.push(Setting {
            name: "[operator]",
            value: format!(
                "{{\"header\":{},\"token_env\":{}}}",
                json_str(&op.header),
                json_str(&op.token_env)
            ),
            default: "null".to_string(),
        });
    }
    // Fournisseurs d'identité : qui peut ouvrir une session (8 décembre
    // 2026). Le nom du secret, jamais sa valeur.
    // Hôtes tiers ouverts dans la politique de contenu (10 décembre 2026).
    if let Some(m) = &c.map {
        out.push(Setting {
            name: "[map] tiles",
            value: json_str(&m.tiles),
            default: "null".to_string(),
        });
    }
    // Un seau (refonte du stockage, 10 décembre 2026) : les fichiers se
    // lisent et s'envoient par des adresses signées, hors du serveur.
    if let Some(s3) = &c.storage.s3 {
        out.push(Setting {
            name: "[storage] bucket",
            value: json_str(&format!(
                "{}/{}, signed addresses valid {} s",
                s3.origin(),
                s3.bucket,
                c.storage.signed_url_seconds
            )),
            default: "null".to_string(),
        });
    }
    if let Some(cl) = c.client.as_ref().filter(|cl| !cl.hosts.is_empty()) {
        out.push(Setting {
            name: "[client] hosts",
            value: json_str(&cl.hosts.join(" ")),
            default: "\"\"".to_string(),
        });
    }
    if !c.oidc.is_empty() {
        let list: Vec<String> = c
            .oidc
            .iter()
            .map(|o| {
                format!(
                    "{{\"name\":{},\"issuer\":{},\"client_id\":{},\"secret_env\":{}}}",
                    json_str(&o.name),
                    json_str(&o.issuer),
                    json_str(&o.client_id),
                    json_str(&format!("{SECRET_ENV_PREFIX}{}", o.secret))
                )
            })
            .collect();
        out.push(Setting {
            name: "[oidc]",
            value: format!("[{}]", list.join(",")),
            default: "[]".to_string(),
        });
    }
    out
}

/// Tables qu'une vue lit : sa requête et ses sous-requêtes, ses `check`, sa
/// règle d'accès. Un prédicat ou une fonction appelés y sont déjà : la
/// compilation les a dépliés dans l'expression.
pub fn view_reads(v: &View) -> BTreeSet<usize> {
    let mut reads = BTreeSet::new();
    query_tables(&v.query, &mut reads);
    // Un `check` de vue lit aussi : ses tables comptent (rapport n° 10).
    for k in &v.checks {
        expr_tables(&k.cond, &mut reads);
    }
    if let Policy::Expr(e) = &v.policy {
        expr_tables(e, &mut reads);
    }
    reads
}

/// Tables dont dépend le rendu d'une page : celles que lisent les vues de
/// ses `load` (ceux du `layout` en font partie), toutes les vues d'un `or`
/// comprises, avec leurs règles d'accès, leurs `check` et leurs
/// sous-requêtes (`view_reads`, le calcul de `lingot access`).
///
/// Sert au direct : une page n'est prévenue que des écritures dans ces
/// tables. `auth_user` n'y figure que si une vue, une règle ou un prédicat la
/// lit vraiment : qu'une page dépende de l'appelant (`authenticated`,
/// `session.user_id`) ne la lie pas aux comptes des autres, sinon toute
/// inscription ferait relire toutes les pages de compte (rapport n° 24).
pub fn page_reads(p: &Program, page: &Page) -> BTreeSet<usize> {
    let mut reads = BTreeSet::new();
    for l in &page.loads {
        for (vi, ..) in l.calls() {
            reads.extend(view_reads(&p.views[vi]));
        }
    }
    reads
}

/// Pour chaque vue et action : sa règle et les tables lues ou écrites.
pub fn access(p: &Program) -> Vec<AccessEntry> {
    let all_routes = routes(p);
    let forms = p.form_routes();
    let mut out = Vec::new();
    for (vi, v) in p.views.iter().enumerate() {
        let reads = view_reads(v);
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
            policy: crate::ir::Limit::in_policy(v.limit.as_ref(), &v.policy_text),
            limit: v.limit.clone(),
            reads: names(p, &reads),
            writes: Vec::new(),
            on_delete: Vec::new(),
            scans: scans.into_iter().collect(),
            declared_scans: declared.into_iter().collect(),
            auth: Vec::new(),
            unscoped: Vec::new(),
            reads_others: Vec::new(),
            batched: Vec::new(),
            ingests: Vec::new(),
            // Appels par ligne (13 décembre 2026) : la colonne, la
            // fonction, et le nombre d'appels d'une lecture au plus.
            extensions: v
                .row_calls()
                .iter()
                .map(|(col, f)| {
                    format!(
                        "{} from ext/{} as `{col}`, once per rendered row (at most {} per read)",
                        f.name,
                        f.module_name,
                        v.rows_max()
                    )
                })
                .collect(),
            upserts: Vec::new(),
            or_routes: or_routes(p, vi),
            scope: Some(view_scope(p, v)),
            routes: entry_routes(&all_routes, "view", &v.name),
            form: false,
            api: p
                .apis
                .iter()
                .any(|a| a.is_view && (a.target == vi || a.alts.contains(&vi))),
        });
    }
    for (ai, a) in p.actions.iter().enumerate() {
        let (mut reads, mut writes) = (BTreeSet::new(), BTreeSet::new());
        let mut on_delete = BTreeSet::new();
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
                    for (ti, how) in follows(p, *table) {
                        on_delete.insert(format!("{} ({how})", p.schema.tables[ti].name));
                    }
                    let mut r = BTreeSet::new();
                    query_tables(query, &mut r);
                    r.remove(table);
                    reads.extend(r);
                }
                CStmt::Return { items } => items.iter().for_each(|(_, e, _)| expr_tables(e, &mut reads)),
                CStmt::Let { expr, .. } => expr_tables(expr, &mut reads),
                CStmt::LetToken { .. } | CStmt::LetCode { .. } => {}
                CStmt::LetExtern { args, .. } => args.iter().for_each(|e| expr_tables(e, &mut reads)),
                CStmt::Perform { args, .. } => args.iter().for_each(|e| expr_tables(e, &mut reads)),
                // Les comptes vivent dans `auth_user` (table 0).
                CStmt::Signup { .. } | CStmt::SetPassword { .. } => {
                    writes.insert(0);
                }
                CStmt::Login { .. } => {
                    reads.insert(0);
                }
                // Les jetons ne vivent dans aucune table que la source lit :
                // la ligne `auth:` dit la révocation.
                CStmt::RevokeTokens { .. } => {}
            }
        }
        out.push(AccessEntry {
            name: a.name.clone(),
            kind: "action",
            policy: crate::ir::Limit::in_policy(a.limit.as_ref(), &a.policy_text),
            limit: a.limit.clone(),
            reads: names(p, &reads),
            writes: names(p, &writes),
            on_delete: on_delete.into_iter().collect(),
            scans: scans.into_iter().collect(),
            declared_scans: Vec::new(),
            auth: a.auth.names().iter().map(|n| n.to_string()).collect(),
            unscoped: a.unscoped.iter().map(|&t| p.schema.tables[t].name.clone()).collect(),
            reads_others: reads_others(p, a),
            batched: {
                let tables: BTreeSet<usize> = a
                    .stmts
                    .iter()
                    .filter(|s| s.batch().is_some())
                    .filter_map(|s| match s {
                        CStmt::InsertSelect { table, .. }
                        | CStmt::Update { table, .. }
                        | CStmt::Delete { table, .. } => Some(*table),
                        _ => None,
                    })
                    .collect();
                names(p, &tables)
            },
            ingests: ingests(p, a),
            extensions: {
                let mut calls: Vec<String> = a
                    .stmts
                    .iter()
                    .filter_map(|s| match s {
                        CStmt::LetExtern { func, .. } => Some(format!("{} from ext/{}", func.name, func.module_name)),
                        _ => None,
                    })
                    .collect();
                calls.dedup();
                calls
            },
            upserts: upserts(p, a),
            or_routes: Vec::new(),
            scope: None,
            routes: entry_routes(&all_routes, "action", &a.name),
            form: forms[ai],
            api: p.apis.iter().any(|x| !x.is_view && x.target == ai),
        });
    }
    out
}

/// Rapport n° 61, M4. Les tables dérogées (`unscoped`) qu'une action lit par
/// la jointure d'un `json_each` : l'appelant nomme les lignes, donc celles
/// d'autres comptes. Pour chacune, les colonnes lues et la colonne où elles
/// sont écrites : `secrets (body -> copies.body)`.
fn reads_others(p: &Program, a: &Action) -> Vec<String> {
    fn cols(e: &CExpr, slot: usize, out: &std::cell::RefCell<BTreeSet<usize>>) {
        if let CExpr::Col { slot: s, col } = e
            && *s == slot
        {
            out.borrow_mut().insert(*col);
        }
        crate::compile::any_child(
            e,
            &|x| {
                cols(x, slot, out);
                false
            },
            &|_| false,
        );
    }
    let mut out: Vec<String> = Vec::new();
    for st in &a.stmts {
        let CStmt::InsertSelect {
            table,
            cols: targets,
            query,
            ..
        } = st
        else {
            continue;
        };
        if query.series.as_ref().and_then(|s| s.each.as_ref()).is_none() {
            continue;
        }
        let into = &p.schema.tables[*table];
        for step in query.steps.iter().filter(|s| a.unscoped.contains(&s.table)) {
            let from = &p.schema.tables[step.table];
            let mut flows: Vec<String> = Vec::new();
            for (i, e) in query.project.iter().enumerate() {
                let read = std::cell::RefCell::new(BTreeSet::new());
                cols(e, step.slot, &read);
                let target = targets.get(i).map_or("?", |c| into.cols[*c].name.as_str());
                for c in read.into_inner() {
                    flows.push(format!("{} -> {}.{target}", from.cols[c].name, into.name));
                }
            }
            let line = if flows.is_empty() {
                format!("{} (no column copied: the rows only decide what is written)", from.name)
            } else {
                format!("{} ({})", from.name, flows.join(", "))
            };
            if !out.contains(&line) {
                out.push(line);
            }
        }
    }
    out
}

/// Les sources `json_each` des `insert ... select` d'une action, en clair.
fn ingests(p: &Program, a: &Action) -> Vec<String> {
    let ex = Ex {
        p,
        slots: Vec::new(),
        lines: Vec::new(),
        indexes: BTreeSet::new(),
        scan_note: "",
        aliases: Vec::new(),
    };
    let names: Vec<ParamDef> = a.params.iter().chain(&a.lets).cloned().collect();
    a.stmts
        .iter()
        .filter_map(|st| match st {
            CStmt::InsertSelect { table, query, .. } => {
                let each = query.series.as_ref()?.each.as_ref()?;
                // Les tables dont un élément désigne une ligne : par
                // `json_id`, ou par les colonnes comparées à une lecture de
                // l'élément (une clé `unique`). L'alias suit le nom quand la
                // table est lue deux fois.
                let by_id = crate::writes::json_id_steps(query);
                let named: Vec<String> = query
                    .steps
                    .iter()
                    .filter_map(|s| {
                        let t = &p.schema.tables[s.table];
                        let by = if by_id.iter().any(|(slot, _)| *slot == s.slot) {
                            "json_id".to_string()
                        } else {
                            let cols = crate::ingest::element_cols(s);
                            if cols.is_empty() {
                                return None;
                            }
                            cols.iter()
                                .map(|c| t.cols[*c].name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        };
                        let twice = query.steps.iter().filter(|o| o.table == s.table).count() > 1;
                        let alias = a.aliases.iter().find(|(slot, _)| *slot == s.slot).filter(|_| twice);
                        Some(match alias {
                            Some((_, n)) => format!("{} ({n}) by {by}", t.name),
                            None => format!("{} by {by}", t.name),
                        })
                    })
                    .collect();
                let named = if named.is_empty() {
                    String::new()
                } else {
                    format!(", each element naming a row of {}", named.join(", "))
                };
                Some(format!(
                    "json_each over {} at '{}', at most {JSON_EACH_MAX_ROWS} rows, into {}{named}",
                    ex.expr(&each.doc, &names),
                    each.pointer,
                    p.schema.tables[*table].name
                ))
            }
            _ => None,
        })
        .collect()
}

/// Les mises à jour sur conflit d'une action, en clair : `offers on
/// conflict (owner, ref) do update set price, title [where ...]`.
fn upserts(p: &Program, a: &Action) -> Vec<String> {
    a.stmts
        .iter()
        .filter_map(|st| match st {
            CStmt::InsertValues {
                table, upsert: Some(u), ..
            }
            | CStmt::InsertSelect {
                table, upsert: Some(u), ..
            } => Some(upsert_text(p, *table, u)),
            _ => None,
        })
        .collect()
}

fn upsert_text(p: &Program, table: usize, u: &Upsert) -> String {
    let t = &p.schema.tables[table];
    let key: Vec<&str> = t.indexes[u.index]
        .cols
        .iter()
        .map(|k| t.cols[k.col].name.as_str())
        .collect();
    let sets: Vec<&str> = u.sets.iter().map(|(c, _)| t.cols[*c].name.as_str()).collect();
    format!(
        "{} on conflict ({}) do update set {}{}",
        t.name,
        key.join(", "),
        sets.join(", "),
        if u.cond.is_some() { " where ..." } else { "" }
    )
}

fn json_list(items: &[String]) -> String {
    format!("[{}]", items.iter().map(|s| json_str(s)).collect::<Vec<_>>().join(","))
}

/// Le rapport en JSON : un tableau. D'abord une entrée par vue et par action
/// (`kind` : `view`, `action`), puis les prédicats (`predicate`), les routes
/// (`route`) et les réglages de sécurité changés (`setting`).
pub fn access_json(p: &Program) -> String {
    let mut entries: Vec<String> = access(p)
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
            let scans = if e.on_delete.is_empty() {
                scans
            } else {
                format!("{scans},\"on_delete\":{}", json_list(&e.on_delete))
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
            // `limit` n'apparaît que pour une règle qui déclare un débit.
            let unscoped = match &e.limit {
                Some(l) => format!(
                    "{unscoped},\"limit\":{{\"count\":{},\"counts\":\"{}\",\"seconds\":{},\"by\":\"{}\"}}",
                    l.count,
                    if l.failures { "failures" } else { "calls" },
                    l.micros / 1_000_000,
                    if l.by_account { "account" } else { "address" }
                ),
                None => unscoped,
            };
            // `batches` n'apparaît que pour une action qui écrit par lots.
            let unscoped = if e.reads_others.is_empty() {
                unscoped
            } else {
                format!("{unscoped},\"reads_others\":{}", json_list(&e.reads_others))
            };
            let unscoped = if e.batched.is_empty() {
                unscoped
            } else {
                format!("{unscoped},\"batches\":{}", json_list(&e.batched))
            };
            // `ingests` n'apparaît que pour une action qui lit `json_each`.
            let unscoped = if e.ingests.is_empty() {
                unscoped
            } else {
                format!("{unscoped},\"ingests\":{}", json_list(&e.ingests))
            };
            // `extensions` n'apparaît que pour une action ou une vue qui
            // appelle un module.
            let unscoped = if e.extensions.is_empty() {
                unscoped
            } else {
                format!("{unscoped},\"extensions\":{}", json_list(&e.extensions))
            };
            // `upserts` n'apparaît que pour une action qui met à jour sur conflit.
            let unscoped = if e.upserts.is_empty() {
                unscoped
            } else {
                format!("{unscoped},\"upserts\":{}", json_list(&e.upserts))
            };
            // `or` n'apparaît que pour une vue liée à d'autres sur une route.
            let unscoped = if e.or_routes.is_empty() {
                unscoped
            } else {
                format!("{unscoped},\"or\":{}", json_list(&e.or_routes))
            };
            // `guessable` n'apparaît que pour une vue `authenticated` dont un
            // paramètre identifiant choisit un conteneur (voir `Guessable`).
            let guessable = e.scope.as_ref().map_or(&[][..], |s| &s.guessable[..]);
            let unscoped = if guessable.is_empty() {
                unscoped
            } else {
                let items: Vec<String> = guessable
                    .iter()
                    .map(|g| {
                        format!(
                            "{{\"param\":{},\"column\":{},\"designates\":{},\"fix\":{}}}",
                            json_str(&g.param),
                            json_str(&g.column),
                            json_str(&g.designates),
                            json_str(&g.fix)
                        )
                    })
                    .collect();
                format!("{unscoped},\"guessable\":[{}]", items.join(","))
            };
            // Une vue porte `scope`, une action `form` ; toutes `routes` et `api`.
            let reach = match &e.scope {
                Some(s) => format!(
                    ",\"scope\":{{\"kind\":{},\"by\":{},\"children\":{},\"references\":{},\"owned_references\":{},\"free\":{},\"filters\":{},\"chosen\":{},\"unruled\":{}{},\"where\":{}}},\"routes\":{},\"api\":{}",
                    json_str(s.kind),
                    json_list(&s.by),
                    json_list(&s.children),
                    json_list(&s.references),
                    json_list(&s.owned_refs),
                    json_list(&s.free),
                    json_list(&s.filters),
                    json_list(&s.chosen),
                    json_list(&s.unruled),
                    // Seulement quand il y a quelque chose à dire.
                    if s.by_value.is_empty() {
                        String::new()
                    } else {
                        format!(",\"by_value\":{}", json_list(&s.by_value))
                    },
                    json_list(&s.conds),
                    json_list(&e.routes),
                    e.api
                ),
                None => format!(
                    ",\"routes\":{},\"form\":{},\"api\":{}",
                    json_list(&e.routes),
                    e.form,
                    e.api
                ),
            };
            format!(
                "{{\"name\":{},\"kind\":{},\"policy\":{},\"reads\":{},\"writes\":{}{scans}{auth}{unscoped}{reach}}}",
                json_str(&e.name),
                json_str(e.kind),
                json_str(&e.policy),
                json_list(&e.reads),
                json_list(&e.writes)
            )
        })
        .collect();
    for f in &p.externs {
        entries.push(format!(
            "{{\"name\":{},\"kind\":\"extension\",\"module\":{},\"sha256\":{},\"bytes\":{},\"signature\":{},\"fuel\":{},\"transaction_fuel\":{},\"memory_bytes\":{},\"result_bytes\":{},\"callers\":{}}}",
            json_str(&f.name),
            json_str(&format!("ext/{}", f.module_name)),
            json_str(&f.module.sha256_hex()),
            f.module.size(),
            json_str(&extern_signature(p, f)),
            f.limits.fuel,
            f.tx_fuel,
            f.limits.memory_bytes,
            extern_result_bytes(f),
            json_list(&extern_callers(p, f))
        ));
    }
    for d in &p.predicates {
        entries.push(format!(
            "{{\"name\":{},\"kind\":\"predicate\",\"params\":{},\"body\":{}}}",
            json_str(&d.name),
            json_str(&d.params),
            json_str(&d.body)
        ));
    }
    for r in routes(p) {
        let targets: Vec<String> = r
            .targets
            .iter()
            .map(|t| {
                format!(
                    "{{\"kind\":{},\"name\":{},\"policy\":{}{}}}",
                    json_str(t.kind),
                    json_str(&t.name),
                    json_str(&t.policy),
                    if t.role.is_empty() {
                        String::new()
                    } else {
                        format!(",\"role\":{}", json_str(&t.role))
                    }
                )
            })
            .collect();
        entries.push(format!(
            "{{\"name\":{},\"kind\":\"route\",\"via\":{},\"method\":{},\"path\":{},\"policy\":{},\"targets\":[{}]}}",
            json_str(&r.name()),
            json_str(r.via),
            json_str(r.method),
            json_str(&r.path),
            json_str(&r.policy),
            targets.join(",")
        ));
    }
    for a in &p.authority {
        entries.push(format!(
            "{{\"name\":{},\"kind\":\"{}\",\"trusted\":{}{}}}",
            json_str(&format!("{}.{}", a.table, a.column)),
            if a.derived {
                "derived"
            } else if a.role {
                "role"
            } else {
                "authority"
            },
            a.trusted,
            a.why
                .as_ref()
                .map_or(String::new(), |w| format!(",\"why\":{}", json_str(w)))
        ));
    }
    // Rapport n° 66 : les rôles globaux prouvés, et les actions qu'ils
    // couvrent. Un rôle global ne cloisonne pas ses porteurs entre eux.
    for (role, actions) in &p.global_roles {
        let takers = password_takers(p, role);
        entries.push(format!(
            "{{\"name\":{},\"kind\":\"global_role\",\"proven\":true,\"actions\":{}{}}}",
            json_str(role),
            json_list(actions),
            if takers.is_empty() {
                String::new()
            } else {
                format!(",\"reached_by_password\":{}", json_list(&takers))
            }
        ));
    }
    // 13 décembre 2026 : les écritures couvertes par un jeton (`tokens.rs`).
    for (token, actions) in &p.token_writes {
        entries.push(format!(
            "{{\"name\":{},\"kind\":\"token\",\"proven\":true,\"actions\":{}}}",
            json_str(token),
            json_list(actions)
        ));
    }
    for m in client_modules(p) {
        let reads: Vec<String> = m
            .reads
            .iter()
            .map(|r| {
                format!(
                    "{{\"page\":{},\"load\":{},\"view\":{},\"policy\":{}}}",
                    json_str(&r.0),
                    json_str(&r.1),
                    json_str(&r.2),
                    json_str(&r.3)
                )
            })
            .collect();
        let calls: Vec<String> = m
            .calls
            .iter()
            .map(|c| format!("{{\"action\":{},\"policy\":{}}}", json_str(&c.0), json_str(&c.1)))
            .collect();
        let sends: Vec<String> = m
            .sends
            .iter()
            .map(|(v, c)| format!("{{\"view\":{},\"columns\":{}}}", json_str(v), json_list(c)))
            .collect();
        let notes: Vec<String> = m
            .notes
            .iter()
            .map(|(l, c, msg)| format!("{{\"line\":{l},\"column\":{c},\"message\":{}}}", json_str(msg)))
            .collect();
        entries.push(format!(
            "{{\"name\":{},\"kind\":\"module\",\"file\":{},\"bytes\":{},\"gzip_bytes\":{},\"confined\":false,\"sends\":[{}],\"notes\":[{}],\"pages\":{},\"reads\":[{}],\"calls\":[{}]}}",
            json_str(&m.name),
            json_str(&format!("client/{}.js", m.name)),
            m.bytes,
            m.gzip_bytes,
            sends.join(","),
            notes.join(","),
            json_list(&m.pages),
            reads.join(","),
            calls.join(",")
        ));
    }
    for l in client_libraries(p) {
        entries.push(format!(
            "{{\"name\":{},\"kind\":\"library\",\"version\":{},\"license\":{},\"bytes\":{},\"gzip_bytes\":{},\"pages\":{}}}",
            json_str(&l.name),
            json_str(l.version),
            json_str(l.license),
            l.bytes,
            l.gzip_bytes,
            json_list(&l.pages)
        ));
    }
    // Rapport n° 62, m6 : les feuilles de l'application et leur poids.
    for (name, bytes, gzip) in &p.app_css.sheets {
        entries.push(format!(
            "{{\"name\":{},\"kind\":\"stylesheet\",\"file\":{},\"bytes\":{bytes},\"gzip_bytes\":{gzip}}}",
            json_str(name),
            json_str(&format!("static/{name}"))
        ));
    }
    for s in settings(p) {
        entries.push(format!(
            "{{\"name\":{},\"kind\":\"setting\",\"value\":{},\"default\":{}}}",
            json_str(s.name),
            s.value,
            s.default
        ));
    }
    for (col, n) in raised_columns(p) {
        entries.push(format!(
            "{{\"name\":{},\"kind\":\"setting\",\"value\":{n},\"default\":{}}}",
            json_str(&format!("{col} max_bytes")),
            lingot_store::rows::TEXT_MAX_BYTES
        ));
    }
    format!("[{}]", entries.join(","))
}

/// Ce qu'un relecteur regarde d'abord : les unités ouvertes, celles que rien
/// ne cloisonne, les dispenses. Une ligne par famille, absente si vide.
/// `(base_cents int, nights int) returns int` : la signature déclarée.
fn extern_signature(p: &Program, f: &ExtFn) -> String {
    let params: Vec<String> = f
        .params
        .iter()
        .map(|(n, t)| format!("{n} {}", crate::compile::type_name(&p.schema, *t)))
        .collect();
    format!(
        "({}) returns {}",
        params.join(", "),
        crate::compile::type_name(&p.schema, f.ret)
    )
}

/// Actions qui appellent une fonction d'extension, et routes `download ...
/// through` qui passent par elle.
fn extern_callers(p: &Program, f: &ExtFn) -> Vec<String> {
    p.actions
        .iter()
        .filter(|a| {
            a.stmts
                .iter()
                .any(|s| matches!(s, CStmt::LetExtern { func, .. } if func.name == f.name))
        })
        .map(|a| a.name.clone())
        .chain(
            p.views
                .iter()
                .filter(|v| v.row_calls().iter().any(|(_, x)| x.name == f.name))
                .map(|v| format!("view {} (per row)", v.name)),
        )
        .chain(
            p.downloads
                .iter()
                .filter(|d| d.through.as_ref().is_some_and(|x| x.name == f.name))
                .map(|d| format!("get {}", d.path)),
        )
        .collect()
}

/// Une ligne par vue qui appelle un module par ligne (13 décembre 2026) :
/// les fonctions, le nombre d'appels d'une lecture au plus, la borne de
/// carburant et ce qu'elle laisse à chaque appel si toutes les lignes sont
/// rendues. Puis une ligne par export CSV d'une telle vue : ses appels se
/// comptent par ligne exportée, sous le carburant d'une action. Rendues par
/// `lingot check`, `lingot access` et l'outil `lingot_check`.
pub fn view_call_lines(p: &Program) -> Vec<String> {
    let mut out = Vec::new();
    for v in &p.views {
        let calls = v.row_calls();
        let Some((_, first)) = calls.first() else { continue };
        let mut names: Vec<&str> = calls.iter().map(|(_, f)| f.name.as_str()).collect();
        names.dedup();
        let max = v.calls_max();
        // Le forfait d'une instance, par appel : ce qu'une page pleine
        // coûte avant la première instruction du module.
        let floor: u64 = calls.iter().map(|(_, f)| f.module.instance_fuel()).sum::<u64>() * v.rows_max();
        out.push(format!(
            "view `{}` calls {} once per rendered row: at most {max} call{} per read, under `[extensions] view_fuel` ({} units, {} per call when every row is rendered; a call costs {} units before its first instruction)",
            v.name,
            names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", "),
            if max == 1 { "" } else { "s" },
            first.view_fuel,
            first.view_fuel / max.max(1),
            first.module.instance_fuel()
        ));
        if floor > first.view_fuel {
            out.push(format!(
                "view `{}` cannot render a full read: its {max} calls cost {floor} units before any instruction, over `[extensions] view_fuel` ({} units); such a read stops with `too_costly`: render fewer rows (`limit`, `page`), raise `view_fuel` in lingot.toml (at most {}), or compute the value in an action and store it in a column",
                v.name,
                first.view_fuel,
                lingot_ext::caps::VIEW_FUEL.1
            ));
        }
    }
    for d in &p.downloads {
        let v = &p.views[d.view];
        let calls = v.row_calls();
        let (Some(_), Some((_, first))) = (&d.csv, calls.first()) else {
            continue;
        };
        // Ce que la borne laisse exporter au mieux : chaque appel coûte au
        // moins le forfait de son instance.
        let per_row: u64 = calls.iter().map(|(_, f)| f.module.instance_fuel()).sum();
        out.push(format!(
            "get {} exports view `{}` as CSV: {} call{} per exported row, all under `[extensions] fuel` ({} units for the whole export: fewer than {} rows, past which it stops with `too_costly`; raise `fuel`, at most {})",
            d.path,
            v.name,
            calls.len(),
            if calls.len() == 1 { "" } else { "s" },
            first.limits.fuel,
            first.limits.fuel / per_row.max(1),
            lingot_ext::caps::FUEL.1
        ));
    }
    // Rapport n° 68 (M2) : les deux bornes communes à toutes ces lectures.
    if !out.is_empty() {
        let (c, e) = (&p.config, &p.config.ext);
        out.push(format!(
            "reads that call a module hold at most {} % of the server threads at once (`[extensions] view_share_percent`); one that waits more than 1 s for its place gets `429 extension_busy`. The accounts of one client address share {} budgets of `fuel` per minute for these reads (`[extensions] address_budgets_per_minute`), each account {} (`budgets_per_minute`)",
            e.view_share_percent,
            e.address_budgets_per_minute.max(c.ext_budgets_per_minute),
            c.ext_budgets_per_minute,
        ));
    }
    out
}

/// Taille du résultat d'une fonction, au plus : celle de son type.
fn extern_result_bytes(f: &ExtFn) -> usize {
    match f.ret {
        ColType::Json => f.json_bytes,
        ColType::File => f.file_bytes,
        ColType::Text => f.limits.result_bytes,
        _ => 8,
    }
}

/// Les modules d'extension d'une application : ce qui sort de la source
/// vérifiée, en tête du rapport de relecture.
fn extensions_text(p: &Program) -> String {
    if p.externs.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "extension modules (code outside the verified source; sandboxed: no I/O, no state between calls, bounded fuel and memory)\n",
    );
    // Rapport n° 63, M1 : ce que la minute permet à un appelant, et le
    // temps du fil d'écriture que cela représente (100 millions d'unités
    // durent de 20 à 90 ms d'un cœur ; 75 ms retenus ici).
    let c = &p.config;
    let tx = crate::ir::ext_tx_fuel_per_minute(c.ext_budgets_per_minute);
    out.push_str(&format!(
        "  one caller, per minute: {} fuel before the transaction, {} fuel in the transaction (about {:.1} s of the write thread, whatever `fuel` and `transaction_fuel` are); then 429 extension_rate_limited\n",
        u64::from(c.ext_budgets_per_minute).saturating_mul(c.ext.fuel),
        tx,
        tx as f64 / 100_000_000.0 * 0.075
    ));
    // Rapport n° 78, m3 : la file, l'autre refus, et ses réglages.
    out.push_str(&format!(
        "  one caller, at once: {} % of the computing threads, {} requests with a call running or waiting (visitors without an account from one address are one caller); then 429 extension_queue_full (`caller_share_percent`, `caller_waiting`)\n",
        c.ext.caller_share_percent, c.ext.caller_waiting
    ));
    for note in extension_notes(p) {
        out.push_str(&format!("  note: {note}\n"));
    }
    for line in view_call_lines(p) {
        out.push_str(&format!("  {line}\n"));
    }
    let mut seen: Vec<&str> = Vec::new();
    for first in &p.externs {
        let m = first.module_name.as_str();
        if seen.contains(&m) {
            continue;
        }
        seen.push(m);
        out.push_str(&format!(
            "  ext/{m}: {} bytes, sha256 {}\n",
            first.module.size(),
            first.module.sha256_hex()
        ));
        for f in p.externs.iter().filter(|f| f.module_name == m) {
            let callers = extern_callers(p, f);
            let sized = match f.ret {
                ColType::Text | ColType::Json | ColType::File => {
                    format!(", a result of {} bytes at most", extern_result_bytes(f))
                }
                _ => String::new(),
            };
            let files = if f.params.iter().any(|x| x.1 == ColType::File) {
                format!(", a file argument of {} bytes at most", f.file_bytes)
            } else {
                String::new()
            };
            out.push_str(&format!(
                "    {}{}, at most {} fuel per action ({} in the transaction) and {} MiB per call{sized}{files}; called by: {}\n",
                f.name,
                extern_signature(p, f),
                f.limits.fuel,
                f.tx_fuel,
                f.limits.memory_bytes >> 20,
                if callers.is_empty() {
                    "no action, no view, no route".to_string()
                } else {
                    callers.join(", ")
                }
            ));
        }
    }
    out.push('\n');
    out
}

fn review_first(
    entries: &[AccessEntry],
    nsettings: usize,
    untrusted: &[AuthorityCol],
    modules: &str,
    unguarded: &[Unguarded],
) -> String {
    let reachable = |e: &&AccessEntry| !e.routes.is_empty();
    let names = |v: Vec<&AccessEntry>| v.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(", ");
    let scope = |e: &AccessEntry, kinds: &[&str]| e.scope.as_ref().is_some_and(|s| kinds.contains(&s.kind));
    let open = |e: &AccessEntry| e.policy.starts_with("public") || e.policy.starts_with("authenticated");
    let lines = [
        (
            "public (no account needed)",
            names(
                entries
                    .iter()
                    .filter(reachable)
                    .filter(|e| e.policy.starts_with("public"))
                    .collect(),
            ),
        ),
        (
            // Rapport n° 82, m7 : une règle sur `session.visitor` se juge
            // pour tout appelant, compte ou non.
            "browser (no account needed, the rule reads session.visitor)",
            names(
                entries
                    .iter()
                    .filter(reachable)
                    .filter(|e| !e.policy.starts_with("public") && e.policy.contains("session.visitor"))
                    .collect(),
            ),
        ),
        (
            "views any signed-in user reads, not bounded by user",
            names(
                entries
                    .iter()
                    .filter(reachable)
                    .filter(|e| e.policy.starts_with("authenticated") && scope(e, &["none", "conditional"]))
                    .collect(),
            ),
        ),
        (
            "views any signed-in user reads by a guessed id (see `guessable`)",
            names(
                entries
                    .iter()
                    .filter(|e| e.scope.as_ref().is_some_and(|s| !s.guessable.is_empty()))
                    .collect(),
            ),
        ),
        (
            "views bounded by user only in part, or reading rows by reference",
            names(
                entries
                    .iter()
                    .filter(|e| scope(e, &["partial", "references"]))
                    .collect(),
            ),
        ),
        (
            "views bounded by a condition, not in every case",
            names(
                entries
                    .iter()
                    .filter(|e| !open(e) && scope(e, &["conditional"]))
                    .collect(),
            ),
        ),
        (
            "views reading, by reference, a table that has its own account column",
            names(
                entries
                    .iter()
                    .filter(|e| e.scope.as_ref().is_some_and(|s| !s.owned_refs.is_empty()))
                    .collect(),
            ),
        ),
        (
            "views where an `exists` reads rows without looking at the user",
            names(
                entries
                    .iter()
                    .filter(|e| e.scope.as_ref().is_some_and(|s| !s.filters.is_empty()))
                    .collect(),
            ),
        ),
        (
            "views where a parameter the rule does not read picks the row",
            names(
                entries
                    .iter()
                    .filter(|e| {
                        !open(e)
                            && e.scope
                                .as_ref()
                                .is_some_and(|s| s.kind != "user" && !s.unruled.is_empty())
                    })
                    .collect(),
            ),
        ),
        (
            "views that reach a table by a value, not by a reference, a parameter or the account",
            names(
                entries
                    .iter()
                    .filter(|e| !open(e) && e.scope.as_ref().is_some_and(|s| !s.by_value.is_empty()))
                    .collect(),
            ),
        ),
        (
            "views reading a table without the predicate most other views apply to it",
            unguarded
                .iter()
                .map(|u| {
                    format!(
                        "{} (`{}` without `{}`, applied by {} views)",
                        u.view, u.table, u.predicate, u.by
                    )
                })
                .collect::<Vec<_>>()
                .join(", ")
                + if unguarded.is_empty() {
                    ""
                } else {
                    // Rapport n° 61, m4 : la limite du signalement, dite là
                    // où il paraît.
                    "; not compared: a guard written in clear (`t.owner = session.user_id`)"
                },
        ),
        (
            // Rapport n° 62, M4 : la vue le déclare dans sa règle ; la note
            // de `lingot check` se tait, la revue le rappelle ici.
            "views reading a table without that predicate on purpose (`unguarded`)",
            entries
                .iter()
                .filter_map(|e| {
                    let (_, tables) = e.policy.split_once(" unguarded (")?;
                    Some(format!("{} (`{}`)", e.name, tables.trim_end_matches(')')))
                })
                .collect::<Vec<_>>()
                .join(", "),
        ),
        (
            "actions reading rows of other accounts through `unscoped`",
            entries
                .iter()
                .filter(|e| !e.reads_others.is_empty())
                .map(|e| format!("{}: {}", e.name, e.reads_others.join(", ")))
                .collect::<Vec<_>>()
                .join("; "),
        ),
        (
            "actions with `unscoped` writes",
            names(
                entries
                    .iter()
                    // Une table sous `unscoped` est écrite, ou elle est le
                    // conteneur d'un dépôt ouvert (rapport n° 37) ; seule
                    // celle qui n'est que lue sort de cette ligne.
                    .filter(|e| {
                        e.unscoped.iter().any(|t| {
                            e.writes.contains(t)
                                || !e.reads_others.iter().any(|r| r.split(' ').next() == Some(t.as_str()))
                        })
                    })
                    .collect(),
            ),
        ),
        (
            "columns a policy cannot rely on, written freely (see `authority`)",
            untrusted
                .iter()
                .map(|a| format!("{}.{}", a.table, a.column))
                .collect::<Vec<_>>()
                .join(", "),
        ),
        (
            "views with a declared `scan`",
            names(entries.iter().filter(|e| !e.declared_scans.is_empty()).collect()),
        ),
        ("JavaScript the application ships (see `client`)", modules.to_string()),
        (
            "security settings away from their default",
            if nsettings == 0 {
                String::new()
            } else {
                format!("{nsettings} (see `settings` below)")
            },
        ),
    ];
    let mut out = String::new();
    for (label, value) in lines.iter().filter(|l| !l.1.is_empty()) {
        out.push_str(&format!("  {label}: {value}\n"));
    }
    if out.is_empty() {
        out
    } else {
        format!("review first\n{out}")
    }
}

/// Section `authority` : les colonnes qui désignent une ligne (clés
/// étrangères, colonnes de compte), celles sur lesquelles une règle peut
/// s'appuyer et celles qu'une écriture libre écarte (`authority.rs`) ; puis
/// les colonnes de rôle, retenues et écartées (`roles.rs`).
fn authority_text(all: &[AuthorityCol]) -> String {
    if all.is_empty() {
        return String::new();
    }
    let mut out = "authority (columns a policy may tie a row to the user through)\n".to_string();
    let mut shortened = false;
    let plain: Vec<AuthorityCol> = all.iter().filter(|a| !a.derived).cloned().collect();
    let cols = &plain[..];
    for role in [false, true] {
        let trusted: Vec<String> = cols
            .iter()
            .filter(|a| a.trusted && a.role == role)
            .map(|a| format!("{}.{}", a.table, a.column))
            .collect();
        let (yes, no) = if role {
            ("roles trusted", "role not trusted")
        } else {
            ("trusted", "not trusted")
        };
        if !trusted.is_empty() {
            out.push_str(&format!("  {yes}: {}\n", trusted.join(", ")));
        }
        // Une colonne de rôle retenue grâce à `unscoped` : la dérogation.
        for a in cols.iter().filter(|a| a.trusted && a.role == role) {
            if let Some(w) = &a.why {
                out.push_str(&format!("  role under `unscoped`: {}.{}: {w}\n", a.table, a.column));
            }
        }
        for a in cols.iter().filter(|a| !a.trusted && a.role == role) {
            let (why, cut) = short_why(a.why.as_deref().unwrap_or("written freely"));
            shortened |= cut;
            out.push_str(&format!("  {no}: {}.{}: {why}\n", a.table, a.column));
        }
    }
    // Les tables de preuve dérivées (`derived.rs`) : retenues par leur
    // colonne en cascade, ou écartées par leur écriture dérivée.
    for a in all.iter().filter(|a| a.derived) {
        let (label, what) = if a.trusted {
            ("derived kept", format!("{} (by `{}.{}`)", a.table, a.table, a.column))
        } else {
            ("derived not kept", format!("{}.{}", a.table, a.column))
        };
        out.push_str(&format!("  {label}: {what}: {}\n", a.why.as_deref().unwrap_or("")));
    }
    if shortened {
        out.push_str("  (first cause of each column; every cause, in full: `lingot access --json`, field `why`)\n");
    }
    out
}

/// La raison d'une colonne écartée, en une ligne lisible (banc n° 1 : des
/// lignes de 600 caractères) : la première écriture en cause, sans sa
/// parenthèse d'explication, puis le nom des autres actions. Vrai si
/// quelque chose a été retiré ; le JSON garde tout.
fn short_why(why: &str) -> (String, bool) {
    let mut causes = why.split("; action ");
    let first = causes.next().unwrap_or("");
    let head = first.split(" (the row of ").next().unwrap_or(first);
    let mut out = head.to_string();
    let mut cut = head.len() != first.len();
    let others: Vec<&str> = causes.map(|c| c.split(" writes ").next().unwrap_or(c)).collect();
    if !others.is_empty() {
        cut = true;
        out.push_str(&format!("; also action {}", others.join(", action ")));
    }
    (out, cut)
}

/// Rapport n° 83, M3 : une vue n'est « scoped by browser » que si chaque
/// condition est exactement `x.<col> = session.visitor`, `<col>` étant une
/// colonne `text default session.visitor` (la seule qui ne reçoit que le
/// navigateur). Un `or`, une autre colonne ou `is not null` ne bornent
/// rien.
fn browser_scoped(p: &Program, conds: &[String]) -> bool {
    let visitor_col = |c: &str| {
        p.schema.tables.iter().any(|t| {
            t.cols.iter().any(|col| {
                col.name == c
                    && col.ty == ColType::Text
                    && col.default == lingot_store::schema::DefaultKind::SessionVisitor
            })
        })
    };
    !conds.is_empty()
        && conds.iter().all(|c| {
            c.strip_suffix(" = session.visitor")
                .and_then(|lhs| lhs.split_once('.'))
                .is_some_and(|(alias, col)| {
                    !alias.is_empty()
                        && alias.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
                        && visitor_col(col)
                })
        })
}

pub fn access_text(p: &Program) -> String {
    let untrusted: Vec<AuthorityCol> = p.authority.iter().filter(|a| !a.trusted).cloned().collect();
    let modules = client_modules(p)
        .iter()
        .map(|m| format!("client/{}.js", m.name))
        .collect::<Vec<_>>()
        .join(", ");
    let mut out = review_first(&access(p), settings(p).len(), &untrusted, &modules, &p.unguarded);
    out.push_str(&extensions_text(p));
    for e in access(p) {
        out.push_str(&format!("{} {}\n  policy: {}\n", e.kind, e.name, e.policy));
        if !e.reads.is_empty() {
            out.push_str(&format!("  reads:  {}\n", e.reads.join(", ")));
        }
        if !e.writes.is_empty() {
            out.push_str(&format!("  writes: {}\n", e.writes.join(", ")));
        }
        if !e.on_delete.is_empty() {
            out.push_str(&format!(
                "  on delete: {} (rows of any account)\n",
                e.on_delete.join(", ")
            ));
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
                    "auth_revoke_tokens" => "auth_revoke_tokens (revokes API tokens of an account)",
                    _ => "auth_set_password (changes a password and closes the account's sessions)",
                })
                .collect();
            out.push_str(&format!("  auth:   {}\n", what.join(", ")));
        }
        if let Some(l) = &e.limit {
            out.push_str(&format!(
                "  limit:  {} {} per {}, counted per {}; beyond: 429 `rate_limited` with `Retry-After`\n",
                l.count,
                if l.failures { "refused calls" } else { "calls" },
                l.interval,
                if l.by_account {
                    "account"
                } else {
                    "client address (IPv4 address, /64 and /48 in IPv6)"
                }
            ));
        }
        for t in &e.unscoped {
            let read = e
                .reads_others
                .iter()
                .find(|r| r.split(' ').next() == Some(t.as_str()))
                .map(|r| {
                    r[t.len()..]
                        .trim()
                        .trim_start_matches('(')
                        .trim_end_matches(')')
                        .to_string()
                });
            let written = e.writes.contains(t);
            let what = match (&read, written) {
                (Some(flow), true) => format!(
                    "rows of other accounts are READ by the join under `json_each`: {flow}; writes exempt from the per-user check"
                ),
                (Some(flow), false) => {
                    format!(
                        "rows of other accounts are READ by the join under `json_each`: {flow}; the table is not written"
                    )
                }
                (None, _) => "writes exempt from the per-user check".to_string(),
            };
            out.push_str(&format!("  unscoped: {t} ({what})\n"));
        }
        if !e.batched.is_empty() {
            out.push_str(&format!(
                "  batches: {} (written in batches: the first in the action, the rest after it commits)\n",
                e.batched.join(", ")
            ));
        }
        for i in &e.ingests {
            out.push_str(&format!("  ingests: {i}\n"));
        }
        for x in &e.extensions {
            out.push_str(&format!(
                "  extension: {x} (code outside the verified source, sandboxed)\n"
            ));
        }
        for u in &e.upserts {
            out.push_str(&format!(
                "  upserts: {u} (a row with the same key is updated instead of inserted)\n"
            ));
        }
        for r in &e.or_routes {
            out.push_str(&format!(
                "  or:     {r} (the first view whose policy admits the caller answers)\n"
            ));
        }
        if let Some(s) = &e.scope {
            let conds = || {
                if s.conds.is_empty() {
                    "session.user_id is read, but bounds no table".to_string()
                } else {
                    s.conds.join(" and ")
                }
            };
            let mut free: Vec<String> = s.owned_refs.clone();
            free.extend(s.free.iter().map(|f| {
                if s.by.iter().any(|b| b.split('.').next() == Some(f.as_str())) {
                    format!("{f} (another read of the table)")
                } else {
                    f.clone()
                }
            }));
            let children = if s.children.is_empty() {
                String::new()
            } else {
                format!(" (and their rows in: {})", s.children.join(", "))
            };
            let refs = if s.references.is_empty() {
                String::new()
            } else {
                format!(
                    "; by reference from those rows, not bounded: {}",
                    s.references.join(", ")
                )
            };
            out.push_str(&match s.kind {
                "user" | "references" => format!("  scope:  {}{children}{refs}\n", s.by.join(", ")),
                "partial" => format!(
                    "  scope:  PARTIAL: {}{children}{refs}; NOT bounded by user: {}\n",
                    s.by.join(", "),
                    free.join(", ")
                ),
                "conditional" if browser_scoped(p, &s.conds) => {
                    format!("  scope:  scoped by browser: {}\n", conds())
                }
                "conditional" => format!("  scope:  not scoped by user in every case: {}\n", conds()),
                _ => "  scope:  not scoped by user (all rows the rule admits)\n".to_string(),
            });
            // Quelle ligne l'appelant choisit, et si la règle lit ce paramètre.
            if !s.chosen.is_empty() && s.kind != "user" {
                let unruled = if s.unruled.is_empty() {
                    String::new()
                } else {
                    format!(" (the rule does not read :{})", s.unruled.join(", :"))
                };
                out.push_str(&format!("  chosen: {}{unruled}\n", s.chosen.join(", ")));
            }
            if !s.by_value.is_empty() {
                out.push_str(&format!(
                    "  by value: {} (no reference links these rows: every row that carries the value is read, whoever owns it)\n",
                    s.by_value.join(", ")
                ));
            }
            // Tout compte connecté choisit le conteneur : la correction suit.
            for g in &s.guessable {
                out.push_str(&format!(
                    "  guessable: {} = :{}: any signed-in user reads the rows of any `{}` whose id they guess\n    fix: {}\n",
                    g.column, g.param, g.designates, g.fix
                ));
            }
            if !s.filters.is_empty() {
                out.push_str(&format!("  filters: an `exists` reads {}\n", s.filters.join(", ")));
            }
        }
        // Une vue chargée par beaucoup de pages : leur nombre suffit ici, la
        // section `routes` les nomme.
        let pages = e.routes.iter().filter(|r| r.starts_with("page ")).count();
        let mut routes: Vec<String> = e
            .routes
            .iter()
            .filter(|r| pages <= 3 || !r.starts_with("page "))
            .cloned()
            .collect();
        if pages > 3 {
            routes.insert(0, format!("{pages} pages"));
        }
        out.push_str(&match (routes.is_empty(), e.kind) {
            (false, _) => format!("  routes: {}\n", routes.join(", ")),
            (true, "view") => "  routes: none (no page, route or download reads it)\n".to_string(),
            (true, _) => "  routes: none (no template posts it, no route exposes it)\n".to_string(),
        });
    }
    if !p.predicates.is_empty() {
        out.push_str("predicates\n");
        for d in &p.predicates {
            out.push_str(&format!("  {}({}): {}\n", d.name, d.params, d.body));
        }
    }
    out.push_str(&authority_text(&p.authority));
    // Rôles globaux prouvés (12 décembre 2026) : ils couvrent toute écriture
    // des actions qui les exigent.
    for (role, actions) in &p.global_roles {
        // Rapport n° 67 (m1) : la preuve porte sur la colonne du rôle. Une
        // action qui fixe le mot de passe d'un autre compte sous `unscoped
        // (auth_user)` donne la session d'un porteur : la ligne la nomme.
        let takers = password_takers(p, role);
        let reach = if takers.is_empty() {
            "no action lets a user reach it without holding it".to_string()
        } else {
            format!(
                "no action writes it without holding it, BUT {} the password of any account under `unscoped (auth_user)`: whoever may call {} signs in as a holder",
                match takers.as_slice() {
                    [one] => format!("`{one}` sets"),
                    many => format!("`{}` set", many.join("`, `")),
                },
                if takers.len() == 1 { "it" } else { "them" }
            )
        };
        out.push_str(&format!(
            "  global role proven: {role} ({reach}; first holders come from `lingot import` or an `operator` action); whoever holds it writes any row (another holder's included) that these actions name: {}\n",
            actions.join(", ")
        ));
    }
    // Jeton = capacité (13 décembre 2026) : les écritures dont la ligne est
    // désignée par un jeton prouvé.
    for (token, actions) in &p.token_writes {
        out.push_str(&format!(
            "  token proven: {token}; whoever presents the token writes, once, the row it names, without an account: {}\n",
            actions.join(", ")
        ));
    }
    let routes = routes(p);
    out.push_str("routes\n");
    let width = routes
        .iter()
        .map(|r| r.path.len())
        .filter(|n| *n <= 36)
        .max()
        .unwrap_or(0);
    for r in &routes {
        out.push_str(&format!(
            "  {:<6} {:<width$}  {:<8}  {}\n",
            r.method.to_uppercase(),
            r.path,
            r.via,
            r.targets_text(p.statics.len())
        ));
    }
    let settings = settings(p);
    if settings.is_empty() {
        out.push_str("settings: the security settings of lingot.toml are at their defaults\n");
    } else {
        out.push_str("settings (lingot.toml, security settings away from their default)\n");
        for s in &settings {
            out.push_str(&match (s.name, &p.config.operator) {
                ("[operator]", Some(op)) => format!(
                    "  [operator] header = {}, token_env = {} (default: no operator access)\n",
                    op.header, op.token_env
                ),
                ("[oidc]", _) => p
                    .config
                    .oidc
                    .iter()
                    .map(|o| {
                        format!(
                            "  [oidc.{}] issuer = {}, client_id = {}, client secret in {SECRET_ENV_PREFIX}{} (default: password accounts only)\n",
                            o.name, o.issuer, o.client_id, o.secret
                        )
                    })
                    .collect(),
                ("[map] tiles", _) => format!(
                    "  [map] tiles = {} (default: no map; its host is allowed in `img-src` of the pages that hold a map)\n",
                    s.value
                ),
                ("[storage] bucket", _) => format!(
                    "  [storage] bucket = {} (default: files on the local disk, served by Lingot; with a bucket, a download is a redirect to a signed address once its rule is judged, a file of a form goes straight to the bucket, and the host of the bucket is allowed in `img-src` and `media-src` of every page and in `connect-src` of the pages that hold a file form)\n",
                    s.value
                ),
                ("[client] hosts", _) => format!(
                    "  [client] hosts = {} (default: none; allowed in `connect-src` and `img-src` of the pages that load a client module)\n",
                    s.value
                ),
                _ => format!("  {} = {} (default {})\n", s.name, s.value, s.default),
            });
        }
    }
    // 13 décembre 2026 : les colonnes `text` relevées par `max_bytes`.
    let raised = raised_columns(p);
    if !raised.is_empty() {
        out.push_str(
            "column limits (schema, `text` columns declared with `max_bytes`; a row is read and written whole)\n",
        );
        for (col, n) in &raised {
            out.push_str(&format!(
                "  {col} max_bytes = {n} (default {})\n",
                lingot_store::rows::TEXT_MAX_BYTES
            ));
        }
    }
    out.push_str(&client_text(p));
    // Rapport n° 62, m6 et m7 : les feuilles de l'application, leur poids
    // (compté dans le budget de la page qui les lie), ce qu'elles
    // redéfinissent.
    if !p.app_css.sheets.is_empty() {
        out.push_str("stylesheets (of the application: read each file of `static/`)\n");
        for (name, bytes, gzip) in &p.app_css.sheets {
            out.push_str(&format!("  static/{name}  {bytes} B ({gzip} B gzip)\n"));
        }
        if let Some((page, bytes, gzip)) = &p.app_css.heaviest_page {
            out.push_str(&format!(
                "  heaviest page: \"{page}\" links {bytes} B ({gzip} B gzip) of them\n"
            ));
        }
        for n in &p.app_css.notes {
            out.push_str(&format!("  note: {n}\n"));
        }
    }
    out
}

/// Un module client de l'application, pour le relecteur (10 décembre 2026).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientModule {
    pub name: String,
    pub bytes: usize,
    pub gzip_bytes: usize,
    /// Pages qui le chargent.
    pub pages: Vec<String>,
    /// Ce qu'il lit : (page, chargement, vue, règle de la vue).
    pub reads: Vec<(String, String, String, String)>,
    /// Ce qu'il appelle : (action, règle de l'action).
    pub calls: Vec<(String, String)>,
    /// Rapport n° 60, m8 : ce qui part au navigateur, toutes les colonnes de
    /// chaque vue lue, que le gabarit les montre ou non : (vue, colonnes).
    pub sends: Vec<(String, Vec<String>)>,
    /// Rapport n° 60, M4 : ce que la politique des pages bloquera dans son
    /// code s'il y passe : (ligne, colonne, message).
    pub notes: Vec<(u32, u32, String)>,
}

/// Une bibliothèque embarquée dans le binaire, servie aux pages qui portent
/// son composant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientLibrary {
    pub name: String,
    pub version: &'static str,
    pub license: &'static str,
    pub bytes: usize,
    pub gzip_bytes: usize,
    pub pages: Vec<String>,
}

fn module_ops<'a>(ops: &'a [Op], out: &mut Vec<&'a Op>) {
    for op in ops {
        match op {
            Op::Module { .. } => out.push(op),
            Op::If { then, els, .. } => {
                module_ops(then, out);
                module_ops(els, out);
            }
            Op::Each { body, els, .. } => {
                module_ops(body, out);
                module_ops(els, out);
            }
            _ => {}
        }
    }
}

/// Les modules client : leur poids, les pages qui les chargent, les vues
/// qu'ils lisent (sous la règle de chacune) et les actions qu'ils appellent.
pub fn client_modules(p: &Program) -> Vec<ClientModule> {
    let Some(client) = &p.client else {
        return Vec::new();
    };
    client
        .modules
        .iter()
        .map(|m| {
            let mut out = ClientModule {
                name: m.name.clone(),
                bytes: m.js.len(),
                gzip_bytes: m.gzip.len(),
                pages: Vec::new(),
                reads: Vec::new(),
                calls: Vec::new(),
                sends: Vec::new(),
                notes: client
                    .notes
                    .iter()
                    .filter(|n| n.file == format!("client/{}.js", m.name))
                    .map(|n| (n.line, n.column, n.message.clone()))
                    .collect(),
            };
            for page in &p.pages {
                let mut hosts = Vec::new();
                module_ops(&page.template, &mut hosts);
                for op in hosts {
                    let Op::Module { name, data, actions } = op else {
                        continue;
                    };
                    if *name != m.name {
                        continue;
                    }
                    if !out.pages.contains(&page.path) {
                        out.pages.push(page.path.clone());
                    }
                    if let Some(d) = data {
                        let load = &page.loads[d.load];
                        for c in load.calls() {
                            let v = &p.views[c.0];
                            if !out.sends.iter().any(|s| s.0 == v.name) {
                                let columns = d
                                    .fields
                                    .iter()
                                    .map(|f| match &f.object {
                                        Some(o) => format!("{}.{}", o.name, f.name),
                                        None => f.name.clone(),
                                    })
                                    .collect();
                                out.sends.push((v.name.clone(), columns));
                            }
                            out.reads.push((
                                page.path.clone(),
                                load.name.clone(),
                                v.name.clone(),
                                v.policy_text.clone(),
                            ));
                        }
                    }
                    for a in actions {
                        let call = (p.actions[*a].name.clone(), p.actions[*a].policy_text.clone());
                        if !out.calls.contains(&call) {
                            out.calls.push(call);
                        }
                    }
                }
            }
            out
        })
        .collect()
}

/// Les bibliothèques embarquées que des pages chargent.
pub fn client_libraries(p: &Program) -> Vec<ClientLibrary> {
    lingot_ui::scripts::LIBRARIES
        .iter()
        .filter_map(|l| {
            let pages: Vec<String> = p
                .page_js
                .iter()
                .filter(|j| j.libraries.iter().any(|n| n == l.name))
                .map(|j| j.page.clone())
                .collect();
            let script = p.scripts().find(|s| s.name == l.name)?;
            (!pages.is_empty()).then(|| ClientLibrary {
                name: l.name.to_string(),
                version: l.version,
                license: l.license,
                bytes: script.js.len(),
                gzip_bytes: script.gzip.len(),
                pages,
            })
        })
        .collect()
}

/// Section `client` de `lingot access` : le JavaScript que l'application
/// livre et les bibliothèques embarquées qu'elle charge. Vide sans eux.
fn client_text(p: &Program) -> String {
    let (modules, libraries) = (client_modules(p), client_libraries(p));
    if modules.is_empty() && libraries.is_empty() {
        return String::new();
    }
    let mut out = String::from("client (JavaScript beyond the modules of Lingot: read each file of `client/`)\n");
    if !modules.is_empty() {
        // Rapport n° 60, m1 : ce que la liste borne, et ce qu'elle ne borne pas.
        out.push_str("  a module runs in the page, with the session of the visitor: `lingot.act` reaches only the actions listed under `calls`, but its code is not confined (it can post any action a form posts, read any page the visitor can open); the lists below are what it declares, the file is what it does\n");
    }
    for m in &modules {
        out.push_str(&format!(
            "  module {}  client/{}.js  {} B ({} B gzip)\n    pages: {}\n",
            m.name,
            m.name,
            m.bytes,
            m.gzip_bytes,
            m.pages.join(", ")
        ));
        for (page, load, view, policy) in &m.reads {
            out.push_str(&format!("    reads: load {load} of {page} = view {view} ({policy})\n"));
        }
        if m.reads.is_empty() {
            out.push_str("    reads: nothing\n");
        }
        out.push_str(&match m.calls.is_empty() {
            true => "    calls: no action\n".to_string(),
            false => format!(
                "    calls: {}\n",
                m.calls
                    .iter()
                    .map(|c| format!("{} ({})", c.0, c.1))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        });
        for (view, columns) in &m.sends {
            out.push_str(&format!(
                "    sends to the browser: every column of {view} ({}), shown by the template or not\n",
                columns.join(", ")
            ));
        }
        for (line, column, message) in &m.notes {
            out.push_str(&format!("    note: client/{}.js:{line}:{column}: {message}\n", m.name));
        }
    }
    for l in &libraries {
        out.push_str(&format!(
            "  library {} {} ({}), embedded  {} B ({} B gzip)\n    pages: {}\n",
            l.name,
            l.version,
            l.license,
            l.bytes,
            l.gzip_bytes,
            l.pages.join(", ")
        ));
    }
    let mut hosts: Vec<String> = Vec::new();
    if let Some(m) = p.config.map.as_ref().filter(|_| !libraries.is_empty()) {
        hosts.push(format!("{} (map tiles: `img-src`)", m.origin));
    }
    if let Some(c) = p.config.client.as_ref().filter(|_| !modules.is_empty()) {
        hosts.extend(c.hosts.iter().map(|h| format!("{h} (`connect-src`, `img-src`)")));
    }
    out.push_str(&match hosts.is_empty() {
        true => "  third-party hosts: none\n".to_string(),
        false => format!("  third-party hosts: {}\n", hosts.join(", ")),
    });
    for j in p
        .page_js
        .iter()
        .filter(|j| !j.modules.is_empty() || !j.libraries.is_empty())
    {
        out.push_str(&format!(
            "  page {}: {} B ({} B gzip) of JavaScript ({})\n",
            j.page,
            j.bytes,
            j.gzip_bytes,
            j.names.join(", ")
        ));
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
    /// Appels d'extension par lecture, au plus : un par ligne rendue et par
    /// colonne calculée. `None` : la vue (ou l'action) n'en fait pas par
    /// ligne.
    pub ext_calls_bound: Option<u64>,
}

struct Ex<'a> {
    p: &'a Program,
    /// Table de chaque emplacement.
    slots: Vec<Option<usize>>,
    lines: Vec<String>,
    indexes: BTreeSet<String>,
    /// Ce qu'on dit d'un accès sans égalité bornante.
    scan_note: &'static str,
    /// Alias d'un emplacement dont la table est lue deux fois ou plus par
    /// l'unité : `mine.parent = x.id` plutôt que `lists.parent = lists.id`.
    aliases: Vec<Option<String>>,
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
        | CExpr::InList(a, _)
        | CExpr::Json(_, a) => collect_expr_slots(a, slots),
        CExpr::Coalesce(a, b)
        | CExpr::Cmp(_, a, b)
        | CExpr::Arith(_, a, b)
        | CExpr::Round(_, a, b)
        | CExpr::Contains(a, b)
        | CExpr::ContainsAll(a, b)
        | CExpr::StartsWith(a, b)
        | CExpr::Only(a, b) => {
            collect_expr_slots(a, slots);
            collect_expr_slots(b, slots);
        }
        CExpr::And(v) | CExpr::Or(v) | CExpr::Concat(v) | CExpr::Text(_, v) | CExpr::Ext(_, v) => {
            v.iter().for_each(|x| collect_expr_slots(x, slots))
        }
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
    fn alias(&self, slot: usize) -> Option<&str> {
        self.aliases.get(slot).and_then(|a| a.as_deref())
    }

    /// Nom d'une table dans une ligne d'étape, suivi de son alias quand la
    /// table est lue deux fois.
    fn step_name(&self, s: &Step) -> String {
        let t = &self.p.schema.tables[s.table].name;
        match self.alias(s.slot) {
            Some(a) => format!("{t} {a}"),
            None => t.clone(),
        }
    }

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
            CExpr::SessionVisitor => "session.visitor".into(),
            CExpr::Col { slot, col } => match self.slots.get(*slot).copied().flatten() {
                Some(t) if self.alias(*slot).is_some() => format!(
                    "{}.{}",
                    self.alias(*slot).unwrap_or_default(),
                    self.p.schema.tables[t].cols[*col].name
                ),
                Some(t) => format!(
                    "{}.{}",
                    self.p.schema.tables[t].name, self.p.schema.tables[t].cols[*col].name
                ),
                None => format!("${slot}.{col}"),
            },
            CExpr::Now => "now()".into(),
            CExpr::Today => "today()".into(),
            CExpr::SeriesValue(_) => "generate_series.value".into(),
            CExpr::EachValue(_) => "json_each.value".into(),
            CExpr::EachIndex(_) => "json_each.index".into(),
            CExpr::Distance(_) => "distance".into(),
            CExpr::Contains(a, b) => format!("contains({}, {})", self.expr(a, params), self.expr(b, params)),
            CExpr::ContainsAll(a, b) => format!("contains_all({}, {})", self.expr(a, params), self.expr(b, params)),
            CExpr::StartsWith(a, b) => format!("starts_with({}, {})", self.expr(a, params), self.expr(b, params)),
            CExpr::Only(a, b) => match a.as_ref() {
                CExpr::Unary(UnOp::StripAlnum, t) => {
                    format!("only_alnum({}, {})", self.expr(t, params), self.expr(b, params))
                }
                _ => format!("only({}, {})", self.expr(a, params), self.expr(b, params)),
            },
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
            CExpr::Decimal(n, scale) => {
                let mut out = String::new();
                lingot_store::value::format_decimal(*n, *scale, &mut out);
                out
            }
            // La promotion d'un `int` ne s'écrit pas dans la source ; vers
            // plus de décimales, `round` est exact et ne change pas la valeur.
            CExpr::Unary(UnOp::Scale(_), a) => self.expr(a, params),
            CExpr::Unary(UnOp::Round { to, .. }, a) => format!("round({}, {to})", self.expr(a, params)),
            CExpr::Round(RoundOp::Mul { to, .. }, a, b) => {
                format!("round({} * {}, {to})", self.expr(a, params), self.expr(b, params))
            }
            CExpr::Round(RoundOp::Div { to, .. }, a, b) => {
                format!("round({} / {}, {to})", self.expr(a, params), self.expr(b, params))
            }
            // Le passage d'une date à un instant ne s'écrit pas dans la source.
            CExpr::Unary(UnOp::DayLocal | UnOp::FromLocal, a) => self.expr(a, params),
            CExpr::Unary(UnOp::DateOf, a) => format!("date({})", self.expr(a, params)),
            CExpr::Unary(UnOp::Extract(part), a) => format!("extract({} from {})", part.name(), self.expr(a, params)),
            CExpr::Unary(UnOp::Trunc(u), a) => format!("date_trunc('{}', {})", u.name(), self.expr(a, params)),
            CExpr::Unary(UnOp::Upper, a) => format!("upper({})", self.expr(a, params)),
            CExpr::Unary(UnOp::Trim, a) => format!("trim({})", self.expr(a, params)),
            CExpr::Unary(UnOp::TrimAscii, a) => format!("trim_ascii({})", self.expr(a, params)),
            CExpr::Unary(UnOp::StripAlnum, a) => format!("strip_alnum({})", self.expr(a, params)),
            CExpr::Unary(UnOp::WordCount, a) => format!("word_count({})", self.expr(a, params)),
            CExpr::Unary(UnOp::Unaccent, a) => format!("unaccent({})", self.expr(a, params)),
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
            CExpr::Json(r, a) => {
                let path = r.pointer.replace('\'', "''");
                match r.kind {
                    JsonKind::Decimal(s) => format!("json_decimal({}, '{path}', {s})", self.expr(a, params)),
                    k => format!("{}({}, '{path}')", k.name(), self.expr(a, params)),
                }
            }
            CExpr::Concat(v) => v.iter().map(|x| self.expr(x, params)).collect::<Vec<_>>().join(" || "),
            CExpr::Text(f, v) => format!(
                "{}({})",
                match f {
                    crate::ir::TextFn::Replace => "replace",
                    crate::ir::TextFn::Substring => "substring",
                    crate::ir::TextFn::SplitPart => "split_part",
                    crate::ir::TextFn::Strpos => "strpos",
                },
                v.iter().map(|x| self.expr(x, params)).collect::<Vec<_>>().join(", ")
            ),
            CExpr::Ext(f, v) => format!(
                "{}({})",
                f.name,
                v.iter().map(|x| self.expr(x, params)).collect::<Vec<_>>().join(", ")
            ),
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
            | CExpr::InList(a, _)
            | CExpr::Json(_, a) => self.sub(a, params, depth),
            CExpr::Coalesce(a, b)
            | CExpr::Cmp(_, a, b)
            | CExpr::Contains(a, b)
            | CExpr::ContainsAll(a, b)
            | CExpr::StartsWith(a, b)
            | CExpr::Only(a, b) => {
                self.sub(a, params, depth);
                self.sub(b, params, depth);
            }
            CExpr::And(v) | CExpr::Or(v) | CExpr::Concat(v) | CExpr::Text(_, v) | CExpr::Ext(_, v) => {
                v.iter().for_each(|x| self.sub(x, params, depth))
            }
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
            let line = match &g.each {
                Some(e) => format!(
                    "JsonEach over {} at '{}', at most {JSON_EACH_MAX_ROWS} rows",
                    self.expr(&e.doc, params),
                    e.pointer
                ),
                None => {
                    let step = match &g.step {
                        Some(e) => format!(", {}", self.expr(e, params)),
                        None => String::new(),
                    };
                    // Bornes littérales : le nombre de valeurs est connu.
                    let int = |e: &CExpr| match e {
                        CExpr::Const(Value::Int(n)) => Some(i128::from(*n)),
                        _ => None,
                    };
                    let values = match (int(&g.first), int(&g.last), g.step.as_ref().map_or(Some(1), int)) {
                        (Some(a), Some(b), Some(st)) if st > 0 => format!(
                            "at most {SERIES_MAX_VALUES} values ({} here)",
                            ((b - a) / st + 1).max(0)
                        ),
                        _ => format!("at most {SERIES_MAX_VALUES} values"),
                    };
                    format!(
                        "Series generate_series({}, {}{step}), {values}",
                        self.expr(&g.first, params),
                        self.expr(&g.last, params)
                    )
                }
            };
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
                // Page fusionnée (issue #12) : un intervalle par ligne de la
                // table d'avant, fusionnés dans l'ordre de la vue.
                _ if q.merge && i == q.lead() => "Merge (one range per row above, in the view's order) ",
                (false, _) => "",
                (_, true) => "Lookup (left) ",
                (_, false) => "Lookup ",
            };
            // Dit en clair ce qu'une unité ordinaire n'aurait pas le droit de faire.
            let note = if s.unbounded { self.scan_note } else { "" };
            let line = match &s.access {
                Access::Point { id } => format!(
                    "{prefix}PointGet {} where id = {}",
                    self.step_name(s),
                    self.expr(id, params)
                ),
                Access::Scan => format!("{prefix}FullScan {} in primary key order{note}", self.step_name(s)),
                Access::Search {
                    search,
                    eq,
                    query,
                    order,
                    geo,
                    ..
                } => {
                    let x = &t.searches[*search];
                    let tree = self.p.schema.trees[x.tree].clone();
                    self.indexes.insert(tree.clone());
                    let mut conds: Vec<String> = x
                        .part
                        .iter()
                        .zip(eq)
                        .map(|(k, e)| format!("{} = {}", t.cols[k.col].name, self.expr(e, params)))
                        .collect();
                    let cols: Vec<&str> = x.cols.iter().map(|&c| t.cols[c].name.as_str()).collect();
                    match geo {
                        Some(g) => {
                            let args: Vec<String> = g.args.iter().map(|a| self.expr(a, params)).collect();
                            let f = match g.shape {
                                GeoShape::Within => "within",
                                GeoShape::Inside => "inside",
                            };
                            conds.push(format!("{f}({}, {})", cols.join(", "), args.join(", ")));
                        }
                        None => conds.push(format!("matches({}, {})", cols.join(", "), self.expr(query, params))),
                    }
                    let (verb, how) = match (order, geo.is_some()) {
                        (SearchOrder::Rank, _) => ("Search", "every match read, ranked (rank desc, id desc)"),
                        (SearchOrder::Recent, false) => ("Search", "newest first (id desc)"),
                        (SearchOrder::Recent, true) => {
                            ("GeoSearch", "every row of the area read, newest first (id desc)")
                        }
                        (SearchOrder::Distance, _) => ("GeoSearch", "nearest first (distance, id), in growing rings"),
                    };
                    format!(
                        "{prefix}{verb} {} using {tree} where {}, {how}",
                        self.step_name(s),
                        conds.join(" and "),
                    )
                }
                Access::Range {
                    index,
                    eq,
                    lo,
                    hi,
                    prefix: starts,
                    at_most_one,
                    ..
                } => {
                    let ix = if s.counted {
                        &t.counts[*index]
                    } else {
                        &t.indexes[*index]
                    };
                    let tree = self.p.schema.trees[ix.tree].clone();
                    self.indexes.insert(tree.clone());
                    let mut conds: Vec<String> = ix
                        .cols
                        .iter()
                        .zip(eq)
                        .map(|(k, e)| format!("{} = {}", t.cols[k.col].name, self.expr(e, params)))
                        .collect();
                    if let Some(k) = ix.cols.get(eq.len()) {
                        if let Some(e) = starts {
                            conds.push(format!("starts_with({}, {})", t.cols[k.col].name, self.expr(e, params)));
                        }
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
                        match (s.counted, s.index_only) {
                            (true, _) => "CountedRange",
                            (false, true) => "IndexOnlyRange",
                            (false, false) => "IndexRange",
                        },
                        self.step_name(s),
                        if conds.is_empty() { "" } else { " where " },
                        conds.join(" and "),
                        if *at_most_one { " (at most one row)" } else { "" }
                    )
                }
            };
            self.line(depth, line);
            if let Some(pf) = &s.prefilter
                && let [PreTerm::Prefix { via, .. }] = pf.terms.as_slice()
            {
                let v = self.p.schema.trees[t.indexes[*via].tree].clone();
                self.indexes.insert(v.clone());
                self.line(
                    depth + 1,
                    format!(
                        "Preselect by prefix using {v}: the rows whose text starts with the value are read by id, in the order of the index, when they are few (at most {}, fewer in a small table); else the range is read as written, filtered",
                        crate::ir::PREFILTER_MAX_ROWS
                    ),
                );
            } else if let Some(pf) = &s.prefilter {
                let mut by: Vec<String> = Vec::new();
                for term in &pf.terms {
                    let (table, search, then) = match term {
                        PreTerm::Free(_) | PreTerm::Prefix { .. } => continue,
                        PreTerm::Own { search, .. } => (s.table, *search, None),
                        PreTerm::Joined { step, search, via, .. } => (q.steps[*step].table, *search, Some(*via)),
                    };
                    let tree = self.p.schema.trees[self.p.schema.tables[table].searches[search].tree].clone();
                    self.indexes.insert(tree.clone());
                    match then {
                        Some(via) => {
                            let v = self.p.schema.trees[t.indexes[via].tree].clone();
                            self.indexes.insert(v.clone());
                            by.push(format!("{tree} then {v}"));
                        }
                        None => by.push(tree),
                    }
                }
                self.line(
                    depth + 1,
                    format!(
                        "Preselect by trigrams using {}: the rows that can match are read by id, in the order of the index, when they are few (at most {}, fewer in a small table); else, or for an empty searched text, the range is read as written",
                        by.join(", "),
                        crate::ir::PREFILTER_MAX_ROWS
                    ),
                );
            }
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
        // Issue #4 : le coût de la page N se dit d'avance.
        if let (Some(nb), Some(n)) = (q.numbered, q.page) {
            // Rapport n° 83, m7 : les lignes sautées sont celles qui passent
            // les conditions ; trouvées sous un filtre, les lignes lues en
            // chemin comptent aussi dans le budget de lecture.
            let size = q.page_max.unwrap_or(n);
            let times = match q.page_max {
                Some(m) => format!("the page size ({n} by default, up to {m})"),
                None => n.to_string(),
            };
            self.line(
                depth,
                format!(
                    "Page number 1 to {} (`page`): page N passes over the (N − 1) × {times} matching rows before it, at most {} matching rows; under a filter, the rows read to find them also count against the read budget",
                    nb.max,
                    (nb.max - 1) * size
                ),
            );
        }
    }
}

/// Borne des lignes lues par une requête, quand elle est connue.
fn bound(q: &Query) -> Option<u64> {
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
    // Sous une suite, chaque table est lue une fois par valeur. Une
    // recherche lit selon les mots cherchés.
    if q.series.is_some() || q.steps.iter().any(|s| matches!(s.access, Access::Search { .. })) {
        return None;
    }
    // Page fusionnée : une lecture d'index par ligne de la table qui
    // l'ouvre, sans borne connue d'avance.
    if q.merge {
        return None;
    }
    // La table menante ; celles qui la précèdent sont lues une fois chacune.
    let li = q.lead();
    let lead = q.steps.get(li)?;
    let filtered = q.steps.iter().any(|s| !s.on.is_empty() || !s.post.is_empty());
    let driving = if lead.single() {
        1
    } else if !q.grouped && q.sort.is_empty() && !filtered {
        // La plus grande page que l'appelant peut demander, et les pages
        // qu'une page numérotée saute (issue #4).
        let size = q.page_max.or(q.page).or(q.limit)?;
        let skipped = q.numbered.map_or(0, |nb| (nb.max - 1) * size);
        size + skipped + 1
    } else {
        return None;
    };
    if !q.steps[li + 1..].iter().all(Step::single) {
        return None;
    }
    let mut total = li as u64 + driving * (q.steps.len() - li) as u64;
    for e in &q.project {
        if let CExpr::Array(sub) | CExpr::Scalar(sub) = e {
            total += driving * bound(sub)?;
        }
    }
    Some(total)
}

/// Borne des lignes lues par une action d'ingestion simple : chacune de ses
/// requêtes est un `insert ... select` mené par `json_each` dont chaque
/// table jointe rend une ligne au plus et qu'aucun `exists` ne suit ; sa
/// règle et ses autres instructions ne lisent aucune table. Chaque élément
/// compte pour une ligne, chaque table jointe pour une de plus. Sinon,
/// `None` (la borne dépend des données).
fn ingest_bound(a: &Action) -> Option<u64> {
    let reads = |e: &CExpr| {
        let mut t = BTreeSet::new();
        expr_tables(e, &mut t);
        !t.is_empty()
    };
    if let Policy::Expr(e) = &a.policy
        && reads(e)
    {
        return None;
    }
    let mut total = 0u64;
    for st in &a.stmts {
        match st {
            CStmt::InsertSelect { query: q, upsert, .. } => {
                q.series.as_ref()?.each.as_ref()?;
                let simple = q.pre.iter().chain(q.series_exprs()).all(|e| !reads(e))
                    && q.steps
                        .iter()
                        .all(|s| s.single() && s.on.iter().chain(&s.post).all(|e| !reads(e)))
                    && q.project.iter().all(|e| !reads(e));
                if !simple {
                    return None;
                }
                // Une mise à jour sur conflit lit la ligne de la clé.
                total += JSON_EACH_MAX_ROWS as u64 * (1 + q.steps.len() as u64 + u64::from(upsert.is_some()));
            }
            CStmt::InsertValues { upsert: Some(_), .. } => total += 1,
            CStmt::LetSelect { .. } | CStmt::Update { .. } | CStmt::Delete { .. } => return None,
            CStmt::Check { cond: e, .. } | CStmt::Let { expr: e, .. } if reads(e) => return None,
            _ => {}
        }
    }
    (total > 0).then_some(total)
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
        aliases: Vec::new(),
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
    // Appels par ligne : après le tri, `limit` et la page, sur les seules
    // lignes rendues.
    for (e, f) in v.query.project.iter().zip(&v.out) {
        if let CExpr::Ext(func, _) = e {
            let text = ex.expr(e, &v.params);
            ex.line(
                0,
                format!(
                    "Call {text} as {} (ext/{}): once per rendered row, after `limit` and the page; at most {} per read, all under view_fuel {}",
                    f.name,
                    func.module_name,
                    v.rows_max(),
                    func.view_fuel
                ),
            );
        }
    }
    // `sort (...)` (tranche 3) : le plan de chaque tri que l'appelant peut
    // choisir, chacun avec son index.
    for (key, sv) in &v.sorts {
        ex.line(0, format!("Sort `{key}` (parameter `sort={key}`)"));
        ex.query(&sv.query, &sv.params, 1);
    }
    // Filtres facultatifs servis par un index (28 décembre 2026) : le plan
    // de la variante prise quand le paramètre est donné.
    fn variants(ex: &mut Ex<'_>, v: &View, depth: usize, given: &str) {
        for (p, fv) in &v.filtered {
            let name = &v.params[*p].name;
            let given = if given.is_empty() {
                format!("`:{name}`")
            } else {
                format!("{given} and `:{name}`")
            };
            ex.line(
                depth,
                format!("When {given} is not null (optional filter served by an index)"),
            );
            ex.query(&fv.query, &fv.params, depth + 1);
            variants(ex, fv, depth + 1, &given);
        }
    }
    variants(&mut ex, v, 0, "");
    for (key, sv) in &v.sorts {
        if !sv.filtered.is_empty() {
            ex.line(0, format!("Sort `{key}`, with an optional filter"));
            variants(&mut ex, sv, 1, "");
        }
    }
    let rows_read_bound = v
        .sorts
        .iter()
        .fold(bound(&v.query), |b, (_, sv)| match (b, bound(&sv.query)) {
            (Some(a), Some(c)) => Some(a.max(c)),
            _ => None,
        });
    Some(Explain {
        plan: ex.lines,
        indexes: ex.indexes.into_iter().collect(),
        rows_read_bound,
        full_scan: v.policy == Policy::Operator && {
            let mut scans = BTreeSet::new();
            query_scans(p, &v.query, &mut scans);
            !scans.is_empty()
        },
        declared_scan: v.declared_scan(),
        ext_calls_bound: Some(v.calls_max()).filter(|n| *n > 0),
    })
}

/// Plan d'une action : sa règle, puis chaque instruction dans l'ordre, avec
/// le plan de sa requête. Une instruction `in batches` est dite telle, avec
/// les bornes d'un lot.
pub fn explain_action(p: &Program, action: &str) -> Option<Explain> {
    let a = &p.actions[p.action(action)?];
    let mut slots = Vec::new();
    if let Policy::Expr(e) = &a.policy {
        collect_expr_slots(e, &mut slots);
    }
    for st in &a.stmts {
        match st {
            CStmt::Check { cond, .. } => collect_expr_slots(cond, &mut slots),
            CStmt::LetSelect { query, .. }
            | CStmt::InsertSelect { query, .. }
            | CStmt::Update { query, .. }
            | CStmt::Delete { query, .. } => collect_slots(query, &mut slots),
            CStmt::Let { expr, .. } => collect_expr_slots(expr, &mut slots),
            _ => {}
        }
    }
    let mut ex = Ex {
        p,
        slots,
        lines: Vec::new(),
        indexes: BTreeSet::new(),
        scan_note: " (full scan, operator only)",
        aliases: Vec::new(),
    };
    // Une table lue deux fois : chaque emplacement est nommé par son alias.
    for (slot, name) in &a.aliases {
        let Some(Some(t)) = ex.slots.get(*slot).copied() else {
            continue;
        };
        if ex.slots.iter().filter(|x| **x == Some(t)).count() > 1 {
            if ex.aliases.len() <= *slot {
                ex.aliases.resize(*slot + 1, None);
            }
            ex.aliases[*slot] = Some(name.clone());
        }
    }
    // Paramètres, puis variables `let` : le rang d'un `:nom` compilé.
    let names: Vec<ParamDef> = a.params.iter().chain(&a.lets).cloned().collect();
    match &a.policy {
        Policy::Public => ex.line(0, "Policy public".into()),
        Policy::Authenticated => ex.line(0, "Policy authenticated".into()),
        Policy::Operator => ex.line(0, "Policy operator".into()),
        Policy::Expr(e) => {
            ex.line(0, format!("Policy {}", a.policy_text));
            ex.sub(e, &names, 1);
        }
    }
    let let_name = |i: usize| names.get(i).map_or("?", |d| d.name.as_str()).to_string();
    for st in &a.stmts {
        let table = |t: usize| p.schema.tables[t].name.clone();
        // Une instruction par lots : ce qu'un lot fait au plus, et quand.
        let batched = match st.batch() {
            Some(_) => {
                let pace = match st {
                    CStmt::InsertSelect { query, .. } | CStmt::Update { query, .. } | CStmt::Delete { query, .. }
                        if query.page.is_some() =>
                    {
                        format!(
                            "at most {BATCH_ROWS} rows and {} ms per batch, cursor on the index key",
                            BATCH_MICROS / 1000
                        )
                    }
                    _ => "at most one row".to_string(),
                };
                format!(" in batches: the first in the action, the rest after it commits ({pace})")
            }
            None => String::new(),
        };
        match st {
            CStmt::Check { cond, code } => {
                let text = ex.expr(cond, &names);
                ex.line(0, format!("Check {text} else '{code}'"));
                ex.sub(cond, &names, 1);
            }
            CStmt::InsertValues { table: t, upsert, .. } => {
                ex.line(0, format!("Insert into {} (one row)", table(*t)));
                if let Some(u) = upsert {
                    ex.line(1, format!("Upsert {}", upsert_text(p, *t, u)));
                }
            }
            CStmt::LetSelect { param, query } => {
                ex.line(0, format!("Let {} = select", let_name(*param)));
                ex.query(query, &names, 1);
            }
            CStmt::InsertSelect {
                table: t,
                query,
                upsert,
                ..
            } => {
                ex.line(0, format!("Insert into {} from select{batched}", table(*t)));
                if let Some(u) = upsert {
                    ex.line(1, format!("Upsert {}", upsert_text(p, *t, u)));
                }
                ex.query(
                    &Query {
                        page: None,
                        ..query.clone()
                    },
                    &names,
                    1,
                );
            }
            CStmt::Update { table: t, query, .. } => {
                ex.line(0, format!("Update {}{batched}", table(*t)));
                ex.query(
                    &Query {
                        page: None,
                        ..query.clone()
                    },
                    &names,
                    1,
                );
            }
            CStmt::Delete { table: t, query, .. } => {
                ex.line(0, format!("Delete from {}{batched}", table(*t)));
                ex.query(
                    &Query {
                        page: None,
                        ..query.clone()
                    },
                    &names,
                    1,
                );
            }
            CStmt::Let { param, expr } => {
                let text = ex.expr(expr, &names);
                ex.line(0, format!("Let {} = {text}", let_name(*param)));
                ex.sub(expr, &names, 1);
            }
            CStmt::LetToken { param } => ex.line(0, format!("Let {} = random_token()", let_name(*param))),
            CStmt::LetCode { param, digits } => ex.line(0, format!("Let {} = random_code({digits})", let_name(*param))),
            CStmt::LetExtern {
                param,
                func,
                args,
                early,
            } => {
                let list: Vec<String> = args.iter().map(|a| ex.expr(a, &names)).collect();
                ex.line(
                    0,
                    format!(
                        "Let {} = {}({}) in ext/{}, {}",
                        let_name(*param),
                        func.name,
                        list.join(", "),
                        func.module_name,
                        if *early {
                            "before the transaction (arguments from the input only)"
                        } else {
                            "in the transaction (an argument comes from a read; holds the write thread)"
                        }
                    ),
                );
            }
            CStmt::Signup { param } => ex.line(0, format!("Let {} = auth_signup(...)", let_name(*param))),
            CStmt::Login { param } => ex.line(0, format!("Let {} = auth_login(...)", let_name(*param))),
            CStmt::SetPassword { .. } => ex.line(0, "Call auth_set_password(...)".into()),
            CStmt::RevokeTokens { .. } => ex.line(0, "Call auth_revoke_tokens(...)".into()),
            CStmt::Perform { name, .. } => ex.line(0, format!("Perform {name}, after the action commits")),
            CStmt::Return { items } => {
                let list: Vec<&str> = items.iter().map(|i| i.0.as_str()).collect();
                ex.line(0, format!("Return {}", list.join(", ")));
            }
        }
    }
    let mut scans = BTreeSet::new();
    for st in &a.stmts {
        if let CStmt::LetSelect { query, .. }
        | CStmt::InsertSelect { query, .. }
        | CStmt::Update { query, .. }
        | CStmt::Delete { query, .. } = st
        {
            query_scans(p, query, &mut scans);
        }
    }
    Some(Explain {
        plan: ex.lines,
        indexes: ex.indexes.into_iter().collect(),
        rows_read_bound: ingest_bound(a),
        full_scan: a.policy == Policy::Operator && !scans.is_empty(),
        declared_scan: false,
        ext_calls_bound: None,
    })
}

pub fn explain_json(e: &Explain) -> String {
    format!(
        "{{\"plan\":{},\"indexes\":{},\"rows_read_bound\":{}{}{}}}",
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
        },
        e.ext_calls_bound
            .map(|n| format!(",\"extension_calls_bound\":{n}"))
            .unwrap_or_default()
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
    if let Some(n) = e.ext_calls_bound {
        out.push_str(&format!("extension calls at most: {n} per read\n"));
    }
    out
}

/// La note d'une vue qui lit une table sans le prédicat que la plupart des
/// autres lui appliquent (banc n° 2, 11 décembre 2026) : une ligne, rendue
/// par `lingot check` et par l'outil `lingot_check`. Pas un refus : la vue
/// peut être voulue.
/// Bornes `[extensions]` qui se contredisent (rapport n° 63, m7) : une
/// ligne chacune, rendue par `lingot check`, `lingot access` et l'outil
/// `lingot_check`. Pas un refus : chaque valeur est admise seule ; mais
/// l'agent l'apprenait à l'exécution, par un `too_costly`.
pub fn extension_notes(p: &Program) -> Vec<String> {
    let mut out = Vec::new();
    if p.externs.is_empty() {
        return out;
    }
    let (e, c) = (&p.config.ext, &p.config);
    let takes = |ty: ColType| p.externs.iter().any(|f| f.params.iter().any(|x| x.1 == ty));
    let gives = |ty: ColType| p.externs.iter().any(|f| f.ret == ty);
    let files = takes(ColType::File) || gives(ColType::File) || p.downloads.iter().any(|d| d.through.is_some());
    let mut over_memory = |key: &str, bytes: usize, used: bool| {
        if used && bytes > e.memory_bytes {
            out.push(format!(
                "`[extensions] {key}` ({bytes} bytes) is over `[extensions] memory_bytes` ({} bytes): a value of that size never fits the memory of a call, which stops with `too_costly`; raise `memory_bytes` to several times `{key}`, or lower `{key}`",
                e.memory_bytes
            ));
        }
    };
    over_memory("file_bytes", e.file_bytes, files);
    over_memory("text_bytes", e.text_bytes, takes(ColType::Text) || gives(ColType::Text));
    over_memory("json_bytes", e.json_bytes, takes(ColType::Json) || gives(ColType::Json));
    if takes(ColType::File) && e.file_bytes > c.max_file_bytes && e.file_bytes != ExtBounds::default().file_bytes {
        out.push(format!(
            "`[extensions] file_bytes` ({} bytes) is over `[uploads] max_file_bytes` ({} bytes): no uploaded file is larger than `max_file_bytes`, so a function never receives more; raise `max_file_bytes` too if larger files are meant to be sent",
            e.file_bytes, c.max_file_bytes
        ));
    }
    if gives(ColType::File) {
        let quotas = [
            ("max_bytes", c.storage.max_bytes),
            ("max_account_bytes", c.storage.max_account_bytes),
        ];
        for (key, quota) in quotas {
            if let Some(q) = quota.filter(|q| (e.file_bytes as u64) > *q) {
                out.push(format!(
                    "`[extensions] file_bytes` ({} bytes) is over `[storage] {key}` ({q} bytes): a file of that size returned by a function is refused when it is stored (`quota_exceeded`)",
                    e.file_bytes
                ));
            }
        }
    }
    out
}

/// `unguarded (T)` déclaré sur une vue qui garde chacune de ses lectures
/// de `T` (rapport n° 63, m13) : une ligne par déclaration.
/// Ligne de `lingot check` (rapport n° 66) : les rôles globaux prouvés et le
/// nombre d'actions que chacun couvre. `None` sans rôle prouvé.
/// Rapport n° 67 (m1) : les actions qui fixent le mot de passe d'un compte
/// qu'elles ne contrôlent pas, sans exiger elles-mêmes le rôle `role` : qui
/// les appelle entre sous le compte d'un porteur.
pub fn password_takers(p: &Program, role: &str) -> Vec<String> {
    p.password_setters
        .iter()
        .filter(|s| !s.1.iter().any(|r| r == role))
        .map(|s| s.0.clone())
        .collect()
}

pub fn global_roles_line(p: &Program) -> Option<String> {
    if p.global_roles.is_empty() {
        return None;
    }
    let each: Vec<String> = p
        .global_roles
        .iter()
        .map(|(role, actions)| {
            format!(
                "{role} ({} action{})",
                actions.len(),
                if actions.len() == 1 { "" } else { "s" }
            )
        })
        .collect();
    // Rapport n° 67 (m1) : la ligne n'affirme pas plus que la preuve.
    let mut takers: Vec<String> = Vec::new();
    for (role, _) in &p.global_roles {
        for t in password_takers(p, role) {
            if !takers.contains(&t) {
                takers.push(t);
            }
        }
    }
    let caveat = if takers.is_empty() {
        String::new()
    } else {
        format!(
            "; reached without the role through `{}`, which set{} the password of any account under `unscoped (auth_user)`",
            takers.join("`, `"),
            if takers.len() == 1 { "s" } else { "" }
        )
    };
    Some(format!(
        "global roles proven: {} (a holder writes any row these actions name; `lingot access` lists them{caveat})",
        each.join(", ")
    ))
}

/// Banc n° 4 (14 décembre 2026) : une action `public` sans débit déclaré,
/// qui écrit ou juge une entrée (`check`). N'importe qui l'appelle sans
/// borne : remplir une table, essayer des codes. Les actions qui passent
/// par `auth_signup` ou `auth_login` ont déjà leur limite par adresse. La
/// note porte la ligne à écrire.
pub fn unlimited_public_notes(p: &Program) -> Vec<String> {
    // (action, ligne à écrire).
    let lines: Vec<(&str, String)> = p
        .actions
        .iter()
        .filter(|a| {
            a.builtin.is_none()
                && a.policy == Policy::Public
                && a.limit.is_none()
                && a.auth.signup.is_none()
                && a.auth.login.is_none()
        })
        .filter_map(|a| {
            let writes = a.stmts.iter().any(|s| {
                matches!(
                    s,
                    CStmt::InsertValues { .. }
                        | CStmt::InsertSelect { .. }
                        | CStmt::Update { .. }
                        | CStmt::Delete { .. }
                        | CStmt::SetPassword { .. }
                        | CStmt::RevokeTokens { .. }
                        | CStmt::Perform { .. }
                )
            });
            let checks = a.stmts.iter().any(|s| matches!(s, CStmt::Check { .. }));
            if !writes && !checks {
                return None;
            }
            let rest = a.policy_text.strip_prefix("public").unwrap_or("");
            let limit = if checks {
                "limit 10 failures per interval '10 minutes'"
            } else {
                "limit 30 per interval '1 minute'"
            };
            Some((a.name.as_str(), format!("`policy {}: public {limit}{rest};`", a.name)))
        })
        .collect();
    if lines.is_empty() {
        return Vec::new();
    }
    // Une seule note, six lignes au plus : une vitrine de treize actions
    // publiques ne remplit pas la sortie de `lingot check`.
    const SHOWN: usize = 6;
    let shown: Vec<&str> = lines.iter().take(SHOWN).map(|l| l.1.as_str()).collect();
    let more: Vec<String> = lines.iter().skip(SHOWN).map(|l| format!("`{}`", l.0)).collect();
    let subject = match lines.as_slice() {
        [one] => format!(
            "action `{}` is `public`, writes or judges what an anonymous caller sends, and declares no limit",
            one.0
        ),
        _ => format!(
            "{} `public` actions write or judge what an anonymous caller sends, and declare no limit",
            lines.len()
        ),
    };
    vec![format!(
        "{subject}: anyone calls {} without bound; add one to the rule, {}{} (per client address; `failures` counts refused calls only, for an action that judges a code or a token; without it every call counts; beyond: 429 `rate_limited`; `lingot://recettes/debit`)",
        if lines.len() == 1 { "it" } else { "them" },
        shown.join(" "),
        if more.is_empty() {
            String::new()
        } else {
            format!(", and the same for {}", more.join(", "))
        }
    )]
}

/// Rapport n° 70 : ce qu'un débit déclaré ou une suite laisse à dire.
///
/// - A-M2 : au-delà de `LIMIT_EXACT` appels, le compte se tient par
///   périodes d'un trente-et-unième de fenêtre ; quand la période dépasse la
///   minute, un refus peut durer nettement plus qu'un compte exact.
/// - A-m4 : `failures` sur une vue qui rend une liste ne compte rien (une
///   liste vide est une réponse).
/// - A-m5 : la borne d'une suite lue dans un paramètre, sur une vue
///   `public` : l'appelant choisit jusqu'à 1 000 valeurs par lecture.
pub fn declared_notes(p: &Program) -> Vec<String> {
    let mut out = Vec::new();
    let span = |micros: i64| {
        let s = (micros + 30) / 31 / 1_000_000;
        if s >= 60 {
            format!("{} minutes", (s + 59) / 60)
        } else {
            format!("{s} seconds")
        }
    };
    let limits = p
        .views
        .iter()
        .map(|v| ("view", v.name.as_str(), &v.limit))
        .chain(p.actions.iter().map(|a| ("action", a.name.as_str(), &a.limit)));
    for (kind, name, limit) in limits {
        let Some(l) = limit else { continue };
        if l.count > crate::ir::LIMIT_EXACT && l.micros / 31 >= 60_000_000 {
            out.push(format!(
                "the limit of {kind} `{name}` (`limit {}`) is counted by periods of {} (a 31st of the window; up to {} calls per window the count is exact): never more than {} calls in the window, but a refused caller may wait up to {} more than an exact count would ask, and `Retry-After` says so; for an exact wait, lower the number or shorten the window",
                l.text(),
                span(l.micros),
                crate::ir::LIMIT_EXACT,
                l.count,
                span(l.micros),
            ));
        }
    }
    for v in &p.views {
        if let Some(l) = v.limit.as_ref().filter(|l| l.failures)
            && !v.returns_one
            && v.checks.is_empty()
        {
            let every = Limit {
                failures: false,
                ..l.clone()
            };
            out.push(format!(
                "the limit of view `{}` counts `failures`, but this view lists rows and has no `check`: an empty list is an answer, so nothing is ever counted; count every read, `policy {}: {};`",
                v.name,
                v.name,
                Limit::in_policy(Some(&every), &v.policy_text)
            ));
        }
        if v.policy != Policy::Public {
            continue;
        }
        let mut queries = Vec::new();
        data_queries(&v.query, &mut queries);
        let mut free: Vec<&str> = Vec::new();
        for g in queries
            .iter()
            .filter_map(|q| q.series.as_deref())
            .filter(|g| g.each.is_none())
        {
            for e in [&g.first, &g.last].into_iter().chain(&g.step) {
                crate::compile::visit_expr_ref(e, &mut |x| {
                    if let CExpr::Param(i) = x
                        && let Some(def) = v.params.get(*i)
                        && !v
                            .checks
                            .iter()
                            .any(|k| crate::compile::any_expr(&k.cond, &|y| *y == CExpr::Param(*i)))
                        && !free.contains(&def.name.as_str())
                    {
                        free.push(&def.name);
                    }
                });
            }
        }
        for name in free {
            out.push(format!(
                "view `{}` is `public` and a bound of its `generate_series` is the parameter `:{name}`: any caller asks for up to {SERIES_MAX_VALUES} values, and each one costs a read of the joined tables (per row, inside an `array(...)`); bound it before the `select`, `check :{name} between 0 and 31 else 'bad_{name}'`, or write the bounds as literals",
                v.name
            ));
        }
    }
    out
}

pub fn unneeded_unguarded_notes(p: &Program) -> Vec<String> {
    let mut out: Vec<String> = p.role_notes.clone();
    out.extend(
        p.unguarded_unneeded
        .iter()
        .map(|(view, table)| {
            format!(
                "view `{view}` declares `unguarded ({table})`, but each of its reads of `{table}` is guarded (by the predicate other views apply, or by `= session.user_id`): remove `{table}` from `unguarded`; left there, it would silence the note the day the guard is removed"
            )
        }),
    );
    out
}

pub fn unguarded_note(u: &Unguarded) -> String {
    if let Some(tie) = &u.tie {
        return format!(
            "view `{}` reads `{}` without `{}`, which {} other views apply to it; its rule already calls `{}` on a parameter, but nothing ties the rows of `{}` it reads to that parameter: add `{tie}` to its `where`; if the view reads them all on purpose, say so in its rule, `policy {}: <rule> unguarded ({});`",
            u.view, u.table, u.predicate, u.by, u.predicate, u.table, u.view, u.table
        );
    }
    format!(
        "view `{}` reads `{}` without `{}`, which {} other views apply to it: if its rows are not meant for everyone, add the predicate; if the view reads them all on purpose, say so in its rule, `policy {}: <rule> unguarded ({});`; `lingot access` lists what each rule lets read",
        u.view, u.table, u.predicate, u.by, u.view, u.table
    )
}

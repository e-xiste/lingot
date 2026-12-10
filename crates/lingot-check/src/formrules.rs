//! Règles d'un formulaire `ui="form"` vérifiées dans le navigateur
//! (interface riche, tranche 1, 9 décembre 2026).
//!
//! Le module `form` juge un champ à sa sortie avec ce que Lingot sait déjà
//! de l'action : la forme d'un paramètre (`int`, `id`, `decimal(s)`,
//! `date`), un paramètre requis qui ne peut pas être vide, et les `check`
//! qui ne lisent que ce paramètre (`length(:p)` borné, `:n` borné pour un
//! entier, `only(:p, '...')`). Le serveur reste juge : une règle qu'on ne
//! sait pas traduire n'est pas envoyée, et le navigateur n'empêche jamais
//! l'envoi. Le texte affiché est le message `ui="error"` du champ, celui que
//! le serveur rendrait : aucun texte n'est écrit ici.

use crate::ir::{Action, CExpr, CStmt};
use lingot_store::value::{ColType, Value};
use lingot_syntax::ast::CmpOp;

#[derive(Default)]
struct Rule {
    /// Vide refusé.
    empty: bool,
    /// Forme, en expression régulière (sans ancres).
    pattern: Option<String>,
    min: Option<i64>,
    max: Option<i64>,
    lo: Option<i64>,
    hi: Option<i64>,
    only: Option<String>,
}

/// Une borne d'un `check` sur un seul paramètre.
enum Atom {
    Len(CmpOp, i64),
    Num(CmpOp, i64),
    Only(String),
}

fn int(e: &CExpr) -> Option<i64> {
    match e {
        CExpr::Const(Value::Int(n)) => Some(*n),
        _ => None,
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

/// Les bornes d'une condition, toutes sur le même paramètre : `None` si
/// une partie ne se traduit pas.
fn atoms(cond: &CExpr, param: &mut Option<usize>, out: &mut Vec<Atom>) -> Option<()> {
    let mut same = |i: usize| match param {
        Some(p) if *p != i => None,
        _ => {
            *param = Some(i);
            Some(())
        }
    };
    match cond {
        CExpr::And(parts) => {
            for p in parts {
                atoms(p, param, out)?;
            }
            Some(())
        }
        CExpr::Cmp(op, a, b) => {
            let (op, x, n) = match (int(a), int(b)) {
                (None, Some(n)) => (*op, a.as_ref(), n),
                (Some(n), None) => (flip(*op), b.as_ref(), n),
                _ => return None,
            };
            if matches!(op, CmpOp::Ne) {
                return None;
            }
            match x {
                CExpr::Length(p) => match p.as_ref() {
                    CExpr::Param(i) => {
                        same(*i)?;
                        out.push(Atom::Len(op, n));
                        Some(())
                    }
                    _ => None,
                },
                CExpr::Param(i) => {
                    same(*i)?;
                    out.push(Atom::Num(op, n));
                    Some(())
                }
                _ => None,
            }
        }
        CExpr::Only(a, b) => match (a.as_ref(), b.as_ref()) {
            (CExpr::Param(i), CExpr::Const(Value::Text(t))) => {
                same(*i)?;
                out.push(Atom::Only(t.to_string()));
                Some(())
            }
            _ => None,
        },
        _ => None,
    }
}

/// `(min, max)` d'une comparaison `x op n`.
fn bounds(op: CmpOp, n: i64) -> (Option<i64>, Option<i64>) {
    match op {
        CmpOp::Eq => (Some(n), Some(n)),
        CmpOp::Ge => (Some(n), None),
        CmpOp::Gt => (n.checked_add(1), None),
        CmpOp::Le => (None, Some(n)),
        CmpOp::Lt => (None, n.checked_sub(1)),
        CmpOp::Ne => (None, None),
    }
}

fn tighten(lo: &mut Option<i64>, hi: &mut Option<i64>, (a, b): (Option<i64>, Option<i64>)) {
    if let Some(a) = a {
        *lo = Some(lo.map_or(a, |l| l.max(a)));
    }
    if let Some(b) = b {
        *hi = Some(hi.map_or(b, |h| h.min(b)));
    }
}

/// Chaîne JSON : guillemets, barre oblique inverse et contrôles échappés.
fn json_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Les règles des paramètres `fields` de l'action, en JSON :
/// `{"title":{"e":1,"min":1,"max":120}}`. Vide (`{}`) si rien ne se
/// traduit.
pub fn client_rules(action: &Action, fields: &[&str]) -> String {
    let mut rules: Vec<Rule> = action.params.iter().map(|_| Rule::default()).collect();
    for stmt in &action.stmts {
        let CStmt::Check { cond, .. } = stmt else { continue };
        let mut param = None;
        let mut found = Vec::new();
        if atoms(cond, &mut param, &mut found).is_none() {
            continue;
        }
        // Un `let` est aussi un `CExpr::Param`, rangé après les paramètres
        // (`check :n < 50` sur `let n = ...`) : il n'a pas de champ
        // (trouvé le 10 décembre 2026 : l'index dépassait, `lingot check`
        // s'arrêtait).
        let Some(i) = param.filter(|&i| i < action.params.len()) else {
            continue;
        };
        let ty = action.params[i].ty;
        let r = &mut rules[i];
        for a in found {
            match a {
                Atom::Len(op, n) if ty == ColType::Text => tighten(&mut r.min, &mut r.max, bounds(op, n)),
                Atom::Num(op, n) if ty == ColType::Int => tighten(&mut r.lo, &mut r.hi, bounds(op, n)),
                Atom::Only(t) if ty == ColType::Text => {
                    r.only = Some(match r.only.take() {
                        Some(o) => o.chars().filter(|c| t.contains(*c)).collect(),
                        None => t,
                    });
                }
                _ => {}
            }
        }
    }
    let mut out = String::from("{");
    for (i, p) in action.params.iter().enumerate() {
        if !fields.contains(&p.name.as_str()) {
            continue;
        }
        let r = &mut rules[i];
        r.pattern = match p.ty {
            ColType::Int => Some("-?[0-9]+".into()),
            ColType::Id => Some("[0-9]+".into()),
            ColType::Decimal(s) => Some(format!("-?[0-9]+(\\.[0-9]{{1,{s}}})?")),
            ColType::Date => Some("[0-9]{4}-[0-9]{2}-[0-9]{2}".into()),
            _ => None,
        };
        // Vide : refusé pour un paramètre requis qui n'est pas un texte ;
        // pour un texte, par une longueur minimale (`""` ou `null` la
        // manquent), sauf si un défaut non nul le remplace.
        r.empty = match p.ty {
            ColType::Text => r.min.is_some_and(|m| m >= 1) && (p.required || p.default == Value::Null),
            ColType::Bool | ColType::File | ColType::Json => false,
            _ => p.required,
        };
        let mut body = Vec::new();
        if r.empty {
            body.push("\"e\":1".to_string());
        }
        if let Some(pt) = &r.pattern {
            let mut s = String::from("\"p\":");
            json_str(pt, &mut s);
            body.push(s);
        }
        for (k, v) in [("min", r.min), ("max", r.max), ("lo", r.lo), ("hi", r.hi)] {
            if let Some(v) = v {
                body.push(format!("\"{k}\":{v}"));
            }
        }
        if let Some(o) = &r.only {
            let mut s = String::from("\"o\":");
            json_str(o, &mut s);
            body.push(s);
        }
        if body.is_empty() {
            continue;
        }
        if out.len() > 1 {
            out.push(',');
        }
        json_str(&p.name, &mut out);
        out.push_str(":{");
        out.push_str(&body.join(","));
        out.push('}');
    }
    out.push('}');
    out
}

//! Empreinte des instructions `in batches`.
//!
//! Un travail par lots vit plus longtemps que la requête qui l'a inscrit : la
//! source peut être rechargée, la base migrée, pendant qu'il attend. Il porte
//! l'empreinte de l'instruction telle qu'elle était compilée ; le serveur ne
//! l'exécute que si l'instruction du programme servi a la même. Sinon le
//! travail est clos, jamais exécuté avec un autre sens.
//!
//! L'empreinte couvre : le nom de l'action, le rang de l'instruction, sa forme
//! compilée (plan, index, expressions), le nom et le type des valeurs qu'elle
//! lit, et pour chaque table qu'elle touche son nom, ses colonnes, ses index
//! et les énumérations de ses colonnes. Une table sans rapport peut changer
//! sans la toucher, tant que le rang des tables lues reste le même.

use crate::compile::{expr_tables, query_tables};
use crate::ir::*;
use std::collections::BTreeSet;
use std::fmt::Write;

/// FNV-1a sur 64 bits, depuis `basis`.
fn fnv(bytes: &[u8], basis: u64) -> u64 {
    let mut h = basis;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Tables qu'une instruction d'écriture lit ou écrit.
fn tables(stmt: &CStmt) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    match stmt {
        CStmt::InsertSelect {
            table, query, defaults, ..
        } => {
            out.insert(*table);
            query_tables(query, &mut out);
            for v in defaults {
                if let InsertValue::Expr(e) = v {
                    expr_tables(e, &mut out);
                }
            }
        }
        CStmt::Update { table, query, sets, .. } => {
            out.insert(*table);
            query_tables(query, &mut out);
            sets.iter().for_each(|(_, e)| expr_tables(e, &mut out));
        }
        CStmt::Delete { table, query, .. } => {
            out.insert(*table);
            query_tables(query, &mut out);
        }
        _ => {}
    }
    out
}

fn type_text(schema: &Schema, ty: ColType, out: &mut String) {
    match ty {
        ColType::Enum(e) => {
            let _ = match schema.enums.get(e as usize) {
                Some((name, values)) => write!(out, "enum#{e} {name} {values:?}"),
                None => write!(out, "enum#{e}"),
            };
        }
        other => {
            let _ = write!(out, "{other:?}");
        }
    }
}

/// Ce que l'empreinte dit d'une table : tout ce dont dépend le sens d'un
/// indice de table, de colonne ou d'index dans une instruction compilée.
fn table_text(schema: &Schema, ti: usize, out: &mut String) {
    let t = &schema.tables[ti];
    let _ = writeln!(out, "table#{ti} {}", t.name);
    for (ci, c) in t.cols.iter().enumerate() {
        let _ = write!(out, "  col#{ci} {} ", c.name);
        type_text(schema, c.ty, out);
        let _ = write!(out, " not_null={} default={:?}", c.not_null, c.default);
        if let Some((rt, on_delete)) = c.references {
            let _ = write!(out, " references {} {}", schema.tables[rt].name, on_delete.keyword());
        }
        out.push('\n');
    }
    for (ii, ix) in t.indexes.iter().enumerate() {
        let _ = writeln!(out, "  index#{ii} unique={} {:?}", ix.unique, ix.cols);
    }
}

/// Empreinte de l'instruction de rang `si` de l'action. Calculée sur le
/// programme définitif, le champ `print` de l'instruction encore à zéro.
pub fn fingerprint(schema: &Schema, action: &Action, si: usize) -> u128 {
    let stmt = &action.stmts[si];
    let mut text = format!("{}\n{si}\n{stmt:?}\n", action.name);
    if let Some(b) = stmt.batch() {
        for i in &b.reads {
            if let Some(def) = action.value_def(*i) {
                let _ = write!(text, "value#{i} {} ", def.name);
                type_text(schema, def.ty, &mut text);
                text.push('\n');
            }
        }
    }
    for ti in tables(stmt) {
        table_text(schema, ti, &mut text);
    }
    let lo = fnv(text.as_bytes(), 0xcbf2_9ce4_8422_2325);
    let hi = fnv(text.as_bytes(), 0x6c62_272e_07bb_0142);
    // Jamais zéro : zéro est « pas encore calculée ».
    ((u128::from(hi) << 64) | u128::from(lo)).max(1)
}

/// Fixe l'empreinte de chaque instruction `in batches` du programme. Le
/// travail garde aussi les paramètres que lit la règle d'accès : elle est
/// rejugée à chaque lot (rapport n° 35, M1).
pub fn seal(schema: &Schema, actions: &mut [Action]) {
    for a in actions {
        let mut by_policy: Vec<usize> = Vec::new();
        if let Policy::Expr(e) = &a.policy {
            crate::compile::visit_expr(e, &mut |x| {
                if let CExpr::Param(i) = x
                    && !by_policy.contains(i)
                {
                    by_policy.push(*i);
                }
            });
        }
        for si in 0..a.stmts.len() {
            if a.stmts[si].batch().is_none() {
                continue;
            }
            if let CStmt::InsertSelect { batch: Some(b), .. }
            | CStmt::Update { batch: Some(b), .. }
            | CStmt::Delete { batch: Some(b), .. } = &mut a.stmts[si]
            {
                for i in &by_policy {
                    if !b.reads.contains(i) {
                        b.reads.push(*i);
                    }
                }
                b.reads.sort_unstable();
            }
            let print = fingerprint(schema, a, si);
            if let CStmt::InsertSelect { batch: Some(b), .. }
            | CStmt::Update { batch: Some(b), .. }
            | CStmt::Delete { batch: Some(b), .. } = &mut a.stmts[si]
            {
                b.print = print;
            }
        }
    }
}

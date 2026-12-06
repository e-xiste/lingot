//! Exécution des actions : une transaction, tout ou rien.

use crate::eval::{Exec, ExecError, Slots, check_policy};
use lingot_check::ir::*;
use lingot_store::rows::id_key;
use lingot_store::schema::{TREE_JOURNAL, TREE_META};
use lingot_store::value::{day_of, write_text};
use lingot_store::{Reader, WriteError, WriteTx, delete_row, insert_row, update_row};

fn write_error(e: WriteError) -> ExecError {
    match e {
        WriteError::Unique(..) => ExecError::Failed("unique_violation".into()),
        WriteError::ForeignKey(..) => ExecError::Failed("foreign_key_violation".into()),
        WriteError::NotNull(..) => ExecError::Failed("invalid_param".into()),
        WriteError::Store(e) => ExecError::Store(e),
    }
}

/// Exécute une action dans la transaction `w`. En cas d'échec, tout ce
/// qu'elle a écrit est défait ; les autres actions de la transaction restent.
/// `params` a un élément par paramètre déclaré. Rend les valeurs de `return`.
pub fn run_action(
    schema: &Schema,
    w: &WriteTx,
    action: &Action,
    params: Vec<Value>,
    user: Option<u64>,
    now: i64,
) -> Result<Vec<Value>, ExecError> {
    action_as(schema, w, action, params, user, false, now, now)
}

/// Exécute une action pour l'opérateur ou le planificateur : l'appelant a
/// vérifié le secret. Sans utilisateur ; une action dont la règle n'est pas
/// `operator` reste soumise à sa règle. `now` est l'instant que voit la
/// source (figé ou non), `real_now` l'instant réel, celui du journal.
pub fn run_action_operator(
    schema: &Schema,
    w: &WriteTx,
    action: &Action,
    params: Vec<Value>,
    now: i64,
    real_now: i64,
) -> Result<Vec<Value>, ExecError> {
    action_as(schema, w, action, params, None, true, now, real_now)
}

/// Comme `run_action`, avec deux instants : `now` pour la source, `real_now`
/// pour le journal (qui ne suit jamais une horloge figée).
pub fn run_action_at(
    schema: &Schema,
    w: &WriteTx,
    action: &Action,
    params: Vec<Value>,
    user: Option<u64>,
    now: i64,
    real_now: i64,
) -> Result<Vec<Value>, ExecError> {
    action_as(schema, w, action, params, user, false, now, real_now)
}

#[allow(clippy::too_many_arguments)]
fn action_as(
    schema: &Schema,
    w: &WriteTx,
    action: &Action,
    mut params: Vec<Value>,
    user: Option<u64>,
    operator: bool,
    now: i64,
    real_now: i64,
) -> Result<Vec<Value>, ExecError> {
    let mark = w.mark();
    params.resize(action.params.len() + action.nlets, Value::Null);
    match run_body(schema, w, action, &mut params, user, operator, now) {
        Ok(out) => {
            journal(schema, w, action, &params, user, real_now)?;
            Ok(out)
        }
        Err(e) => {
            w.rollback_to(mark)?;
            Err(e)
        }
    }
}

fn run_body(
    schema: &Schema,
    w: &WriteTx,
    action: &Action,
    params: &mut [Value],
    user: Option<u64>,
    operator: bool,
    now: i64,
) -> Result<Vec<Value>, ExecError> {
    let mut s = Slots::new(action.nslots);
    check_policy(
        &Exec::new(schema, w, params, user, now).as_operator(operator),
        &action.policy,
        &mut s,
    )?;
    let mut out = Vec::new();
    for stmt in &action.stmts {
        let ex = Exec::new(schema, w, params, user, now);
        let dynamic =
            |v: &InsertValue, ex: &Exec<'_, WriteTx>, s: &mut Slots, row: &[Value]| -> Result<Value, ExecError> {
                Ok(match v {
                    InsertValue::Expr(e) => ex.eval(e, s)?,
                    InsertValue::Now => Value::Ts(now),
                    InsertValue::Today => Value::Date(day_of(now)),
                    InsertValue::SessionUser => user.map_or(Value::Null, Value::Id),
                    InsertValue::FromSelect(i) => row[*i].clone(),
                })
            };
        match stmt {
            CStmt::Check { cond, code } => {
                if !matches!(ex.eval(cond, &mut s)?, Value::Bool(true)) {
                    return Err(ExecError::Failed(code.clone()));
                }
            }
            CStmt::InsertValues {
                table,
                values,
                on_conflict_nothing,
                let_param,
            } => {
                let mut vals = Vec::with_capacity(values.len());
                for v in values {
                    vals.push(dynamic(v, &ex, &mut s, &[])?);
                }
                insert_row(w, schema, *table, &mut vals, *on_conflict_nothing).map_err(write_error)?;
                if let Some((pi, col)) = let_param {
                    let v = std::mem::replace(&mut vals[*col], Value::Null);
                    params[*pi] = v;
                }
            }
            CStmt::LetSelect { param, query } => {
                // Lue dans la transaction, comme un `check exists` : les
                // écritures précédentes de l'action sont visibles.
                let v = ex
                    .query(query, &mut s, None)?
                    .rows
                    .into_iter()
                    .next()
                    .and_then(|r| r.into_iter().next())
                    .unwrap_or(Value::Null);
                params[*param] = v;
            }
            CStmt::InsertSelect {
                table,
                defaults,
                query,
                on_conflict_nothing,
                ..
            } => {
                let rows = ex.query(query, &mut s, None)?.rows;
                for row in rows {
                    let mut vals = Vec::with_capacity(defaults.len());
                    for v in defaults {
                        vals.push(dynamic(v, &ex, &mut s, &row)?);
                    }
                    insert_row(w, schema, *table, &mut vals, *on_conflict_nothing).map_err(write_error)?;
                }
            }
            CStmt::Update {
                table,
                query,
                sets,
                let_param,
            } => {
                let slot = query.steps[0].slot;
                let mut ids = Vec::new();
                ex.for_each(query, &mut s, &mut |s| {
                    ids.push(s.id(slot));
                    true
                })?;
                let t = &schema.tables[*table];
                let mut buf = Vec::new();
                let mut touched = 0i64;
                for id in ids {
                    if !w.get(t.tree, &id_key(id), &mut buf)? {
                        continue;
                    }
                    touched += 1;
                    let old = t.layout.decode(&buf, id);
                    s.bind(slot, *table, id, &buf);
                    let mut new = old.clone();
                    for (c, e) in sets {
                        new[*c] = ex.eval(e, &mut s)?;
                    }
                    update_row(w, schema, *table, id, &old, &new).map_err(write_error)?;
                }
                if let Some(pi) = let_param {
                    params[*pi] = Value::Int(touched);
                }
            }
            CStmt::Delete {
                table,
                query,
                let_param,
            } => {
                let slot = query.steps[0].slot;
                let mut ids = Vec::new();
                ex.for_each(query, &mut s, &mut |s| {
                    ids.push(s.id(slot));
                    true
                })?;
                // Lignes de cette table seulement : les suppressions en
                // cascade ne comptent pas.
                let mut touched = 0i64;
                for id in ids {
                    touched += i64::from(delete_row(w, schema, *table, id).map_err(write_error)?);
                }
                if let Some(pi) = let_param {
                    params[*pi] = Value::Int(touched);
                }
            }
            CStmt::Return { items } => {
                for (_, e, _) in items {
                    out.push(ex.eval(e, &mut s)?);
                }
            }
        }
    }
    Ok(out)
}

/// Ajoute l'entrée de journal : instant, utilisateur, action, paramètres.
fn journal(
    schema: &Schema,
    w: &WriteTx,
    action: &Action,
    params: &[Value],
    user: Option<u64>,
    now: i64,
) -> Result<(), ExecError> {
    let mut buf = Vec::new();
    let seq = if w.get(TREE_META, b"seq:journal", &mut buf)? && buf.len() == 8 {
        let mut a = [0u8; 8];
        a.copy_from_slice(&buf);
        u64::from_le_bytes(a)
    } else {
        1
    };
    w.put(TREE_META, b"seq:journal", &(seq + 1).to_le_bytes())?;
    let enums = schema.enum_values();
    let mut line = format!("{now}\t{}\t{}", user.unwrap_or(0), action.name);
    for (p, v) in action.params.iter().zip(params) {
        line.push('\t');
        line.push_str(&p.name);
        line.push('=');
        if v.is_null() {
            line.push_str("\\N");
        } else {
            let mut t = String::new();
            write_text(v, p.ty, &enums, &mut t);
            for c in t.chars() {
                match c {
                    '\t' => line.push_str("\\t"),
                    '\n' => line.push_str("\\n"),
                    '\\' => line.push_str("\\\\"),
                    c => line.push(c),
                }
            }
        }
    }
    w.put(TREE_JOURNAL, &seq.to_be_bytes(), line.as_bytes())?;
    Ok(())
}

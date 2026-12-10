//! Appel d'une fonction d'extension (`let v = f(args);`) depuis une action.
//!
//! L'appel a lieu dans la transaction de l'action, sur le fil d'écriture.
//! Le module ne voit que ses arguments et ne touche à rien : s'il échoue,
//! l'action rend un code et tout ce qu'elle a écrit est défait, comme pour
//! un `check`.
//!
//! | Issue                                   | Code de l'action   | Statut |
//! |-----------------------------------------|--------------------|--------|
//! | carburant, mémoire ou résultat au-delà  | `too_costly`       | 400    |
//! | piège (panique, accès hors mémoire...)  | `extension_failed` | 500    |
//! | résultat qui n'a pas le type déclaré    | `extension_failed` | 500    |
//!
//! Un argument `null` donne `null` sans appel : le module ne reçoit jamais
//! de valeur absente.

use crate::eval::ExecError;
use lingot_check::ir::ExtFn;
use lingot_ext::{Arg, CallError, Ret};
use lingot_store::value::{ColType, Value};

fn failed(action: &str, func: &ExtFn, why: &str) -> ExecError {
    // La cause va à l'opérateur ; l'appelant ne reçoit que le code.
    eprintln!(
        "lingot: action {action}: extension function {} (ext/{}) failed: {why}",
        func.name, func.module_name
    );
    ExecError::Failed("extension_failed".into())
}

/// Appelle `func` avec `args`, déjà évalués et du type déclaré.
pub fn call(action: &str, func: &ExtFn, args: &[Value]) -> Result<Value, ExecError> {
    let mut wire = Vec::with_capacity(args.len());
    for v in args {
        wire.push(match v {
            Value::Null => return Ok(Value::Null),
            Value::Int(n) => Arg::Int(*n),
            Value::Bool(b) => Arg::Bool(*b),
            Value::Text(t) => Arg::Bytes(t.as_bytes()),
            _ => {
                return Err(failed(
                    action,
                    func,
                    "an argument has a type that does not cross the boundary",
                ));
            }
        });
    }
    let ret = match func.module.call(&func.name, &func.sig, &wire, &func.limits) {
        Ok((ret, _fuel)) => ret,
        Err(CallError::Fuel | CallError::Memory) => return Err(ExecError::Failed("too_costly".into())),
        Err(CallError::Trap(why)) => return Err(failed(action, func, &why)),
    };
    Ok(match (func.ret, ret) {
        (ColType::Int | ColType::Decimal(_), Ret::Int(n)) => Value::Int(n),
        (ColType::Bool, Ret::Bool(b)) => Value::Bool(b),
        (ColType::Text | ColType::Json, Ret::Bytes(None)) => Value::Null,
        (ColType::Text, Ret::Bytes(Some(bytes))) => match String::from_utf8(bytes) {
            Ok(t) => Value::Text(t.into()),
            Err(_) => return Err(failed(action, func, "the `text` result is not valid UTF-8")),
        },
        (ColType::Json, Ret::Bytes(Some(bytes))) => {
            // Même contrôle qu'un `json` reçu d'un appelant : valide, sans
            // clé en double, dans la taille d'un document. Le document
            // `null` est la valeur nulle.
            match std::str::from_utf8(&bytes)
                .ok()
                .and_then(lingot_syntax::json::canonical)
            {
                Some(doc) if doc == "null" => Value::Null,
                Some(doc) => Value::Text(doc.into()),
                None => {
                    return Err(failed(
                        action,
                        func,
                        "the `json` result is not a valid document (RFC 8259, no duplicate key, 65536 bytes at most)",
                    ));
                }
            }
        }
        _ => return Err(failed(action, func, "the result has another type than declared")),
    })
}

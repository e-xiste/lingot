//! Appel d'une fonction d'extension (`let v = f(args);`) depuis une action.
//!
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
//!
//! **Où l'appel s'exécute.** Le fil d'écriture est unique : un module lent
//! appelé dans la transaction retarde toutes les écritures. Deux règles :
//!
//! - un appel `early` (ses arguments ne dépendent que de l'entrée de
//!   l'action) est fait par `prepare`, avant la transaction et hors du fil
//!   d'écriture. Dans la transaction, l'instruction réévalue ses arguments
//!   et prend le résultat préparé s'ils sont les mêmes : un module est une
//!   fonction pure, le résultat est celui qu'un appel sur place aurait
//!   rendu. Sans résultat préparé (action planifiée, suite d'un effet), elle
//!   appelle sur place ;
//! - les autres appels d'une action (un argument vient d'une lecture) se
//!   font dans la transaction.
//!
//! **Borne.** Le carburant se compte par action, pas par appel : les appels
//! `early` d'une action se partagent `ACTION_FUEL`, ses appels faits dans la
//! transaction aussi. Une action préparée ne retient donc jamais le fil
//! d'écriture plus longtemps qu'un budget, quel que soit le nombre de ses
//! appels ; une action non préparée, deux. L'issue d'une action ne dépend
//! pas de la préparation : les deux comptes sont tenus de la même façon
//! avec ou sans elle.

use crate::eval::{Exec, ExecError, Slots};
use lingot_check::ir::{Action, CStmt, ExtFn, Policy};
use lingot_ext::{Arg, CallError, Ret};
use lingot_store::db::ScanFn;
use lingot_store::value::{ColType, Value};
use lingot_store::{Schema, StoreError};
use std::ops::Bound;

/// Carburant d'une action pour ses appels `early`, et autant pour ses appels
/// faits dans la transaction : la borne d'un appel (`Limits::default`).
pub const ACTION_FUEL: u64 = 100_000_000;

/// Pourquoi un appel n'a pas rendu de valeur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Carburant, mémoire ou résultat au-delà de la borne.
    TooCostly,
    /// Piège, ou résultat qui n'a pas le type déclaré : la cause, pour
    /// l'opérateur.
    Failed(String),
}

impl Failure {
    /// Le code que rend l'action. La cause d'un piège va à l'opérateur, sur
    /// la sortie d'erreur ; l'appelant ne reçoit que le code.
    pub fn into_error(self, action: &str, func: &ExtFn) -> ExecError {
        match self {
            Failure::TooCostly => ExecError::Failed("too_costly".into()),
            Failure::Failed(why) => {
                eprintln!(
                    "lingot: action {action}: extension function {} (ext/{}) failed: {why}",
                    func.name, func.module_name
                );
                ExecError::Failed("extension_failed".into())
            }
        }
    }
}

fn failed(why: &str) -> Failure {
    Failure::Failed(why.into())
}

/// Un appel fait avant la transaction : l'instruction, les arguments reçus,
/// l'issue et le carburant consommé.
#[derive(Clone, Debug)]
struct Early {
    stmt: usize,
    args: Vec<Value>,
    out: Result<(Value, u64), Failure>,
}

/// Les appels `early` d'une action, faits par `prepare` hors du fil
/// d'écriture. Vide : chaque appel se fait sur place.
#[derive(Clone, Debug, Default)]
pub struct Prepared(Vec<Early>);

impl Prepared {
    /// L'issue préparée pour l'instruction `stmt`, si elle a été calculée
    /// pour ces arguments-là.
    pub(crate) fn get(&self, stmt: usize, args: &[Value]) -> Option<Result<(Value, u64), Failure>> {
        self.0
            .iter()
            .find(|e| e.stmt == stmt && e.args == args)
            .map(|e| e.out.clone())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Carburant dépensé par ces appels : le compte de chacun, et le budget
    /// entier dès que l'un a échoué (rapport n° 61, M1 : le débit des appels
    /// d'un appelant se compte en carburant).
    pub fn spent(&self) -> u64 {
        if self.0.iter().any(|e| e.out.is_err()) {
            return ACTION_FUEL;
        }
        self.0.iter().map(|e| e.out.as_ref().map_or(0, |(_, used)| *used)).sum()
    }
}

/// Un lecteur sans base : les arguments d'un appel `early` ne lisent aucune
/// table (`lingot check` le garantit) ; toute lecture est une erreur.
struct NoStore;

impl lingot_store::Reader for NoStore {
    fn get(&self, _: usize, _: &[u8], _: &mut Vec<u8>) -> Result<bool, StoreError> {
        Err(no_store())
    }
    fn contains(&self, _: usize, _: &[u8]) -> Result<bool, StoreError> {
        Err(no_store())
    }
    fn scan(&self, _: usize, _: Bound<&[u8]>, _: Bound<&[u8]>, _: &mut ScanFn<'_>) -> Result<(), StoreError> {
        Err(no_store())
    }
    fn scan_rev(&self, _: usize, _: Bound<&[u8]>, _: Bound<&[u8]>, _: &mut ScanFn<'_>) -> Result<(), StoreError> {
        Err(no_store())
    }
}

fn no_store() -> StoreError {
    StoreError("an extension argument read the store before the transaction".into())
}

/// Vrai si l'action a un appel à faire avant la transaction.
pub fn has_early(action: &Action) -> bool {
    action
        .stmts
        .iter()
        .any(|s| matches!(s, CStmt::LetExtern { early: true, .. }))
}

/// Vrai si l'action a un appel qui se fera dans la transaction.
pub fn has_late(action: &Action) -> bool {
    action
        .stmts
        .iter()
        .any(|s| matches!(s, CStmt::LetExtern { early: false, .. }))
}

/// Fait, hors de toute transaction, les appels `early` de l'action pour ces
/// paramètres. À appeler hors du fil d'écriture ; coûte au plus `ACTION_FUEL`. `user` et `operator` : ceux que recevra l'exécution.
///
/// S'arrête au premier appel qui échoue, et à la première condition `check`
/// connue d'avance qui refuse : l'action s'arrêtera là, ou avant. Sans
/// compte, une action qui en demande un ne prépare rien.
pub fn prepare(schema: &Schema, action: &Action, params: &[Value], user: Option<u64>, operator: bool) -> Prepared {
    let mut done = Vec::new();
    let refused = match action.policy {
        Policy::Public => false,
        Policy::Authenticated | Policy::Expr(_) => user.is_none() || operator,
        Policy::Operator => !operator,
    };
    if refused || !has_early(action) {
        return Prepared(done);
    }
    let user = if operator { None } else { user };
    let nparams = action.params.len();
    let mut vals = params.to_vec();
    vals.resize(nparams + action.nlets, Value::Null);
    let mut known = Vec::new();
    let mut fuel = ACTION_FUEL;
    for (si, stmt) in action.stmts.iter().enumerate() {
        match stmt {
            CStmt::Check { cond, .. } if lingot_check::compile::input_only(cond, nparams, &known) => {
                let ex = Exec::new(schema, &NoStore, &vals, user, 0).as_operator(operator);
                match ex.eval(cond, &mut Slots::new(action.nslots)) {
                    Ok(Value::Bool(true)) => {}
                    _ => break,
                }
            }
            CStmt::LetExtern {
                param,
                func,
                args,
                early: true,
            } => {
                let ex = Exec::new(schema, &NoStore, &vals, user, 0).as_operator(operator);
                let mut s = Slots::new(action.nslots);
                let mut argv = Vec::with_capacity(args.len());
                for a in args {
                    match ex.eval(a, &mut s) {
                        Ok(v) => argv.push(v),
                        // `overflow`, `division_by_zero` : l'action le dira.
                        Err(_) => return Prepared(done),
                    }
                }
                let out = call(func, &argv, fuel);
                let stop = out.is_err();
                if let Ok((v, used)) = &out {
                    vals[*param] = v.clone();
                    known.push(*param);
                    fuel -= used;
                }
                done.push(Early {
                    stmt: si,
                    args: argv,
                    out,
                });
                if stop {
                    break;
                }
            }
            _ => {}
        }
    }
    Prepared(done)
}

/// Appelle `func` avec `args`, déjà évalués et du type déclaré, sous `fuel`
/// unités de carburant au plus. Rend aussi le carburant consommé.
pub fn call(func: &ExtFn, args: &[Value], fuel: u64) -> Result<(Value, u64), Failure> {
    let mut wire = Vec::with_capacity(args.len());
    for v in args {
        wire.push(match v {
            Value::Null => return Ok((Value::Null, 0)),
            Value::Int(n) => Arg::Int(*n),
            Value::Bool(b) => Arg::Bool(*b),
            Value::Text(t) => Arg::Bytes(t.as_bytes()),
            _ => return Err(failed("an argument has a type that does not cross the boundary")),
        });
    }
    let limits = lingot_ext::Limits {
        fuel: fuel.min(func.limits.fuel),
        ..func.limits
    };
    let (ret, used) = match func.module.call(&func.name, &func.sig, &wire, &limits) {
        Ok(done) => done,
        Err(CallError::Fuel | CallError::Memory) => return Err(Failure::TooCostly),
        Err(CallError::Trap(why)) => return Err(failed(&why)),
    };
    let value = convert(func, ret)?;
    Ok((value, used))
}

fn convert(func: &ExtFn, ret: Ret) -> Result<Value, Failure> {
    Ok(match (func.ret, ret) {
        (ColType::Int | ColType::Decimal(_), Ret::Int(n)) => Value::Int(n),
        (ColType::Bool, Ret::Bool(b)) => Value::Bool(b),
        (ColType::Text | ColType::Json, Ret::Bytes(None)) => Value::Null,
        (ColType::Text, Ret::Bytes(Some(bytes))) => match String::from_utf8(bytes) {
            Ok(t) => Value::Text(t.into()),
            Err(_) => return Err(failed("the `text` result is not valid UTF-8")),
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
                    // Rapport n° 61, m8 : la profondeur est une des causes.
                    return Err(failed(&format!(
                        "the `json` result is not a valid document (RFC 8259, no duplicate key, 65536 bytes at most, {} levels of nesting at most)",
                        lingot_syntax::json::MAX_DEPTH
                    )));
                }
            }
        }
        _ => return Err(failed("the result has another type than declared")),
    })
}
